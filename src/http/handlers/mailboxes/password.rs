use laravel::db;
use laravel::inertia;
use laravel::prelude::*;
use laravel::task;
use laravel::validation::{ValidRequest, invalid};

use crate::addresses::MIN_PASSWORD_CHARS;
use crate::calendars::SealedPassword;
use crate::jobs::{MailServerJob, SetUpCalendars};
use crate::mailserver::Address;
use crate::mailserver::crypt::{self, Password};
use crate::mailserver::ops::MailOp;
use crate::models::{AuditAction, AuditLog, Mailbox, MailboxPolicy, User};

#[laravel::input]
#[validate(authenticated)]
pub struct NewPassword {
    #[validate(required, max_length(128))]
    password: String,
}

/// Replaces the password, and makes sure the calendar and address book exist. Apps already signed
/// in keep their session until they next connect; a suspended mailbox stays suspended.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    mailbox: Mailbox,
    input: ValidRequest<NewPassword>,
) -> laravel::Result<Redirect> {
    user.authorize(MailboxPolicy::update, &mailbox).await?;
    let (form, request) = input.into_parts();
    if form.password.chars().count() < MIN_PASSWORD_CHARS {
        invalid!(password => format!("Use at least {MIN_PASSWORD_CHARS} characters, or the generated password."));
    }
    let password = Password::new(form.password);
    let sealed = SealedPassword::seal(&password)?;
    let hash = task::spawn_blocking(move || crypt::hash(&password)).await??;
    let address: Address = mailbox.address.parse()?;

    db::transaction(async |_tx| {
        MailServerJob::start(
            MailOp::SetPassword {
                address: address.clone(),
                hash: hash.clone(),
            },
            &user,
        )
        .await?;
        // Creating the collections is safe to repeat; mailboxes made before they existed get them now.
        SetUpCalendars::start(address.clone(), sealed.clone(), &user).await?;
        AuditLog::record(
            AuditAction::PasswordReset,
            address.as_str(),
            Some(mailbox.domain_id),
            &user,
            request.ip(),
        )
        .await?;
        Ok(())
    })
    .await?;

    inertia::flash("toast", format!("New password set for {address}."))?;

    Ok(Redirect::back())
}
