use laravel::db;
use laravel::prelude::*;

use super::{admin_only, not_yourself};
use crate::http::handlers::two_factor::clear;
use crate::models::{AuditAction, AuditLog, User};

/// Clears someone's two-step sign-in after they lost their phone. Their next sign-in needs only
/// the password, and an admin is then asked to set it up again.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    mut person: User,
    request: Request,
) -> laravel::Result<Redirect> {
    admin_only(&user)?;
    not_yourself(&user, &person)?;
    let email = person.email.clone();
    db::transaction(async |_tx| {
        clear(&mut person).await?;
        AuditLog::record(AuditAction::TwoFactorReset, &email, None, &user, request.ip()).await?;
        Ok(())
    })
    .await?;
    laravel::inertia::flash(
        "toast",
        format!("Two-step sign-in for {email} is cleared. They set it up again on their next sign-in."),
    )?;
    Ok(Redirect::back())
}
