use laravel::config::Section;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::url;
use serde::Serialize;

use crate::config::mailserver::MailServer;
use crate::http::handlers::calendar_profiles;
use crate::jobs::SET_UP_CALENDARS;
use crate::models::{Domain, JobRun, JobRunStatus, Mailbox, User};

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
struct MailboxDav {
    address: String,
    domain: String,
    collections: Collections,
    /// Opens on the phone itself without a login; works for 30 minutes.
    phone_link: Option<String>,
}

pub async fn index(Authenticated(user): Authenticated<User>, server: Section<MailServer>) -> laravel::Result<Page> {
    let dav_host = server.dav_hostname.clone().filter(|host| !host.is_empty());
    let domains = if user.is_admin() {
        Domain::query().order_by(Domain::name.asc()).get().await?
    } else {
        user.domains().query().order_by(Domain::name.asc()).get().await?
    };

    let mut mailboxes = Vec::new();
    for domain in &domains {
        let rows = Mailbox::query()
            .filter(Mailbox::domain_id.eq(domain.id))
            .order_by(Mailbox::address.asc())
            .get()
            .await?;
        for mailbox in rows {
            let phone_link = match dav_host {
                Some(_) => Some(url::temporary_signed_route(
                    calendar_profiles::show,
                    30.minutes(),
                    &mailbox,
                )?),
                None => None,
            };
            mailboxes.push(MailboxDav {
                collections: collections_of(&mailbox.address).await?,
                address: mailbox.address,
                domain: domain.name.clone(),
                phone_link,
            });
        }
    }

    Ok(inertia::render(
        "Calendars/Index",
        props! { davHost => dav_host, mailboxes },
    ))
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
