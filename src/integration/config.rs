use ::laravel::config::Section;

use crate::settings::{CacheSettings, ForeignKeys, Handling, Settings, Tables};

/// The `laratrust` configuration section, read from the environment. It maps to `config/laratrust.php` of the PHP
/// package (the model classes, the morph map and the panel have no counterpart).
///
/// Change single fields in `src/app.rs` with `config.section_mut::<LaratrustConfig>().teams = true`.
#[derive(Debug, Clone, Section)]
pub struct LaratrustConfig {
    /// Use the framework's cache for roles and permissions (`laratrust.cache.enabled`).
    #[env("LARATRUST_ENABLE_CACHE", default = false)]
    pub cache_enabled: bool,
    /// Seconds to keep cached roles and permissions (`laratrust.cache.expiration_time`).
    #[env("LARATRUST_CACHE_EXPIRATION", default = 3600)]
    pub cache_expiration: u64,
    /// The `user_type` stored in the pivot tables for your users, and used by the middleware and view sharing.
    #[env("LARATRUST_USER_TYPE", default = "users")]
    pub user_type: String,
    /// Turn the teams feature on (`laratrust.teams.enabled`). Decide before the first `migrate`: it adds the `teams`
    /// table and the team column of the pivot tables.
    #[env("LARATRUST_TEAMS", default = false)]
    pub teams: bool,
    /// A check without a team only matches assignments without a team (`laratrust.teams.strict_check`).
    #[env("LARATRUST_TEAMS_STRICT_CHECK", default = false)]
    pub teams_strict_check: bool,
    /// The roles table (`laratrust.tables.roles`).
    #[env("LARATRUST_TABLE_ROLES", default = "roles")]
    pub table_roles: String,
    /// The permissions table.
    #[env("LARATRUST_TABLE_PERMISSIONS", default = "permissions")]
    pub table_permissions: String,
    /// The teams table.
    #[env("LARATRUST_TABLE_TEAMS", default = "teams")]
    pub table_teams: String,
    /// The table that gives roles to users.
    #[env("LARATRUST_TABLE_ROLE_USER", default = "role_user")]
    pub table_role_user: String,
    /// The table that gives permissions to users.
    #[env("LARATRUST_TABLE_PERMISSION_USER", default = "permission_user")]
    pub table_permission_user: String,
    /// The table that gives permissions to roles.
    #[env("LARATRUST_TABLE_PERMISSION_ROLE", default = "permission_role")]
    pub table_permission_role: String,
    /// The user key column (`laratrust.foreign_keys.user`).
    #[env("LARATRUST_FOREIGN_KEY_USER", default = "user_id")]
    pub foreign_key_user: String,
    /// The role key column.
    #[env("LARATRUST_FOREIGN_KEY_ROLE", default = "role_id")]
    pub foreign_key_role: String,
    /// The permission key column.
    #[env("LARATRUST_FOREIGN_KEY_PERMISSION", default = "permission_id")]
    pub foreign_key_permission: String,
    /// The team key column.
    #[env("LARATRUST_FOREIGN_KEY_TEAM", default = "team_id")]
    pub foreign_key_team: String,
    /// What the middleware does with a refused request: `abort` or `redirect` (`laratrust.middleware.handling`).
    #[env("LARATRUST_MIDDLEWARE_HANDLING", default = "abort")]
    pub middleware_handling: String,
    /// The status of an `abort` (`laratrust.middleware.handlers.abort.code`).
    #[env("LARATRUST_ABORT_CODE", default = 403)]
    pub abort_code: u16,
    /// The message of an `abort`.
    #[env(
        "LARATRUST_ABORT_MESSAGE",
        default = "User does not have any of the necessary access rights."
    )]
    pub abort_message: String,
    /// Where a `redirect` goes (`laratrust.middleware.handlers.redirect.url`).
    #[env("LARATRUST_REDIRECT_URL", default = "/home")]
    pub redirect_url: String,
    /// The session key of the message a `redirect` flashes.
    #[env("LARATRUST_REDIRECT_MESSAGE_KEY", default = "error")]
    pub redirect_message_key: String,
    /// The message a `redirect` flashes; empty flashes nothing.
    #[env("LARATRUST_REDIRECT_MESSAGE", default = "")]
    pub redirect_message: String,
    /// Allow checking permissions through [`can`](crate::integration::can) (`laratrust.permissions_as_gates`).
    #[env("LARATRUST_PERMISSIONS_AS_GATES", default = false)]
    pub permissions_as_gates: bool,
    /// The JSON file the `laratrust:seeder` command reads (`config/laratrust_seeder.php`).
    #[env("LARATRUST_SEEDER_FILE", default = "config/laratrust_seeder.json")]
    pub seeder_file: String,
}

impl LaratrustConfig {
    /// The framework-independent settings for this section.
    #[must_use]
    pub fn settings(&self) -> Settings {
        let handling = if self.middleware_handling.eq_ignore_ascii_case("redirect") {
            Handling::Redirect {
                url: self.redirect_url.clone(),
                message_key: self.redirect_message_key.clone(),
                message: self.redirect_message.clone(),
            }
        } else {
            Handling::Abort {
                code: self.abort_code,
                message: self.abort_message.clone(),
            }
        };

        Settings {
            tables: Tables {
                roles: self.table_roles.clone(),
                permissions: self.table_permissions.clone(),
                teams: self.table_teams.clone(),
                role_user: self.table_role_user.clone(),
                permission_user: self.table_permission_user.clone(),
                permission_role: self.table_permission_role.clone(),
            },
            foreign_keys: ForeignKeys {
                user: self.foreign_key_user.clone(),
                role: self.foreign_key_role.clone(),
                permission: self.foreign_key_permission.clone(),
                team: self.foreign_key_team.clone(),
            },
            cache: CacheSettings {
                enabled: self.cache_enabled,
                expiration_seconds: self.cache_expiration,
            },
            teams: self.teams,
            teams_strict_check: self.teams_strict_check,
            handling,
            permissions_as_gates: self.permissions_as_gates,
        }
    }
}
