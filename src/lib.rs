//! Roles, permissions and teams for [Laravel Rust](https://laravel.com/rust), the counterpart of
//! [santigarcor/laratrust](https://github.com/santigarcor/laratrust).
//!
//! A community package, not an official Laravel package.
//!
//! The crate has two layers:
//!
//! - The **core** ([`Laratrust`], [`Store`], [`MemoryStore`], [`Settings`], [`PermissionLookup`], [`Requirement`],
//!   [`SeederConfig`]) does not depend on any framework and compiles with `--no-default-features`. It has the PHP
//!   package's checks (`has_role`, `has_permission`, `is_able_to`, `ability`, wildcard permissions, `require_all`),
//!   assignments (`add_role`, `give_permission`, `sync_*`), teams with strict checks, the cache, events and the seeder.
//! - The **`laravel` feature** (on by default) adds the integration in [`integration`]: the `laratrust` config section,
//!   the [`LaratrustServiceProvider`](integration::LaratrustServiceProvider), the migration, the database store, the
//!   `role`, `permission` and `ability` middleware, framework events, console commands and view sharing.
//!
//! ```
//! use laravel_laratrust::{Laratrust, MemoryStore, Settings, Subject};
//!
//! # tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
//! let laratrust = Laratrust::new(MemoryStore::new(Settings::default()));
//! laratrust.create_role("editor").await?;
//! laratrust.create_permission("posts.edit").await?;
//! laratrust.role("editor").await?.give_permission("posts.edit").await?;
//!
//! let user = laratrust.user(Subject::user(7));
//! user.add_role("editor").await?;
//!
//! assert!(user.has_role("admin|editor").await?);
//! assert!(user.is_able_to("posts.*").await?);
//! assert!(!user.has_all_roles(["editor", "admin"]).await?);
//! # Ok::<(), laravel_laratrust::Error>(())
//! # }).unwrap();
//! ```

mod error;
mod events;
mod laratrust;
mod lookup;
mod memory;
mod names;
mod requirement;
mod seeder;
mod settings;
mod store;
mod types;

#[cfg(feature = "laravel")]
pub mod integration;

pub use error::{Error, Result};
pub use events::{
    Event, Holder, PermissionAdded, PermissionRemoved, PermissionSynced, RoleAdded, RoleRemoved, RoleSynced,
};
pub use laratrust::{AbilityReport, Laratrust, RoleHandle, Snapshot, UserHandle};
pub use lookup::{PermissionLookup, TeamScope};
pub use memory::MemoryStore;
pub use names::{Names, wildcard_matches};
pub use requirement::{Options, Requirement};
pub use seeder::{PlannedRole, SeedReport, SeederConfig};
pub use settings::{CacheSettings, ForeignKeys, Handling, Settings, Tables};
pub use store::Store;
pub use types::{
    Dependents, Id, Kind, NewRecord, PermissionAssignment, Record, Ref, RoleAssignment, RoleData, StoredAssignments,
    Subject, SyncChanges, TeamFilter,
};
