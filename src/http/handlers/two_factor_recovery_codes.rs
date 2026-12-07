use laravel::db;
use laravel::prelude::*;
use laravel::validation::ValidRequest;
use laravel_two_factor::TwoFactor;

use super::two_factor::{self, CurrentCode, confirm_current_code, issue_recovery_codes};
use crate::models::{AuditAction, AuditLog, User};

/// New recovery codes, shown once; the old ones stop working.
pub async fn store(
    Authenticated(mut user): Authenticated<User>,
    factor: TwoFactor,
    input: ValidRequest<CurrentCode>,
) -> laravel::Result<Redirect> {
    let (form, request) = input.into_parts();
    confirm_current_code(&user, &factor, form.code()).await?;
    let email = user.email.clone();
    db::transaction(async |_tx| {
        issue_recovery_codes(&mut user).await?;
        AuditLog::record(AuditAction::RecoveryCodesReplaced, &email, None, &user, request.ip()).await?;
        Ok(())
    })
    .await?;
    Ok(redirect!(two_factor::show))
}
