//! An in-process [`Store`] for plain Rust programs and tests.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::error::{Error, Result};
use crate::events::Event;
use crate::lookup::TeamScope;
use crate::settings::Settings;
use crate::store::Store;
use crate::types::{
    Dependents, Id, Kind, NewRecord, PermissionAssignment, Record, RoleAssignment, RoleData, StoredAssignments,
    Subject, SyncChanges,
};

#[derive(Default)]
struct State {
    next_id: HashMap<Kind, Id>,
    records: HashMap<Kind, Vec<Record>>,
    role_permissions: Vec<(Id, Id)>,
    role_user: Vec<(Subject, Id, Option<Id>)>,
    permission_user: Vec<(Subject, Id, Option<Id>)>,
    cache: HashMap<String, (String, Instant)>,
    events: Vec<Event>,
}

/// Roles, permissions, teams and assignments kept in memory.
///
/// Cloning is not supported on purpose: share one store behind the [`Laratrust`](crate::Laratrust) engine.
///
/// ```
/// use laravel_laratrust::{Laratrust, MemoryStore, Settings, Subject};
///
/// # tokio_test_block(async {
/// let laratrust = Laratrust::new(MemoryStore::new(Settings::default()));
/// laratrust.create_role("admin").await?;
/// laratrust.create_permission("posts.edit").await?;
/// laratrust.role("admin").await?.give_permission("posts.edit").await?;
///
/// let user = laratrust.user(Subject::user(1));
/// user.add_role("admin").await?;
/// assert!(user.is_able_to("posts.*").await?);
/// # Ok::<(), laravel_laratrust::Error>(())
/// # }).unwrap();
/// # fn tokio_test_block<F: std::future::Future<Output = laravel_laratrust::Result<()>>>(future: F) -> laravel_laratrust::Result<()> {
/// #     tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(future)
/// # }
/// ```
pub struct MemoryStore {
    settings: Settings,
    state: Mutex<State>,
}

impl MemoryStore {
    /// An empty store.
    #[must_use]
    pub fn new(settings: Settings) -> Self {
        Self {
            settings,
            state: Mutex::new(State::default()),
        }
    }

    /// The events the store received, oldest first.
    #[must_use]
    pub fn events(&self) -> Vec<Event> {
        self.lock().events.clone()
    }

    /// Take the recorded events, leaving the list empty.
    #[must_use]
    pub fn take_events(&self) -> Vec<Event> {
        std::mem::take(&mut self.lock().events)
    }

    /// The number of entries currently in the in-memory cache.
    #[must_use]
    pub fn cached_entries(&self) -> usize {
        let now = Instant::now();

        self.lock().cache.values().filter(|(_, expires)| *expires > now).count()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // The state holds plain data, so a poisoned lock is still consistent.
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn team(&self, team: Option<Id>) -> Option<Id> {
        if self.settings.teams { team } else { None }
    }

    fn scope_matches(&self, scope: &TeamScope, team: Option<Id>) -> bool {
        if !self.settings.teams {
            return !matches!(scope, TeamScope::Unknown);
        }

        match scope {
            TeamScope::Any => true,
            TeamScope::NoTeam => team.is_none(),
            TeamScope::Team(id) => team == Some(*id),
            TeamScope::Unknown => false,
        }
    }
}

impl State {
    fn records(&self, kind: Kind) -> &[Record] {
        self.records.get(&kind).map_or(&[], Vec::as_slice)
    }

    fn record(&self, kind: Kind, id: Id) -> Option<&Record> {
        self.records(kind).iter().find(|record| record.id == id)
    }

    fn pivot_mut(&mut self, kind: Kind) -> &mut Vec<(Subject, Id, Option<Id>)> {
        if kind == Kind::Role {
            &mut self.role_user
        } else {
            &mut self.permission_user
        }
    }

    fn role_permission_ids(&self, role: Id) -> Vec<Id> {
        self.role_permissions
            .iter()
            .filter(|(role_id, _)| *role_id == role)
            .map(|(_, permission)| *permission)
            .collect()
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX))
}

impl Store for MemoryStore {
    fn settings(&self) -> &Settings {
        &self.settings
    }

    async fn find_id(&self, kind: Kind, name: &str) -> Result<Option<Id>> {
        Ok(self
            .lock()
            .records(kind)
            .iter()
            .find(|record| record.name == name)
            .map(|record| record.id))
    }

    async fn assignments(&self, subject: &Subject) -> Result<StoredAssignments> {
        let state = self.lock();

        Ok(StoredAssignments {
            roles: state
                .role_user
                .iter()
                .filter(|(holder, _, _)| holder == subject)
                .map(|(_, id, team)| RoleAssignment { id: *id, team: *team })
                .collect(),
            permissions: state
                .permission_user
                .iter()
                .filter(|(holder, _, _)| holder == subject)
                .filter_map(|(_, id, team)| {
                    state
                        .record(Kind::Permission, *id)
                        .map(|permission| PermissionAssignment {
                            name: permission.name.clone(),
                            team: *team,
                        })
                })
                .collect(),
        })
    }

