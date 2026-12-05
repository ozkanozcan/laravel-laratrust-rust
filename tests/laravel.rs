//! The Laravel Rust integration: provider, migration, database store, cache, events, middleware, commands.
#![cfg(feature = "laravel")]

use laravel::auth::{Authenticatable, RememberToken};
use laravel::config::database::ConnectionConfig;
use laravel::event;
use laravel::foundation::ApplicationBuilder;
use laravel::hash::PasswordHash;
use laravel::model::{create, model};
use laravel::prelude::*;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_laratrust::integration::{
    DbLaratrust, LaratrustConfig, LaratrustMiddleware, LaratrustServiceProvider, LaratrustUser, ShareAuthorization,
};
use laravel_laratrust::{Kind, RoleAdded, Subject};

#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub email: String,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl LaratrustUser for User {
    fn laratrust_subject(&self) -> Subject {
        Subject::user(self.id)
    }
}

async fn ok() -> &'static str {
    "ok"
}

laravel::db::migrations!(fn test_migrations = "tests/migrations");

fn configure() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(LaratrustServiceProvider);
        })
        .with_migrations(test_migrations())
        .with_config(|config, _| {
            let mut connection = ConnectionConfig::new("sqlite::memory:");
            connection.max_connections = 1;
            config.database.default = "app".into();
            config.database.add_connection("app", connection);
        })
        .with_auth(|auth, _| {
            auth.session::<laravel::model::Users<User>>();
        })
        .with_routing(|routing, _| {
            routing.web(|route| {
                route
                    .get("/admin", ok)
                    .middleware(LaratrustMiddleware::<User>::role("admin|owner"));
                route
                    .get("/edit", ok)
                    .middleware(LaratrustMiddleware::<User>::permission("posts.edit|posts.delete").require_all());
                route
                    .get("/ability", ok)
                    .middleware(LaratrustMiddleware::<User>::ability("admin", "posts.*"));
                route.get("/shared", ok).middleware(ShareAuthorization::<User>::new());
            });
        })
}

async fn app() -> Application {
    let app = configure().create();
    app.command("migrate").await.assert_successful();

    app
}

async fn user(app: &Application, email: &str) -> User {
    app.scope(async || {
        create!(User {
            name: "Test",
            email: email,
            password: "password",
        })
        .await
    })
    .await
    .unwrap()
}

#[laravel::test]
async fn the_config_section_reads_the_environment() {
    let app = configure()
        .with_envs([
            ("LARATRUST_TEAMS", "true"),
            ("LARATRUST_ENABLE_CACHE", "true"),
            ("LARATRUST_TABLE_ROLES", "acl_roles"),
        ])
        .create();
    let settings = app.config().section::<LaratrustConfig>().settings();

    assert!(settings.teams);
    assert!(settings.cache.enabled);
    assert_eq!(settings.tables.roles, "acl_roles");
    assert_eq!(settings.foreign_keys.team, "team_id");
}

#[laravel::test]
async fn invalid_table_names_stop_the_boot() {
    let error = configure()
        .with_envs([("LARATRUST_TABLE_ROLES", "roles; drop table users")])
        .create()
        .boot()
        .await
        .expect_err("booting should fail")
        .to_string();

    assert!(error.contains("tables.roles"));
}

