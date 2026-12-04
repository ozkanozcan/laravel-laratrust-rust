use ::laravel::http::Request;

use crate::integration::middleware::{DbLaratrust, LaratrustUser, into_framework};
use crate::names::Names;

/// Whether the request's user has the permission (`"posts.edit"`, `"posts.*"` or `"a|b"`), the counterpart of the PHP
/// package's `permissions_as_gates` (`$user->can('posts.edit')`).
///
/// Call it from a handler, a policy or your own middleware. It returns `false` for a guest and when
/// `LARATRUST_PERMISSIONS_AS_GATES` is off, exactly like `can()` ignores Laratrust in the PHP package when the option is
/// off. Teams are not part of this check; use [`DbLaratrust::user`] and `in_team` for team checks.
///
/// # Errors
///
/// Authentication or database errors.
pub async fn can<U: LaratrustUser>(request: &Request, permission: impl Into<Names>) -> ::laravel::Result<bool> {
    let laratrust = ::laravel::resolve::<DbLaratrust>().await?;

    if !laratrust.settings().permissions_as_gates {
        return Ok(false);
    }

    let Some(user) = request.user::<U>().await? else {
        return Ok(false);
    };

    laratrust
        .user(user.laratrust_subject())
        .has_permission(permission)
        .await
        .map_err(into_framework)
}

/// Like [`can`], but a refusal is a `403`.
///
/// # Errors
///
/// A `403` when the user lacks the permission, plus the errors of [`can`].
pub async fn authorize<U: LaratrustUser>(request: &Request, permission: impl Into<Names>) -> ::laravel::Result<()> {
    if can::<U>(request, permission).await? {
        Ok(())
    } else {
        Err(::laravel::abort_with(403, "This action is unauthorized."))
    }
}
