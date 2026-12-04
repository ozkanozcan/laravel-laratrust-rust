use std::marker::PhantomData;

use ::laravel::http::{Middleware, Next, Request, Response};

use crate::integration::middleware::{DbLaratrust, LaratrustUser, into_framework};
use crate::laratrust::Snapshot;

/// Middleware that shares the signed-in user's roles and permissions with every view rendered during the request, as
/// `laratrust.roles` and `laratrust.permissions` (lists of names). It is the Rust counterpart of the PHP package's
/// `@role`, `@permission` and `@ability` Blade directives:
///
/// ```html
/// {% if "admin" in laratrust.roles %}<a href="/admin">Admin</a>{% endif %}
/// {% if "posts.edit" in laratrust.permissions %}<a href="/posts/1/edit">Edit</a>{% endif %}
/// ```
///
/// A guest gets two empty lists, so templates never fail on a missing variable. Append it to the `web` group after
/// the session middleware:
///
/// ```ignore
/// .with_middleware(|middleware, _| {
///     middleware.web(|web| {
///         web.append(ShareAuthorization::<User>::new());
///     });
/// })
/// ```
pub struct ShareAuthorization<U> {
    user: PhantomData<fn() -> U>,
}

impl<U> ShareAuthorization<U> {
    /// The middleware.
    #[must_use]
    pub fn new() -> Self {
        Self { user: PhantomData }
    }
}

impl<U> Default for ShareAuthorization<U> {
    fn default() -> Self {
        Self::new()
    }
}

impl<U> Clone for ShareAuthorization<U> {
    fn clone(&self) -> Self {
        Self::new()
    }
}

impl<U: LaratrustUser> Middleware for ShareAuthorization<U> {
    async fn handle(&self, request: Request, next: Next) -> ::laravel::Result<Response> {
        let snapshot = match request.user::<U>().await? {
            Some(user) => {
                let laratrust = ::laravel::resolve::<DbLaratrust>().await?;

                laratrust
                    .user(user.laratrust_subject())
                    .snapshot()
                    .await
                    .map_err(into_framework)?
            }
            None => Snapshot::default(),
        };

        ::laravel::view::share("laratrust", snapshot);

        Ok(next.run(request).await)
    }
}