    async fn roles_data(&self, ids: &[Id]) -> Result<HashMap<Id, RoleData>> {
        let state = self.lock();

        Ok(ids
            .iter()
            .filter_map(|id| {
                let role = state.record(Kind::Role, *id)?;
                let permissions = state
                    .role_permission_ids(*id)
                    .into_iter()
                    .filter_map(|permission| state.record(Kind::Permission, permission))
                    .map(|permission| permission.name.clone())
                    .collect();

                Some((
                    *id,
                    RoleData {
                        name: Some(role.name.clone()),
                        permissions,
                    },
                ))
            })
            .collect())
    }

    async fn attach(&self, subject: &Subject, kind: Kind, id: Id, team: Option<Id>) -> Result<bool> {
        let team = self.team(team);
        let mut state = self.lock();
        let pivot = state.pivot_mut(kind);

        if pivot.iter().any(|(holder, key, row_team)| {
            holder == subject && *key == id && (!self.settings.teams || *row_team == team)
        }) {
            return Ok(false);
        }

        pivot.push((subject.clone(), id, team));

        Ok(true)
    }

    async fn detach(&self, subject: &Subject, kind: Kind, id: Id, team: Option<Id>) -> Result<bool> {
        let team = self.team(team);
        let settings_teams = self.settings.teams;
        let mut state = self.lock();
        let pivot = state.pivot_mut(kind);
        let before = pivot.len();

        pivot.retain(|(holder, key, row_team)| {
            !(holder == subject && *key == id && (!settings_teams || *row_team == team))
        });

        Ok(pivot.len() != before)
    }

    async fn sync(
        &self,
        subject: &Subject,
        kind: Kind,
        ids: &[Id],
        team: Option<Id>,
        detaching: bool,
    ) -> Result<SyncChanges> {
        let team = self.team(team);
        let settings_teams = self.settings.teams;
        let mut state = self.lock();
        let pivot = state.pivot_mut(kind);
        let wanted: BTreeSet<Id> = ids.iter().copied().collect();
        let current: BTreeSet<Id> = pivot
            .iter()
            .filter(|(holder, _, row_team)| holder == subject && (!settings_teams || *row_team == team))
            .map(|(_, id, _)| *id)
            .collect();
        let mut changes = SyncChanges::default();

        if detaching {
            for id in current.difference(&wanted) {
                changes.detached.push(*id);
            }

            pivot.retain(|(holder, key, row_team)| {
                !(holder == subject && (!settings_teams || *row_team == team) && changes.detached.contains(key))
            });
        }

        for id in ids.iter().copied().filter(|id| !current.contains(id)) {
            if !changes.attached.contains(&id) {
                changes.attached.push(id);
                pivot.push((subject.clone(), id, team));
            }
        }

        Ok(changes)
    }

    async fn role_attach(&self, role: Id, permission: Id) -> Result<bool> {
        let mut state = self.lock();

        if state.role_permissions.contains(&(role, permission)) {
            return Ok(false);
        }

        state.role_permissions.push((role, permission));

        Ok(true)
    }

    async fn role_detach(&self, role: Id, permission: Id) -> Result<bool> {
        let mut state = self.lock();
        let before = state.role_permissions.len();

        state.role_permissions.retain(|pair| *pair != (role, permission));

        Ok(state.role_permissions.len() != before)
    }

    async fn role_sync(&self, role: Id, ids: &[Id]) -> Result<SyncChanges> {
        let mut state = self.lock();
        let wanted: BTreeSet<Id> = ids.iter().copied().collect();
        let current: BTreeSet<Id> = state.role_permission_ids(role).into_iter().collect();
        let mut changes = SyncChanges::default();

        for id in current.difference(&wanted) {
            changes.detached.push(*id);
        }

        state
            .role_permissions
            .retain(|(role_id, permission)| !(*role_id == role && changes.detached.contains(permission)));

        for id in ids.iter().copied().filter(|id| !current.contains(id)) {
            if !changes.attached.contains(&id) {
                changes.attached.push(id);
                state.role_permissions.push((role, id));
            }
        }

        Ok(changes)
    }

