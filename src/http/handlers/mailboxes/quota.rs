use laravel::db;
use laravel::inertia;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::{ValidRequest, invalid};

use crate::jobs::MailServerJob;
use crate::mailserver::Address;
use crate::mailserver::files::QuotaSize;
use crate::mailserver::ops::MailOp;
use crate::models::{AuditAction, AuditLog, Domain, Mailbox, MailboxPolicy, User};

#[laravel::input]
#[validate(authenticated)]
pub struct NewQuota {
    #[validate(required, min_value(1), max_value(1000))]
    quota_gb: i32,
}

/// Lowering it below what is stored stops new mail arriving; it never deletes mail.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    mailbox: Mailbox,
    input: ValidRequest<NewQuota>,
) -> laravel::Result<Redirect> {
    user.authorize(MailboxPolicy::update, &mailbox).await?;
    let (form, request) = input.into_parts();
    let domain = Domain::query().find_or_fail(mailbox.domain_id).await?;
    let room = mailbox.quota_room_gb(&domain).await?;
    if i64::from(form.quota_gb) > room {
        invalid!(quota_gb => format!("{} has room for at most {room} GB here, within its {} GB plan.", domain.name, domain.quota_gb));
    }
    let address: Address = mailbox.address.parse()?;
    let quota = QuotaSize::gigabytes(u32::try_from(form.quota_gb)?)?;
    let mut mailbox = mailbox;

    db::transaction(async |_tx| {
        update!(mailbox {
            quota_gb: form.quota_gb
        })
        .await?;
        MailServerJob::start(
            MailOp::SetQuota {
                address: address.clone(),
                quota: Some(quota),
            },
            &user,
        )
        .await?;
        AuditLog::record(
            AuditAction::QuotaChanged,
            address.as_str(),
            Some(domain.id),
            &user,
            request.ip(),
        )
        .await?;
        Ok(())
    })
    .await?;

    inertia::flash("toast", format!("{address} can now hold {} GB.", form.quota_gb))?;

    Ok(Redirect::back())
}
