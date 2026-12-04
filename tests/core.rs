//! The framework-independent core against the in-memory store.

use laravel_laratrust::{
    AbilityReport, Error, Event, Holder, Kind, Laratrust, MemoryStore, NewRecord, Ref, RoleAdded, SeederConfig,
    Settings, Subject, TeamFilter,
};

fn engine(configure: impl FnOnce(&mut Settings)) -> Laratrust<MemoryStore> {
    let mut settings = Settings::default();
    configure(&mut settings);

    Laratrust::new(MemoryStore::new(settings))
}

async fn blog(laratrust: &Laratrust<MemoryStore>) {
    for role in ["admin", "editor", "reader"] {
        laratrust.create_role(role).await.unwrap();
    }

    for permission in ["posts.create", "posts.edit", "posts.delete", "users.read"] {
        laratrust.create_permission(permission).await.unwrap();
    }

    laratrust
        .role("admin")
        .await
        .unwrap()
        .give_permissions(["posts.create", "posts.edit", "posts.delete", "users.read"])
        .await
        .unwrap();
    laratrust
        .role("editor")
        .await
        .unwrap()
        .give_permissions(["posts.create", "posts.edit"])
        .await
        .unwrap();
}

#[tokio::test]
async fn roles_are_checked_by_name_list_and_pipe_string() {
    let laratrust = engine(|_| {});
    blog(&laratrust).await;
    let user = laratrust.user(Subject::user(1));
    user.add_role("editor").await.unwrap();

    assert!(user.has_role("editor").await.unwrap());
    assert!(user.has_role("admin|editor").await.unwrap());
    assert!(user.has_role(["admin", "editor"]).await.unwrap());
    assert!(!user.has_role("admin").await.unwrap());
    assert!(!user.has_all_roles("admin|editor").await.unwrap());
    assert!(user.has_all_roles("editor").await.unwrap());
    // An empty list passes an any-of check, like the PHP package.
    assert!(user.has_role(Vec::<String>::new()).await.unwrap());
    assert_eq!(user.roles().await.unwrap(), ["editor"]);
}

#[tokio::test]
async fn permissions_come_from_roles_and_directly_and_support_wildcards() {
    let laratrust = engine(|_| {});
    blog(&laratrust).await;
    let user = laratrust.user(Subject::user(1));
    user.add_role("editor").await.unwrap();
    user.give_permission("users.read").await.unwrap();

    assert!(user.has_permission("posts.edit").await.unwrap());
    assert!(user.is_able_to("posts.*").await.unwrap());
    assert!(user.has_permission("users.read").await.unwrap());
    assert!(!user.has_permission("posts.delete").await.unwrap());
    assert!(user.is_not_able_to("posts.delete").await.unwrap());
    assert!(user.doesnt_have_permission("nothing.*").await.unwrap());
    assert!(user.has_permission("posts.delete|posts.edit").await.unwrap());
    assert!(!user.has_all_permissions("posts.delete|posts.edit").await.unwrap());
    assert!(
        user.has_all_permissions(["posts.create", "posts.edit", "users.read"])
            .await
            .unwrap()
    );

    let names: Vec<String> = user
        .all_permissions()
        .await
        .unwrap()
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(names.len(), 3);
}

#[tokio::test]
async fn ability_combines_roles_and_permissions() {
    let laratrust = engine(|_| {});
    blog(&laratrust).await;
    let user = laratrust.user(Subject::user(1));
    user.add_role("editor").await.unwrap();

    assert!(user.ability("admin", "posts.edit").await.unwrap());
    assert!(!user.ability_all("admin", "posts.edit").await.unwrap());
    assert!(user.ability_all("editor", "posts.edit|posts.create").await.unwrap());

    let report = user
        .ability_report("admin|editor", "posts.delete|posts.edit", false)
        .await
        .unwrap();
    assert_eq!(
        report,
        AbilityReport {
            passes: true,
            roles: vec![("admin".into(), false), ("editor".into(), true)],
            permissions: vec![("posts.delete".into(), false), ("posts.edit".into(), true)],
        }
    );

    let strict = user.ability_report("admin|editor", "posts.edit", true).await.unwrap();
    assert!(!strict.passes);
}

