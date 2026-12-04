use laravel::inertia;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;

use super::Credentials;
use crate::jobs::MailServerJob;
use crate::mailserver::crypt::{self, Password};
use crate::mailserver::ops::MailOp;
use crate::models::{ApiKey, AuditAction, AuditLog, Sender, SenderPolicy, User, sender_password};

/// Rotate: a new SMTP password and a new API key, shown once. The old ones stop working as soon
/// as the mail server applies the password (seconds) and at once for the API.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    sender: Sender,
    request: Request,
) -> laravel::Result<Redirect> {
    user.authorize(SenderPolicy::update, &sender).await?;
    if sender.is_revoked() {
        invalid!(sender => "This sender is revoked. Create a new one instead.");
    }
    let password = sender_password();
    let hash = crypt::hash(&Password::new(password.clone()))?;
    let key = ApiKey::generate();

    let mut rotated = sender.clone();
    update!(rotated {
        api_key_hash: key.hash(),
        api_key_last4: key.last4(),
        keys_rotated_at: laravel::now().timestamp(),
        smtp_password: Some(password.as_str())
    })
    .await?;
    AuditLog::record(
        AuditAction::KeyRotated,
        &sender.login,
        Some(sender.domain_id),
        &user,
        request.ip(),
    )
    .await?;
    MailServerJob::start(
        MailOp::SetPassword {
            address: sender.login.parse()?,
            hash,
        },
        &user,
    )
    .await?;

    inertia::flash(
        "credentials",
        Credentials {
            sender_id: sender.id,
            login: sender.login.clone(),
            password,
            api_key: key.expose().to_owned(),
        },
    )?;
    Ok(Redirect::back())
}
