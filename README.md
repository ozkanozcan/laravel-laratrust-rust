# laravel-laratrust

> Part of **OzSuite**, open-source packages for Laravel Rust by Özkan Özcan. A community package, not an official Laravel package. See [all OzSuite packages](https://github.com/ozkanozcan/laravel-rust-packages).

The Laravel Rust counterpart of [santigarcor/laratrust](https://github.com/santigarcor/laratrust) (created by Santiago
Garcia and contributors, MIT licensed): roles, permissions and teams, with the same checks, table layout and option
names. The core works without the framework.

> **Beta notice.** Laravel Rust (`laravel-rust` 0.3.x and 0.4.x) is pre-1.0 and its API may change. All framework code lives in
> the `integration` module behind the `laravel` feature.

## Installation

```shell
cargo add laravel-laratrust
```

Without Laravel Rust (in-memory store, or your own `Store`): `cargo add laravel-laratrust --no-default-features`.
Backends: `sqlite` (default), `postgres`, `mysql`.

## Register the provider

```rust
Application::configure()
    .with_providers(|providers| {
        providers.add(laravel_laratrust::integration::LaratrustServiceProvider);
    })
```

Run `laravel migrate`: it creates `roles`, `permissions`, `role_user`, `permission_user`, `permission_role` and, with
`LARATRUST_TEAMS=true`, `teams` plus the team column. Decide on teams before the first migrate.

Implement `LaratrustUser` for your user model:

```rust
impl LaratrustUser for User {
    fn laratrust_subject(&self) -> Subject { Subject::user(self.id) }
}
```

## Usage

```rust
let laratrust = laravel::resolve::<DbLaratrust>().await?; // or Inject<DbLaratrust>
laratrust.create_role("editor").await?;
laratrust.create_permission("posts.edit").await?;
laratrust.role("editor").await?.give_permission("posts.edit").await?;

let user = laratrust.user(Subject::user(7));
user.add_role("editor").await?;
user.has_role("admin|editor").await?;          // any of
user.has_all_roles(["editor", "admin"]).await?; // requireAll
user.is_able_to("posts.*").await?;              // wildcard
user.in_team("acme").add_role("admin").await?;  // teams
```

Middleware, after your authentication middleware:

```rust
route.get("/admin", admin::index).middleware(LaratrustMiddleware::<User>::role("admin|owner"));
route.get("/posts/edit", posts::edit)
    .middleware(LaratrustMiddleware::<User>::permission("posts.edit").team("acme").require_all());
```

Views: append `ShareAuthorization::<User>::new()` to the `web` group, then `{% if "admin" in laratrust.roles %}` and
`{% if "posts.edit" in laratrust.permissions %}`.

Plain Rust: see `examples/plain.rs` (`MemoryStore`).

## Environment variables

| Variable | Default | PHP config key |
| --- | --- | --- |
| `LARATRUST_ENABLE_CACHE` | `false` | `cache.enabled` |
| `LARATRUST_CACHE_EXPIRATION` | `3600` | `cache.expiration_time` |
| `LARATRUST_USER_TYPE` | `users` | `user_type` stored in pivots |
| `LARATRUST_TEAMS` / `LARATRUST_TEAMS_STRICT_CHECK` | `false` | `teams.enabled` / `teams.strict_check` |
| `LARATRUST_TABLE_{ROLES,PERMISSIONS,TEAMS,ROLE_USER,PERMISSION_USER,PERMISSION_ROLE}` | PHP names | `tables.*` |
| `LARATRUST_FOREIGN_KEY_{USER,ROLE,PERMISSION,TEAM}` | `*_id` | `foreign_keys.*` |
| `LARATRUST_MIDDLEWARE_HANDLING` | `abort` | `middleware.handling` |
| `LARATRUST_ABORT_CODE` / `LARATRUST_ABORT_MESSAGE` | `403` | `handlers.abort` |
| `LARATRUST_REDIRECT_URL` / `_MESSAGE_KEY` / `_MESSAGE` | `/home`, `error`, empty | `handlers.redirect` |
| `LARATRUST_PERMISSIONS_AS_GATES` | `false` | `permissions_as_gates` |
| `LARATRUST_SEEDER_FILE` | `config/laratrust_seeder.json` | `laratrust_seeder.php` |

Commands: `laratrust:seeder`, `laratrust:role`, `laratrust:permission`, `laratrust:team`, `laratrust:add-role`,
`laratrust:list`.

## Coverage of santigarcor/laratrust (about 80%)

| Feature | Status |
| --- | --- |
| Config: tables, foreign keys, cache, teams, middleware handling | done |
| Migration with configurable names, teams switch | done |
| hasRole, hasPermission, isAbleTo, isNotAbleTo, doesntHavePermission, getRoles | done |
| requireAll, `a\|b` strings, wildcard permissions | done |
| ability() with validate_all and per-name result | done (typed: `ability`, `ability_report`) |
| addRole(s), removeRole(s), syncRoles(+WithoutDetaching) | done |
| givePermission(s), removePermission(s), syncPermissions(+WithoutDetaching) | done |
| Role: hasPermission, give/remove/sync permissions | done |
| allPermissions, allTeams | done |
| Teams, strict check, unknown team matches nothing | done |
| Cache with invalidation | done |
| Events (6) | done |
| Scopes whereHasRole/Permission, whereDoesntHave* | done as key lists |
| Middleware role, permission, ability, abort/redirect, parameter strings | done (`guard:` parsed, not applied) |
| Seeder (roles_structure, permissions_map, truncate_tables) | done (`create_users` not applicable) |
| Commands: seeder, role/permission/team | done as record-creating commands |
| View helpers (@role, @permission, @ability) | partial: shared `laratrust` lists |
| permissions_as_gates | partial: `can` / `authorize` helpers |
| Enums as names | done via `AsRef<str>` |
| laratrust:migration, :setup, :setup-teams | not done (provider migration is config driven) |
| Admin panel (routes, views) | not done |
| Model classes, morph map, user_models, SoftDeletes | not applicable in Rust |

## Testing

`cargo test` runs the core against `MemoryStore` and the integration against the framework's in-memory SQLite.

## OzSuite packages

OzSuite is a family of open-source packages for Laravel Rust, maintained by Özkan Özcan. The full, up-to-date list lives at [ozkanozcan/laravel-rust-packages](https://github.com/ozkanozcan/laravel-rust-packages).

## Support and custom work

This package is built and maintained by [Özkan Özcan](https://ozkanozcan.com). See it running in the
[live demo](https://rustdemo.ozkanozcan.com).

Need a fix sooner, a custom feature, a port of another Laravel package, or a project moved to Laravel Rust?
[Hire me](https://ozkanozcan.com/laravel-rust/?utm_source=github&utm_medium=readme&utm_campaign=laravel-laratrust-rust): I reply within one working day.

## License

MIT. See `LICENSE` and `NOTICE` (original copyright of santigarcor/laratrust).
