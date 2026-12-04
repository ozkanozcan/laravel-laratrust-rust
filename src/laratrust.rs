//! The engine: checks, assignments, records and cache handling on top of a [`Store`].

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::error::{Error, Result};
use crate::events::{
    Event, Holder, PermissionAdded, PermissionRemoved, PermissionSynced, RoleAdded, RoleRemoved, RoleSynced,
};
use crate::lookup::{PermissionLookup, TeamScope};
use crate::names::Names;
use crate::store::Store;
use crate::types::{Id, Kind, NewRecord, Record, Ref, RoleData, StoredAssignments, Subject, TeamFilter};

/// The roles, permissions and teams engine. Build one per application on a [`Store`] and share it.
///
/// ```
/// use laravel_laratrust::{Laratrust, MemoryStore, Settings, Subject};
///
/// # async fn run() -> laravel_laratrust::Result<()> {
/// let laratrust = Laratrust::new(MemoryStore::new(Settings::default()));
/// laratrust.create_role("admin").await?;
///
/// let user = laratrust.user(Subject::user(1));
/// user.add_role("admin").await?;
/// assert!(user.has_role("admin|editor").await?);
/// # Ok(()) }
/// ```
pub struct Laratrust<S: Store> {
    store: S,
}

impl<S: Store> Laratrust<S> {
    /// An engine on this store. The store carries the [`Settings`](crate::Settings).
    #[must_use]
    pub fn new(store: S) -> Self {
        Self { store }
    }

    /// The store.
    pub fn store(&self) -> &S {
        &self.store
    }

    /// The settings.
    pub fn settings(&self) -> &crate::Settings {
        self.store.settings()
    }