    async fn create(&self, kind: Kind, record: &NewRecord) -> Result<Record> {
        if record.name.trim().is_empty() {
            return Err(Error::InvalidName("the name must not be empty".into()));
        }

        let mut state = self.lock();

        if state.records(kind).iter().any(|existing| existing.name == record.name) {
            return Err(Error::Duplicate {
                kind,
                name: record.name.clone(),
            });
        }

        let id = state.next_id.entry(kind).or_insert(0);
        *id += 1;
        let created = Record {
            id: *id,
            name: record.name.clone(),
            display_name: record.display_name.clone(),
            description: record.description.clone(),
            created_at: Some(now()),
            updated_at: Some(now()),
        };

        state.records.entry(kind).or_default().push(created.clone());

        Ok(created)
    }

    async fn update(&self, kind: Kind, id: Id, record: &NewRecord) -> Result<Record> {
        if record.name.trim().is_empty() {
            return Err(Error::InvalidName("the name must not be empty".into()));
        }

        let mut state = self.lock();

        if state
            .records(kind)
            .iter()
            .any(|existing| existing.id != id && existing.name == record.name)
        {
            return Err(Error::Duplicate {
                kind,
                name: record.name.clone(),
            });
        }

        let existing = state
            .records
            .entry(kind)
            .or_default()
            .iter_mut()
            .find(|existing| existing.id == id)
            .ok_or_else(|| Error::NotFound {
                kind,
                reference: id.to_string(),
            })?;

        existing.name.clone_from(&record.name);
        existing.display_name.clone_from(&record.display_name);
        existing.description.clone_from(&record.description);
        existing.updated_at = Some(now());

        Ok(existing.clone())
    }

    async fn delete(&self, kind: Kind, id: Id) -> Result<bool> {
        let mut state = self.lock();
        let before = state.records(kind).len();

        state.records.entry(kind).or_default().retain(|record| record.id != id);

        if state.records(kind).len() == before {
            return Ok(false);
        }

        match kind {
            Kind::Role => {
                state.role_user.retain(|(_, role, _)| *role != id);
                state.role_permissions.retain(|(role, _)| *role != id);
            }
            Kind::Permission => {
                state.permission_user.retain(|(_, permission, _)| *permission != id);
                state.role_permissions.retain(|(_, permission)| *permission != id);
            }
            Kind::Team => {
                state.role_user.retain(|(_, _, team)| *team != Some(id));
                state.permission_user.retain(|(_, _, team)| *team != Some(id));
            }
        }

        Ok(true)
    }

    async fn find(&self, kind: Kind, id: Id) -> Result<Option<Record>> {
        Ok(self.lock().record(kind, id).cloned())
    }

    async fn find_by_name(&self, kind: Kind, name: &str) -> Result<Option<Record>> {
        Ok(self
            .lock()
            .records(kind)
            .iter()
            .find(|record| record.name == name)
            .cloned())
    }

    async fn all(&self, kind: Kind) -> Result<Vec<Record>> {
        let mut records = self.lock().records(kind).to_vec();
        records.sort_by_key(|record| record.id);

        Ok(records)
    }

    async fn dependents(&self, kind: Kind, id: Id) -> Result<Dependents> {
        let state = self.lock();
        let mut dependents = Dependents::default();
        let mut push = |subject: &Subject| {
            if !dependents.subjects.contains(subject) {
                dependents.subjects.push(subject.clone());
            }
        };

        match kind {
            Kind::Role => {
                for (subject, role, _) in &state.role_user {
                    if *role == id {
                        push(subject);
                    }
                }
            }
            Kind::Permission => {
                for (subject, permission, _) in &state.permission_user {
                    if *permission == id {
                        push(subject);
                    }
                }

                for (role, permission) in &state.role_permissions {
                    if *permission == id {
                        for (subject, assigned, _) in &state.role_user {
                            if assigned == role {
                                push(subject);
                            }
                        }
                    }
                }
            }
            Kind::Team => {
                for (subject, _, team) in state.role_user.iter().chain(&state.permission_user) {
                    if *team == Some(id) {
                        push(subject);
                    }
                }
            }
        }

        if kind == Kind::Permission {
            for (role, permission) in &state.role_permissions {
                if *permission == id && !dependents.roles.contains(role) {
                    dependents.roles.push(*role);
                }
            }
        }

        Ok(dependents)
    }

    async fn role_permissions(&self, role: Id) -> Result<Vec<Record>> {
        let state = self.lock();

        Ok(state
            .role_permission_ids(role)
            .into_iter()
            .filter_map(|permission| state.record(Kind::Permission, permission).cloned())
            .collect())
    }

    async fn all_permissions(&self, subject: &Subject, scope: &TeamScope) -> Result<Vec<Record>> {
        let state = self.lock();
        let mut found: Vec<Record> = Vec::new();
        let mut push = |record: &Record| {
            if !found.iter().any(|existing| existing.id == record.id) {
                found.push(record.clone());
            }
        };

        for (holder, permission, team) in &state.permission_user {
            if holder == subject
                && self.scope_matches(scope, *team)
                && let Some(record) = state.record(Kind::Permission, *permission)
            {
                push(record);
            }
        }

        for (holder, role, team) in &state.role_user {
            if holder == subject && self.scope_matches(scope, *team) && state.record(Kind::Role, *role).is_some() {
                for permission in state.role_permission_ids(*role) {
                    if let Some(record) = state.record(Kind::Permission, permission) {
                        push(record);
                    }
                }
            }
        }

        Ok(found)
    }

