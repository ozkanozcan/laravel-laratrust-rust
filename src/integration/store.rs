use std::collections::{BTreeSet, HashMap};
use std::fmt::Display;
use std::time::Duration;

use ::laravel::db::{self, Builder, Values, col};
use ::laravel::time::Timestamp;

use crate::error::{Error, Result};
use crate::events::Event;
use crate::lookup::TeamScope;
use crate::settings::Settings;
use crate::store::Store;
use crate::types::{
    Dependents, Id, Kind, NewRecord, PermissionAssignment, Record, RoleAssignment, RoleData, StoredAssignments,
    Subject, SyncChanges,
};

fn store_error(error: impl Display) -> Error {
    Error::store(error)
}

#[derive(db::FromRow)]
struct RecordRow {
    id: i64,
    name: String,
    display_name: Option<String>,
    description: Option<String>,
    created_at: Option<Timestamp>,
    updated_at: Option<Timestamp>,
}

impl From<RecordRow> for Record {
    fn from(row: RecordRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            display_name: row.display_name,
            description: row.description,
            created_at: row.created_at.map(|at| at.as_second()),
            updated_at: row.updated_at.map(|at| at.as_second()),
        }
    }
}

/// The [`Store`] on the framework's database: the `roles`, `permissions`, `teams`, `role_user`, `permission_user` and
/// `permission_role` tables the package's migration creates (names and columns come from the settings).
///
/// It uses the default database connection. Roles and permissions are cached in the framework's default cache store
/// when `cache.enabled` is set, and events are dispatched through the framework.
#[derive(Debug, Clone)]
pub struct DbStore {
    settings: Settings,
}

impl DbStore {
    /// A store on these settings.
    #[must_use]
    pub fn new(settings: Settings) -> Self {
        Self { settings }
    }

    fn table(&self, kind: Kind) -> &str {
        match kind {
            Kind::Role => &self.settings.tables.roles,
            Kind::Permission => &self.settings.tables.permissions,
            Kind::Team => &self.settings.tables.teams,
        }
    }

    /// The pivot table and its key column for roles or permissions given to subjects.
    fn pivot(&self, kind: Kind) -> (&str, &str) {
        if kind == Kind::Role {
            (&self.settings.tables.role_user, &self.settings.foreign_keys.role)
        } else {
            (
                &self.settings.tables.permission_user,
                &self.settings.foreign_keys.permission,
            )
        }
    }

    fn record_columns(alias: &str) -> [String; 6] {
        ["id", "name", "display_name", "description", "created_at", "updated_at"]
            .map(|column| format!("{alias}.{column}"))
    }

    fn subject_filter(&self, alias: &str, subject: &Subject) -> ::laravel::db::Condition {
        col(format!("{alias}.{}", self.settings.foreign_keys.user)).eq(subject.id)
            & col(format!("{alias}.user_type")).eq(subject.kind.clone())
    }

    /// The team condition of a scope on a pivot alias. `None` means "match nothing".
    fn scope_filter(&self, alias: &str, scope: &TeamScope) -> Option<Option<::laravel::db::Condition>> {
        if !self.settings.teams {
            return Some(None);
        }

        let column = col(format!("{alias}.{}", self.settings.foreign_keys.team));

        match scope {
            TeamScope::Any => Some(None),
            TeamScope::NoTeam => Some(Some(column.is_null())),
            TeamScope::Team(id) => Some(Some(column.eq(*id))),
            TeamScope::Unknown => None,
        }
    }

    fn pivot_row(&self, kind: Kind, subject: &Subject, id: Id, team: Option<Id>) -> Builder {
        let (table, key) = self.pivot(kind);
        let keys = &self.settings.foreign_keys;
        let mut query = db::table(table)
            .filter(col(&keys.user).eq(subject.id) & col("user_type").eq(subject.kind.clone()) & col(key).eq(id));

        if self.settings.teams {
            query = query.filter(col(&keys.team).eq(team));
        }

        query
    }

