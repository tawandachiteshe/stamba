use std::collections::HashSet;
use std::path::PathBuf;

use laravel::config::Section;
use laravel::console::{Console, command};
use laravel::model::create;
use laravel::task;

use crate::calendars::Collection;
use crate::calendars::sharing::{self, RadicaleDir};
use crate::config::mailserver::MailServer;
use crate::jobs::{SET_UP_CALENDARS, sync_sharing};
use crate::mailserver::Address;
use crate::models::{JobRun, JobRunStatus, Mailbox};

/// Give every mailbox its Personal calendar and Contacts address book, and write Radicale's
/// rights file. For mailboxes the mail server had before Stamba (whose passwords Stamba never
/// had); run it once Radicale is set up. Safe to run again.
#[command("calendars:set-up")]
pub async fn set_up_existing(console: &mut Console, server: Section<MailServer>) -> laravel::Result<u8> {
    let Some(dir) = server.radicale_dir.clone().filter(|dir| !dir.is_empty()) else {
        console.error("RADICALE_DIR isn't set, so there is no calendar storage to write to.");
        return Ok(1);
    };
    sync_sharing(&server).await?;

    let ready: HashSet<String> = JobRun::query()
        .filter(JobRun::operation.eq(SET_UP_CALENDARS))
        .filter(JobRun::status.eq(JobRunStatus::Done))
        .get()
        .await?
        .into_iter()
        .map(|run| run.subject)
        .collect();
    let mailboxes = Mailbox::query().order_by(Mailbox::address.asc()).get().await?;

    let mut rows = Vec::new();
    for mailbox in mailboxes.into_iter().filter(|m| !ready.contains(&m.address)) {
        let login: Address = mailbox.address.parse()?;
        let radicale = RadicaleDir::new(PathBuf::from(&dir));
        let made = task::spawn_blocking(move || sharing::ensure_own(&radicale, &login)).await??;
        create!(JobRun {
            operation: SET_UP_CALENDARS,
            subject: mailbox.address.as_str(),
            status: JobRunStatus::Done,
        })
        .await?;
        rows.push([mailbox.address, describe(&made)]);
    }

    if rows.is_empty() {
        console.info("Every mailbox already has its calendar and address book.");
        return Ok(0);
    }
    console.table(["Mailbox", "Made"], rows);
    console.success("Done. Each person sees Personal and Contacts on their next sync.");
    Ok(0)
}

fn describe(made: &[Collection]) -> String {
    match made {
        [] => "Already there".to_owned(),
        [Collection::Personal, Collection::Contacts] => "Personal and Contacts".to_owned(),
        [Collection::Personal] => "Personal".to_owned(),
        _ => "Contacts".to_owned(),
    }
}
