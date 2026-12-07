use laravel::schedule::{self, Schedule};

use crate::jobs::{
    CheckBlocklists, EnsureSendingLimits, ExpireExports, PruneMailLog, PurgeDeletedCalendars, ReadInvites, ReadMailLog,
    RecheckDns, SendAnswers,
};

mod calendars;
mod mailserver;
mod users;

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    // Also moves DKIM key changes along, so a published key starts signing within 15 minutes.
    schedule.job(RecheckDns).every_fifteen_minutes();
    // The Logs page and last sign-in on Mailboxes.
    schedule.job(ReadMailLog).every_minute().without_overlapping();
    // Meeting invites DMS dropped, into people's calendars.
    schedule.job(ReadInvites).every_minute().without_overlapping();
    // Answers given in calendar apps, to the organisers.
    schedule.job(SendAnswers).every_minute().without_overlapping();
    schedule.job(PruneMailLog).daily();
    // Calendars of mailboxes deleted 30 days ago.
    schedule.job(PurgeDeletedCalendars).daily();
    schedule.job(ExpireExports).hourly();
    schedule.job(EnsureSendingLimits).hourly();
    // Emails the admins when a blacklist adds or drops this server.
    schedule.job(CheckBlocklists).every_six_hours();
}
