//! Framework-independent settings, the counterpart of `config/laratrust.php`.

use crate::error::{Error, Result};

/// The table names (`laratrust.tables`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tables {
    /// Roles.
    pub roles: String,
    /// Permissions.
    pub permissions: String,
    /// Teams.
    pub teams: String,
    /// Roles given to users (and teams).
    pub role_user: String,
    /// Permissions given to users (and teams).
    pub permission_user: String,
    /// Permissions of roles.
    pub permission_role: String,
}

impl Default for Tables {
    fn default() -> Self {
        Self {
            roles: "roles".into(),
            permissions: "permissions".into(),
            teams: "teams".into(),
            role_user: "role_user".into(),
            permission_user: "permission_user".into(),
            permission_role: "permission_role".into(),
        }
    }
}

/// The column names of the pivot tables (`laratrust.foreign_keys`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForeignKeys {
    /// The user key column.
    pub user: String,
    /// The role key column.
    pub role: String,
    /// The permission key column.
    pub permission: String,
    /// The team key column.
    pub team: String,
}

impl Default for ForeignKeys {
    fn default() -> Self {
        Self {
            user: "user_id".into(),
            role: "role_id".into(),
            permission: "permission_id".into(),
            team: "team_id".into(),
        }
    }
}

/// The cache of roles and permissions across requests (`laratrust.cache`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheSettings {
    /// Whether to use the store's cache at all.
    pub enabled: bool,
    /// How long to keep entries, in seconds.
    pub expiration_seconds: u64,
}

impl Default for CacheSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            expiration_seconds: 3600,
        }
    }
}

/// What the middleware does with a request that is not allowed (`laratrust.middleware.handling`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Handling {
    /// Answer with an error status.
    Abort {
        /// The status, `403` by default.
        code: u16,
        /// The message.
        message: String,
    },
    /// Redirect somewhere else.
    Redirect {
        /// Where to, `/home` by default.
        url: String,
        /// The session key of the flashed message.
        message_key: String,
        /// The flashed message; empty flashes nothing.
        message: String,
    },
}

impl Default for Handling {
    fn default() -> Self {
        Self::Abort {
            code: 403,
            message: "User does not have any of the necessary access rights.".into(),
        }
    }
}

/// Every setting the engine reads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    /// Table names.
    pub tables: Tables,
    /// Pivot column names.
    pub foreign_keys: ForeignKeys,
    /// The cache.
    pub cache: CacheSettings,
    /// Whether the teams feature is on (`laratrust.teams.enabled`).
    pub teams: bool,
    /// Whether a check without a team only matches assignments without a team (`laratrust.teams.strict_check`).
    pub teams_strict_check: bool,
    /// What the middleware does when a request is refused.
    pub handling: Handling,
    /// Whether a permission can be checked as a gate (`laratrust.permissions_as_gates`).
    pub permissions_as_gates: bool,
}

impl Settings {
    /// Check that every table and column name is a plain identifier (letters, digits and underscores), so the names can
    /// be put into SQL safely.
    ///
    /// # Errors
    ///
    /// [`Error::Settings`] naming the first offender.
    pub fn validate(&self) -> Result<()> {
        let tables = &self.tables;
        let keys = &self.foreign_keys;

        for (setting, value) in [
            ("tables.roles", &tables.roles),
            ("tables.permissions", &tables.permissions),
            ("tables.teams", &tables.teams),
            ("tables.role_user", &tables.role_user),
            ("tables.permission_user", &tables.permission_user),
            ("tables.permission_role", &tables.permission_role),
            ("foreign_keys.user", &keys.user),
            ("foreign_keys.role", &keys.role),
            ("foreign_keys.permission", &keys.permission),
            ("foreign_keys.team", &keys.team),
        ] {
            if !is_identifier(value) {
                return Err(Error::Settings(format!(
                    "{setting} must be letters, digits and underscores, got [{value}]"
                )));
            }
        }

        if self.cache.enabled && self.cache.expiration_seconds == 0 {
            return Err(Error::Settings(
                "cache.expiration_seconds must be greater than zero".into(),
            ));
        }

        Ok(())
    }
}

fn is_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !value.starts_with(|c: char| c.is_ascii_digit())
}
