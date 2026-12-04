//! A lookup table of a subject's roles and permissions, so a check is a hash lookup.

use std::collections::{HashMap, HashSet};

use crate::names::wildcard_matches;
use crate::types::{Id, RoleData, StoredAssignments};

/// Which assignments a check looks at.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TeamScope {
    /// Teams are ignored: any assignment counts (teams are off, or a non-strict check without a team).
    Any,
    /// Only assignments without a team.
    NoTeam,
    /// Only assignments in this team.
    Team(Id),
    /// A team that does not exist: nothing is assigned in it.
    Unknown,
}

#[derive(Debug, Default, Clone)]
struct Scope {
    roles: HashSet<String>,
    role_ids: HashSet<Id>,
    permissions: HashSet<String>,
}

/// The roles and permissions of one subject, grouped by team scope.
///
/// A role whose name is `None` no longer exists and is skipped.
#[derive(Debug, Clone, Default)]
pub struct PermissionLookup {
    assigned: Vec<(String, TeamScope)>,
    scopes: HashMap<TeamScope, Scope>,
    role_permissions: HashMap<Id, HashSet<String>>,
}

fn team_scope(team: Option<Id>) -> TeamScope {
    team.map_or(TeamScope::NoTeam, TeamScope::Team)
}

impl PermissionLookup {
    /// Build the lookup from a subject's stored assignments and the data of the roles it references.
    #[must_use]
    pub fn build(assignments: &StoredAssignments, roles: &HashMap<Id, RoleData>) -> Self {
        let mut lookup = Self::default();

        for (id, data) in roles {
            lookup
                .role_permissions
                .insert(*id, data.permissions.iter().cloned().collect());
        }

        for role in &assignments.roles {
            let Some(name) = roles.get(&role.id).and_then(|data| data.name.clone()) else {
                continue;
            };

            let scope = team_scope(role.team);
            lookup.assigned.push((name.clone(), scope.clone()));

            for scope in [scope, TeamScope::Any] {
                let entry = lookup.scopes.entry(scope).or_default();
                entry.roles.insert(name.clone());
                entry.role_ids.insert(role.id);
            }
        }

        for permission in &assignments.permissions {
            for scope in [team_scope(permission.team), TeamScope::Any] {
                lookup
                    .scopes
                    .entry(scope)
                    .or_default()
                    .permissions
                    .insert(permission.name.clone());
            }
        }

        lookup
    }

    /// Whether `granted` includes `permission`. An exact name is a hash lookup; a wildcard in the requested name
    /// (`posts.*`) is matched against the granted names.
    #[must_use]
    pub fn grants(granted: &HashSet<String>, permission: &str) -> bool {
        if !permission.contains('*') {
            return granted.contains(permission);
        }

        granted.iter().any(|name| wildcard_matches(permission, name))
    }

    /// The names of the assigned roles, in assignment order, within the scope.
    #[must_use]
    pub fn role_names(&self, scope: &TeamScope) -> Vec<String> {
        if *scope == TeamScope::Unknown {
            return Vec::new();
        }

        self.assigned
            .iter()
            .filter(|(_, role_scope)| *scope == TeamScope::Any || scope == role_scope)
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// Whether a role with this name is assigned within the scope.
    #[must_use]
    pub fn has_role(&self, name: &str, scope: &TeamScope) -> bool {
        self.scope(scope).is_some_and(|scope| scope.roles.contains(name))
    }

    /// Whether the permission is given directly or through a role within the scope.
    #[must_use]
    pub fn has_permission(&self, name: &str, scope: &TeamScope) -> bool {
        let Some(scope) = self.scope(scope) else {
            return false;
        };

        Self::grants(&scope.permissions, name)
            || scope.role_ids.iter().any(|id| {
                self.role_permissions
                    .get(id)
                    .is_some_and(|permissions| Self::grants(permissions, name))
            })
    }

    /// Every permission name the subject has within the scope: direct ones and those of its roles, sorted.
    #[must_use]
    pub fn permission_names(&self, scope: &TeamScope) -> Vec<String> {
        let Some(scope) = self.scope(scope) else {
            return Vec::new();
        };

        let mut names: HashSet<&String> = scope.permissions.iter().collect();

        for id in &scope.role_ids {
            if let Some(permissions) = self.role_permissions.get(id) {
                names.extend(permissions);
            }
        }

        let mut names: Vec<String> = names.into_iter().cloned().collect();
        names.sort();

        names
    }

    fn scope(&self, scope: &TeamScope) -> Option<&Scope> {
        match scope {
            TeamScope::Unknown => None,
            other => self.scopes.get(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{PermissionAssignment, RoleAssignment};

    fn role(name: &str, permissions: &[&str]) -> RoleData {
        RoleData {
            name: Some(name.to_owned()),
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
        }
    }

    #[test]
    fn roles_and_permissions_are_scoped_by_team() {
        let assignments = StoredAssignments {
            roles: vec![
                RoleAssignment { id: 1, team: None },
                RoleAssignment { id: 2, team: Some(7) },
            ],
            permissions: vec![PermissionAssignment {
                name: "posts.read".into(),
                team: Some(7),
            }],
        };
        let roles = HashMap::from([
            (1, role("admin", &["users.delete"])),
            (2, role("editor", &["posts.edit"])),
        ]);
        let lookup = PermissionLookup::build(&assignments, &roles);

        assert!(lookup.has_role("admin", &TeamScope::Any));
        assert!(lookup.has_role("admin", &TeamScope::NoTeam));
        assert!(!lookup.has_role("admin", &TeamScope::Team(7)));
        assert!(lookup.has_role("editor", &TeamScope::Team(7)));
        assert!(!lookup.has_role("editor", &TeamScope::NoTeam));
        assert!(!lookup.has_role("editor", &TeamScope::Unknown));

        assert!(lookup.has_permission("posts.edit", &TeamScope::Team(7)));
        assert!(lookup.has_permission("posts.read", &TeamScope::Team(7)));
        assert!(!lookup.has_permission("posts.read", &TeamScope::NoTeam));
        assert!(lookup.has_permission("posts.*", &TeamScope::Any));
        assert!(!lookup.has_permission("users.delete", &TeamScope::Team(7)));
        assert!(lookup.has_permission("users.delete", &TeamScope::NoTeam));

        assert_eq!(lookup.role_names(&TeamScope::Any), ["admin", "editor"]);
        assert_eq!(lookup.role_names(&TeamScope::Team(7)), ["editor"]);
        assert_eq!(
            lookup.permission_names(&TeamScope::Any),
            ["posts.edit", "posts.read", "users.delete"]
        );
    }

    #[test]
    fn a_deleted_role_counts_as_not_assigned() {
        let assignments = StoredAssignments {
            roles: vec![RoleAssignment { id: 1, team: None }],
            permissions: vec![],
        };
        let roles = HashMap::from([(1, RoleData::default())]);
        let lookup = PermissionLookup::build(&assignments, &roles);

        assert!(!lookup.has_role("admin", &TeamScope::Any));
        assert!(lookup.role_names(&TeamScope::Any).is_empty());
    }
}
