//! The seeder, the counterpart of `config/laratrust_seeder.php` and the `laratrust:seeder` stub.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::laratrust::Laratrust;
use crate::store::Store;
use crate::types::{Kind, NewRecord};

/// Which roles to create, with which permissions.
///
/// `roles_structure` maps a role to its modules, and each module to a comma separated list of abbreviations that
/// `permissions_map` expands: `users: "c,r,u"` gives `users-create`, `users-read` and `users-update`.
///
/// It reads from JSON with [`SeederConfig::from_json`], so the same file layout works for the Rust and Go ports:
///
/// ```json
/// {
///   "truncate_tables": true,
///   "roles_structure": { "administrator": { "users": "c,r,u,d", "profile": "r,u" } },
///   "permissions_map": { "c": "create", "r": "read", "u": "update", "d": "delete" }
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeederConfig {
    /// Delete every role and permission (not only the assignments) before seeding. Defaults to `true`.
    #[serde(default = "default_true")]
    pub truncate_tables: bool,
    /// Role name, then module, then the abbreviations of its permissions.
    #[serde(default)]
    pub roles_structure: IndexMap<String, IndexMap<String, String>>,
    /// The abbreviations and the permission words they stand for.
    #[serde(default = "default_permissions_map")]
    pub permissions_map: IndexMap<String, String>,
}

fn default_true() -> bool {
    true
}

fn default_permissions_map() -> IndexMap<String, String> {
    [("c", "create"), ("r", "read"), ("u", "update"), ("d", "delete")]
        .into_iter()
        .map(|(abbreviation, word)| (abbreviation.to_owned(), word.to_owned()))
        .collect()
}

impl Default for SeederConfig {
    fn default() -> Self {
        Self {
            truncate_tables: true,
            roles_structure: IndexMap::new(),
            permissions_map: default_permissions_map(),
        }
    }
}

/// One role the seeder will create, with its permissions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedRole {
    /// The role.
    pub role: NewRecord,
    /// Its permissions, in order.
    pub permissions: Vec<NewRecord>,
}

/// What a seeder run did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SeedReport {
    /// The roles that were created.
    pub roles_created: usize,
    /// The roles that already existed.
    pub roles_existing: usize,
    /// The permissions that were created.
    pub permissions_created: usize,
    /// The permissions that already existed.
    pub permissions_existing: usize,
}

impl SeederConfig {
    /// Read the configuration from JSON.
    ///
    /// # Errors
    ///
    /// [`Error::Seeder`] for invalid JSON.
    pub fn from_json(json: &str) -> Result<Self> {
        serde_json::from_str(json).map_err(|error| Error::Seeder(error.to_string()))
    }

    /// Expand the structure into the roles and permissions to create.
    ///
    /// # Errors
    ///
    /// [`Error::Seeder`] for an abbreviation `permissions_map` does not define.
    pub fn plan(&self) -> Result<Vec<PlannedRole>> {
        let mut roles = Vec::new();

        for (name, modules) in &self.roles_structure {
            let mut permissions: Vec<NewRecord> = Vec::new();

            for (module, abbreviations) in modules {
                for abbreviation in abbreviations
                    .split(',')
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                {
                    let word = self.permissions_map.get(abbreviation).ok_or_else(|| {
                        Error::Seeder(format!(
                            "role [{name}], module [{module}]: [{abbreviation}] is not in permissions_map"
                        ))
                    })?;
                    let display = format!("{} {}", ucfirst(word), ucfirst(module));

                    permissions.push(
                        NewRecord::new(format!("{module}-{word}"))
                            .display_name(display.clone())
                            .description(display),
                    );
                }
            }

            let display = ucwords(&name.replace('_', " "));

            roles.push(PlannedRole {
                role: NewRecord::new(name.clone())
                    .display_name(display.clone())
                    .description(display),
                permissions,
            });
        }

        Ok(roles)
    }
}

fn ucfirst(value: &str) -> String {
    let mut characters = value.chars();

    characters.next().map_or_else(String::new, |first| {
        first.to_uppercase().collect::<String>() + characters.as_str()
    })
}

fn ucwords(value: &str) -> String {
    value.split(' ').map(ucfirst).collect::<Vec<_>>().join(" ")
}

impl<S: Store> Laratrust<S> {
    /// Create the roles and permissions of a [`SeederConfig`] and sync each role's permissions. Roles and permissions
    /// that already exist (by name) are reused. With `truncate_tables` every assignment, role and permission is
    /// deleted first, otherwise only the assignments.
    ///
    /// # Errors
    ///
    /// [`Error::Seeder`] for an invalid structure, storage errors.
    pub async fn seed(&self, config: &SeederConfig) -> Result<SeedReport> {
        let plan = config.plan()?;
        let mut report = SeedReport::default();

        self.store().truncate(config.truncate_tables).await?;

        for planned in plan {
            let existing = self
                .store()
                .find_by_name(Kind::Role, &planned.role.name)
                .await?
                .is_some();
            let role = self.first_or_create(Kind::Role, &planned.role).await?;

            if existing {
                report.roles_existing += 1;
            } else {
                report.roles_created += 1;
            }

            let mut ids = Vec::new();

            for permission in &planned.permissions {
                let existing = self
                    .store()
                    .find_by_name(Kind::Permission, &permission.name)
                    .await?
                    .is_some();
                let record = self.first_or_create(Kind::Permission, permission).await?;

                if existing {
                    report.permissions_existing += 1;
                } else {
                    report.permissions_created += 1;
                }

                ids.push(record.id);
            }

            self.role_by_id(role.id).sync_permissions(ids).await?;
        }

        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_structure_expands_like_the_php_seeder() {
        let config =
            SeederConfig::from_json(r#"{"roles_structure":{"super_admin":{"users":"c,r","profile":"u"}}}"#).unwrap();
        let plan = config.plan().unwrap();

        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].role.name, "super_admin");
        assert_eq!(plan[0].role.display_name.as_deref(), Some("Super Admin"));
        let names: Vec<&str> = plan[0].permissions.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["users-create", "users-read", "profile-update"]);
        assert_eq!(plan[0].permissions[0].display_name.as_deref(), Some("Create Users"));
    }

    #[test]
    fn an_unknown_abbreviation_is_an_error() {
        let config = SeederConfig::from_json(r#"{"roles_structure":{"a":{"m":"x"}}}"#).unwrap();

        assert!(matches!(config.plan(), Err(Error::Seeder(_))));
    }
}
