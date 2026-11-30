use std::fmt;

/// Error type for everything the backend does. Serialises to a plain message
/// so Tauri commands can return it straight to the frontend.
#[derive(Debug)]
pub enum AppError {
    Db(rusqlite::Error),
    Migration(rusqlite_migration::Error),
    Io(std::io::Error),
    Json(serde_json::Error),
    Msg(String),
    /// A background job was cancelled by the user.
    Cancelled,
}

pub type AppResult<T> = Result<T, AppError>;

impl AppError {
    pub fn msg(s: impl Into<String>) -> Self {
        AppError::Msg(s.into())
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AppError::Db(e) => write!(f, "Database error: {e}"),
            AppError::Migration(e) => write!(f, "Database migration failed: {e}"),
            AppError::Io(e) => write!(f, "File error: {e}"),
            AppError::Json(e) => write!(f, "Data error: {e}"),
            AppError::Msg(m) => f.write_str(m),
            AppError::Cancelled => f.write_str("Cancelled"),
        }
    }
}

impl std::error::Error for AppError {}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        AppError::Db(e)
    }
}
impl From<rusqlite_migration::Error> for AppError {
    fn from(e: rusqlite_migration::Error) -> Self {
        AppError::Migration(e)
    }
}
impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        AppError::Io(e)
    }
}
impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        AppError::Json(e)
    }
}

impl serde::Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}