#[tokio::test]
async fn assignments_are_idempotent_and_fire_events() {
    let laratrust = engine(|_| {});
    blog(&laratrust).await;
    let user = laratrust.user(Subject::user(1));

    user.add_role("editor").await.unwrap();
    user.add_role("editor").await.unwrap();
    user.add_roles(["reader", "admin"]).await.unwrap();
    user.remove_role("reader").await.unwrap();
    user.remove_role("reader").await.unwrap();

    let events = laratrust.store().take_events();
    // Role->permission events come first (blog setup); keep the user's.
    let role_events: Vec<&Event> = events
        .iter()
        .filter(|e| matches!(e, Event::RoleAdded(_) | Event::RoleRemoved(_)))
        .collect();
    assert_eq!(role_events.len(), 4, "one add of editor, reader, admin and one remove");
    assert!(matches!(
        role_events[0],
        Event::RoleAdded(RoleAdded {
            role: 2,
            team: None,
            ..
        })
    ));

    assert_eq!(user.roles().await.unwrap(), ["editor", "admin"]);
    user.sync_roles(["reader"]).await.unwrap();
    assert_eq!(user.roles().await.unwrap(), ["reader"]);
    user.sync_roles_without_detaching(["admin"]).await.unwrap();
    assert_eq!(user.roles().await.unwrap(), ["reader", "admin"]);
    user.remove_roles(Vec::<String>::new()).await.unwrap();
    assert_eq!(user.roles().await.unwrap().len(), 2);
}

#[tokio::test]
async fn an_unknown_name_is_not_found_and_numeric_strings_are_keys() {
    let laratrust = engine(|_| {});
    blog(&laratrust).await;
    let user = laratrust.user(Subject::user(1));

    let error = user.add_role("ghost").await.err().unwrap();
    assert!(matches!(error, Error::NotFound { kind: Kind::Role, ref reference } if reference == "ghost"));

    user.add_role("1").await.unwrap();
    assert_eq!(user.roles().await.unwrap(), ["admin"]);
    user.add_role(Ref::Id(2)).await.unwrap();
    assert!(user.has_all_roles("admin|editor").await.unwrap());
}

#[tokio::test]
async fn role_permissions_can_be_changed_and_checked() {
    let laratrust = engine(|_| {});
    blog(&laratrust).await;
    let editor = laratrust.role("editor").await.unwrap();

    assert!(editor.has_permission("posts.edit").await.unwrap());
    assert!(editor.has_all_permissions("posts.edit|posts.create").await.unwrap());
    assert!(!editor.has_all_permissions("posts.edit|posts.delete").await.unwrap());
    assert!(editor.has_permission("posts.*").await.unwrap());
    assert!(editor.doesnt_have_permission("users.read").await.unwrap());

    editor.remove_permission("posts.create").await.unwrap();
    editor.give_permission("users.read").await.unwrap();
    assert!(!editor.has_permission("posts.create").await.unwrap());
    assert!(editor.has_permission("users.read").await.unwrap());

    editor.sync_permissions(["posts.delete"]).await.unwrap();
    let names: Vec<String> = editor
        .permissions()
        .await
        .unwrap()
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(names, ["posts.delete"]);

    let events = laratrust.store().events();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::PermissionSynced(e) if e.holder == Holder::Role(editor.id())))
    );
}

#[tokio::test]
async fn deleting_a_role_or_permission_removes_its_assignments() {
    let laratrust = engine(|_| {});
    blog(&laratrust).await;
    let user = laratrust.user(Subject::user(1));
    user.add_role("editor").await.unwrap();
    user.give_permission("users.read").await.unwrap();

    laratrust.delete(Kind::Permission, "users.read").await.unwrap();
    laratrust.delete(Kind::Role, "editor").await.unwrap();

    let fresh = laratrust.user(Subject::user(1));
    assert!(fresh.roles().await.unwrap().is_empty());
    assert!(!fresh.has_permission("users.read").await.unwrap());
    assert!(!fresh.has_permission("posts.edit").await.unwrap());
}

#[tokio::test]
async fn duplicate_and_empty_names_are_refused_and_records_can_be_updated() {
    let laratrust = engine(|_| {});
    let role = laratrust
        .create_role(NewRecord::new("admin").display_name("Admin"))
        .await
        .unwrap();

    assert!(matches!(
        laratrust.create_role("admin").await,
        Err(Error::Duplicate { kind: Kind::Role, .. })
    ));
    assert!(matches!(laratrust.create_role("  ").await, Err(Error::InvalidName(_))));

    let renamed = laratrust
        .update(Kind::Role, role.id, &NewRecord::new("owner").description("Owns"))
        .await
        .unwrap();
    assert_eq!(renamed.name, "owner");
    assert_eq!(renamed.description.as_deref(), Some("Owns"));
    assert!(laratrust.find(Kind::Role, "owner").await.unwrap().is_some());
    assert!(laratrust.find(Kind::Role, "admin").await.unwrap().is_none());
    assert_eq!(laratrust.all(Kind::Role).await.unwrap().len(), 1);
}

