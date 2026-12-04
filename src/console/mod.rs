use laravel::schedule::{self, Schedule};

use crate::jobs::{ReadMailLog, RecheckDns};

mod users;

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    // Also moves DKIM key changes along, so a published key starts signing within 15 minutes.
    schedule.job(RecheckDns).every_fifteen_minutes();
    // Last sign-in on the Mailboxes page; later also the Logs page (Phase 5).
    schedule.job(ReadMailLog).every_minute().without_overlapping();
}