    fn pivot_rows(&self, kind: Kind, subject: &Subject, team: Option<Id>) -> Builder {
        let (table, _) = self.pivot(kind);
        let keys = &self.settings.foreign_keys;
        let mut query =
            db::table(table).filter(col(&keys.user).eq(subject.id) & col("user_type").eq(subject.kind.clone()));

        if self.settings.teams {
            query = query.filter(col(&keys.team).eq(team));
        }

        query
    }

    async fn subjects_of(&self, query: Builder, user: &str) -> Result<Vec<Id>> {
        let ids: Vec<i64> = query.pluck::<i64>(user).await.map_err(store_error)?;

        Ok(ids.into_iter().collect::<BTreeSet<_>>().into_iter().collect())
    }
}

fn now() -> Timestamp {
    ::laravel::now().timestamp()
}

impl Store for DbStore {
    fn settings(&self) -> &Settings {
        &self.settings
    }

    async fn find_id(&self, kind: Kind, name: &str) -> Result<Option<Id>> {
        db::table(self.table(kind))
            .filter(col("name").eq(name))
            .value::<i64>("id")
            .await
            .map_err(store_error)
    }

    async fn assignments(&self, subject: &Subject) -> Result<StoredAssignments> {
        let keys = &self.settings.foreign_keys;
        let user = col(&keys.user).eq(subject.id) & col("user_type").eq(subject.kind.clone());

        let roles = if self.settings.teams {
            db::table(self.settings.tables.role_user.as_str())
                .filter(user.clone())
                .select([keys.role.as_str(), keys.team.as_str()])
                .get::<(i64, Option<i64>)>()
                .await
                .map_err(store_error)?
        } else {
            db::table(self.settings.tables.role_user.as_str())
                .filter(user.clone())
                .pluck::<i64>(&keys.role)
                .await
                .map_err(store_error)?
                .into_iter()
                .map(|id| (id, None))
                .collect()
        };

        let direct = db::table(format!("{} as pu", self.settings.tables.permission_user))
            .join(
                format!("{} as p", self.settings.tables.permissions),
                col("p.id").eq(col(format!("pu.{}", keys.permission))),
            )
            .filter(self.subject_filter("pu", subject));

        let permissions: Vec<(String, Option<i64>)> = if self.settings.teams {
            direct
                .select(["p.name".to_owned(), format!("pu.{}", keys.team)])
                .get::<(String, Option<i64>)>()
                .await
                .map_err(store_error)?
        } else {
            direct
                .pluck::<String>("p.name")
                .await
                .map_err(store_error)?
                .into_iter()
                .map(|name| (name, None))
                .collect()
        };

        Ok(StoredAssignments {
            roles: roles
                .into_iter()
                .map(|(id, team)| RoleAssignment { id, team })
                .collect(),
            permissions: permissions
                .into_iter()
                .map(|(name, team)| PermissionAssignment { name, team })
                .collect(),
        })
    }