async fn teams_setup(strict: bool) -> Laratrust<MemoryStore> {
    let laratrust = engine(|settings| {
        settings.teams = true;
        settings.teams_strict_check = strict;
    });
    blog(&laratrust).await;
    laratrust.create_team("acme").await.unwrap();
    laratrust.create_team("globex").await.unwrap();

    laratrust
}

#[tokio::test]
async fn teams_scope_checks_and_a_missing_team_matches_nothing() {
    let laratrust = teams_setup(false).await;
    let user = laratrust.user(Subject::user(1));
    user.in_team("acme").add_role("admin").await.unwrap();
    user.add_role("reader").await.unwrap();
    laratrust.create_permission("billing.read").await.unwrap();
    user.in_team("globex").give_permission("billing.read").await.unwrap();

    assert!(user.has_role("admin").await.unwrap(), "non strict: any team");
    assert!(user.in_team("acme").has_role("admin").await.unwrap());
    assert!(!user.in_team("globex").has_role("admin").await.unwrap());
    assert!(
        !user.in_team("nope").has_role("admin").await.unwrap(),
        "unknown team matches nothing"
    );
    assert!(user.in_team("globex").has_permission("billing.read").await.unwrap());
    assert!(!user.in_team("acme").has_permission("billing.read").await.unwrap());
    assert!(user.in_team(1).has_permission("posts.*").await.unwrap());

    assert_eq!(user.in_team("acme").roles().await.unwrap(), ["admin"]);
    assert_eq!(user.roles().await.unwrap(), ["admin", "reader"]);

    let teams: Vec<String> = user.all_teams().await.unwrap().into_iter().map(|t| t.name).collect();
    assert_eq!(teams, ["acme", "globex"]);

    let acme: Vec<String> = user
        .in_team("acme")
        .all_permissions()
        .await
        .unwrap()
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(acme.len(), 4);
    let without: Vec<String> = user
        .all_permissions_in(&TeamFilter::NoTeam)
        .await
        .unwrap()
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert!(without.is_empty());
    assert!(user.in_team("zzz").all_permissions().await.unwrap().is_empty());

    assert!(matches!(
        user.in_team("zzz").add_role("admin").await,
        Err(Error::NotFound { kind: Kind::Team, .. })
    ));
}

#[tokio::test]
async fn a_strict_check_without_a_team_only_sees_assignments_without_a_team() {
    let laratrust = teams_setup(true).await;
    let user = laratrust.user(Subject::user(1));
    user.in_team("acme").add_role("admin").await.unwrap();
    user.add_role("reader").await.unwrap();

    assert!(!user.has_role("admin").await.unwrap());
    assert!(user.has_role("reader").await.unwrap());
    assert!(user.in_team("acme").has_role("admin").await.unwrap());
}

#[tokio::test]
async fn syncing_in_a_team_only_touches_that_team() {
    let laratrust = teams_setup(false).await;
    let user = laratrust.user(Subject::user(1));
    user.in_team("acme").add_roles(["admin", "editor"]).await.unwrap();
    user.in_team("globex").add_role("admin").await.unwrap();

    user.in_team("acme").sync_roles(["reader"]).await.unwrap();

    assert_eq!(user.in_team("acme").roles().await.unwrap(), ["reader"]);
    assert_eq!(user.in_team("globex").roles().await.unwrap(), ["admin"]);

    // The same role in two teams is two assignments; removing one keeps the other.
    user.in_team("acme").add_role("admin").await.unwrap();
    user.in_team("acme").remove_role("admin").await.unwrap();
    assert!(user.in_team("globex").has_role("admin").await.unwrap());
}

#[tokio::test]
async fn deleting_a_team_removes_its_assignments() {
    let laratrust = teams_setup(false).await;
    let user = laratrust.user(Subject::user(1));
    user.in_team("acme").add_role("admin").await.unwrap();
    laratrust.delete(Kind::Team, "acme").await.unwrap();

    assert!(laratrust.user(Subject::user(1)).roles().await.unwrap().is_empty());
}

