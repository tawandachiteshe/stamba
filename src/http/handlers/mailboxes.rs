use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::task;
use laravel::time::Timestamp;
use laravel::validation::{ValidRequest, invalid};
use serde::Serialize;

use crate::jobs::MailServerJob;
use crate::mailserver::Address;
use crate::mailserver::crypt::{self, Password};
use crate::mailserver::files::QuotaSize;
use crate::mailserver::ops::MailOp;
use crate::models::{
    AuditAction, AuditLog, Domain, DomainPolicy, JobRun, JobRunStatus, Mailbox, MailboxPolicy, MailboxStatus, User,
};

/// Quotas the New mailbox panel offers, in GB (Mailboxes.dc.html).
const QUOTA_PRESETS_GB: [i32; 5] = [1, 2, 5, 10, 25];
/// Shorter than this and a generated five-word phrase is the better choice.
const MIN_PASSWORD_CHARS: usize = 12;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MailboxRow {
    address: String,
    display_name: Option<String>,
    domain: String,
    quota_gb: i32,
    status: MailboxStatus,
    /// The mail server's side: `creating` until the change applies, `failed` with its reason.
    server: ServerState,
    last_login_at: Option<Timestamp>,
    last_client: Option<String>,
    created_at: Timestamp,
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
enum ServerState {
    Ready,
    Applying,
    Failed { message: Option<String> },
}

impl ServerState {
    async fn of(address: &str) -> laravel::Result<Self> {
        let last = JobRun::query()
            .filter(JobRun::subject.eq(address))
            .order_by(JobRun::id.desc())
            .first()
            .await?;
        Ok(match last.map(|run| (run.status, run.message)) {
            Some((JobRunStatus::Queued | JobRunStatus::Applying, _)) => Self::Applying,
            Some((JobRunStatus::Failed, message)) => Self::Failed { message },
            _ => Self::Ready,
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DomainOption {
    name: String,
    quota_gb: i32,
    allocated_gb: i64,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let domains = if user.is_admin() {
        Domain::query().order_by(Domain::name.asc()).get().await?
    } else {
        user.domains().query().order_by(Domain::name.asc()).get().await?
    };

    let mut options = Vec::with_capacity(domains.len());
    let mut rows = Vec::new();
    for domain in &domains {
        options.push(DomainOption {
            name: domain.name.clone(),
            quota_gb: domain.quota_gb,
            allocated_gb: Mailbox::allocated_gb(domain.id).await?,
        });
        let mailboxes = Mailbox::query()
            .filter(Mailbox::domain_id.eq(domain.id))
            .order_by(Mailbox::address.asc())
            .get()
            .await?;
        for mailbox in mailboxes {
            rows.push(MailboxRow {
                server: ServerState::of(&mailbox.address).await?,
                address: mailbox.address,
                display_name: mailbox.display_name,
                domain: domain.name.clone(),
                quota_gb: mailbox.quota_gb,
                status: mailbox.status,
                last_login_at: mailbox.last_login_at,
                last_client: mailbox.last_client,
                created_at: mailbox.created_at,
            });
        }
    }

    Ok(inertia::render(
        "Mailboxes/Index",
        props! { mailboxes => rows, domains => options, quotaPresets => QUOTA_PRESETS_GB },
    ))
}

#[laravel::input]
#[validate(authenticated)]
pub struct NewMailbox {
    #[transform(lowercase)]
    #[validate(required, max_length(64))]
    local_part: String,
    #[transform(lowercase)]
    #[validate(required)]
    domain: String,
    #[validate(max_length(120))]
    display_name: Option<String>,
    #[validate(required, max_length(128))]
    password: String,
    #[validate(required, min_value(1), max_value(1000))]
    quota_gb: i32,
}

/// Letters, digits, dots, hyphens and underscores; no dot at either end or twice in a row.
fn valid_local_part(local: &str) -> bool {
    !local.is_empty()
        && local
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '_'))
        && !local.starts_with('.')
        && !local.ends_with('.')
        && !local.contains("..")
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    input: ValidRequest<NewMailbox>,
) -> laravel::Result<Redirect> {
    let (form, request) = input.into_parts();
    let Some(domain) = Domain::query()
        .filter(Domain::name.eq(form.domain.as_str()))
        .first()
        .await?
    else {
        invalid!(domain => "Pick one of your domains.");
    };
    user.authorize(DomainPolicy::update, &domain).await?;

    let local = form.local_part.trim();
    let address: Address = match format!("{local}@{}", domain.name).parse() {
        Ok(address) if valid_local_part(local) => address,
        _ => {
            invalid!(local_part => "Use letters, digits, dots, hyphens or underscores, like rudo or accounts.payable.")
        }
    };
    if Mailbox::query()
        .filter(Mailbox::address.eq(address.as_str()))
        .exists()
        .await?
    {
        invalid!(local_part => format!("{address} is already a mailbox."));
    }
    if form.password.chars().count() < MIN_PASSWORD_CHARS {
        invalid!(password => format!("Use at least {MIN_PASSWORD_CHARS} characters, or the generated password."));
    }
    let free = i64::from(domain.quota_gb) - Mailbox::allocated_gb(domain.id).await?;
    if i64::from(form.quota_gb) > free {
        invalid!(quota_gb => format!("{} has {free} GB unallocated of its {} GB plan.", domain.name, domain.quota_gb));
    }

    let password = Password::new(form.password);
    let hash = task::spawn_blocking(move || crypt::hash(&password)).await??;
    let quota = QuotaSize::gigabytes(u32::try_from(form.quota_gb)?)?;
    let display_name = form.display_name.filter(|name| !name.trim().is_empty());

    db::transaction(async |_tx| {
        create!(Mailbox {
            domain_id: domain.id,
            local_part: local,
            address: address.as_str(),
            display_name: display_name.clone(),
            quota_gb: form.quota_gb,
            created_by: Some(user.id),
        })
        .await?;
        MailServerJob::start(
            MailOp::CreateMailbox {
                address: address.clone(),
                hash: hash.clone(),
                quota: Some(quota),
            },
            &user,
        )
        .await?;
        AuditLog::record(
            AuditAction::MailboxCreated,
            address.as_str(),
            Some(domain.id),
            &user,
            request.ip(),
        )
        .await?;
        Ok(())
    })
    .await?;

    inertia::flash(
        "toast",
        format!("{address} created. The mail server picks it up within a few seconds."),
    )?;

    Ok(Redirect::back())
}

/// Removes the login. Mail sent to the address bounces from then on.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    mailbox: Mailbox,
    request: Request,
) -> laravel::Result<Redirect> {
    user.authorize(MailboxPolicy::delete, &mailbox).await?;
    let address: Address = mailbox.address.parse()?;
    let domain_id = mailbox.domain_id;

    db::transaction(async |_tx| {
        mailbox.clone().delete().await?;
        MailServerJob::start(
            MailOp::DeleteMailbox {
                address: address.clone(),
            },
            &user,
        )
        .await?;
        AuditLog::record(
            AuditAction::MailboxDeleted,
            address.as_str(),
            Some(domain_id),
            &user,
            request.ip(),
        )
        .await?;
        Ok(())
    })
    .await?;

    inertia::flash("toast", format!("{address} deleted."))?;

    Ok(Redirect::to("/mailboxes"))
}

#[cfg(test)]
mod tests {
    use super::valid_local_part;

    #[test]
    fn local_parts_stay_simple() {
        for good in ["rudo", "accounts.payable", "no-reply", "info_2"] {
            assert!(valid_local_part(good), "{good}");
        }
        for bad in ["", ".rudo", "rudo.", "a..b", "rudo moyo", "rudo+tag", "Rudo"] {
            assert!(!valid_local_part(bad), "{bad}");
        }
    }
}
