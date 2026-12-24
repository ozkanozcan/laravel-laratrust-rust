# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project follows
[Semantic Versioning](https://semver.org/) (0.x releases may change the API between minor versions).

## [0.3.2] - 2026-12-25

### Changed

- Accept Laravel Rust 0.5 as well as 0.3 to 0.4 (`laravel-rust = ">=0.3, <0.6"`). No code changes; the package builds
  and its tests pass on 0.5.

## [0.3.1] - 2026-12-18

### Changed

- The `laravel` feature now accepts Laravel Rust 0.4 as well as 0.3 (`laravel-rust = ">=0.3, <0.5"`, also as a
  dev-dependency). No code changes; the package builds and its tests pass on 0.4.

## [0.3.0] - 2026-12-09

### Changed

- Requires Laravel Rust 0.3 (`laravel-rust = "0.3"`), which replaced sqlx with its own database drivers. The
  integration uses the renamed `laravel::db` types (`Transaction`, `Connection`, `Row`). Applications on Laravel
  Rust 0.2 or older stay on the previous release of this package.

## [0.2.0] - 2026-12-05

### Changed

- **Breaking:** the `laravel` feature now requires Laravel Rust 0.2 (`laravel-rust = "0.2"`). Laravel Rust
  0.2 changed how embedded migrations are declared, so this release no longer builds against 0.1. Applications
  on Laravel Rust 0.1 stay on the previous release. The framework-independent core is unchanged.

## [0.1.0] - 2026-12-04

### Added

- The framework-independent core: `Laratrust` engine, `Store` trait, `MemoryStore`, `Settings`.
- Checks: `has_role`, `has_permission`, `is_able_to`, `is_not_able_to`, `doesnt_have_permission`, `ability` (with a
  per-name report), `require_all`, `a|b` strings, wildcard permissions (`posts.*`), `roles`, `all_permissions`,
  `all_teams`.
- Assignments: `add_role(s)`, `remove_role(s)`, `sync_roles`, `sync_roles_without_detaching`, `give_permission(s)`,
  `remove_permission(s)`, `sync_permissions`, `sync_permissions_without_detaching`, and the same on roles.
- Teams with `strict_check`; a team name that does not exist matches nothing.
- Cache of roles and permissions with expiry and invalidation; per-handle memoization.
- Events: `RoleAdded`, `RoleRemoved`, `RoleSynced`, `PermissionAdded`, `PermissionRemoved`, `PermissionSynced`.
- Query scopes as key lists: `users_with_role`, `users_with_permission`, `users_without_roles`,
  `users_without_permissions`.
- Seeder (`SeederConfig`, `Laratrust::seed`) and middleware parameter parsing (`Requirement`).
- The `laravel` feature: `LaratrustConfig`, `LaratrustServiceProvider`, config driven migration, `DbStore` (SQLite,
  PostgreSQL, MySQL), `LaratrustMiddleware` (role, permission, ability; abort or redirect), `ShareAuthorization` for
  views, `can`/`authorize` gate helpers and the `laratrust:seeder`, `laratrust:role`, `laratrust:permission`,
  `laratrust:team`, `laratrust:add-role` and `laratrust:list` commands.
- NOTICE with the `santigarcor/laratrust` copyright and license text.
