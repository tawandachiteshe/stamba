use std::collections::BTreeMap;

use laravel::config::Section;
use laravel::db::{self, col};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::{SignedDuration, Timestamp};
use serde::Serialize;

use crate::config::mailserver::MailServer;
use crate::http::handlers::logs::{LogFilters, LogLine, LogRow, Period, Reach, StatusFilter, matching};
use crate::models::{
    Direction, DnsCheck, DnsCheckStatus, Domain, FailedLogin, JobRun, JobRunStatus, Mailbox, MailboxStatus, User,
};

/// The queue list is a glance; the Logs page has the rest.
const QUEUE_ROWS: u64 = 8;
const FAILED_LOGIN_ROWS: usize = 10;
/// Enough to group a busy day of password guessing without loading the whole table.
const FAILED_LOGIN_SCAN: u64 = 5_000;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Stats {
    domains: usize,
    domains_with_problems: usize,
    mailboxes: usize,
    suspended: usize,
    allocated_gb: i64,
    plan_gb: i64,
    deferred: u64,
    sent: u64,
    bounced: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DnsProblem {
    domain: String,
    /// Purposes (`mx`, `spf`, `dkim`, ...) that aren't as the records page asks; empty when the
    /// domain was never checked.
    failing: Vec<String>,
    hint: Option<String>,
    checked_at: Option<Timestamp>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum SignInOutcome {
    /// The same account signed in after the failures: likely a typo or an old password.
    SignedInLater,
    StillFailing,
    /// Not a mailbox here: someone guessing addresses.
    NoSuchMailbox,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct FailedSignIn {
    last_try: Timestamp,
    account: String,
    ip: Option<String>,
    protocol: String,
    tries: i64,
    outcome: SignInOutcome,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Server {
    hostname: String,
    public_ip: Option<String>,
    provider: Option<String>,
    last_applied: Option<Timestamp>,
    failed_changes: u64,
}

#[laravel::auth::page(home)]
pub async fn show(Authenticated(user): Authenticated<User>, server: Section<MailServer>) -> laravel::Result<Page> {
    let reach = Reach::of(&user).await?;
    let domains = if user.is_admin() {
        Domain::query().order_by(Domain::name.asc()).get().await?
    } else {
        user.domains().query().order_by(Domain::name.asc()).get().await?
    };
    let domain_ids: Vec<u64> = domains.iter().map(|domain| domain.id).collect();
    let mailboxes = Mailbox::query()
        .filter(Mailbox::domain_id.is_in(&domain_ids))
        .get()
        .await?;

    let problems = dns_problems(&domains).await?;
    let queue: Vec<LogRow> = matching(&deferred(), &reach)
        .limit(QUEUE_ROWS)
        .get::<LogLine>()
        .await?
        .into_iter()
        .map(LogRow::from)
        .collect();

    let stats = Stats {
        domains: domains.len(),
        domains_with_problems: problems.len(),
        mailboxes: mailboxes.len(),
        suspended: mailboxes
            .iter()
            .filter(|m| m.status == MailboxStatus::Suspended)
            .count(),
        allocated_gb: mailboxes.iter().map(|m| i64::from(m.quota_gb)).sum(),
        plan_gb: domains.iter().map(|d| i64::from(d.quota_gb)).sum(),
        deferred: matching(&deferred(), &reach).count().await?,
        sent: matching(&sent_today(StatusFilter::Delivered), &reach).count().await?,
        bounced: matching(&sent_today(StatusFilter::Bounced), &reach).count().await?,
    };
    let failed_sign_ins = failed_sign_ins(&reach, &mailboxes).await?;
    let server = if user.is_admin() {
        Some(server_facts(&server).await?)
    } else {
        None
    };

    Ok(inertia::render(
        "Overview",
        props! { stats, problems, failedSignIns => failed_sign_ins, queue, server },
    ))
}

/// Deliveries waiting to retry; Postfix gives up after 5 days, so a week covers the queue.
fn deferred() -> LogFilters {
    LogFilters {
        q: String::new(),
        domain: None,
        period: Period::Week,
        direction: None,
        status: Some(StatusFilter::Deferred),
    }
}

fn sent_today(status: StatusFilter) -> LogFilters {
    LogFilters {
        q: String::new(),
        domain: None,
        period: Period::Day,
        direction: Some(Direction::Outgoing),
        status: Some(status),
    }
}

async fn dns_problems(domains: &[Domain]) -> laravel::Result<Vec<DnsProblem>> {
    let mut problems = Vec::new();
    for domain in domains {
        let checks = DnsCheck::latest(domain.id).await?;
        if checks.is_empty() {
            problems.push(DnsProblem {
                domain: domain.name.clone(),
                failing: Vec::new(),
                hint: None,
                checked_at: None,
            });
            continue;
        }
        // A missing optional record (autoconfig, CalDAV) is a nice-to-have; a missing required
        // one, or any record with the wrong value, is a problem.
        let failing: Vec<&DnsCheck> = checks
            .iter()
            .filter(|check| match check.status {
                DnsCheckStatus::Found => false,
                DnsCheckStatus::Mismatch => true,
                DnsCheckStatus::Pending => check.required,
            })
            .collect();
        if failing.is_empty() {
            continue;
        }
        problems.push(DnsProblem {
            domain: domain.name.clone(),
            hint: failing.iter().find_map(|check| check.hint.clone()),
            failing: failing.iter().map(|check| check.purpose.clone()).collect(),
            checked_at: checks.first().map(|check| check.checked_at),
        });
    }
    Ok(problems)
}

/// Failures in the last 24 hours, one row per account and address they came from.
async fn failed_sign_ins(reach: &Reach, mailboxes: &[Mailbox]) -> laravel::Result<Vec<FailedSignIn>> {
    let now = laravel::now().timestamp();
    let since = now.checked_sub(SignedDuration::from_hours(24)).unwrap_or(now);
    let mut query = FailedLogin::query()
        .filter(FailedLogin::at.ge(since))
        .order_by(FailedLogin::at.desc())
        .limit(FAILED_LOGIN_SCAN);
    if !reach.everything {
        if reach.domains.is_empty() {
            return Ok(Vec::new());
        }
        query = query.filter(db::any(
            reach
                .domains
                .iter()
                .map(|name| col("address").ends_with(format!("@{name}"))),
        ));
    }

    let mut groups: BTreeMap<(String, Option<String>), FailedSignIn> = BTreeMap::new();
    for failure in query.get().await? {
        let entry = groups
            .entry((failure.address.clone(), failure.ip.clone()))
            .or_insert_with(|| FailedSignIn {
                last_try: failure.at,
                account: failure.address.clone(),
                ip: failure.ip.clone(),
                protocol: failure.protocol.clone(),
                tries: 0,
                outcome: SignInOutcome::StillFailing,
            });
        entry.tries += i64::from(failure.attempts);
        entry.last_try = entry.last_try.max(failure.at);
    }

    let mut rows: Vec<FailedSignIn> = groups
        .into_values()
        .map(|mut row| {
            // `mailboxes` holds every mailbox this user can see, and the failures are already
            // limited to those domains, so not finding one means it doesn't exist.
            row.outcome = match mailboxes.iter().find(|m| m.address == row.account) {
                None => SignInOutcome::NoSuchMailbox,
                Some(mailbox) if mailbox.last_login_at.is_some_and(|at| at > row.last_try) => {
                    SignInOutcome::SignedInLater
                }
                Some(_) => SignInOutcome::StillFailing,
            };
            row
        })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.last_try));
    rows.truncate(FAILED_LOGIN_ROWS);
    Ok(rows)
}

async fn server_facts(server: &MailServer) -> laravel::Result<Server> {
    let now = laravel::now().timestamp();
    let since = now.checked_sub(SignedDuration::from_hours(24)).unwrap_or(now);
    let last = JobRun::query()
        .filter(JobRun::status.eq(JobRunStatus::Done))
        .order_by(JobRun::updated_at.desc())
        .first()
        .await?;
    let failed_changes = JobRun::query()
        .filter(JobRun::status.eq(JobRunStatus::Failed))
        .filter(JobRun::updated_at.ge(since))
        .count()
        .await?;
    Ok(Server {
        hostname: server.hostname.clone(),
        public_ip: server.public_ip.clone(),
        provider: server.provider.clone(),
        last_applied: last.map(|run| run.updated_at),
        failed_changes,
    })
}
