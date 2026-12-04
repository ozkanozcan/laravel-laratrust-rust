//! The storage a [`Laratrust`](crate::Laratrust) engine runs on.

use std::collections::HashMap;
use std::future::Future;

use crate::error::Result;
use crate::events::Event;
use crate::lookup::TeamScope;
use crate::settings::Settings;
use crate::types::{Dependents, Id, Kind, NewRecord, Record, RoleData, StoredAssignments, Subject, SyncChanges};

/// Storage for roles, permissions, teams and their assignments.
///
/// [`MemoryStore`](crate::MemoryStore) is the in-process implementation; the `laravel` feature adds `DbStore` on the
/// framework's database. Implement it to put Laratrust on any other backend.
///
/// The three groups of defaults at the end (cache and events) are optional: a store without a cache is simply always
/// read, and a store that ignores events fires none.
///
/// A `team` argument is only meaningful when [`Settings::teams`] is on; a store ignores it otherwise.
pub trait Store: Send + Sync {
    /// The settings this store was built with (table names, teams, cache).
    fn settings(&self) -> &Settings;

    /// The key of the role, permission or team with this name.
    fn find_id(&self, kind: Kind, name: &str) -> impl Future<Output = Result<Option<Id>>> + Send;

    /// The roles and direct permissions stored for the subject.
    fn assignments(&self, subject: &Subject) -> impl Future<Output = Result<StoredAssignments>> + Send;

    /// The names and permission names of the roles with these keys. A role that does not exist is left out.
    fn roles_data(&self, ids: &[Id]) -> impl Future<Output = Result<HashMap<Id, RoleData>>> + Send;

    /// Give the subject a role or permission. `false` when the subject already had it (in that team).
    fn attach(
        &self,
        subject: &Subject,
        kind: Kind,
        id: Id,
        team: Option<Id>,
    ) -> impl Future<Output = Result<bool>> + Send;

    /// Take a role or permission from the subject. `false` when the subject did not have it (in that team).
    fn detach(
        &self,
        subject: &Subject,
        kind: Kind,
        id: Id,
        team: Option<Id>,
    ) -> impl Future<Output = Result<bool>> + Send;

    /// Make the subject's roles or permissions (in that team) match `ids`. With `detaching` false nothing is removed.
    fn sync(
        &self,
        subject: &Subject,
        kind: Kind,
        ids: &[Id],
        team: Option<Id>,
        detaching: bool,
    ) -> impl Future<Output = Result<SyncChanges>> + Send;

    /// Give a role a permission. `false` when it already had it.
    fn role_attach(&self, role: Id, permission: Id) -> impl Future<Output = Result<bool>> + Send;

    /// Take a permission from a role. `false` when it did not have it.
    fn role_detach(&self, role: Id, permission: Id) -> impl Future<Output = Result<bool>> + Send;

    /// Make a role's permissions match `ids`.
    fn role_sync(&self, role: Id, ids: &[Id]) -> impl Future<Output = Result<SyncChanges>> + Send;

    /// Create a role, permission or team. [`Error::Duplicate`](crate::Error::Duplicate) when the name is taken.
    fn create(&self, kind: Kind, record: &NewRecord) -> impl Future<Output = Result<Record>> + Send;

    /// Change a record's name, display name and description.
    fn update(&self, kind: Kind, id: Id, record: &NewRecord) -> impl Future<Output = Result<Record>> + Send;

    /// Delete a record and every assignment that references it. `false` when it did not exist.
    fn delete(&self, kind: Kind, id: Id) -> impl Future<Output = Result<bool>> + Send;

    /// One record by key.
    fn find(&self, kind: Kind, id: Id) -> impl Future<Output = Result<Option<Record>>> + Send;

    /// One record by name.
    fn find_by_name(&self, kind: Kind, name: &str) -> impl Future<Output = Result<Option<Record>>> + Send;

    /// Every record of a kind, ordered by key.
    fn all(&self, kind: Kind) -> impl Future<Output = Result<Vec<Record>>> + Send;

    /// Who depends on a record, so their cached data can be forgotten when it changes or goes away.
    fn dependents(&self, kind: Kind, id: Id) -> impl Future<Output = Result<Dependents>> + Send;

    /// The permissions of a role.
    fn role_permissions(&self, role: Id) -> impl Future<Output = Result<Vec<Record>>> + Send;

    /// The subject's direct permissions plus those of its roles, once each, within the team scope.
    fn all_permissions(&self, subject: &Subject, scope: &TeamScope)
    -> impl Future<Output = Result<Vec<Record>>> + Send;

    /// The teams the subject has a role or a permission in, once each.
    fn teams_of(&self, subject: &Subject) -> impl Future<Output = Result<Vec<Record>>> + Send;

    /// The keys of the subjects of this type that have one of the roles (by name) within the team scope.
    fn subjects_with_role(
        &self,
        user_type: &str,
        names: &[String],
        scope: &TeamScope,
    ) -> impl Future<Output = Result<Vec<Id>>> + Send;

    /// The keys of the subjects of this type that have one of the permissions (by name), directly or through a role,
    /// within the team scope.
    fn subjects_with_permission(
        &self,
        user_type: &str,
        names: &[String],
        scope: &TeamScope,
    ) -> impl Future<Output = Result<Vec<Id>>> + Send;

    /// Of the candidate keys, those that have no role.
    fn subjects_without_roles(
        &self,
        user_type: &str,
        candidates: &[Id],
    ) -> impl Future<Output = Result<Vec<Id>>> + Send;

    /// Of the candidate keys, those that have no permission, neither directly nor through a role.
    fn subjects_without_permissions(
        &self,
        user_type: &str,
        candidates: &[Id],
    ) -> impl Future<Output = Result<Vec<Id>>> + Send;

    /// Delete every assignment, and with `records` also every role and permission (the seeder's `truncate_tables`).
    fn truncate(&self, records: bool) -> impl Future<Output = Result<()>> + Send;

    /// Read cache entries, in the order of `keys`. The default store has no cache.
    fn cache_get(&self, keys: &[String]) -> impl Future<Output = Result<Vec<Option<String>>>> + Send {
        let misses = vec![None; keys.len()];

        async move { Ok(misses) }
    }

    /// Write cache entries that live for `ttl_seconds`.
    fn cache_put(&self, entries: Vec<(String, String)>, ttl_seconds: u64) -> impl Future<Output = Result<()>> + Send {
        let _ = (entries, ttl_seconds);

        async { Ok(()) }
    }

    /// Remove a cache entry.
    fn cache_forget(&self, key: &str) -> impl Future<Output = Result<()>> + Send {
        let _ = key;

        async { Ok(()) }
    }

    /// Receive an event after an assignment changed.
    fn dispatch(&self, event: Event) -> impl Future<Output = Result<()>> + Send {
        let _ = event;

        async { Ok(()) }
    }
}