    async fn teams_of(&self, subject: &Subject) -> Result<Vec<Record>> {
        let state = self.lock();
        let mut found: Vec<Record> = Vec::new();

        for (holder, _, team) in state.role_user.iter().chain(&state.permission_user) {
            if holder != subject {
                continue;
            }

            if let Some(record) = team.and_then(|team| state.record(Kind::Team, team))
                && !found.iter().any(|existing| existing.id == record.id)
            {
                found.push(record.clone());
            }
        }

        Ok(found)
    }

    async fn subjects_with_role(&self, user_type: &str, names: &[String], scope: &TeamScope) -> Result<Vec<Id>> {
        let state = self.lock();
        let mut found = BTreeSet::new();

        for (subject, role, team) in &state.role_user {
            let named = state
                .record(Kind::Role, *role)
                .is_some_and(|record| names.contains(&record.name));

            if subject.kind == user_type && named && self.scope_matches(scope, *team) {
                found.insert(subject.id);
            }
        }

        Ok(found.into_iter().collect())
    }

    async fn subjects_with_permission(&self, user_type: &str, names: &[String], scope: &TeamScope) -> Result<Vec<Id>> {
        let state = self.lock();
        let mut found = BTreeSet::new();

        for (subject, permission, team) in &state.permission_user {
            let named = state
                .record(Kind::Permission, *permission)
                .is_some_and(|record| names.contains(&record.name));

            if subject.kind == user_type && named && self.scope_matches(scope, *team) {
                found.insert(subject.id);
            }
        }

        for (subject, role, team) in &state.role_user {
            if subject.kind != user_type
                || !self.scope_matches(scope, *team)
                || state.record(Kind::Role, *role).is_none()
            {
                continue;
            }

            let granted = state.role_permission_ids(*role).into_iter().any(|permission| {
                state
                    .record(Kind::Permission, permission)
                    .is_some_and(|record| names.contains(&record.name))
            });

            if granted {
                found.insert(subject.id);
            }
        }

        Ok(found.into_iter().collect())
    }

    async fn subjects_without_roles(&self, user_type: &str, candidates: &[Id]) -> Result<Vec<Id>> {
        let state = self.lock();

        Ok(candidates
            .iter()
            .copied()
            .filter(|id| {
                !state
                    .role_user
                    .iter()
                    .any(|(subject, _, _)| subject.kind == user_type && subject.id == *id)
            })
            .collect())
    }

    async fn subjects_without_permissions(&self, user_type: &str, candidates: &[Id]) -> Result<Vec<Id>> {
        let state = self.lock();

        Ok(candidates
            .iter()
            .copied()
            .filter(|id| {
                let direct = state
                    .permission_user
                    .iter()
                    .any(|(subject, _, _)| subject.kind == user_type && subject.id == *id);
                let through_roles = state.role_user.iter().any(|(subject, role, _)| {
                    subject.kind == user_type && subject.id == *id && !state.role_permission_ids(*role).is_empty()
                });

                !direct && !through_roles
            })
            .collect())
    }

    async fn truncate(&self, records: bool) -> Result<()> {
        let mut state = self.lock();

        state.role_permissions.clear();
        state.role_user.clear();
        state.permission_user.clear();

        if records {
            state.records.remove(&Kind::Role);
            state.records.remove(&Kind::Permission);
            state.next_id.remove(&Kind::Role);
            state.next_id.remove(&Kind::Permission);
        }

        Ok(())
    }

    async fn cache_get(&self, keys: &[String]) -> Result<Vec<Option<String>>> {
        let now = Instant::now();
        let state = self.lock();

        Ok(keys
            .iter()
            .map(|key| {
                state
                    .cache
                    .get(key)
                    .filter(|(_, expires)| *expires > now)
                    .map(|(value, _)| value.clone())
            })
            .collect())
    }

    async fn cache_put(&self, entries: Vec<(String, String)>, ttl_seconds: u64) -> Result<()> {
        let expires = Instant::now() + Duration::from_secs(ttl_seconds);
        let mut state = self.lock();

        for (key, value) in entries {
            state.cache.insert(key, (value, expires));
        }

        Ok(())
    }

    async fn cache_forget(&self, key: &str) -> Result<()> {
        self.lock().cache.remove(key);

        Ok(())
    }

    async fn dispatch(&self, event: Event) -> Result<()> {
        self.lock().events.push(event);

        Ok(())
    }
}