#[laravel::test]
async fn roles_permissions_and_checks_run_on_the_database() {
    let app = app().await;
    let user = user(&app, "a@example.com").await;

    app.scope(async || {
        let laratrust = laravel::resolve::<DbLaratrust>().await?;
        laratrust.create_role("editor").await.unwrap();
        laratrust.create_permission("posts.edit").await.unwrap();
        laratrust.create_permission("posts.create").await.unwrap();
        laratrust
            .role("editor")
            .await
            .unwrap()
            .give_permissions(["posts.edit", "posts.create"])
            .await
            .unwrap();

        let handle = laratrust.user(user.laratrust_subject());
        handle.add_role("editor").await.unwrap();
        handle.give_permission("posts.create").await.unwrap();

        assert!(handle.has_role("admin|editor").await.unwrap());
        assert!(handle.is_able_to("posts.*").await.unwrap());
        assert!(handle.has_all_permissions("posts.edit|posts.create").await.unwrap());
        assert_eq!(handle.all_permissions().await.unwrap().len(), 2);
        assert_eq!(
            laratrust.users_with_role("users", "editor", None).await.unwrap(),
            [user.id]
        );
        assert_eq!(
            laratrust
                .users_with_permission("users", "posts.edit", None)
                .await
                .unwrap(),
            [user.id]
        );
        assert!(laratrust.users_without_roles("users", &[user.id, 999]).await.unwrap() == [999]);

        handle.sync_roles(Vec::<String>::new()).await.unwrap();
        assert!(
            laratrust
                .user(user.laratrust_subject())
                .roles()
                .await
                .unwrap()
                .is_empty()
        );

        // Deleting a role and a permission removes the assignments.
        laratrust.delete(Kind::Permission, "posts.create").await.unwrap();
        assert!(
            laratrust
                .user(user.laratrust_subject())
                .all_permissions()
                .await
                .unwrap()
                .is_empty()
        );

        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
}

#[laravel::test]
async fn teams_run_on_the_database() {
    let app = configure().with_envs([("LARATRUST_TEAMS", "true")]).create();
    app.command("migrate").await.assert_successful();
    let user = user(&app, "t@example.com").await;

    app.scope(async || {
        let laratrust = laravel::resolve::<DbLaratrust>().await?;
        laratrust.create_role("admin").await.unwrap();
        laratrust.create_team("acme").await.unwrap();
        laratrust.create_team("globex").await.unwrap();

        let handle = laratrust.user(user.laratrust_subject());
        handle.in_team("acme").add_role("admin").await.unwrap();
        handle.in_team("acme").add_role("admin").await.unwrap();

        assert!(handle.in_team("acme").has_role("admin").await.unwrap());
        assert!(!handle.in_team("globex").has_role("admin").await.unwrap());
        assert!(!handle.in_team("missing").has_role("admin").await.unwrap());
        assert_eq!(handle.all_teams().await.unwrap().len(), 1);

        laratrust.delete(Kind::Team, "acme").await.unwrap();
        assert!(
            laratrust
                .user(user.laratrust_subject())
                .roles()
                .await
                .unwrap()
                .is_empty()
        );

        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
}

#[laravel::test]
async fn the_cache_and_events_use_the_framework() {
    let app = configure().with_envs([("LARATRUST_ENABLE_CACHE", "true")]).create();
    app.command("migrate").await.assert_successful();
    let user = user(&app, "c@example.com").await;
    app.scope(async || {
        let events = event::fake();
        let laratrust = laravel::resolve::<DbLaratrust>().await?;
        laratrust.create_role("editor").await.unwrap();
        laratrust.create_permission("posts.edit").await.unwrap();
        laratrust
            .role("editor")
            .await
            .unwrap()
            .give_permission("posts.edit")
            .await
            .unwrap();
        laratrust
            .user(user.laratrust_subject())
            .add_role("editor")
            .await
            .unwrap();
        events.assert_dispatched::<RoleAdded>();
        events.assert_dispatched::<laravel_laratrust::PermissionAdded>();

        assert!(
            laratrust
                .user(user.laratrust_subject())
                .has_permission("posts.edit")
                .await
                .unwrap()
        );
        assert!(laravel::cache::has("laratrust_role_1").await?);
        assert!(laravel::cache::has(&user.laratrust_subject().cache_key()).await?);

        laratrust
            .role("editor")
            .await
            .unwrap()
            .remove_permission("posts.edit")
            .await
            .unwrap();
        assert!(
            !laratrust
                .user(user.laratrust_subject())
                .has_permission("posts.edit")
                .await
                .unwrap()
        );

        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
}

#[laravel::test]
async fn the_middleware_allows_and_refuses() {
    let app = app().await;
    let admin = user(&app, "admin@example.com").await;
    let guest_like = user(&app, "plain@example.com").await;

    app.scope(async || {
        let laratrust = laravel::resolve::<DbLaratrust>().await?;
        laratrust.create_role("admin").await.unwrap();
        laratrust.create_permission("posts.edit").await.unwrap();
        laratrust.create_permission("posts.delete").await.unwrap();
        laratrust
            .user(admin.laratrust_subject())
            .add_role("admin")
            .await
            .unwrap();
        laratrust
            .user(admin.laratrust_subject())
            .give_permissions(["posts.edit", "posts.delete"])
            .await
            .unwrap();
        laratrust
            .user(guest_like.laratrust_subject())
            .give_permission("posts.edit")
            .await
            .unwrap();

        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();

    app.get("/admin").acting_as(&admin).await.assert_ok();
    app.get("/admin").acting_as(&guest_like).await.assert_forbidden();
    app.get("/admin").await.assert_forbidden();
    app.get("/edit").acting_as(&admin).await.assert_ok();
    app.get("/edit").acting_as(&guest_like).await.assert_forbidden();
    app.get("/ability").acting_as(&admin).await.assert_ok();
    app.get("/shared").acting_as(&admin).await.assert_ok();
    app.get("/shared").await.assert_ok();
}

#[laravel::test]
async fn redirect_handling_redirects() {
    let app = configure()
        .with_envs([
            ("LARATRUST_MIDDLEWARE_HANDLING", "redirect"),
            ("LARATRUST_REDIRECT_URL", "/home"),
            ("LARATRUST_REDIRECT_MESSAGE", "No access"),
        ])
        .create();
    app.command("migrate").await.assert_successful();
    let plain = user(&app, "r@example.com").await;

    app.get("/admin").acting_as(&plain).await.assert_redirect();
}

#[laravel::test]
async fn the_commands_create_records_and_seed() {
    let app = app().await;
    let path = std::env::temp_dir().join(format!("laratrust-seed-{}.json", std::process::id()));
    std::fs::write(&path, r#"{"roles_structure":{"administrator":{"users":"c,r"}}}"#).unwrap();

    app.command("laratrust:role moderator").await.assert_successful();
    app.command("laratrust:role moderator").await.assert_failed();
    app.command("laratrust:permission posts.edit").await.assert_successful();
    app.command(&format!("laratrust:seeder --file {}", path.to_str().unwrap()))
        .await
        .assert_successful();
    app.command("laratrust:list")
        .await
        .assert_successful()
        .assert_output_contains("administrator");

    let _ = std::fs::remove_file(path);
}
