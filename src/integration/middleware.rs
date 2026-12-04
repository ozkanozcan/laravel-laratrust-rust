use std::marker::PhantomData;

use ::laravel::auth::Authenticatable;
use ::laravel::http::{IntoResponse, Middleware, Next, Redirect, Request, Response};

use crate::error::{Error, Result};
use crate::integration::store::DbStore;
use crate::laratrust::Laratrust;
use crate::names::Names;
use crate::requirement::Requirement;
use crate::settings::Handling;
use crate::types::Subject;

/// The engine on the framework's database, as the provider registers it. Resolve it with
/// `laravel::resolve::<DbLaratrust>().await?` or `Inject<DbLaratrust>`.
pub type DbLaratrust = Laratrust<DbStore>;

/// Your user type, so the middleware, the gate helpers and view sharing can find its roles and permissions.
///
/// ```ignore
/// impl LaratrustUser for User {
///     fn laratrust_subject(&self) -> Subject {
///         Subject::user(self.id)
///     }
/// }
/// ```
pub trait LaratrustUser: Authenticatable {
    /// The `user_type` and key under which this user's roles and permissions are stored.
    fn laratrust_subject(&self) -> Subject;
}

/// The `role`, `permission` and `ability` middleware of the PHP package, for the user type `U`.
///
/// ```ignore
/// use laravel_laratrust::integration::LaratrustMiddleware;
///
/// routing.web(|route| {
///     route.get("/admin", admin::index).middleware(LaratrustMiddleware::<User>::role("admin|owner"));
///     route
///         .get("/posts/edit", posts::edit)
///         .middleware(LaratrustMiddleware::<User>::permission("posts.edit").team("acme").require_all());
///     route
///         .get("/reports", reports::index)
///         .middleware(LaratrustMiddleware::<User>::ability("admin", "reports.read"));
/// });
/// ```
///
/// A guest, a user that is not `U`, or a user without the roles or permissions is refused the way
/// `LARATRUST_MIDDLEWARE_HANDLING` says: an error status (`403` by default) or a redirect with an optional flash
/// message. Attach it after the authentication middleware so the user is known.
pub struct LaratrustMiddleware<U> {
    requirement: Requirement,
    user: PhantomData<fn() -> U>,
}

impl<U> Clone for LaratrustMiddleware<U> {
    fn clone(&self) -> Self {
        Self {
            requirement: self.requirement.clone(),
            user: PhantomData,
        }
    }
}

impl<U> std::fmt::Debug for LaratrustMiddleware<U> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LaratrustMiddleware")
            .field("requirement", &self.requirement)
            .finish()
    }
}

impl<U> LaratrustMiddleware<U> {
    /// Require one of the roles (`"admin|editor"` or a list).
    #[must_use]
    pub fn role(names: impl Into<Names>) -> Self {
        Self::from_requirement(Requirement::Roles {
            names: names.into(),
            options: crate::Options::default(),
        })
    }

    /// Require one of the permissions, directly or through a role.
    #[must_use]
    pub fn permission(names: impl Into<Names>) -> Self {
        Self::from_requirement(Requirement::Permissions {
            names: names.into(),
            options: crate::Options::default(),
        })
    }

    /// Require roles and permissions together (one of them, or all of them with [`require_all`](Self::require_all)).
    #[must_use]
    pub fn ability(roles: impl Into<Names>, permissions: impl Into<Names>) -> Self {
        Self::from_requirement(Requirement::Ability {
            roles: roles.into(),
            permissions: permissions.into(),
            options: crate::Options::default(),
        })
    }

    /// From a requirement parsed with [`Requirement::roles`], [`Requirement::permissions`] or
    /// [`Requirement::ability`].
    #[must_use]
    pub fn from_requirement(requirement: Requirement) -> Self {
        Self {
            requirement,
            user: PhantomData,
        }
    }

    /// Check inside a team (a key or a name).
    #[must_use]
    pub fn team(mut self, team: impl ToString) -> Self {
        self.requirement = self.requirement.with_team(team);
        self
    }

    /// Require every name.
    #[must_use]
    pub fn require_all(mut self) -> Self {
        self.requirement = self.requirement.with_require_all();
        self
    }

    /// The requirement.
    #[must_use]
    pub fn requirement(&self) -> &Requirement {
        &self.requirement
    }
}

impl<U: LaratrustUser> Middleware for LaratrustMiddleware<U> {
    async fn handle(&self, request: Request, next: Next) -> ::laravel::Result<Response> {
        let laratrust = ::laravel::resolve::<DbLaratrust>().await?;
        let allowed = match request.user::<U>().await? {
            Some(user) => {
                let handle = laratrust.user(user.laratrust_subject());

                self.requirement.passes(&handle).await.map_err(into_framework)?
            }
            None => false,
        };

        if allowed {
            return Ok(next.run(request).await);
        }

        unauthorized(&laratrust.settings().handling)
    }
}

pub(crate) fn into_framework(error: Error) -> ::laravel::Error {
    match &error {
        Error::NotFound { .. } => ::laravel::Error::new(404, error),
        Error::InvalidName(_) | Error::Duplicate { .. } | Error::InvalidParameter(_) => {
            ::laravel::Error::new(422, error)
        }
        _ => ::laravel::Error::new(500, error),
    }
}

fn unauthorized(handling: &Handling) -> ::laravel::Result<Response> {
    match handling {
        Handling::Abort { code, message } => Err(::laravel::abort_with(*code, message.clone())),
        Handling::Redirect {
            url,
            message_key,
            message,
        } => {
            let mut redirect = Redirect::to(url.clone());

            if !message.is_empty() {
                redirect = redirect.with(message_key.clone(), message.clone());
            }

            Ok(redirect.into_response())
        }
    }
}

#[allow(dead_code)]
fn _result_alias(_: Result<()>) {}