    async fn roles_data(&self, ids: &[Id]) -> Result<HashMap<Id, RoleData>> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }

        let keys = &self.settings.foreign_keys;
        let ids = ids.to_vec();
        let roles = db::table(self.settings.tables.roles.as_str())
            .filter(col("id").is_in(&ids))
            .select(["id", "name"])
            .get::<(i64, String)>()
            .await
            .map_err(store_error)?;
        let granted = db::table(format!("{} as pr", self.settings.tables.permission_role))
            .join(
                format!("{} as p", self.settings.tables.permissions),
                col("p.id").eq(col(format!("pr.{}", keys.permission))),
            )
            .filter(col(format!("pr.{}", keys.role)).is_in(&ids))
            .select([format!("pr.{}", keys.role), "p.name".to_owned()])
            .get::<(i64, String)>()
            .await
            .map_err(store_error)?;

        let mut data: HashMap<Id, RoleData> = roles
            .into_iter()
            .map(|(id, name)| {
                (
                    id,
                    RoleData {
                        name: Some(name),
                        permissions: Vec::new(),
                    },
                )
            })
            .collect();

        for (role, permission) in granted {
            if let Some(entry) = data.get_mut(&role) {
                entry.permissions.push(permission);
            }
        }

        Ok(data)
    }

    async fn attach(&self, subject: &Subject, kind: Kind, id: Id, team: Option<Id>) -> Result<bool> {
        if self
            .pivot_row(kind, subject, id, team)
            .exists()
            .await
            .map_err(store_error)?
        {
            return Ok(false);
        }

        let (table, key) = self.pivot(kind);
        let keys = &self.settings.foreign_keys;
        let mut values = Values::new()
            .set(&keys.user, subject.id)
            .set("user_type", subject.kind.clone())
            .set(key, id);

        if self.settings.teams {
            values = values.set(&keys.team, team);
        }

        db::table(table).insert(values).await.map_err(store_error)?;

        Ok(true)
    }

    async fn detach(&self, subject: &Subject, kind: Kind, id: Id, team: Option<Id>) -> Result<bool> {
        let removed = self
            .pivot_row(kind, subject, id, team)
            .delete()
            .await
            .map_err(store_error)?;

        Ok(removed > 0)
    }

    async fn sync(
        &self,
        subject: &Subject,
        kind: Kind,
        ids: &[Id],
        team: Option<Id>,
        detaching: bool,
    ) -> Result<SyncChanges> {
        let (table, key) = self.pivot(kind);
        let keys = &self.settings.foreign_keys;

        db::transaction(async |_| {
            let current: Vec<i64> = self.pivot_rows(kind, subject, team).pluck::<i64>(key).await?;
            let mut changes = SyncChanges::default();

            if detaching {
                changes.detached = current.iter().copied().filter(|id| !ids.contains(id)).collect();

                if !changes.detached.is_empty() {
                    self.pivot_rows(kind, subject, team)
                        .filter(col(key).is_in(&changes.detached))
                        .delete()
                        .await?;
                }
            }

            for id in ids {
                if current.contains(id) || changes.attached.contains(id) {
                    continue;
                }

                let mut values = Values::new()
                    .set(&keys.user, subject.id)
                    .set("user_type", subject.kind.clone())
                    .set(key, *id);

                if self.settings.teams {
                    values = values.set(&keys.team, team);
                }

                db::table(table).insert(values).await?;
                changes.attached.push(*id);
            }

            Ok(changes)
        })
        .await
        .map_err(store_error)
    }

    async fn role_attach(&self, role: Id, permission: Id) -> Result<bool> {
        let keys = &self.settings.foreign_keys;
        let table = &self.settings.tables.permission_role;
        let pair = col(&keys.role).eq(role) & col(&keys.permission).eq(permission);

        if db::table(&table[..]).filter(pair).exists().await.map_err(store_error)? {
            return Ok(false);
        }

        db::table(&table[..])
            .insert(Values::new().set(&keys.role, role).set(&keys.permission, permission))
            .await
            .map_err(store_error)?;

        Ok(true)
    }

    async fn role_detach(&self, role: Id, permission: Id) -> Result<bool> {
        let keys = &self.settings.foreign_keys;
        let removed = db::table(self.settings.tables.permission_role.as_str())
            .filter(col(&keys.role).eq(role) & col(&keys.permission).eq(permission))
            .delete()
            .await
            .map_err(store_error)?;

        Ok(removed > 0)
    }

    async fn role_sync(&self, role: Id, ids: &[Id]) -> Result<SyncChanges> {
        let keys = &self.settings.foreign_keys;
        let table = &self.settings.tables.permission_role;

        db::transaction(async |_| {
            let current: Vec<i64> = db::table(&table[..])
                .filter(col(&keys.role).eq(role))
                .pluck::<i64>(&keys.permission)
                .await?;
            let mut changes = SyncChanges {
                detached: current.iter().copied().filter(|id| !ids.contains(id)).collect(),
                attached: Vec::new(),
            };

            if !changes.detached.is_empty() {
                db::table(&table[..])
                    .filter(col(&keys.role).eq(role) & col(&keys.permission).is_in(&changes.detached))
                    .delete()
                    .await?;
            }

            for id in ids {
                if current.contains(id) || changes.attached.contains(id) {
                    continue;
                }

                db::table(&table[..])
                    .insert(Values::new().set(&keys.role, role).set(&keys.permission, *id))
                    .await?;
                changes.attached.push(*id);
            }

            Ok(changes)
        })
        .await
        .map_err(store_error)
    }

    async fn create(&self, kind: Kind, record: &NewRecord) -> Result<Record> {
        if record.name.trim().is_empty() {
            return Err(Error::InvalidName("the name must not be empty".into()));
        }

        if self.find_id(kind, &record.name).await?.is_some() {
            return Err(Error::Duplicate {
                kind,
                name: record.name.clone(),
            });
        }

        let at = now();
        let id = db::table(self.table(kind))
            .insert_get_id(
                Values::new()
                    .set("name", record.name.clone())
                    .set("display_name", record.display_name.clone())
                    .set("description", record.description.clone())
                    .set("created_at", at)
                    .set("updated_at", at),
                "id",
            )
            .await
            .map_err(store_error)?;

        self.find(kind, id).await?.ok_or(Error::NotFound {
            kind,
            reference: id.to_string(),
        })
    }

    async fn update(&self, kind: Kind, id: Id, record: &NewRecord) -> Result<Record> {
        if record.name.trim().is_empty() {
            return Err(Error::InvalidName("the name must not be empty".into()));
        }

        if let Some(other) = self.find_id(kind, &record.name).await?
            && other != id
        {
            return Err(Error::Duplicate {
                kind,
                name: record.name.clone(),
            });
        }

        let changed = db::table(self.table(kind))
            .filter(col("id").eq(id))
            .update(
                Values::new()
                    .set("name", record.name.clone())
                    .set("display_name", record.display_name.clone())
                    .set("description", record.description.clone())
                    .set("updated_at", now()),
            )
            .await
            .map_err(store_error)?;

        if changed == 0 {
            return Err(Error::NotFound {
                kind,
                reference: id.to_string(),
            });
        }

        self.find(kind, id).await?.ok_or(Error::NotFound {
            kind,
            reference: id.to_string(),
        })
    }

    async fn delete(&self, kind: Kind, id: Id) -> Result<bool> {
        let keys = &self.settings.foreign_keys;
        let tables = &self.settings.tables;

        db::transaction(async |_| {
            // The migration's foreign keys cascade, but a database without them (SQLite with foreign keys off) must
            // not keep orphans, so the assignments are removed explicitly.
            match kind {
                Kind::Role => {
                    db::table(tables.role_user.as_str())
                        .filter(col(&keys.role).eq(id))
                        .delete()
                        .await?;
                    db::table(tables.permission_role.as_str())
                        .filter(col(&keys.role).eq(id))
                        .delete()
                        .await?;
                }
                Kind::Permission => {
                    db::table(tables.permission_user.as_str())
                        .filter(col(&keys.permission).eq(id))
                        .delete()
                        .await?;
                    db::table(tables.permission_role.as_str())
                        .filter(col(&keys.permission).eq(id))
                        .delete()
                        .await?;
                }
                Kind::Team => {
                    if self.settings.teams {
                        db::table(tables.role_user.as_str())
                            .filter(col(&keys.team).eq(id))
                            .delete()
                            .await?;
                        db::table(tables.permission_user.as_str())
                            .filter(col(&keys.team).eq(id))
                            .delete()
                            .await?;
                    }
                }
            }

            let removed = db::table(self.table(kind)).filter(col("id").eq(id)).delete().await?;

            Ok(removed > 0)
        })
        .await
        .map_err(store_error)
    }

    async fn find(&self, kind: Kind, id: Id) -> Result<Option<Record>> {
        let row = db::table(self.table(kind))
            .filter(col("id").eq(id))
            .select(["id", "name", "display_name", "description", "created_at", "updated_at"])
            .first::<RecordRow>()
            .await
            .map_err(store_error)?;

        Ok(row.map(Record::from))
    }

    async fn find_by_name(&self, kind: Kind, name: &str) -> Result<Option<Record>> {
        let row = db::table(self.table(kind))
            .filter(col("name").eq(name))
            .select(["id", "name", "display_name", "description", "created_at", "updated_at"])
            .first::<RecordRow>()
            .await
            .map_err(store_error)?;

        Ok(row.map(Record::from))
    }

    async fn all(&self, kind: Kind) -> Result<Vec<Record>> {
        let rows = db::table(self.table(kind))
            .select(["id", "name", "display_name", "description", "created_at", "updated_at"])
            .order_by("id")
            .get::<RecordRow>()
            .await
            .map_err(store_error)?;

        Ok(rows.into_iter().map(Record::from).collect())
    }

    async fn dependents(&self, kind: Kind, id: Id) -> Result<Dependents> {
        let keys = &self.settings.foreign_keys;
        let tables = &self.settings.tables;
        let mut dependents = Dependents::default();
        let mut subjects: BTreeSet<(String, i64)> = BTreeSet::new();
        let mut collect = |rows: Vec<(i64, String)>| {
            for (user, user_type) in rows {
                subjects.insert((user_type, user));
            }
        };
        let columns = [keys.user.as_str(), "user_type"];

        match kind {
            Kind::Role => {
                collect(
                    db::table(tables.role_user.as_str())
                        .filter(col(&keys.role).eq(id))
                        .select(columns)
                        .get()
                        .await
                        .map_err(store_error)?,
                );
            }
            Kind::Permission => {
                collect(
                    db::table(tables.permission_user.as_str())
                        .filter(col(&keys.permission).eq(id))
                        .select(columns)
                        .get()
                        .await
                        .map_err(store_error)?,
                );

                let roles: Vec<i64> = db::table(tables.permission_role.as_str())
                    .filter(col(&keys.permission).eq(id))
                    .pluck(&keys.role)
                    .await
                    .map_err(store_error)?;

                if !roles.is_empty() {
                    collect(
                        db::table(tables.role_user.as_str())
                            .filter(col(&keys.role).is_in(&roles))
                            .select(columns)
                            .get()
                            .await
                            .map_err(store_error)?,
                    );
                }

                dependents.roles = roles;
            }
            Kind::Team => {
                if self.settings.teams {
                    for table in [&tables.role_user, &tables.permission_user] {
                        collect(
                            db::table(&table[..])
                                .filter(col(&keys.team).eq(id))
                                .select(columns)
                                .get()
                                .await
                                .map_err(store_error)?,
                        );
                    }
                }
            }
        }

        dependents.subjects = subjects.into_iter().map(|(kind, id)| Subject { kind, id }).collect();

        Ok(dependents)
    }

    async fn role_permissions(&self, role: Id) -> Result<Vec<Record>> {
        let keys = &self.settings.foreign_keys;
        let rows = db::table(format!("{} as pr", self.settings.tables.permission_role))
            .join(
                format!("{} as p", self.settings.tables.permissions),
                col("p.id").eq(col(format!("pr.{}", keys.permission))),
            )
            .filter(col(format!("pr.{}", keys.role)).eq(role))
            .select(Self::record_columns("p"))
            .order_by("p.id")
            .get::<RecordRow>()
            .await
            .map_err(store_error)?;

        Ok(rows.into_iter().map(Record::from).collect())
    }

    async fn all_permissions(&self, subject: &Subject, scope: &TeamScope) -> Result<Vec<Record>> {
        let keys = &self.settings.foreign_keys;
        let tables = &self.settings.tables;
        let Some(team) = self.scope_filter("ru", scope) else {
            return Ok(Vec::new());
        };
        let team_direct = self.scope_filter("pu", scope).flatten();
        let mut found: Vec<Record> = Vec::new();

        let direct = db::table(format!("{} as pu", tables.permission_user))
            .join(
                format!("{} as p", tables.permissions),
                col("p.id").eq(col(format!("pu.{}", keys.permission))),
            )
            .filter(self.subject_filter("pu", subject))
            .filter(team_direct)
            .select(Self::record_columns("p"))
            .order_by("p.id")
            .get::<RecordRow>()
            .await
            .map_err(store_error)?;

        let through_roles = db::table(format!("{} as ru", tables.role_user))
            .join(
                format!("{} as pr", tables.permission_role),
                col(format!("pr.{}", keys.role)).eq(col(format!("ru.{}", keys.role))),
            )
            .join(
                format!("{} as p", tables.permissions),
                col("p.id").eq(col(format!("pr.{}", keys.permission))),
            )
            .filter(self.subject_filter("ru", subject))
            .filter(team)
            .select(Self::record_columns("p"))
            .order_by("p.id")
            .get::<RecordRow>()
            .await
            .map_err(store_error)?;

        for row in direct.into_iter().chain(through_roles) {
            if !found.iter().any(|existing| existing.id == row.id) {
                found.push(row.into());
            }
        }

        Ok(found)
    }

    async fn teams_of(&self, subject: &Subject) -> Result<Vec<Record>> {
        let keys = &self.settings.foreign_keys;
        let tables = &self.settings.tables;
        let mut found: Vec<Record> = Vec::new();

        for table in [&tables.role_user, &tables.permission_user] {
            let rows = db::table(format!("{table} as pivot"))
                .join(
                    format!("{} as t", tables.teams),
                    col("t.id").eq(col(format!("pivot.{}", keys.team))),
                )
                .filter(self.subject_filter("pivot", subject))
                .select(Self::record_columns("t"))
                .order_by("t.id")
                .get::<RecordRow>()
                .await
                .map_err(store_error)?;

            for row in rows {
                if !found.iter().any(|existing| existing.id == row.id) {
                    found.push(row.into());
                }
            }
        }

        found.sort_by_key(|record| record.id);

        Ok(found)
    }

    async fn subjects_with_role(&self, user_type: &str, names: &[String], scope: &TeamScope) -> Result<Vec<Id>> {
        let keys = &self.settings.foreign_keys;
        let Some(team) = self.scope_filter("ru", scope) else {
            return Ok(Vec::new());
        };
        let names = names.to_vec();

        let query = db::table(format!("{} as ru", self.settings.tables.role_user))
            .join(
                format!("{} as r", self.settings.tables.roles),
                col("r.id").eq(col(format!("ru.{}", keys.role))),
            )
            .filter(col("ru.user_type").eq(user_type) & col("r.name").is_in(&names))
            .filter(team);

        self.subjects_of(query, &format!("ru.{}", keys.user)).await
    }

    async fn subjects_with_permission(&self, user_type: &str, names: &[String], scope: &TeamScope) -> Result<Vec<Id>> {
        let keys = &self.settings.foreign_keys;
        let tables = &self.settings.tables;
        let (Some(team_roles), Some(team_direct)) = (self.scope_filter("ru", scope), self.scope_filter("pu", scope))
        else {
            return Ok(Vec::new());
        };
        let names = names.to_vec();

        let direct = db::table(format!("{} as pu", tables.permission_user))
            .join(
                format!("{} as p", tables.permissions),
                col("p.id").eq(col(format!("pu.{}", keys.permission))),
            )
            .filter(col("pu.user_type").eq(user_type) & col("p.name").is_in(&names))
            .filter(team_direct);
        let through_roles = db::table(format!("{} as ru", tables.role_user))
            .join(
                format!("{} as pr", tables.permission_role),
                col(format!("pr.{}", keys.role)).eq(col(format!("ru.{}", keys.role))),
            )
            .join(
                format!("{} as p", tables.permissions),
                col("p.id").eq(col(format!("pr.{}", keys.permission))),
            )
            .filter(col("ru.user_type").eq(user_type) & col("p.name").is_in(&names))
            .filter(team_roles);

        let mut found: BTreeSet<Id> = self
            .subjects_of(direct, &format!("pu.{}", keys.user))
            .await?
            .into_iter()
            .collect();
        found.extend(self.subjects_of(through_roles, &format!("ru.{}", keys.user)).await?);

        Ok(found.into_iter().collect())
    }

    async fn subjects_without_roles(&self, user_type: &str, candidates: &[Id]) -> Result<Vec<Id>> {
        if candidates.is_empty() {
            return Ok(Vec::new());
        }

        let keys = &self.settings.foreign_keys;
        let candidate_list = candidates.to_vec();
        let with: BTreeSet<Id> = self
            .subjects_of(
                db::table(self.settings.tables.role_user.as_str())
                    .filter(col("user_type").eq(user_type) & col(&keys.user).is_in(&candidate_list)),
                &keys.user,
            )
            .await?
            .into_iter()
            .collect();

        Ok(candidates.iter().copied().filter(|id| !with.contains(id)).collect())
    }

    async fn subjects_without_permissions(&self, user_type: &str, candidates: &[Id]) -> Result<Vec<Id>> {
        if candidates.is_empty() {
            return Ok(Vec::new());
        }

        let keys = &self.settings.foreign_keys;
        let tables = &self.settings.tables;
        let candidate_list = candidates.to_vec();
        let mut with: BTreeSet<Id> = self
            .subjects_of(
                db::table(tables.permission_user.as_str())
                    .filter(col("user_type").eq(user_type) & col(&keys.user).is_in(&candidate_list)),
                &keys.user,
            )
            .await?
            .into_iter()
            .collect();

        with.extend(
            self.subjects_of(
                db::table(format!("{} as ru", tables.role_user))
                    .join(
                        format!("{} as pr", tables.permission_role),
                        col(format!("pr.{}", keys.role)).eq(col(format!("ru.{}", keys.role))),
                    )
                    .filter(
                        col("ru.user_type").eq(user_type) & col(format!("ru.{}", keys.user)).is_in(&candidate_list),
                    ),
                &format!("ru.{}", keys.user),
            )
            .await?,
        );

        Ok(candidates.iter().copied().filter(|id| !with.contains(id)).collect())
    }

    async fn truncate(&self, records: bool) -> Result<()> {
        let tables = &self.settings.tables;

        db::transaction(async |_| {
            db::table(tables.permission_role.as_str()).delete().await?;
            db::table(tables.permission_user.as_str()).delete().await?;
            db::table(tables.role_user.as_str()).delete().await?;

            if records {
                db::table(tables.roles.as_str()).delete().await?;
                db::table(tables.permissions.as_str()).delete().await?;
            }

            Ok(())
        })
        .await
        .map_err(store_error)
    }

    async fn cache_get(&self, keys: &[String]) -> Result<Vec<Option<String>>> {
        ::laravel::cache::many::<String>(keys).await.map_err(store_error)
    }

    async fn cache_put(&self, entries: Vec<(String, String)>, ttl_seconds: u64) -> Result<()> {
        ::laravel::cache::put_many(entries, Duration::from_secs(ttl_seconds))
            .await
            .map_err(store_error)
    }

    async fn cache_forget(&self, key: &str) -> Result<()> {
        ::laravel::cache::forget(key).await.map(|_| ()).map_err(store_error)
    }

    async fn dispatch(&self, event: Event) -> Result<()> {
        let dispatched = match event {
            Event::RoleAdded(event) => event.dispatch().await,
            Event::RoleRemoved(event) => event.dispatch().await,
            Event::RoleSynced(event) => event.dispatch().await,
            Event::PermissionAdded(event) => event.dispatch().await,
            Event::PermissionRemoved(event) => event.dispatch().await,
            Event::PermissionSynced(event) => event.dispatch().await,
        };

        dispatched.map_err(store_error)
    }
}
