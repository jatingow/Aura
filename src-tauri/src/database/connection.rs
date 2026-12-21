use crate::database::migrations::{run_migrations, run_migrations_to, LATEST_SCHEMA_VERSION};
use crate::error::AppError;
use rusqlite::{backup::Backup, Connection, OpenFlags};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

pub struct Database {
    conn: Mutex<Connection>,
    #[allow(dead_code)]
    db_path: Option<PathBuf>,
}

impl Database {
    pub fn open_at(path: &Path) -> Result<Self, AppError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| AppError::io(format!("Could not create database directory: {e}")))?;
        }

        let mut conn = Connection::open(path)
            .map_err(|e| AppError::io(format!("Could not open SQLite database: {e}")))?;

        configure_connection(&conn)?;

        if let Err(err) = run_migrations(&mut conn) {
            return Err(AppError::io(format!("Database migration failed: {err}")));
        }

        Ok(Self {
            conn: Mutex::new(conn),
            db_path: Some(path.to_path_buf()),
        })
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self, AppError> {
        let mut conn = Connection::open_in_memory()
            .map_err(|e| AppError::io(format!("Could not open in-memory database: {e}")))?;
        configure_connection(&conn)?;
        run_migrations(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            db_path: None,
        })
    }

    pub fn lock_conn(&self) -> Result<MutexGuard<'_, Connection>, AppError> {
        self.conn
            .lock()
            .map_err(|_| AppError::lock("Database connection lock error."))
    }

    #[allow(dead_code)]
    pub fn db_path(&self) -> Option<&Path> {
        self.db_path.as_deref()
    }

    /// Create a consistent backup without overwriting an existing file.
    pub fn backup_to(&self, dest_path: &Path) -> Result<(), AppError> {
        let parent = dest_path
            .parent()
            .ok_or_else(|| AppError::validation("Backup needs a parent directory."))?;
        if !parent.is_dir() {
            return Err(AppError::validation("Backup directory does not exist."));
        }
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dest_path)
            .map_err(|e| AppError::io(format!("Could not create new backup file: {e}")))?;
        let result = (|| {
            let src = self.lock_conn()?;
            let mut dest = Connection::open(dest_path)
                .map_err(|e| AppError::io(format!("Could not open backup: {e}")))?;
            copy_database(&src, &mut dest)
        })();
        if result.is_err() {
            let _ = fs::remove_file(dest_path);
        }
        result
    }

    /// Stage, validate, and migrate a read-only backup before touching live data.
    fn stage_backup(backup_path: &Path) -> Result<Connection, AppError> {
        crate::fs_security::ensure_not_symlink(backup_path).map_err(AppError::validation)?;
        let metadata = fs::metadata(backup_path)
            .map_err(|e| AppError::validation(format!("Invalid backup: {e}")))?;
        if !metadata.is_file() || metadata.len() > 512 * 1024 * 1024 {
            return Err(AppError::validation(
                "Backup must be a regular SQLite file no larger than 512 MB.",
            ));
        }
        let src = Connection::open_with_flags(backup_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| AppError::validation(format!("Invalid SQLite backup: {e}")))?;
        let mut staged = Connection::open_in_memory().map_err(|e| AppError::io(e.to_string()))?;
        copy_database(&src, &mut staged)?;
        let version: i64 = staged
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |r| r.get(0),
            )
            .map_err(|_| AppError::validation("Backup is not an Aura database."))?;
        if !(1..=LATEST_SCHEMA_VERSION).contains(&version) {
            return Err(AppError::validation(
                "Unsupported Aura backup schema version.",
            ));
        }
        let mut reference =
            Connection::open_in_memory().map_err(|e| AppError::io(e.to_string()))?;
        run_migrations_to(&mut reference, version)?;
        if schema_signature(&staged)? != schema_signature(&reference)? {
            return Err(AppError::validation(
                "Backup schema differs from Aura's known schema.",
            ));
        }
        let integrity: String = staged
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .map_err(|e| AppError::validation(format!("Backup integrity check failed: {e}")))?;
        if integrity != "ok" {
            return Err(AppError::validation(
                "Backup failed SQLite integrity check.",
            ));
        }
        let foreign_key_errors: i64 = staged
            .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| {
                r.get(0)
            })
            .map_err(|e| AppError::validation(e.to_string()))?;
        if foreign_key_errors != 0 {
            return Err(AppError::validation(
                "Backup contains invalid foreign keys.",
            ));
        }
        configure_connection(&staged)?;
        run_migrations(&mut staged)?;
        Ok(staged)
    }

    #[cfg(test)]
    pub fn restore_from(&self, backup_path: &Path) -> Result<(), AppError> {
        self.restore_authorized(backup_path, None)
    }

    /// Restored data never grants filesystem access. Disable unapproved roots and
    /// tracks while preserving playlists, favorites, and listening history.
    pub fn restore_authorized(
        &self,
        backup_path: &Path,
        approved: Option<&[String]>,
    ) -> Result<(), AppError> {
        let staged = Self::stage_backup(backup_path)?;
        if let Some(approved) = approved {
            let folders: Vec<(i64, String)> = {
                let mut stmt = staged
                    .prepare("SELECT id, path FROM music_folders")
                    .map_err(|e| AppError::io(e.to_string()))?;
                let rows = stmt
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                    .map_err(|e| AppError::io(e.to_string()))?;
                rows.collect::<Result<_, _>>()
                    .map_err(|e| AppError::io(e.to_string()))?
            };
            for (id, path) in folders {
                if !approved.contains(&path) {
                    staged
                        .execute("UPDATE music_folders SET enabled=0 WHERE id=?1", [id])
                        .map_err(|e| AppError::io(e.to_string()))?;
                    staged
                        .execute("UPDATE tracks SET is_available=0 WHERE folder_id=?1", [id])
                        .map_err(|e| AppError::io(e.to_string()))?;
                }
            }
            let tracks: Vec<(String, String)> = {
                let mut stmt = staged
                    .prepare("SELECT id, path FROM tracks WHERE is_available=1")
                    .map_err(|e| AppError::io(e.to_string()))?;
                let rows = stmt
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                    .map_err(|e| AppError::io(e.to_string()))?;
                rows.collect::<Result<_, _>>()
                    .map_err(|e| AppError::io(e.to_string()))?
            };
            let roots: Vec<_> = approved.iter().map(PathBuf::from).collect();
            for (id, path) in tracks {
                if crate::fs_security::validate_existing_audio_file(Path::new(&path), &roots)
                    .is_err()
                {
                    staged
                        .execute("UPDATE tracks SET is_available=0 WHERE id=?1", [id])
                        .map_err(|e| AppError::io(e.to_string()))?;
                }
            }
            // Imported paths must never silently enable outbound lyrics lookup.
            staged.execute("INSERT INTO settings VALUES ('aura_offline_mode','true',0), ('aura_lyrics_fallback','false',0), ('legacy_localstorage_migrated_v1','true',0), ('aura_preferences_migrated_v2','true',0) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [])
                .map_err(|e| AppError::io(e.to_string()))?;
        }
        let mut dest = self.lock_conn()?;
        copy_database(&staged, &mut dest)
    }
}

