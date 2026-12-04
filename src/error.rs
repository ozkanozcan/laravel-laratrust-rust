//! Typed errors.

use crate::types::Kind;

/// Result type used across the crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Everything that can go wrong.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A role, permission or team given by name (or key) does not exist.
    #[error("no {kind} found for [{reference}]")]
    NotFound {
        /// What was looked up.
        kind: Kind,
        /// The name or key that matched nothing.
        reference: String,
    },
    /// A record with the same name already exists.
    #[error("a {kind} named [{name}] already exists")]
    Duplicate {
        /// The kind of record.
        kind: Kind,
        /// The name that is taken.
        name: String,
    },
    /// A name that cannot be stored, such as an empty one.
    #[error("invalid name: {0}")]
    InvalidName(String),
    /// A middleware parameter list that does not fit, so a mistyped team is never ignored.
    #[error("unexpected Laratrust middleware parameter [{0}]. The team must come before the options.")]
    InvalidParameter(String),
    /// An invalid seeder structure.
    #[error("invalid seeder configuration: {0}")]
    Seeder(String),
    /// An invalid setting, such as a table name that is not a plain identifier.
    #[error("invalid setting: {0}")]
    Settings(String),
    /// The storage backend failed (a database error, for example).
    #[error("storage error: {0}")]
    Store(String),
    /// A cached value could not be encoded.
    #[error("cache error: {0}")]
    Cache(#[from] serde_json::Error),
}

impl Error {
    /// A [`Error::Store`] from anything printable.
    pub fn store(error: impl std::fmt::Display) -> Self {
        Self::Store(error.to_string())
    }
}