    /// A handle for one subject's roles and permissions. Create one per request: it remembers what it loaded, like the
    /// PHP package does for the current request, until the handle itself changes an assignment.
    pub fn user(&self, subject: Subject) -> UserHandle<'_, S> {
        UserHandle {
            engine: self,
            subject,
            team: None,
            memo: Arc::new(Mutex::new(Memo::default())),
        }
    }

    /// A handle for a role by key or name.
    ///
    /// # Errors
    ///
    /// [`Error::NotFound`] for a name no role has.
    pub async fn role(&self, role: impl Into<Ref>) -> Result<RoleHandle<'_, S>> {
        let id = self.resolve(Kind::Role, role.into()).await?;

        Ok(RoleHandle { engine: self, id })
    }

    /// A handle for the role with this key, without checking that it exists.
    pub fn role_by_id(&self, id: Id) -> RoleHandle<'_, S> {
        RoleHandle { engine: self, id }
    }

    /// Create a role.
    ///
    /// # Errors
    ///
    /// [`Error::Duplicate`] when the name is taken, [`Error::InvalidName`] for an empty name.
    pub async fn create_role(&self, record: impl Into<NewRecord>) -> Result<Record> {
        self.create(Kind::Role, &record.into()).await
    }

    /// Create a permission.
    ///
    /// # Errors
    ///
    /// See [`create_role`](Self::create_role).
    pub async fn create_permission(&self, record: impl Into<NewRecord>) -> Result<Record> {
        self.create(Kind::Permission, &record.into()).await
    }

    /// Create a team.
    ///
    /// # Errors
    ///
    /// See [`create_role`](Self::create_role).
    pub async fn create_team(&self, record: impl Into<NewRecord>) -> Result<Record> {
        self.create(Kind::Team, &record.into()).await
    }

    /// Create a record of any kind, forgetting what the cache keeps about it.
    ///
    /// # Errors
    ///
    /// See [`create_role`](Self::create_role).
    pub async fn create(&self, kind: Kind, record: &NewRecord) -> Result<Record> {
        let created = self.store.create(kind, record).await?;

        self.forget_record(kind, created.id).await?;

        Ok(created)
    }

    /// Return the record with this name, creating it when it does not exist (Eloquent's `firstOrCreate`, matched by
    /// name).
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn first_or_create(&self, kind: Kind, record: &NewRecord) -> Result<Record> {
        match self.store.find_by_name(kind, &record.name).await? {
            Some(existing) => Ok(existing),
            None => self.create(kind, record).await,
        }
    }

    /// Change a record, forgetting the cache entries that hold its old name.
    ///
    /// # Errors
    ///
    /// [`Error::NotFound`], [`Error::Duplicate`], [`Error::InvalidName`].
    pub async fn update(&self, kind: Kind, record: impl Into<Ref>, changes: &NewRecord) -> Result<Record> {
        let id = self.resolve(kind, record.into()).await?;
        // The roles and users that cached the old name must forget it.
        self.forget_dependents(kind, id).await?;
        let updated = self.store.update(kind, id, changes).await?;
        self.forget_record(kind, id).await?;

        Ok(updated)
    }

    /// Delete a record and every assignment that references it, forgetting the cache of everyone it affected.
    ///
    /// # Errors
    ///
    /// [`Error::NotFound`] for a name nothing has. Deleting a key that does not exist returns `false`.
    pub async fn delete(&self, kind: Kind, record: impl Into<Ref>) -> Result<bool> {
        let id = self.resolve(kind, record.into()).await?;

        self.forget_dependents(kind, id).await?;
        let deleted = self.store.delete(kind, id).await?;
        self.forget_record(kind, id).await?;

        Ok(deleted)
    }

    /// One record by key or name.
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn find(&self, kind: Kind, record: impl Into<Ref>) -> Result<Option<Record>> {
        match record.into() {
            Ref::Id(id) => self.store.find(kind, id).await,
            Ref::Name(name) => self.store.find_by_name(kind, &name).await,
        }
    }

    /// Every record of a kind.
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn all(&self, kind: Kind) -> Result<Vec<Record>> {
        self.store.all(kind).await
    }

    /// The keys of the subjects of this type that have one of the roles within the team (the PHP scope
    /// `whereHasRole`). With teams on, a missing `team` matches any team unless `teams.strict_check` is set.
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn users_with_role(
        &self,
        user_type: &str,
        roles: impl Into<Names>,
        team: Option<Ref>,
    ) -> Result<Vec<Id>> {
        let scope = self.constraint_scope(team).await?;

        self.store
            .subjects_with_role(user_type, roles.into().as_slice(), &scope)
            .await
    }

    /// The keys of the subjects of this type that have one of the permissions, directly or through a role (the PHP
    /// scope `whereHasPermission`).
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn users_with_permission(
        &self,
        user_type: &str,
        permissions: impl Into<Names>,
        team: Option<Ref>,
    ) -> Result<Vec<Id>> {
        let scope = self.constraint_scope(team).await?;

        self.store
            .subjects_with_permission(user_type, permissions.into().as_slice(), &scope)
            .await
    }

    /// Of the candidate keys, those without any role (the PHP scope `whereDoesntHaveRoles`).
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn users_without_roles(&self, user_type: &str, candidates: &[Id]) -> Result<Vec<Id>> {
        self.store.subjects_without_roles(user_type, candidates).await
    }

    /// Of the candidate keys, those without any permission, direct or through a role (the PHP scope
    /// `whereDoesntHavePermissions`).
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn users_without_permissions(&self, user_type: &str, candidates: &[Id]) -> Result<Vec<Id>> {
        self.store.subjects_without_permissions(user_type, candidates).await
    }

    pub(crate) async fn resolve(&self, kind: Kind, reference: Ref) -> Result<Id> {
        match reference {
            Ref::Id(id) => Ok(id),
            Ref::Name(name) => self
                .store
                .find_id(kind, &name)
                .await?
                .ok_or(Error::NotFound { kind, reference: name }),
        }
    }

    /// Like [`resolve`](Self::resolve), but a name nothing has gives `None`.
    pub(crate) async fn find_ref(&self, kind: Kind, reference: &Ref) -> Result<Option<Id>> {
        match reference {
            Ref::Id(id) => Ok(Some(*id)),
            Ref::Name(name) => self.store.find_id(kind, name).await,
        }
    }

    async fn constraint_scope(&self, team: Option<Ref>) -> Result<TeamScope> {
        let settings = self.settings();

        if !settings.teams || (team.is_none() && !settings.teams_strict_check) {
            return Ok(TeamScope::Any);
        }

        match team {
            None => Ok(TeamScope::NoTeam),
            Some(team) => Ok(self
                .find_ref(Kind::Team, &team)
                .await?
                .map_or(TeamScope::Unknown, TeamScope::Team)),
        }
    }

    fn cache_enabled(&self) -> bool {
        self.settings().cache.enabled
    }

    fn ttl(&self) -> u64 {
        self.settings().cache.expiration_seconds
    }

    pub(crate) async fn load_assignments(&self, subject: &Subject) -> Result<StoredAssignments> {
        if !self.cache_enabled() {
            return self.store.assignments(subject).await;
        }

        let key = subject.cache_key();
        let cached = self.store.cache_get(std::slice::from_ref(&key)).await?;

        // An invalid or outdated cached value is a cache miss.
        if let Some(assignments) = cached
            .into_iter()
            .next()
            .flatten()
            .and_then(|json| serde_json::from_str::<StoredAssignments>(&json).ok())
        {
            return Ok(assignments);
        }

        let assignments = self.store.assignments(subject).await?;
        self.store
            .cache_put(vec![(key, serde_json::to_string(&assignments)?)], self.ttl())
            .await?;

        Ok(assignments)
    }

    pub(crate) async fn load_roles(&self, ids: &[Id]) -> Result<HashMap<Id, RoleData>> {
        let mut found: HashMap<Id, RoleData> = HashMap::new();
        let mut missing: Vec<Id> = ids.to_vec();

        if self.cache_enabled() && !ids.is_empty() {
            let keys: Vec<String> = ids.iter().map(|id| role_cache_key(*id)).collect();
            let cached = self.store.cache_get(&keys).await?;

            missing.clear();

            for (id, value) in ids.iter().zip(cached) {
                match value.and_then(|json| serde_json::from_str::<RoleData>(&json).ok()) {
                    Some(data) => {
                        found.insert(*id, data);
                    }
                    None => missing.push(*id),
                }
            }
        }

        if missing.is_empty() {
            return Ok(found);
        }

        let mut loaded = self.store.roles_data(&missing).await?;
        let mut entries = Vec::new();

        // A role the store does not return was deleted: remembered as missing, so it counts as not assigned.
        for id in missing {
            let data = loaded.remove(&id).unwrap_or_default();

            entries.push((role_cache_key(id), serde_json::to_string(&data)?));
            found.insert(id, data);
        }

        if self.cache_enabled() {
            self.store.cache_put(entries, self.ttl()).await?;
        }

        Ok(found)
    }

    pub(crate) async fn forget_user(&self, subject: &Subject) -> Result<()> {
        if self.cache_enabled() {
            self.store.cache_forget(&subject.cache_key()).await?;
        }

        Ok(())
    }

    pub(crate) async fn forget_role(&self, id: Id) -> Result<()> {
        if self.cache_enabled() {
            self.store.cache_forget(&role_cache_key(id)).await?;
        }

        Ok(())
    }

    /// Forget the cache of the roles and subjects that depend on a record.
    async fn forget_dependents(&self, kind: Kind, id: Id) -> Result<()> {
        if !self.cache_enabled() {
            return Ok(());
        }

        let dependents = self.store.dependents(kind, id).await?;

        for role in dependents.roles {
            self.forget_role(role).await?;
        }

        for subject in dependents.subjects {
            self.forget_user(&subject).await?;
        }

        Ok(())
    }

    async fn forget_record(&self, kind: Kind, id: Id) -> Result<()> {
        if kind == Kind::Role {
            self.forget_role(id).await?;
        }

        Ok(())
    }

    pub(crate) async fn dispatch(&self, event: impl Into<Event>) -> Result<()> {
        self.store.dispatch(event.into()).await
    }
}

