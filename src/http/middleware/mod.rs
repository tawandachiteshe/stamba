mod handle_inertia_requests;

use laravel::auth::Auth;
use laravel::http::{Next, Request, Response, middleware};
use laravel::prelude::*;

use crate::http::handlers::two_factor;
use crate::models::User;

pub use handle_inertia_requests::HandleInertiaRequests;

/// Admins must turn on two-step sign-in before they can use the dashboard (HANDOFF §3).
#[middleware]
pub async fn require_two_factor(auth: Auth<User>, request: Request, next: Next) -> laravel::Result<Response> {
    if let Some(user) = auth.user().await?
        && user.is_admin()
        && !user.has_two_factor()
    {
        return Ok(redirect!(two_factor::show).into_response());
    }

    Ok(next.run(request).await)
}
