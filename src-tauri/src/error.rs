use serde::Serialize;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    UnauthorizedDirectory,
    UnauthorizedPath,
    LyricsFileExists,
    ValidationError,
    NotFound,
    IoError,
    AudioDeviceError,
    DecodeError,
    SeekError,
    LockError,
    PlatformError,
    InternalError,
}

#[derive(Debug, Clone, Serialize)]
pub struct AppError {
    pub code: ErrorCode,
    pub message: String,
}

impl AppError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn validation(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::ValidationError, message)
    }

    pub fn unauthorized_dir(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::UnauthorizedDirectory, message)
    }

    pub fn unauthorized_path(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::UnauthorizedPath, message)
    }

    pub fn lyrics_exists(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::LyricsFileExists, message)
    }

    pub fn audio_device(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::AudioDeviceError, message)
    }

    pub fn decode(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::DecodeError, message)
    }

    pub fn seek(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::SeekError, message)
    }

    pub fn lock(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::LockError, message)
    }

    pub fn io(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::IoError, message)
    }

    pub fn platform(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::PlatformError, message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InternalError, message)
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.code, self.message)
    }
}

impl std::error::Error for AppError {}

impl From<AppError> for String {
    fn from(err: AppError) -> Self {
        err.message
    }
}
