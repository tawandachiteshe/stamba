pub mod export;

use laravel::db::{self, Condition, col};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::models::{DeliveryStatus, Direction, Domain, User};

/// The page shows the newest rows only; the rest are a narrower filter or the CSV away.
const PAGE_ROWS: u64 = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
pub enum Period {
    #[default]
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "7d")]
    Week,
    #[serde(rename = "30d")]
    Month,
}

impl Period {
    fn hours(self) -> i64 {
        match self {
            Self::Day => 24,
            Self::Week => 7 * 24,
            Self::Month => 30 * 24,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum StatusFilter {
    Delivered,
    Deferred,
    /// Bounced, or gave up after the queue lifetime.
    Bounced,
    Rejected,
    /// Received but no delivery attempt logged yet.
    Queued,
}

#[laravel::query]
#[derive(Debug, Serialize)]
pub struct LogFilters {
    #[default]
    #[validate(max_length(200))]
    pub(crate) q: String,
    pub(crate) domain: Option<String>,
    #[default]
    pub(crate) period: Period,
    pub(crate) direction: Option<Direction>,
    pub(crate) status: Option<StatusFilter>,
}

/// One message and one of its recipients, as the query returns it.
#[derive(Debug, db::FromRow)]
pub(crate) struct LogLine {
    message_id: i64,
    delivery_id: Option<i64>,
    queue_id: Option<String>,
    received_at: Timestamp,
    direction: Direction,
    sender: Option<String>,
    subject: Option<String>,
    size: Option<i64>,
    client: Option<String>,
    sasl_username: Option<String>,
    spam_verdict: Option<String>,
    checks: Option<String>,
    recipient: Option<String>,
    status: Option<DeliveryStatus>,
    relay: Option<String>,
    reply: Option<String>,
    attempts: Option<i32>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LogRow {
    key: String,
    at: Timestamp,
    direction: Direction,
    from: Option<String>,
    to: Option<String>,
    subject: Option<String>,
    status: &'static str,
    queue_id: Option<String>,
    reply: Option<String>,
    attempts: Option<i32>,
    received_from: Option<String>,
    delivered_to: Option<String>,
    signed_in_as: Option<String>,
    checks: Option<String>,
    spam: Option<String>,
    size: Option<i64>,
}

impl LogRow {
    pub(crate) fn queue_id(&self) -> Option<&str> {
        self.queue_id.as_deref()
    }
}

impl From<LogLine> for LogRow {
    fn from(line: LogLine) -> Self {
        let status = match line.status {
            None => "queued",
            Some(DeliveryStatus::Sent) => "delivered",
            Some(DeliveryStatus::Deferred) => "deferred",
            Some(DeliveryStatus::Bounced) => "bounced",
            Some(DeliveryStatus::Expired) => "expired",
            Some(DeliveryStatus::Rejected) => "rejected",
        };
        Self {
            key: format!("{}-{}", line.message_id, line.delivery_id.unwrap_or_default()),
            at: line.received_at,
            direction: line.direction,
            from: line.sender,
            to: line.recipient,
            subject: line.subject,
            status,
            queue_id: line.queue_id,
            reply: line.reply,
            attempts: line.attempts,
            received_from: line.client,
            delivered_to: line.relay,
            signed_in_as: line.sasl_username,
            checks: line.checks,
            spam: line.spam_verdict,
            size: line.size,
        }
    }
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<LogFilters>,
) -> laravel::Result<Page> {
    let reach = Reach::of(&user).await?;
    let query = matching(&filters, &reach);
    let total = query.count().await?;
    let rows: Vec<LogRow> = query
        .limit(PAGE_ROWS)
        .get::<LogLine>()
        .await?
        .into_iter()
        .map(LogRow::from)
        .collect();

    Ok(inertia::render(
        "Logs/Index",
        props! { rows, total, limit => PAGE_ROWS, domains => reach.domains, filters },
    ))
}

/// Whose mail a user may read: admins everything, owners mail to or from their domains.
#[derive(Debug)]
pub(crate) struct Reach {
    pub(crate) domains: Vec<String>,
    pub(crate) everything: bool,
}

impl Reach {
    pub(crate) async fn of(user: &User) -> laravel::Result<Self> {
        let domains = if user.is_admin() {
            Domain::query().order_by(Domain::name.asc()).get().await?
        } else {
            user.domains().query().order_by(Domain::name.asc()).get().await?
        };
        Ok(Self {
            domains: domains.into_iter().map(|domain| domain.name).collect(),
            everything: user.is_admin(),
        })
    }
}

/// Rows for these filters, newest first. Admins also see mail for no domain of ours (refused,
/// or the server's own bounce notices).
pub(crate) fn matching(filters: &LogFilters, reach: &Reach) -> db::Builder {
    let since = laravel::now()
        .timestamp()
        .checked_sub(SignedDuration::from_hours(filters.period.hours()));
    let picked = filters.domain.as_ref().filter(|domain| reach.domains.contains(domain));
    let scope: Option<Vec<&String>> = match picked {
        Some(domain) => Some(vec![domain]),
        None if reach.everything => None,
        None => Some(reach.domains.iter().collect()),
    };

    let query = db::table("mail_messages as m")
        .left_join("mail_deliveries as d", col("d.mail_message_id").eq(col("m.id")))
        .select([
            "m.id as message_id",
            "d.id as delivery_id",
            "m.queue_id",
            "m.received_at",
            "m.direction",
            "m.sender",
            "m.subject",
            "m.size",
            "m.client",
            "m.sasl_username",
            "m.spam_verdict",
            "m.checks",
            "d.recipient",
            "d.status",
            "d.relay",
            "d.reply",
            "d.attempts",
        ])
        .when_some(since.ok(), |query, since| query.filter(col("m.received_at").ge(since)))
        .when_some(filters.direction, |query, direction| {
            query.filter(col("m.direction").eq(direction))
        })
        .when_some(filters.status, |query, status| query.filter(status_is(status)))
        .when(!filters.q.trim().is_empty(), |query| {
            let q = filters.q.trim();
            query.filter(
                col("m.sender").contains(q)
                    | col("d.recipient").contains(q)
                    | col("m.subject").contains(q)
                    | col("m.queue_id").contains(q),
            )
        })
        .order_by(col("m.received_at").desc())
        .order_by(col("m.id").desc())
        .order_by(col("d.id").asc());

    match scope {
        None => query,
        // An owner without domains, or a filter nothing matches: no rows.
        Some(names) if names.is_empty() => query.filter(col("m.id").lt(0)),
        Some(names) => query.filter(db::any(names.into_iter().flat_map(|name| {
            let at = format!("@{name}");
            [
                col("m.sender").ends_with(at.as_str()),
                col("d.recipient").ends_with(at.as_str()),
                col("m.sasl_username").ends_with(at.as_str()),
            ]
        }))),
    }
}

fn status_is(status: StatusFilter) -> Condition {
    match status {
        StatusFilter::Delivered => col("d.status").eq(DeliveryStatus::Sent),
        StatusFilter::Deferred => col("d.status").eq(DeliveryStatus::Deferred),
        StatusFilter::Bounced => {
            col("d.status").eq(DeliveryStatus::Bounced) | col("d.status").eq(DeliveryStatus::Expired)
        }
        StatusFilter::Rejected => col("d.status").eq(DeliveryStatus::Rejected),
        StatusFilter::Queued => col("d.id").is_null(),
    }
}
