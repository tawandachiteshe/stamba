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

/// How often `last_active_at` is written while someone uses the dashboard; the People list
/// needs no finer detail, and most requests then write nothing.
const ACTIVE_EVERY_MINUTES: i64 = 5;

/// Keeps "Last active" in Settings › People current.
#[middleware]
pub async fn touch_last_active(auth: Auth<User>, request: Request, next: Next) -> laravel::Result<Response> {
    if let Some(mut user) = auth.user().await? {
        let now = laravel::now();
        let stale_before = now.timestamp() - ACTIVE_EVERY_MINUTES.minutes();
        if user.last_active_at.is_none_or(|at| at < stale_before) {
            laravel::model::update!(user {
                last_active_at: Some(now)
            })
            .await?;
        }
    }
    Ok(next.run(request).await)
}
