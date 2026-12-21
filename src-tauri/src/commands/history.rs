use crate::database::repositories::history_repo;
use crate::database::Database;
use crate::models::AnalyticsSummary;
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub async fn get_analytics_summary(
    range_days: Option<u32>,
    db: State<'_, Arc<Database>>,
) -> Result<AnalyticsSummary, String> {
    let db_arc = Arc::clone(db.inner());
    tauri::async_runtime::spawn_blocking(move || {
        history_repo::get_analytics_summary(&db_arc, range_days).map_err(|e| e.message)
    })
    .await
    .map_err(|_| "Analytics aggregation task failed.".to_string())?
}

#[tauri::command]
pub fn clear_listening_history(db: State<'_, Arc<Database>>) -> Result<(), String> {
    history_repo::clear_listening_history(&db).map_err(|e| e.message)
}