fn role_cache_key(id: Id) -> String {
    format!("laratrust_role_{id}")
}

#[derive(Default)]
struct Memo {
    lookup: Option<Arc<PermissionLookup>>,
    teams: HashMap<String, Option<Id>>,
}

/// The role and permission names of a subject, to share with a view or a frontend. `permissions` holds every permission
/// the subject has, directly and through its roles, so a template can test `"posts.edit" in laratrust.permissions`.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Snapshot {
    /// The names of the subject's roles.
    pub roles: Vec<String>,
    /// The names of every permission the subject has.
    pub permissions: Vec<String>,
}

/// The result of an [`ability`](UserHandle::ability_report) check with the outcome of every name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AbilityReport {
    /// Whether the check passed.
    pub passes: bool,
    /// Each checked role and whether the subject has it.
    pub roles: Vec<(String, bool)>,
    /// Each checked permission and whether the subject has it.
    pub permissions: Vec<(String, bool)>,
}

/// One subject's roles and permissions: checks, assignments and the cache.
///
/// Get one with [`Laratrust::user`]. Without a team it behaves like the PHP package without a team argument; call
/// [`in_team`](Self::in_team) to check or change a team's assignments.
pub struct UserHandle<'a, S: Store> {
    engine: &'a Laratrust<S>,
    subject: Subject,
    team: Option<Ref>,
    memo: Arc<Mutex<Memo>>,
}

