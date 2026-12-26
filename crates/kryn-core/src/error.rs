use serde::ser::SerializeStruct;

/// Errors produced by the core. Serialized to the frontend as `{ code, message }`
/// (docs/DESIGN.md §4.8).
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    /// The database was written by a newer Kryn version. We refuse to open it
    /// rather than risk corrupting data with an older schema.
    #[error("database {db} has schema version {found}, this build only knows up to {supported}")]
    SchemaTooNew { db: &'static str, found: u32, supported: u32 },

    #[error("migration {version} of database {db} failed: {source}")]
    Migration { db: &'static str, version: u32, source: rusqlite::Error },

    /// The request is invalid (bad path, bad argument…). Message is user-facing.
    #[error("{0}")]
    InvalidInput(String),

    #[error("{0}")]
    AlreadyExists(String),

    /// A document needs a password. User-facing.
    #[error("{0}")]
    Locked(String),

    #[error("{0}")]
    NotFound(String),

    /// A model server could not be reached or answered with an error. User-facing.
    #[error("{0}")]
    Provider(String),

    /// A model server refused for now: too many requests, or too much work. User-facing.
    #[error("{message}")]
    Busy {
        message: String,
        /// How long it asks to wait.
        after: Option<std::time::Duration>,
    },

    #[error("internal error: {0}")]
    Internal(String),
}

impl CoreError {
    /// Stable machine-readable code for the frontend.
    pub fn code(&self) -> &'static str {
        match self {
            CoreError::Db(_) => "db",
            CoreError::Io(_) => "io",
            CoreError::Json(_) => "json",
            CoreError::SchemaTooNew { .. } => "schema_too_new",
            CoreError::Migration { .. } => "migration",
            CoreError::InvalidInput(_) => "invalid_input",
            CoreError::AlreadyExists(_) => "already_exists",
            CoreError::Locked(_) => "locked",
            CoreError::NotFound(_) => "not_found",
            CoreError::Provider(_) | CoreError::Busy { .. } => "provider",
            CoreError::Internal(_) => "internal",
        }
    }
}

impl serde::Serialize for CoreError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        let mut st = s.serialize_struct("AppError", 2)?;
        st.serialize_field("code", self.code())?;
        st.serialize_field("message", &self.to_string())?;
        st.end()
    }
}

pub type Result<T> = std::result::Result<T, CoreError>;
