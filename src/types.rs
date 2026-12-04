//! Plain data types shared by the core, the stores and the integration.

use std::fmt;

use serde::{Deserialize, Serialize};

/// The key type of roles, permissions, teams and users (`bigIncrements`, like the PHP package's migration).
pub type Id = i64;

/// Which kind of record a name or key refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A role.
    Role,
    /// A permission.
    Permission,
    /// A team.
    Team,
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Role => "role",
            Self::Permission => "permission",
            Self::Team => "team",
        })
    }
}

/// The thing that holds roles and permissions: a row of one of your user tables. `kind` is stored in the
/// `user_type` column of the pivot tables (the PHP package stores the model class or its morph alias there).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Subject {
    /// The `user_type` value, for example `"users"`.
    pub kind: String,
    /// The user's key.
    pub id: Id,
}

impl Subject {
    /// The `user_type` the integration uses when a user does not say otherwise.
    pub const DEFAULT_KIND: &'static str = "users";

    /// A subject of the given type.
    #[must_use]
    pub fn new(kind: impl Into<String>, id: Id) -> Self {
        Self { kind: kind.into(), id }
    }

    /// A subject of the default `users` type.
    #[must_use]
    pub fn user(id: Id) -> Self {
        Self::new(Self::DEFAULT_KIND, id)
    }

    /// The key the cache stores the subject's roles and permissions under, like the PHP package's
    /// `laratrustCacheKey()`.
    #[must_use]
    pub fn cache_key(&self) -> String {
        format!("laratrust_user_{}_{}", self.kind, self.id)
    }
}

/// A role, permission or team given by key or by name.
///
/// A string that is only digits is a key, exactly like the PHP package treats numeric strings. Use [`Ref::name`] for a
/// name that looks like a number.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Ref {
    /// The record's key.
    Id(Id),
    /// The record's unique name.
    Name(String),
}

impl Ref {
    /// Always a name, even when it is made of digits.
    #[must_use]
    pub fn name(name: impl Into<String>) -> Self {
        Self::Name(name.into())
    }
}

impl fmt::Display for Ref {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Id(id) => write!(f, "{id}"),
            Self::Name(name) => f.write_str(name),
        }
    }
}

impl From<Id> for Ref {
    fn from(id: Id) -> Self {
        Self::Id(id)
    }
}

impl From<i32> for Ref {
    fn from(id: i32) -> Self {
        Self::Id(Id::from(id))
    }
}

impl From<&str> for Ref {
    fn from(value: &str) -> Self {
        match value.trim().parse::<Id>() {
            Ok(id) => Self::Id(id),
            Err(_) => Self::Name(value.to_owned()),
        }
    }
}

impl From<String> for Ref {
    fn from(value: String) -> Self {
        Self::from(value.as_str())
    }
}

impl From<&String> for Ref {
    fn from(value: &String) -> Self {
        Self::from(value.as_str())
    }
}

impl From<&Record> for Ref {
    fn from(record: &Record) -> Self {
        Self::Id(record.id)
    }
}

/// A role, permission or team row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// The key.
    pub id: Id,
    /// The unique name checks use.
    pub name: String,
    /// A human readable name.
    pub display_name: Option<String>,
    /// A longer description.
    pub description: Option<String>,
    /// Unix timestamp (seconds) of creation, when the store keeps one.
    pub created_at: Option<i64>,
    /// Unix timestamp (seconds) of the last change, when the store keeps one.
    pub updated_at: Option<i64>,
}

/// The fields of a role, permission or team to create.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewRecord {
    /// The unique name.
    pub name: String,
    /// A human readable name.
    pub display_name: Option<String>,
    /// A longer description.
    pub description: Option<String>,
}

impl NewRecord {
    /// A record with only a name.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }

    /// Set the display name.
    #[must_use]
    pub fn display_name(mut self, display_name: impl Into<String>) -> Self {
        self.display_name = Some(display_name.into());
        self
    }

    /// Set the description.
    #[must_use]
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }
}

/// What a `sync` changed, like Eloquent's `sync()` result.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncChanges {
    /// Keys that were added.
    pub attached: Vec<Id>,
    /// Keys that were removed.
    pub detached: Vec<Id>,
}

impl SyncChanges {
    /// Whether the sync changed nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.attached.is_empty() && self.detached.is_empty()
    }
}

/// How a check treats teams.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum TeamFilter {
    /// Any team, and no team (the PHP package's `false`).
    #[default]
    Any,
    /// Only assignments made without a team (the PHP package's `null`).
    NoTeam,
    /// Only assignments made in this team.
    Team(Ref),
}

impl<T: Into<Ref>> From<T> for TeamFilter {
    fn from(team: T) -> Self {
        Self::Team(team.into())
    }
}

/// One stored role assignment of a subject: the role's key and the team it was given in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleAssignment {
    /// The role's key.
    pub id: Id,
    /// The team, `None` for an assignment without a team.
    pub team: Option<Id>,
}

/// One stored direct permission of a subject: the permission's name and the team it was given in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionAssignment {
    /// The permission's name.
    pub name: String,
    /// The team, `None` for an assignment without a team.
    pub team: Option<Id>,
}

/// Everything stored about a subject: what the cache keeps under the subject's cache key.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredAssignments {
    /// The assigned roles, in assignment order.
    pub roles: Vec<RoleAssignment>,
    /// The direct permissions.
    pub permissions: Vec<PermissionAssignment>,
}

/// A role's name and permission names, as the lookup and the cache keep them. A `None` name means the role no longer
/// exists (deleted, or hidden by the store).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleData {
    /// The role's name.
    pub name: Option<String>,
    /// The names of the permissions the role has.
    pub permissions: Vec<String>,
}

/// Who and what depends on a record, so their cached data can be forgotten when it changes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Dependents {
    /// Roles that have the record (a permission) attached.
    pub roles: Vec<Id>,
    /// Subjects that have the record (a role, permission or team) attached.
    pub subjects: Vec<Subject>,
}

impl From<&str> for NewRecord {
    fn from(name: &str) -> Self {
        Self::new(name)
    }
}

impl From<String> for NewRecord {
    fn from(name: String) -> Self {
        Self::new(name)
    }
}