impl<S: Store> Clone for UserHandle<'_, S> {
    fn clone(&self) -> Self {
        Self {
            engine: self.engine,
            subject: self.subject.clone(),
            team: self.team.clone(),
            memo: Arc::clone(&self.memo),
        }
    }
}

impl<S: Store> UserHandle<'_, S> {
    /// The subject.
    #[must_use]
    pub fn subject(&self) -> &Subject {
        &self.subject
    }

    /// The same subject, with every check and change scoped to a team (by key or name). Ignored when teams are off.
    #[must_use]
    pub fn in_team(&self, team: impl Into<Ref>) -> Self {
        Self {
            team: Some(team.into()),
            ..self.clone()
        }
    }

    fn memo(&self) -> MutexGuard<'_, Memo> {
        self.memo.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    async fn lookup(&self) -> Result<Arc<PermissionLookup>> {
        if let Some(lookup) = self.memo().lookup.clone() {
            return Ok(lookup);
        }

        let assignments = self.engine.load_assignments(&self.subject).await?;
        let mut ids: Vec<Id> = Vec::new();

        for role in &assignments.roles {
            if !ids.contains(&role.id) {
                ids.push(role.id);
            }
        }

        let roles = self.engine.load_roles(&ids).await?;
        let lookup = Arc::new(PermissionLookup::build(&assignments, &roles));

        self.memo().lookup = Some(Arc::clone(&lookup));

        Ok(lookup)
    }

    /// The team's key, remembered for this handle; `None` for a name no team has.
    async fn team_id(&self, team: &Ref) -> Result<Option<Id>> {
        let name = match team {
            Ref::Id(id) => return Ok(Some(*id)),
            Ref::Name(name) => name,
        };

        if let Some(id) = self.memo().teams.get(name) {
            return Ok(*id);
        }

        let id = self.engine.store.find_id(Kind::Team, name).await?;
        self.memo().teams.insert(name.clone(), id);

        Ok(id)
    }

    /// Which team scope a check looks into. A team name that does not exist matches nothing, never more.
    async fn check_scope(&self) -> Result<TeamScope> {
        let settings = self.engine.settings();

        if !settings.teams {
            return Ok(TeamScope::Any);
        }

        match &self.team {
            None if settings.teams_strict_check => Ok(TeamScope::NoTeam),
            None => Ok(TeamScope::Any),
            Some(team) => Ok(self.team_id(team).await?.map_or(TeamScope::Unknown, TeamScope::Team)),
        }
    }

    /// The team key a change is made in. `None` when teams are off or no team was given.
    async fn write_team(&self) -> Result<Option<Id>> {
        if !self.engine.settings().teams {
            return Ok(None);
        }

        match &self.team {
            None => Ok(None),
            Some(team) => match self.team_id(team).await? {
                Some(id) => Ok(Some(id)),
                None => Err(Error::NotFound {
                    kind: Kind::Team,
                    reference: team.to_string(),
                }),
            },
        }
    }

    async fn resolve(&self, kind: Kind, reference: Ref) -> Result<Id> {
        self.engine.resolve(kind, reference).await
    }

    /// Forget the subject's roles and permissions from the cache and from this handle.
    ///
    /// # Errors
    ///
    /// Cache errors.
    pub async fn flush_cache(&self) -> Result<()> {
        {
            let mut memo = self.memo();
            memo.lookup = None;
        }

        self.engine.forget_user(&self.subject).await
    }

    /// The names of the subject's roles, in assignment order (within the team, for a handle from
    /// [`in_team`](Self::in_team)).
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn roles(&self) -> Result<Vec<String>> {
        let lookup = self.lookup().await?;

        Ok(lookup.role_names(&self.check_scope().await?))
    }

    /// The subject's role and permission names (within the team, for a handle from [`in_team`](Self::in_team)), ready to
    /// serialize into a view or an Inertia prop.
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn snapshot(&self) -> Result<Snapshot> {
        let lookup = self.lookup().await?;
        let scope = self.check_scope().await?;

        Ok(Snapshot {
            roles: lookup.role_names(&scope),
            permissions: lookup.permission_names(&scope),
        })
    }

    /// Whether the subject has one of the roles (`"admin|editor"` or a list). An empty list passes.
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn has_role(&self, roles: impl Into<Names>) -> Result<bool> {
        self.has_roles(roles.into(), false).await
    }

    /// Whether the subject has every one of the roles.
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn has_all_roles(&self, roles: impl Into<Names>) -> Result<bool> {
        self.has_roles(roles.into(), true).await
    }

    /// [`has_role`](Self::has_role) with `require_all` chosen at run time.
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn has_roles(&self, roles: Names, require_all: bool) -> Result<bool> {
        let lookup = self.lookup().await?;
        let scope = self.check_scope().await?;

        Ok(any_or_all(roles.as_slice(), require_all, |name| {
            lookup.has_role(name, &scope)
        }))
    }

    /// Whether the subject has one of the permissions, directly or through a role. A requested name may contain `*`
    /// (`posts.*`). An empty list passes.
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn has_permission(&self, permissions: impl Into<Names>) -> Result<bool> {
        self.has_permissions(permissions.into(), false).await
    }

    /// Whether the subject has every one of the permissions.
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn has_all_permissions(&self, permissions: impl Into<Names>) -> Result<bool> {
        self.has_permissions(permissions.into(), true).await
    }

    /// [`has_permission`](Self::has_permission) with `require_all` chosen at run time.
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn has_permissions(&self, permissions: Names, require_all: bool) -> Result<bool> {
        let lookup = self.lookup().await?;
        let scope = self.check_scope().await?;

        Ok(any_or_all(permissions.as_slice(), require_all, |name| {
            lookup.has_permission(name, &scope)
        }))
    }

    /// The opposite of [`has_permission`](Self::has_permission).
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn doesnt_have_permission(&self, permissions: impl Into<Names>) -> Result<bool> {
        Ok(!self.has_permission(permissions).await?)
    }

    /// An alias of [`has_permission`](Self::has_permission).
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn is_able_to(&self, permissions: impl Into<Names>) -> Result<bool> {
        self.has_permission(permissions).await
    }

    /// The opposite of [`is_able_to`](Self::is_able_to).
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn is_not_able_to(&self, permissions: impl Into<Names>) -> Result<bool> {
        Ok(!self.has_permission(permissions).await?)
    }

    /// The PHP `ability()` check as a boolean: one role or permission is enough, or with `validate_all` every one of
    /// them is needed.
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn ability(&self, roles: impl Into<Names>, permissions: impl Into<Names>) -> Result<bool> {
        self.ability_with(roles.into(), permissions.into(), false).await
    }

    /// [`ability`](Self::ability) with `validate_all` set.
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn ability_all(&self, roles: impl Into<Names>, permissions: impl Into<Names>) -> Result<bool> {
        self.ability_with(roles.into(), permissions.into(), true).await
    }

    /// [`ability`](Self::ability) with `validate_all` chosen at run time.
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn ability_with(&self, roles: Names, permissions: Names, validate_all: bool) -> Result<bool> {
        let has_roles = self.has_roles(roles, validate_all).await?;
        let has_permissions = self.has_permissions(permissions, validate_all).await?;

        Ok(if validate_all {
            has_roles && has_permissions
        } else {
            has_roles || has_permissions
        })
    }

    /// The PHP `ability()` check with `return_type` `both`: the outcome of every name and whether the check passed.
    /// With `validate_all` there must be no `false`; otherwise at least one `true`.
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn ability_report(
        &self,
        roles: impl Into<Names>,
        permissions: impl Into<Names>,
        validate_all: bool,
    ) -> Result<AbilityReport> {
        let lookup = self.lookup().await?;
        let scope = self.check_scope().await?;
        let mut report = AbilityReport::default();

        for role in roles.into().into_vec() {
            let has = lookup.has_role(&role, &scope);

            upsert(&mut report.roles, role, has);
        }

        for permission in permissions.into().into_vec() {
            let has = lookup.has_permission(&permission, &scope);

            upsert(&mut report.permissions, permission, has);
        }

        let results = || report.roles.iter().chain(&report.permissions).map(|(_, has)| *has);

        report.passes = if validate_all {
            results().all(|has| has)
        } else {
            results().any(|has| has)
        };

        Ok(report)
    }

    /// Every permission the subject has, direct and through roles, once each. Without a team this is every team.
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn all_permissions(&self) -> Result<Vec<Record>> {
        let filter = match &self.team {
            Some(team) => TeamFilter::Team(team.clone()),
            None => TeamFilter::Any,
        };

        self.all_permissions_in(&filter).await
    }

    /// [`all_permissions`](Self::all_permissions) for an explicit team filter.
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn all_permissions_in(&self, filter: &TeamFilter) -> Result<Vec<Record>> {
        let scope = if !self.engine.settings().teams {
            TeamScope::Any
        } else {
            match filter {
                TeamFilter::Any => TeamScope::Any,
                TeamFilter::NoTeam => TeamScope::NoTeam,
                TeamFilter::Team(team) => self.team_id(team).await?.map_or(TeamScope::Unknown, TeamScope::Team),
            }
        };

        if scope == TeamScope::Unknown {
            return Ok(Vec::new());
        }

        self.engine.store.all_permissions(&self.subject, &scope).await
    }

    /// The teams the subject has a role or a permission in. Empty when teams are off.
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn all_teams(&self) -> Result<Vec<Record>> {
        if !self.engine.settings().teams {
            return Ok(Vec::new());
        }

        self.engine.store.teams_of(&self.subject).await
    }

    /// Add a role. Adding one the subject already has (in that team) does nothing.
    ///
    /// # Errors
    ///
    /// [`Error::NotFound`] for a role or team name that does not exist.
    pub async fn add_role(&self, role: impl Into<Ref>) -> Result<&Self> {
        self.attach(Kind::Role, role.into()).await
    }

    /// Add several roles.
    ///
    /// # Errors
    ///
    /// See [`add_role`](Self::add_role).
    pub async fn add_roles<R: Into<Ref>>(&self, roles: impl IntoIterator<Item = R>) -> Result<&Self> {
        for role in roles {
            self.attach(Kind::Role, role.into()).await?;
        }

        Ok(self)
    }

    /// Remove a role. Removing one the subject does not have does nothing.
    ///
    /// # Errors
    ///
    /// [`Error::NotFound`] for a role or team name that does not exist.
    pub async fn remove_role(&self, role: impl Into<Ref>) -> Result<&Self> {
        self.detach(Kind::Role, role.into()).await
    }

    /// Remove several roles. An empty list removes nothing: to remove them all, use `sync_roles([])`.
    ///
    /// # Errors
    ///
    /// See [`remove_role`](Self::remove_role).
    pub async fn remove_roles<R: Into<Ref>>(&self, roles: impl IntoIterator<Item = R>) -> Result<&Self> {
        for role in roles {
            self.detach(Kind::Role, role.into()).await?;
        }

        Ok(self)
    }

    /// Make the subject's roles (in the team, if any) exactly these.
    ///
    /// # Errors
    ///
    /// See [`add_role`](Self::add_role).
    pub async fn sync_roles<R: Into<Ref>>(&self, roles: impl IntoIterator<Item = R>) -> Result<&Self> {
        self.sync(Kind::Role, roles.into_iter().map(Into::into).collect(), true)
            .await
    }

    /// Add these roles without removing the others.
    ///
    /// # Errors
    ///
    /// See [`add_role`](Self::add_role).
    pub async fn sync_roles_without_detaching<R: Into<Ref>>(
        &self,
        roles: impl IntoIterator<Item = R>,
    ) -> Result<&Self> {
        self.sync(Kind::Role, roles.into_iter().map(Into::into).collect(), false)
            .await
    }

    /// Give the subject a permission directly.
    ///
    /// # Errors
    ///
    /// [`Error::NotFound`] for a permission or team name that does not exist.
    pub async fn give_permission(&self, permission: impl Into<Ref>) -> Result<&Self> {
        self.attach(Kind::Permission, permission.into()).await
    }

    /// Give several permissions.
    ///
    /// # Errors
    ///
    /// See [`give_permission`](Self::give_permission).
    pub async fn give_permissions<P: Into<Ref>>(&self, permissions: impl IntoIterator<Item = P>) -> Result<&Self> {
        for permission in permissions {
            self.attach(Kind::Permission, permission.into()).await?;
        }

        Ok(self)
    }

    /// Take a direct permission away.
    ///
    /// # Errors
    ///
    /// See [`give_permission`](Self::give_permission).
    pub async fn remove_permission(&self, permission: impl Into<Ref>) -> Result<&Self> {
        self.detach(Kind::Permission, permission.into()).await
    }

    /// Take several direct permissions away. An empty list removes nothing.
    ///
    /// # Errors
    ///
    /// See [`give_permission`](Self::give_permission).
    pub async fn remove_permissions<P: Into<Ref>>(&self, permissions: impl IntoIterator<Item = P>) -> Result<&Self> {
        for permission in permissions {
            self.detach(Kind::Permission, permission.into()).await?;
        }

        Ok(self)
    }

    /// Make the subject's direct permissions (in the team, if any) exactly these.
    ///
    /// # Errors
    ///
    /// See [`give_permission`](Self::give_permission).
    pub async fn sync_permissions<P: Into<Ref>>(&self, permissions: impl IntoIterator<Item = P>) -> Result<&Self> {
        self.sync(
            Kind::Permission,
            permissions.into_iter().map(Into::into).collect(),
            true,
        )
        .await
    }

    /// Give these permissions without removing the others.
    ///
    /// # Errors
    ///
    /// See [`give_permission`](Self::give_permission).
    pub async fn sync_permissions_without_detaching<P: Into<Ref>>(
        &self,
        permissions: impl IntoIterator<Item = P>,
    ) -> Result<&Self> {
        self.sync(
            Kind::Permission,
            permissions.into_iter().map(Into::into).collect(),
            false,
        )
        .await
    }

    async fn attach(&self, kind: Kind, reference: Ref) -> Result<&Self> {
        let id = self.resolve(kind, reference).await?;
        let team = self.write_team().await?;

        if !self.engine.store.attach(&self.subject, kind, id, team).await? {
            return Ok(self);
        }

        self.flush_cache().await?;

        let subject = self.subject.clone();
        let event: Event = match kind {
            Kind::Role => RoleAdded {
                subject,
                role: id,
                team,
            }
            .into(),
            _ => PermissionAdded {
                holder: Holder::Subject(subject),
                permission: id,
                team,
            }
            .into(),
        };
        self.engine.dispatch(event).await?;

        Ok(self)
    }

    async fn detach(&self, kind: Kind, reference: Ref) -> Result<&Self> {
        let id = self.resolve(kind, reference).await?;
        let team = self.write_team().await?;

        if !self.engine.store.detach(&self.subject, kind, id, team).await? {
            return Ok(self);
        }

        self.flush_cache().await?;

        let subject = self.subject.clone();
        let event: Event = match kind {
            Kind::Role => RoleRemoved {
                subject,
                role: id,
                team,
            }
            .into(),
            _ => PermissionRemoved {
                holder: Holder::Subject(subject),
                permission: id,
                team,
            }
            .into(),
        };
        self.engine.dispatch(event).await?;

        Ok(self)
    }

    async fn sync(&self, kind: Kind, references: Vec<Ref>, detaching: bool) -> Result<&Self> {
        let team = self.write_team().await?;
        let mut ids = Vec::with_capacity(references.len());

        for reference in references {
            let id = self.resolve(kind, reference).await?;

            if !ids.contains(&id) {
                ids.push(id);
            }
        }

        let changes = self
            .engine
            .store
            .sync(&self.subject, kind, &ids, team, detaching)
            .await?;

        self.flush_cache().await?;

        let subject = self.subject.clone();
        let event: Event = match kind {
            Kind::Role => RoleSynced { subject, changes, team }.into(),
            _ => PermissionSynced {
                holder: Holder::Subject(subject),
                changes,
                team,
            }
            .into(),
        };
        self.engine.dispatch(event).await?;

        Ok(self)
    }
}

