//! The Laravel Rust integration, behind the `laravel` feature.
//!
//! Everything that touches the framework's API lives in this module so beta changes stay local. The core
//! ([`Laratrust`](crate::Laratrust), [`Store`](crate::Store), [`Requirement`](crate::Requirement)) never depends on it.

mod commands;
mod config;
mod gate;
mod middleware;
mod provider;
mod share;
mod store;

pub use config::LaratrustConfig;
pub use gate::{authorize, can};
pub use middleware::{DbLaratrust, LaratrustMiddleware, LaratrustUser};
pub use provider::LaratrustServiceProvider;
pub use share::ShareAuthorization;
pub use store::DbStore;
