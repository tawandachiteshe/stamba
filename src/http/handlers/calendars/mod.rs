pub mod shared_calendars;
pub mod shares;

use std::collections::HashMap;
use std::net::IpAddr;
use std::path::Path;

use laravel::config::Section;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::task;
use laravel::time::Timestamp;
use laravel::url;
use laravel::validation::invalid;
use serde::Serialize;

use crate::calendars::sharing::RadicaleDir;
use crate::config::mailserver::{DashboardMailbox, MailServer, ProfileSigning};
use crate::http::handlers::calendar_profiles;
use crate::jobs::{SET_UP_CALENDARS, SHARING_SUBJECT};
use crate::models::{
    AuditAction, AuditLog, CalendarShare, Domain, InviteEvent, InviteResult, JobRun, JobRunStatus, Mailbox,
    MailboxPolicy, SharePermission, SharedCalendar, User,
};

/// More than this at once is easier as a group mailbox.
const MAX_PEOPLE: usize = 50;
/// The invites log shows the latest few; Logs and the audit log keep the rest.
const RECENT_INVITES: u64 = 30;

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case", tag = "state")]
enum Collections {
    Ready,
    SettingUp,
    Failed {
        message: Option<String>,
    },
    /// Made before Stamba created calendars, or while Radicale wasn't configured.
    Missing,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SharedWithThem {
    name: String,
    permission: SharePermission,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct MailboxDav {
    address: String,
    domain: String,
    collections: Collections,
    /// Shared calendars this mailbox sees besides its own.
    shared: Vec<SharedWithThem>,
    /// Opens on the phone itself without a login; works for 30 minutes.
    phone_link: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ShareRow {
    id: u64,
    address: String,
    permission: SharePermission,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct InviteRow {
    id: u64,
    at: Timestamp,
    summary: Option<String>,
    starts: Option<String>,
    from: Option<String>,
    to: String,
    result: InviteResult,
    note: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SharedCalendarRow {
    id: u64,
    name: String,
    owner: String,
    /// As in the `CalDAV` URL: `/tawanda@chiteshe.co.zw/team/`.
    path: String,
    /// `None` when the dashboard can't see Radicale's storage, or the calendar isn't there yet.
    events: Option<usize>,
    shares: Vec<ShareRow>,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    server: Section<MailServer>,
    dashboard: Section<DashboardMailbox>,
    signing: Section<ProfileSigning>,
) -> laravel::Result<Page> {
    let dav_host = server.dav_hostname.clone().filter(|host| !host.is_empty());
    let domains = if user.is_admin() {
        Domain::query().order_by(Domain::name.asc()).get().await?
    } else {
        user.domains().query().order_by(Domain::name.asc()).get().await?
    };

    let mut rows = Vec::new();
    for domain in &domains {
        let mailboxes = Mailbox::query()
            .filter(Mailbox::domain_id.eq(domain.id))
            .order_by(Mailbox::address.asc())
            .get()
            .await?;
        rows.extend(mailboxes.into_iter().map(|mailbox| (domain.name.clone(), mailbox)));
    }
    let calendars = shared_calendars(&rows, &server).await?;
    let invites = recent_invites(&rows).await?;

    let mut mailboxes = Vec::with_capacity(rows.len());
    for (domain, mailbox) in rows {
        let phone_link = match dav_host {
            Some(_) => Some(url::temporary_signed_route(
                calendar_profiles::show,
                30.minutes(),
                &mailbox,
            )?),
            None => None,
        };
        let shared = calendars
            .iter()
            .filter_map(|calendar| {
                let share = calendar.shares.iter().find(|share| share.address == mailbox.address)?;
                Some(SharedWithThem {
                    name: calendar.name.clone(),
                    permission: share.permission,
                })
            })
            .collect();
        mailboxes.push(MailboxDav {
            collections: collections_of(&mailbox.address).await?,
            address: mailbox.address,
            domain,
            shared,
            phone_link,
        });
    }

    Ok(inertia::render(
        "Calendars/Index",
        props! {
            davHost => dav_host,
            mailboxes,
            sharedCalendars => calendars,
            sharing => JobRun::progress_of(SHARING_SUBJECT).await?,
            invites,
            answersOn => dashboard.credentials().is_some(),
            profileSigning => calendar_profiles::signing_state(&signing, user.is_admin()).await?,
        },
    ))
}

/// The shared calendars owned by these mailboxes, with who has each.
async fn shared_calendars(
    mailboxes: &[(String, Mailbox)],
    server: &MailServer,
) -> laravel::Result<Vec<SharedCalendarRow>> {
    let owners: HashMap<u64, &str> = mailboxes
        .iter()
        .map(|(_, mailbox)| (mailbox.id, mailbox.address.as_str()))
        .collect();
    let ids: Vec<u64> = owners.keys().copied().collect();
    let calendars = SharedCalendar::query()
        .with(SharedCalendar::shares)
        .filter(SharedCalendar::mailbox_id.is_in(&ids))
        .order_by(SharedCalendar::name.asc())
        .get()
        .await?;
    // People may be on other domains than the owner's.
    let addresses: HashMap<u64, String> = Mailbox::query()
        .get()
        .await?
        .into_iter()
        .map(|mailbox| (mailbox.id, mailbox.address))
        .collect();
    let storage = server
        .radicale_dir
        .clone()
        .filter(|dir| !dir.is_empty())
        .map(RadicaleDir::new);

    let mut rows = Vec::with_capacity(calendars.len());
    for calendar in calendars {
        let owner = owners.get(&calendar.mailbox_id).copied().unwrap_or_default().to_owned();
        let folder = match (&storage, owner.parse(), calendar.path.parse()) {
            (Some(dir), Ok(address), Ok(path)) => Some(dir.calendar(&address, &path)),
            _ => None,
        };
        let events = match folder {
            Some(folder) => task::spawn_blocking(move || count_events(&folder)).await?,
            None => None,
        };
        let mut shares: Vec<&CalendarShare> = calendar.shares.iter().collect();
        shares.sort_by_key(|share| share.id);
        rows.push(SharedCalendarRow {
            id: calendar.id,
            path: format!("/{owner}/{}/", calendar.path),
            name: calendar.name.clone(),
            owner,
            events,
            shares: shares
                .into_iter()
                .map(|share| ShareRow {
                    id: share.id,
                    address: addresses.get(&share.mailbox_id).cloned().unwrap_or_default(),
                    permission: share.permission,
                })
                .collect(),
        });
    }
    Ok(rows)
}

/// The latest invites that reached these mailboxes.
async fn recent_invites(mailboxes: &[(String, Mailbox)]) -> laravel::Result<Vec<InviteRow>> {
    let ids: Vec<Option<u64>> = mailboxes.iter().map(|(_, mailbox)| Some(mailbox.id)).collect();
    Ok(InviteEvent::query()
        .filter(InviteEvent::mailbox_id.is_in(&ids))
        .order_by(InviteEvent::id.desc())
        .limit(RECENT_INVITES)
        .get()
        .await?
        .into_iter()
        .map(|event| InviteRow {
            id: event.id,
            at: event.created_at,
            summary: event.summary,
            starts: event.starts,
            from: event.organizer.or(event.sender),
            to: event.recipient,
            result: event.result,
            note: event.note,
        })
        .collect())
}

/// Radicale keeps one file per event, beside its own hidden `.Radicale.*` files.
fn count_events(folder: &Path) -> Option<usize> {
    let entries = std::fs::read_dir(folder).ok()?;
    Some(
        entries
            .filter_map(Result::ok)
            .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .count(),
    )
}

async fn collections_of(address: &str) -> laravel::Result<Collections> {
    let last = JobRun::query()
        .filter(JobRun::subject.eq(address))
        .filter(JobRun::operation.eq(SET_UP_CALENDARS))
        .order_by(JobRun::id.desc())
        .first()
        .await?;
    Ok(match last {
        None => Collections::Missing,
        Some(run) => match run.status {
            JobRunStatus::Done => Collections::Ready,
            JobRunStatus::Queued | JobRunStatus::Applying => Collections::SettingUp,
            JobRunStatus::Failed => Collections::Failed { message: run.message },
        },
    })
}

/// The mailbox at `address`, if this user manages it.
async fn shareable(user: &User, address: &str) -> laravel::Result<Option<Mailbox>> {
    let Some(mailbox) = Mailbox::query()
        .filter(Mailbox::address.eq(address.trim()))
        .first()
        .await?
    else {
        return Ok(None);
    };
    Ok(user.can(MailboxPolicy::update, &mailbox).await?.then_some(mailbox))
}

/// The people to share with: mailboxes this user manages, other than the owner, without repeats.
async fn members(user: &User, addresses: &[String], owner: &Mailbox) -> laravel::Result<Vec<Mailbox>> {
    let mut people: Vec<Mailbox> = Vec::new();
    for address in addresses
        .iter()
        .map(|a| a.trim().to_lowercase())
        .filter(|a| !a.is_empty())
    {
        if address == owner.address {
            invalid!(people => format!("{address} owns the calendar already."));
        }
        let Some(person) = shareable(user, &address).await? else {
            invalid!(people => format!("{address} isn't one of your mailboxes."));
        };
        if !people.iter().any(|p| p.id == person.id) {
            people.push(person);
        }
    }
    if people.len() > MAX_PEOPLE {
        invalid!(people => format!("Share with at most {MAX_PEOPLE} people at once."));
    }
    Ok(people)
}

#[derive(Debug, Clone, Copy)]
enum Change {
    Added(SharePermission),
    Now(SharePermission),
    Removed,
}

/// One audit entry per person: sharing hands someone another mailbox's calendar.
async fn record(
    calendar: &SharedCalendar,
    owner: &Mailbox,
    person: &Mailbox,
    change: Change,
    actor: &User,
    ip: IpAddr,
) -> laravel::Result<()> {
    let can = |permission| match permission {
        SharePermission::View => "can view",
        SharePermission::Edit => "can edit",
    };
    let what = match change {
        Change::Added(permission) => format!("shared with {}, {}", person.address, can(permission)),
        Change::Now(permission) => format!("{} now {}", person.address, can(permission)),
        Change::Removed => format!("no longer shared with {}", person.address),
    };
    AuditLog::record(
        AuditAction::CalendarShareChanged,
        &format!("{} ({}): {what}", calendar.name, owner.address),
        Some(owner.domain_id),
        actor,
        ip,
    )
    .await?;
    Ok(())
}
