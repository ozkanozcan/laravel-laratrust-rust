//! The events fired when assignments change, the counterparts of the PHP package's `RoleAdded`, `RoleRemoved`,
//! `RoleSynced`, `PermissionAdded`, `PermissionRemoved` and `PermissionSynced`.
//!
//! With the `laravel` feature each struct is a framework event, so listeners can be registered with
//! `#[listener]` as usual.

use crate::types::{Id, Subject, SyncChanges};

/// Who a permission was given to or taken from: a subject, or a role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Holder {
    /// A user.
    Subject(Subject),
    /// A role (the key).
    Role(Id),
}

macro_rules! events {
    ($($(#[$meta:meta])* $name:ident { $($(#[$field_meta:meta])* $field:ident: $type:ty),* $(,)? })*) => {
        $(
            $(#[$meta])*
            #[derive(Debug, Clone, PartialEq, Eq)]
            #[cfg_attr(feature = "laravel", derive(::laravel::event::Event))]
            pub struct $name {
                $($(#[$field_meta])* pub $field: $type,)*
            }

            impl From<$name> for Event {
                fn from(event: $name) -> Self {
                    Self::$name(event)
                }
            }
        )*

        /// Any of the events, as a store receives it.
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub enum Event {
            $(
                #[doc = concat!("See [`", stringify!($name), "`].")]
                $name($name),
            )*
        }
    };
}

events! {
    /// A role was added to a subject.
    RoleAdded {
        /// The subject.
        subject: Subject,
        /// The role's key.
        role: Id,
        /// The team the role was added in.
        team: Option<Id>,
    }
    /// A role was removed from a subject.
    RoleRemoved {
        /// The subject.
        subject: Subject,
        /// The role's key.
        role: Id,
        /// The team the role was removed from.
        team: Option<Id>,
    }
    /// A subject's roles were synced.
    RoleSynced {
        /// The subject.
        subject: Subject,
        /// What changed.
        changes: SyncChanges,
        /// The team that was synced.
        team: Option<Id>,
    }
    /// A permission was given to a subject or a role.
    PermissionAdded {
        /// The subject or role.
        holder: Holder,
        /// The permission's key.
        permission: Id,
        /// The team the permission was given in (subjects only).
        team: Option<Id>,
    }
    /// A permission was taken from a subject or a role.
    PermissionRemoved {
        /// The subject or role.
        holder: Holder,
        /// The permission's key.
        permission: Id,
        /// The team the permission was removed from (subjects only).
        team: Option<Id>,
    }
    /// A subject's or role's permissions were synced.
    PermissionSynced {
        /// The subject or role.
        holder: Holder,
        /// What changed.
        changes: SyncChanges,
        /// The team that was synced (subjects only).
        team: Option<Id>,
    }
}