/// A role: its permissions.
pub struct RoleHandle<'a, S: Store> {
    engine: &'a Laratrust<S>,
    id: Id,
}

impl<S: Store> RoleHandle<'_, S> {
    /// The role's key.
    #[must_use]
    pub fn id(&self) -> Id {
        self.id
    }

    async fn granted(&self) -> Result<HashSet<String>> {
        let roles = self.engine.load_roles(&[self.id]).await?;

        Ok(roles
            .get(&self.id)
            .map(|data| data.permissions.iter().cloned().collect())
            .unwrap_or_default())
    }

    /// Whether the role has one of the permissions (wildcards allowed in the requested name). An empty list passes.
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn has_permission(&self, permissions: impl Into<Names>) -> Result<bool> {
        self.has_permissions(permissions.into(), false).await
    }

    /// Whether the role has every one of the permissions.
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn has_all_permissions(&self, permissions: impl Into<Names>) -> Result<bool> {
        self.has_permissions(permissions.into(), true).await
    }

    /// [`has_permission`](Self::has_permission) with `require_all` chosen at run time.
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn has_permissions(&self, permissions: Names, require_all: bool) -> Result<bool> {
        if permissions.is_empty() {
            return Ok(true);
        }

        let granted = self.granted().await?;

        Ok(any_or_all(permissions.as_slice(), require_all, |name| {
            PermissionLookup::grants(&granted, name)
        }))
    }

    /// The opposite of [`has_permission`](Self::has_permission).
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn doesnt_have_permission(&self, permissions: impl Into<Names>) -> Result<bool> {
        Ok(!self.has_permission(permissions).await?)
    }

    /// The role's permission records.
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn permissions(&self) -> Result<Vec<Record>> {
        self.engine.store.role_permissions(self.id).await
    }

    /// Give the role a permission. Giving one it already has does nothing.
    ///
    /// # Errors
    ///
    /// [`Error::NotFound`] for a permission name that does not exist.
    pub async fn give_permission(&self, permission: impl Into<Ref>) -> Result<&Self> {
        let id = self.engine.resolve(Kind::Permission, permission.into()).await?;

        if !self.engine.store.role_attach(self.id, id).await? {
            return Ok(self);
        }

        self.flush_cache().await?;
        self.engine
            .dispatch(PermissionAdded {
                holder: Holder::Role(self.id),
                permission: id,
                team: None,
            })
            .await?;

        Ok(self)
    }

    /// Give the role several permissions.
    ///
    /// # Errors
    ///
    /// See [`give_permission`](Self::give_permission).
    pub async fn give_permissions<P: Into<Ref>>(&self, permissions: impl IntoIterator<Item = P>) -> Result<&Self> {
        for permission in permissions {
            self.give_permission(permission).await?;
        }

        Ok(self)
    }

    /// Take a permission from the role. Removing one it does not have does nothing.
    ///
    /// # Errors
    ///
    /// [`Error::NotFound`] for a permission name that does not exist.
    pub async fn remove_permission(&self, permission: impl Into<Ref>) -> Result<&Self> {
        let id = self.engine.resolve(Kind::Permission, permission.into()).await?;

        if !self.engine.store.role_detach(self.id, id).await? {
            return Ok(self);
        }

        self.flush_cache().await?;
        self.engine
            .dispatch(PermissionRemoved {
                holder: Holder::Role(self.id),
                permission: id,
                team: None,
            })
            .await?;

        Ok(self)
    }

    /// Take several permissions from the role.
    ///
    /// # Errors
    ///
    /// See [`remove_permission`](Self::remove_permission).
    pub async fn remove_permissions<P: Into<Ref>>(&self, permissions: impl IntoIterator<Item = P>) -> Result<&Self> {
        for permission in permissions {
            self.remove_permission(permission).await?;
        }

        Ok(self)
    }

    /// Make the role's permissions exactly these.
    ///
    /// # Errors
    ///
    /// See [`give_permission`](Self::give_permission).
    pub async fn sync_permissions<P: Into<Ref>>(&self, permissions: impl IntoIterator<Item = P>) -> Result<&Self> {
        let mut ids = Vec::new();

        for permission in permissions {
            let id = self.engine.resolve(Kind::Permission, permission.into()).await?;

            if !ids.contains(&id) {
                ids.push(id);
            }
        }

        let changes = self.engine.store.role_sync(self.id, &ids).await?;

        self.flush_cache().await?;
        self.engine
            .dispatch(PermissionSynced {
                holder: Holder::Role(self.id),
                changes,
                team: None,
            })
            .await?;

        Ok(self)
    }

    /// Forget the role's name and permissions from the cache.
    ///
    /// # Errors
    ///
    /// Cache errors.
    pub async fn flush_cache(&self) -> Result<()> {
        self.engine.forget_role(self.id).await
    }
}

/// Run the check against each name: with `require_all` every name must pass, otherwise one is enough. An empty list
/// of names passes.
fn any_or_all(names: &[String], require_all: bool, check: impl Fn(&str) -> bool) -> bool {
    if require_all {
        names.iter().all(|name| check(name))
    } else {
        names.is_empty() || names.iter().any(|name| check(name))
    }
}

fn upsert(list: &mut Vec<(String, bool)>, name: String, has: bool) {
    match list.iter_mut().find(|(existing, _)| *existing == name) {
        Some(entry) => entry.1 = has,
        None => list.push((name, has)),
    }
}
