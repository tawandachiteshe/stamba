use std::sync::{Arc, OnceLock};

use laravel::auth::Passwords;
use laravel::prelude::*;
use serde::Serialize;

use super::{admin_only, not_yourself};
use crate::http::handlers::password_resets;
use crate::models::{AuditAction, AuditLog, User};

#[derive(Debug, Serialize)]
pub struct ResetLink {
    link: String,
}

/// A password reset link for an admin to pass on by hand, for someone who forgot their password
/// when the dashboard can't email them. One use, 60 minutes; the reset doesn't sign them in.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    person: User,
    passwords: Passwords<User>,
    request: Request,
) -> laravel::Result<Json<ResetLink>> {
    admin_only(&user)?;
    not_yourself(&user, &person)?;
    if person.is_invited() {
        return Err(laravel::abort(409));
    }
    let made = Arc::new(OnceLock::new());
    let slot = Arc::clone(&made);
    let email = person.email.clone();
    passwords
        .send_reset_link_with(&email, async |_person, token| {
            let link = route!(password_resets::show, token = &token, email = &email)?;
            let _ = slot.set(link);
            Ok(())
        })
        .await?;
    // The framework makes at most one link a minute per person.
    let Some(link) = made.get().cloned() else {
        return Err(laravel::abort_with(
            429,
            "A link was made less than a minute ago. Try again in a minute.",
        ));
    };
    AuditLog::record(AuditAction::PasswordResetLinkMade, &email, None, &user, request.ip()).await?;
    Ok(Json(ResetLink { link }))
}
