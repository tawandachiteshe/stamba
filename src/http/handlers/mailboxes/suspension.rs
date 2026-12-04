use laravel::db;
use laravel::inertia;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::ValidRequest;

use crate::jobs::MailServerJob;
use crate::mailserver::Address;
use crate::mailserver::ops::MailOp;
use crate::models::{AuditAction, AuditLog, Mailbox, MailboxPolicy, MailboxStatus, User};

#[laravel::input]
#[validate(authenticated)]
pub struct Suspension {
    #[validate(max_length(200))]
    reason: Option<String>,
}

/// Stops sign-in and sending (S2: `nologin` plus a send-access REJECT). Mail keeps arriving and
/// waits in the mailbox, so nothing is lost while it is suspended.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    mailbox: Mailbox,
    input: ValidRequest<Suspension>,
) -> laravel::Result<Redirect> {
    user.authorize(MailboxPolicy::update, &mailbox).await?;
    let (form, request) = input.into_parts();
    let address: Address = mailbox.address.parse()?;
    let reason = form
        .reason
        .map(|reason| reason.trim().to_owned())
        .filter(|reason| !reason.is_empty());
    let mut mailbox = mailbox;

    db::transaction(async |_tx| {
        update!(mailbox {
            status: MailboxStatus::Suspended,
            suspended_at: Some(laravel::now()),
            suspended_reason: reason.clone(),
        })
        .await?;
        MailServerJob::start(
            MailOp::LockLogin {
                address: address.clone(),
            },
            &user,
        )
        .await?;
        AuditLog::record(
            AuditAction::MailboxSuspended,
            address.as_str(),
            Some(mailbox.domain_id),
            &user,
            request.ip(),
        )
        .await?;
        Ok(())
    })
    .await?;

    inertia::flash("toast", format!("{address} suspended. Its mail keeps arriving."))?;

    Ok(Redirect::back())
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    mailbox: Mailbox,
    request: Request,
) -> laravel::Result<Redirect> {
    user.authorize(MailboxPolicy::update, &mailbox).await?;
    let address: Address = mailbox.address.parse()?;
    let mut mailbox = mailbox;

    db::transaction(async |_tx| {
        update!(mailbox {
            status: MailboxStatus::Active,
            suspended_at: None::<laravel::time::Timestamp>,
            suspended_reason: None::<String>,
        })
        .await?;
        MailServerJob::start(
            MailOp::UnlockLogin {
                address: address.clone(),
            },
            &user,
        )
        .await?;
        AuditLog::record(
            AuditAction::MailboxEnabled,
            address.as_str(),
            Some(mailbox.domain_id),
            &user,
            request.ip(),
        )
        .await?;
        Ok(())
    })
    .await?;

    inertia::flash("toast", format!("{address} enabled again."))?;

    Ok(Redirect::back())
}
