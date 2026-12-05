use ::laravel::config::{Config, Env};
use ::laravel::container::{Container, Registrar};
use ::laravel::foundation::ServiceProvider;

use crate::integration::config::LaratrustConfig;
use crate::integration::store::DbStore;
use crate::laratrust::Laratrust;

/// Registers the `laratrust` config section, the package's migration (the roles, permissions, teams and pivot
/// tables), the [`DbLaratrust`](crate::integration::DbLaratrust) engine and the `laratrust:*` console commands.
///
/// ```ignore
/// Application::configure().with_providers(|providers| {
///     providers.add(laravel_laratrust::integration::LaratrustServiceProvider);
/// })
/// ```
///
/// Then run `laravel migrate`. Resolve the engine with `laravel::resolve::<DbLaratrust>().await?` or
/// `Inject<DbLaratrust>`.
///
/// Booting fails on a table or column name that is not a plain identifier.
#[derive(Debug, Clone, Copy, Default)]
pub struct LaratrustServiceProvider;

::laravel::db::migrations!(fn migrations = "database/migrations");

impl ServiceProvider for LaratrustServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.migrations().add(migrations());

        app.singleton(async |app| {
            let settings = app.config().section::<LaratrustConfig>().settings();

            settings
                .validate()
                .map_err(|error| ::laravel::Error::msg(format!("laratrust: {error}")))?;

            Ok(Laratrust::new(DbStore::new(settings)))
        });

        app.discover(env!("CARGO_CRATE_NAME"));
    }

    async fn boot(&self, app: &Container) -> ::laravel::Result<()> {
        app.config()
            .section::<LaratrustConfig>()
            .settings()
            .validate()
            .map_err(|error| ::laravel::Error::msg(format!("laratrust: {error}")))
    }
}