#[tokio::test]
async fn the_cache_is_used_and_forgotten_on_changes() {
    let laratrust = engine(|settings| {
        settings.cache.enabled = true;
        settings.cache.expiration_seconds = 60;
    });
    blog(&laratrust).await;
    let subject = Subject::user(1);

    laratrust.user(subject.clone()).add_role("editor").await.unwrap();
    assert_eq!(laratrust.store().cached_entries(), 0, "changes forget the cache");

    assert!(
        laratrust
            .user(subject.clone())
            .has_permission("posts.edit")
            .await
            .unwrap()
    );
    assert_eq!(
        laratrust.store().cached_entries(),
        2,
        "the user and the role are cached"
    );

    // A role change forgets the role entry, so a new handle sees it.
    laratrust
        .role("editor")
        .await
        .unwrap()
        .remove_permission("posts.edit")
        .await
        .unwrap();
    assert!(
        !laratrust
            .user(subject.clone())
            .has_permission("posts.edit")
            .await
            .unwrap()
    );

    // Deleting a permission, a role or a user's assignment keeps every fresh handle correct.
    laratrust.user(subject.clone()).remove_role("editor").await.unwrap();
    assert!(laratrust.user(subject.clone()).roles().await.unwrap().is_empty());
    laratrust.user(subject.clone()).flush_cache().await.unwrap();
}

#[tokio::test]
async fn a_handle_remembers_what_it_loaded_until_it_changes_something() {
    let laratrust = engine(|_| {});
    blog(&laratrust).await;
    let user = laratrust.user(Subject::user(1));
    let other = laratrust.user(Subject::user(1));

    assert!(!user.has_role("reader").await.unwrap(), "this loads the lookup");
    other.add_role("reader").await.unwrap();
    assert!(
        !user.has_role("reader").await.unwrap(),
        "the handle keeps what it loaded"
    );
    user.flush_cache().await.unwrap();
    assert!(user.has_role("reader").await.unwrap());
    user.add_role("admin").await.unwrap();
    assert!(user.has_role("admin").await.unwrap(), "its own changes reset it");
}

#[tokio::test]
async fn query_scopes_return_the_matching_keys() {
    let laratrust = teams_setup(false).await;
    for id in 1..=4 {
        let _ = laratrust.user(Subject::user(id));
    }
    laratrust
        .user(Subject::user(1))
        .in_team("acme")
        .add_role("admin")
        .await
        .unwrap();
    laratrust
        .user(Subject::user(2))
        .in_team("globex")
        .add_role("editor")
        .await
        .unwrap();
    laratrust
        .user(Subject::user(3))
        .give_permission("users.read")
        .await
        .unwrap();
    laratrust
        .user(Subject::new("admins", 9))
        .add_role("admin")
        .await
        .unwrap();

    assert_eq!(
        laratrust.users_with_role("users", "admin|editor", None).await.unwrap(),
        [1, 2]
    );
    assert_eq!(
        laratrust
            .users_with_role("users", "admin", Some("globex".into()))
            .await
            .unwrap(),
        Vec::<i64>::new()
    );
    assert_eq!(
        laratrust
            .users_with_role("users", "admin", Some("acme".into()))
            .await
            .unwrap(),
        [1]
    );
    assert_eq!(
        laratrust
            .users_with_permission("users", "users.read", None)
            .await
            .unwrap(),
        [1, 3]
    );
    assert_eq!(
        laratrust
            .users_with_permission("users", "posts.edit", Some("globex".into()))
            .await
            .unwrap(),
        [2]
    );
    assert_eq!(
        laratrust.users_without_roles("users", &[1, 2, 3, 4]).await.unwrap(),
        [3, 4]
    );
    assert_eq!(
        laratrust
            .users_without_permissions("users", &[1, 2, 3, 4])
            .await
            .unwrap(),
        [4]
    );
}

#[tokio::test]
async fn the_seeder_creates_roles_and_permissions_and_is_repeatable() {
    let laratrust = engine(|_| {});
    let config = SeederConfig::from_json(
        r#"{"roles_structure":{"administrator":{"users":"c,r,u,d","profile":"r,u"},"user":{"profile":"r,u"}}}"#,
    )
    .unwrap();

    let report = laratrust.seed(&config).await.unwrap();
    assert_eq!((report.roles_created, report.permissions_created), (2, 6));
    assert_eq!(
        report.permissions_existing, 2,
        "profile-read and profile-update are shared"
    );

    let again = laratrust.seed(&config).await.unwrap();
    assert_eq!(again.roles_created, 2, "truncate_tables starts over");

    let keep = SeederConfig {
        truncate_tables: false,
        ..config
    };
    let third = laratrust.seed(&keep).await.unwrap();
    assert_eq!((third.roles_created, third.roles_existing), (0, 2));

    let user = laratrust.user(Subject::user(1));
    user.add_role("user").await.unwrap();
    assert!(user.has_permission("profile-update").await.unwrap());
    assert!(!user.has_permission("users-read").await.unwrap());
}