fn copy_database(src: &Connection, dest: &mut Connection) -> Result<(), AppError> {
    let backup = Backup::new(src, dest)
        .map_err(|e| AppError::io(format!("Could not initialize SQLite backup: {e}")))?;
    backup
        .run_to_completion(100, Duration::from_millis(10), None)
        .map_err(|e| AppError::io(format!("SQLite copy failed: {e}")))
}

fn schema_signature(conn: &Connection) -> Result<Vec<(String, String, String, String)>, AppError> {
    let mut stmt = conn
        .prepare(
            "SELECT type, name, tbl_name, COALESCE(sql, '') FROM sqlite_master
        WHERE name NOT GLOB 'sqlite_autoindex_*' AND name != 'sqlite_sequence' ORDER BY type, name",
        )
        .map_err(|e| AppError::validation(e.to_string()))?;
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .map_err(|e| AppError::validation(e.to_string()))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| AppError::validation(e.to_string()))
}

fn configure_connection(conn: &Connection) -> Result<(), AppError> {
    conn.busy_timeout(Duration::from_millis(5000))
        .map_err(|e| AppError::io(format!("Could not set SQLite busy timeout: {e}")))?;
    conn.execute_batch(
        "
        PRAGMA foreign_keys = ON;
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        ",
    )
    .map_err(|e| AppError::io(format!("Could not configure SQLite pragmas: {e}")))?;
    Ok(())
}
