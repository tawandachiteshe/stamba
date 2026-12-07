//! What a page needs to follow the mail-server changes its user started: the toast that says
//! "Creating …" turns into "Mailbox ready" or "Alias not saved" when the job ends
//! (`States.dc.html`).

use laravel::http::Json;
use laravel::prelude::*;
use serde::Serialize;

use crate::jobs::SET_UP_CALENDARS;
use crate::models::{JobRun, JobRunStatus, User};

/// Older unfinished changes are a stuck worker, which Settings › Server reports, not a toast.
const FOLLOW_MINUTES: i64 = 10;

/// The person's changes the mail server hasn't finished. Setting up a new mailbox's calendars
/// waits for Dovecot and retries for minutes, so it is left to the Calendars page.
pub async fn pending(user: &User) -> laravel::Result<Vec<u64>> {
    let since = laravel::now().minus(FOLLOW_MINUTES.minutes()).timestamp();
    let runs = JobRun::query()
        .filter(JobRun::actor_id.eq(user.id))
        .filter(JobRun::status.is_in([JobRunStatus::Queued, JobRunStatus::Applying]))
        .filter(JobRun::operation.ne(SET_UP_CALENDARS))
        .filter(JobRun::created_at.gt(since))
        .order_by(JobRun::id.asc())
        .get()
        .await?;
    Ok(runs.into_iter().map(|run| run.id).collect())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunState {
    id: u64,
    status: JobRunStatus,
    /// The toast's heading once it ends: `Mailbox ready`, or `Mailbox not created`.
    title: String,
    /// The address it acted on, or why it failed.
    detail: Option<String>,
}

impl From<JobRun> for RunState {
    fn from(run: JobRun) -> Self {
        let (done, failed) = titles(&run.operation);
        let (title, detail) = match run.status {
            JobRunStatus::Failed => (failed, run.message.or(Some(run.subject))),
            _ => (done, Some(run.subject)),
        };
        Self {
            id: run.id,
            status: run.status,
            title: title.to_owned(),
            detail,
        }
    }
}

/// What the toast says when the change is done, and when it failed.
fn titles(operation: &str) -> (&'static str, &'static str) {
    match operation {
        "create_mailbox" => ("Mailbox ready", "Mailbox not created"),
        "set_password" => ("Password changed", "Password not changed"),
        "delete_mailbox" => ("Mailbox deleted", "Mailbox not deleted"),
        "set_quota" => ("Storage limit changed", "Storage limit not changed"),
        "lock_login" => ("Mailbox suspended", "Mailbox not suspended"),
        "unlock_login" => ("Mailbox enabled", "Mailbox not enabled"),
        "set_send_access" | "set_receive_access" => ("Access changed", "Access not changed"),
        "put_alias" => ("Alias saved", "Alias not saved"),
        "delete_alias" => ("Alias deleted", "Alias not deleted"),
        "put_dkim_key" => ("Signing key installed", "Signing key not installed"),
        "remove_dkim_key" => ("Signing key removed", "Signing key not removed"),
        "create_sender" => ("Sender ready", "Sender not created"),
        "sync_senders" => ("Sender rules updated", "Sender rules not updated"),
        "sync_calendar_sharing" => ("Sharing updated", "Sharing not updated"),
        _ => ("Change applied", "Change not applied"),
    }
}

/// One run's state, for the person who started it or an admin.
pub async fn show(Authenticated(user): Authenticated<User>, run: JobRun) -> laravel::Result<Json<RunState>> {
    if !user.is_admin() && run.actor_id != Some(user.id) {
        return Err(laravel::abort(404));
    }
    Ok(Json(RunState::from(run)))
}
