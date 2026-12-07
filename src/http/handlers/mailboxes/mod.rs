pub mod calendar_profile;
pub mod calendar_profile_qr;
pub mod exports;
pub mod password;
pub mod quota;
pub mod suspension;

use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::{ValidRequest, invalid};
use serde::Serialize;

use crate::addresses::{self, MailboxRequest};
use crate::config::mailserver::MailServer;
use crate::jobs::{MailServerJob, RetireCalendars, SyncCalendarSharing};
use crate::mailserver::Address;
use crate::mailserver::crypt::Password;
use crate::mailserver::ops::MailOp;
use crate::models::{
    AuditAction, AuditLog, CalendarShare, Domain, DomainPolicy, JobRun, Mailbox, MailboxPolicy, MailboxStatus,
    Progress, SharedCalendar, User,
};
use laravel::config::Section;

/// Quotas the New mailbox panel offers, in GB (Mailboxes.dc.html).
pub(crate) const QUOTA_PRESETS_GB: [i32; 5] = [1, 2, 5, 10, 25];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MailboxRow {
    address: String,
    display_name: Option<String>,
    domain: String,
    quota_gb: i32,
    status: MailboxStatus,
    suspended_reason: Option<String>,
    /// Storage the Change quota dialog may offer: its own quota plus the domain's unallocated.
    room_gb: i64,
    /// The mail server's side: `creating` until the change applies, `failed` with its reason.
    server: Progress,
    last_login_at: Option<Timestamp>,
    last_client: Option<String>,
    created_at: Timestamp,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DomainOption {
    name: String,
    quota_gb: i32,
    allocated_gb: i64,
}

pub async fn index(Authenticated(user): Authenticated<User>, server: Section<MailServer>) -> laravel::Result<Page> {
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
            let room_gb = mailbox.quota_room_gb(domain).await?;
            rows.push(MailboxRow {
                server: JobRun::progress_of(&mailbox.address).await?,
                room_gb,
                address: mailbox.address,
                display_name: mailbox.display_name,
                domain: domain.name.clone(),
                quota_gb: mailbox.quota_gb,
                status: mailbox.status,
                suspended_reason: mailbox.suspended_reason,
                last_login_at: mailbox.last_login_at,
                last_client: mailbox.last_client,
                created_at: mailbox.created_at,
            });
        }
    }

    Ok(inertia::render(
        "Mailboxes/Index",
        props! {
            mailboxes => rows,
            domains => options,
            quotaPresets => QUOTA_PRESETS_GB,
            davHost => server.dav_hostname.clone(),
            exports => crate::http::handlers::exports::recent(&user).await?,
        },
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
    let checked = addresses::check_mailbox(
        &domain,
        MailboxRequest {
            local: form.local_part,
            display_name: form.display_name,
            password: Password::new(form.password),
            quota_gb: form.quota_gb,
        },
    )
    .await?;
    let address = checked.address.clone();

    db::transaction(async |_tx| {
        addresses::create_mailbox(&domain, checked, &user, request.ip())
            .await
            .map(drop)
    })
    .await?;

    inertia::flash(
        "toast",
        format!("{address} created. The mail server picks it up within a few seconds."),
    )?;

    Ok(Redirect::back())
}

/// Removes the login. Mail sent to the address bounces from then on, and aliases that also
/// forward elsewhere stop forwarding here.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    mailbox: Mailbox,
    request: Request,
) -> laravel::Result<Redirect> {
    user.authorize(MailboxPolicy::delete, &mailbox).await?;
    let address: Address = mailbox.address.parse()?;
    let forwarding = addresses::aliases_forwarding_to(address.as_str()).await?;
    let stranded: Vec<&str> = forwarding
        .iter()
        .filter(|(_, others)| others.is_empty())
        .map(|(alias, _)| alias.address.as_str())
        .collect();
    if !stranded.is_empty() {
        invalid!(mailbox => format!(
            "{} forward only to this mailbox. Point them somewhere else or delete them first.",
            stranded.join(", ")
        ));
    }

    // Its shared calendars and shares go with it (cascade); Radicale's files must follow, and
    // its own folder moves away so a mailbox made later with this address starts empty.
    let in_sharing = SharedCalendar::query()
        .filter(SharedCalendar::mailbox_id.eq(mailbox.id))
        .exists()
        .await?
        || CalendarShare::query()
            .filter(CalendarShare::mailbox_id.eq(mailbox.id))
            .exists()
            .await?;

    db::transaction(async |_tx| {
        for (alias, others) in &forwarding {
            let owner = Domain::query().find_or_fail(alias.domain_id).await?;
            addresses::set_destinations(alias, &owner, others, &user).await?;
        }
        mailbox.clone().delete().await?;
        if in_sharing {
            SyncCalendarSharing::start(&user).await?;
        }
        // After DMS has dropped the login, so a phone still syncing can't make the folder again.
        RetireCalendars {
            address: address.clone(),
        }
        .dispatch()
        .delay(1.minutes())
        .await?;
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
            Some(mailbox.domain_id),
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
