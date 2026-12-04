pub mod keys;
pub mod test_emails;

use laravel::config::Section;
use laravel::db::{self, col};
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::{SignedDuration, Timestamp};
use laravel::url;
use laravel::validation::{ValidRequest, invalid};
use serde::Serialize;

use crate::addresses;
use crate::config::mailserver::MailServer;
use crate::http::handlers::logs::{LogFilters, LogLine, LogRow, Period, Reach, matching};
use crate::jobs::MailServerJob;
use crate::mailserver::Address;
use crate::mailserver::crypt::{self, Password};
use crate::mailserver::ops::MailOp;
use crate::models::{
    ApiKey, AuditAction, AuditLog, Domain, DomainPolicy, JobRun, MailMessage, Progress, SendEvent, SendStatus, SendVia,
    Sender, SenderFromAddress, SenderPolicy, User, failing_purposes, sender_password,
};

/// Rate-limit choices on the New sender sheet (Sending.dc.html), per hour.
const LIMIT_PRESETS: [i32; 3] = [60, 200, 1_000];
const MAX_LIMIT_DAY: i32 = 100_000;
/// A sender may send this many hours' worth in a day unless someone sets the daily limit.
const DEFAULT_DAY_HOURS: i32 = 10;
const MAX_FROM_ADDRESSES: usize = 20;
const RECENT_SENDS: u64 = 20;

/// Shown once, right after creating a sender or rotating its keys.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Credentials {
    sender_id: u64,
    login: String,
    password: String,
    api_key: String,
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum Health {
    NotChecked,
    Passing,
    Failing { purposes: Vec<String> },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SenderRow {
    id: u64,
    name: String,
    domain: String,
    login: String,
    froms: Vec<String>,
    health: Health,
    sent_24h: u64,
    limit_hour: i32,
    limit_day: i32,
    last_used_at: Option<Timestamp>,
    revoked_at: Option<Timestamp>,
    api_key_last4: String,
    keys_rotated_at: Timestamp,
    server: Progress,
}

async fn row(sender: &Sender, domain: &Domain) -> laravel::Result<SenderRow> {
    let now = laravel::now().timestamp();
    let since = now.checked_sub(SignedDuration::from_hours(24)).unwrap_or(now);
    let sent = MailMessage::query().filter(MailMessage::sasl_username.eq(sender.login.as_str()));
    let last = sent.clone().order_by(MailMessage::received_at.desc()).first().await?;
    Ok(SenderRow {
        id: sender.id,
        name: sender.name.clone(),
        domain: domain.name.clone(),
        login: sender.login.clone(),
        froms: sender.froms(),
        health: match failing_purposes(domain.id).await? {
            None => Health::NotChecked,
            Some((_, purposes)) if purposes.is_empty() => Health::Passing,
            Some((_, purposes)) => Health::Failing { purposes },
        },
        sent_24h: sent.filter(MailMessage::received_at.ge(since)).count().await?,
        limit_hour: sender.limit_hour,
        limit_day: sender.limit_day,
        last_used_at: last.map(|message| message.received_at),
        revoked_at: sender.revoked_at,
        api_key_last4: sender.api_key_last4.clone(),
        keys_rotated_at: sender.keys_rotated_at,
        server: JobRun::progress_of(&sender.login).await?,
    })
}

async fn domains_of(user: &User) -> laravel::Result<Vec<Domain>> {
    if user.is_admin() {
        Domain::query().order_by(Domain::name.asc()).get().await
    } else {
        user.domains().query().order_by(Domain::name.asc()).get().await
    }
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let domains = domains_of(&user).await?;
    let mut rows = Vec::new();
    for domain in &domains {
        let senders = Sender::query()
            .with(Sender::from_addresses)
            .filter(Sender::domain_id.eq(domain.id))
            .order_by(Sender::name.asc())
            .get()
            .await?;
        for sender in &senders {
            rows.push(row(sender, domain).await?);
        }
    }
    // Revoked senders go last; they stay listed so their history makes sense.
    rows.sort_by_key(|row| row.revoked_at.is_some());
    let names: Vec<String> = domains.into_iter().map(|domain| domain.name).collect();

    Ok(inertia::render(
        "Sending/Index",
        props! { senders => rows, domains => names, limitPresets => LIMIT_PRESETS },
    ))
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    sender: Sender,
    server: Section<MailServer>,
) -> laravel::Result<Page> {
    user.authorize(SenderPolicy::view, &sender).await?;
    let sender = Sender::query()
        .with(Sender::from_addresses)
        .find_or_fail(sender.id)
        .await?;
    let domain = Domain::query().find_or_fail(sender.domain_id).await?;
    let recent = recent_sends(&sender).await?;
    let last_test = last_test(&sender).await?;

    Ok(inertia::render(
        "Sending/Show",
        props! {
            sender => row(&sender, &domain).await?,
            recent,
            lastTest => last_test,
            smtpHost => server.hostname.clone(),
            apiUrl => url::to("/api/v1/emails"),
        },
    ))
}

/// How a sent email reached the mail server.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Via {
    Smtp,
    Api,
    Test,
}

#[derive(Serialize)]
struct SentRow {
    #[serde(flatten)]
    row: LogRow,
    via: Via,
}

/// The latest "Send a test email", with its row from Logs once the log has been read.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TestResult {
    to: String,
    at: Timestamp,
    status: SendStatus,
    reply: Option<String>,
    log: Option<LogRow>,
}

/// Everything the sender's login handed to the server in the last 30 days, newest first.
fn sent_by(sender: &Sender) -> db::Builder {
    matching(
        &LogFilters {
            q: String::new(),
            domain: None,
            period: Period::Month,
            direction: None,
            status: None,
        },
        &Reach {
            domains: Vec::new(),
            everything: true,
        },
    )
    .filter(col("m.sasl_username").eq(sender.login.as_str()))
}

async fn recent_sends(sender: &Sender) -> laravel::Result<Vec<SentRow>> {
    let rows: Vec<LogRow> = sent_by(sender)
        .limit(RECENT_SENDS)
        .get::<LogLine>()
        .await?
        .into_iter()
        .map(LogRow::from)
        .collect();
    let queue_ids: Vec<Option<String>> = rows
        .iter()
        .filter_map(LogRow::queue_id)
        .map(|id| Some(id.to_owned()))
        .collect();
    let ours = SendEvent::query()
        .filter(SendEvent::sender_id.eq(sender.id))
        .filter(SendEvent::queue_id.is_in(&queue_ids))
        .get()
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let via = match ours.iter().find(|event| event.queue_id.as_deref() == row.queue_id()) {
                None => Via::Smtp,
                Some(event) if event.via == SendVia::Test => Via::Test,
                Some(_) => Via::Api,
            };
            SentRow { row, via }
        })
        .collect())
}

async fn last_test(sender: &Sender) -> laravel::Result<Option<TestResult>> {
    let Some(test) = SendEvent::query()
        .filter(SendEvent::sender_id.eq(sender.id))
        .filter(SendEvent::via.eq(SendVia::Test))
        .order_by(SendEvent::id.desc())
        .first()
        .await?
    else {
        return Ok(None);
    };
    let log = match test.queue_id.as_deref() {
        None => None,
        Some(queue_id) => sent_by(sender)
            .filter(col("m.queue_id").eq(queue_id))
            .limit(1)
            .get::<LogLine>()
            .await?
            .into_iter()
            .next()
            .map(LogRow::from),
    };
    Ok(Some(TestResult {
        to: test.recipients,
        at: test.created_at,
        status: test.status,
        reply: test.reply,
        log,
    }))
}

#[laravel::input]
#[validate(authenticated)]
pub struct NewSender {
    #[transform(lowercase)]
    #[validate(required)]
    domain: String,
    #[validate(required, max_length(80))]
    name: String,
    froms: Vec<String>,
    #[validate(min_value(1), max_value(10_000))]
    limit_hour: i32,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    input: ValidRequest<NewSender>,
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
    let froms = from_addresses(&form.froms, &domain)?;
    let login = free_login(&form.name, &domain).await?;
    let password = sender_password();
    let hash = crypt::hash(&Password::new(password.clone()))?;
    let key = ApiKey::generate();

    let sender = db::transaction(async |_tx| {
        let sender = create!(Sender {
            domain_id: domain.id,
            name: form.name.trim(),
            login: login.as_str(),
            api_key_hash: key.hash(),
            api_key_last4: key.last4(),
            keys_rotated_at: laravel::now().timestamp(),
            smtp_password: Some(password.as_str()),
            limit_hour: form.limit_hour,
            limit_day: (form.limit_hour.saturating_mul(DEFAULT_DAY_HOURS)).min(MAX_LIMIT_DAY),
            created_by: Some(user.id),
        })
        .await?;
        for from in &froms {
            create!(SenderFromAddress {
                sender_id: sender.id,
                address: from.as_str(),
            })
            .await?;
        }
        AuditLog::record(
            AuditAction::SenderCreated,
            login.as_str(),
            Some(domain.id),
            &user,
            request.ip(),
        )
        .await?;
        Ok(sender)
    })
    .await?;

    MailServerJob::start(
        MailOp::CreateSender {
            address: login.clone(),
            hash,
        },
        &user,
    )
    .await?;
    sync(&user).await?;

    inertia::flash(
        "credentials",
        Credentials {
            sender_id: sender.id,
            login: login.to_string(),
            password,
            api_key: key.expose().to_owned(),
        },
    )?;
    Ok(Redirect::to(format!("/sending/{}", sender.id)))
}

#[laravel::input]
#[validate(authenticated)]
pub struct ChangedSender {
    froms: Vec<String>,
    #[validate(min_value(1), max_value(10_000))]
    limit_hour: i32,
    #[validate(min_value(1), max_value(100_000))]
    limit_day: i32,
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    sender: Sender,
    input: ValidRequest<ChangedSender>,
) -> laravel::Result<Redirect> {
    user.authorize(SenderPolicy::update, &sender).await?;
    let (form, request) = input.into_parts();
    if sender.is_revoked() {
        invalid!(froms => "This sender is revoked. Create a new one instead.");
    }
    if form.limit_day < form.limit_hour {
        invalid!(limit_day => "The daily limit can't be lower than the hourly one.");
    }
    let domain = Domain::query().find_or_fail(sender.domain_id).await?;
    let froms = from_addresses(&form.froms, &domain)?;

    db::transaction(async |_tx| {
        let mut sender = sender.clone();
        update!(sender {
            limit_hour: form.limit_hour,
            limit_day: form.limit_day
        })
        .await?;
        SenderFromAddress::query()
            .filter(SenderFromAddress::sender_id.eq(sender.id))
            .delete()
            .await?;
        for from in &froms {
            create!(SenderFromAddress {
                sender_id: sender.id,
                address: from.as_str(),
            })
            .await?;
        }
        AuditLog::record(
            AuditAction::SenderChanged,
            &sender.login,
            Some(domain.id),
            &user,
            request.ip(),
        )
        .await?;
        Ok(())
    })
    .await?;
    sync(&user).await?;

    inertia::flash(
        "toast",
        format!(
            "{} updated. The mail server applies it within a few seconds.",
            sender.name
        ),
    )?;
    Ok(Redirect::back())
}

/// Revoke: the login stops working at once and the API key with it. The row stays, so Logs can
/// still name the app behind old mail.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    sender: Sender,
    request: Request,
) -> laravel::Result<Redirect> {
    user.authorize(SenderPolicy::update, &sender).await?;
    if sender.is_revoked() {
        return Ok(Redirect::back());
    }
    let address: Address = sender.login.parse()?;
    let mut revoked = sender.clone();
    update!(revoked {
        revoked_at: Some(laravel::now().timestamp())
    })
    .await?;
    AuditLog::record(
        AuditAction::KeyRevoked,
        &sender.login,
        Some(sender.domain_id),
        &user,
        request.ip(),
    )
    .await?;
    MailServerJob::start(MailOp::DeleteMailbox { address }, &user).await?;
    sync(&user).await?;

    inertia::flash(
        "toast",
        format!("{} revoked. Its password and API key no longer work.", sender.name),
    )?;
    Ok(Redirect::to("/sending"))
}

/// Queues a rewrite of every sender's From addresses and limits.
async fn sync(user: &User) -> laravel::Result<()> {
    MailServerJob::start(MailOp::SyncSenders { rules: None }, user).await?;
    Ok(())
}

/// Each From address must be on the sender's domain, so DKIM signs it and DMARC aligns.
fn from_addresses(froms: &[String], domain: &Domain) -> laravel::Result<Vec<Address>> {
    let mut addresses: Vec<Address> = Vec::new();
    for from in froms
        .iter()
        .map(|from| from.trim().to_lowercase())
        .filter(|from| !from.is_empty())
    {
        let (local, from_domain) = from.split_once('@').unwrap_or((&from, ""));
        if from_domain != domain.name || !addresses::valid_local_part(local) {
            invalid!(froms => format!("{from} isn't an address on {}.", domain.name));
        }
        let Ok(address) = from.parse::<Address>() else {
            invalid!(froms => format!("{from} isn't an address on {}.", domain.name));
        };
        if !addresses.contains(&address) {
            addresses.push(address);
        }
    }
    if addresses.is_empty() {
        invalid!(froms => "Add at least one From address.");
    }
    if addresses.len() > MAX_FROM_ADDRESSES {
        invalid!(froms => format!("A sender can use at most {MAX_FROM_ADDRESSES} From addresses."));
    }
    Ok(addresses)
}

/// `Website contact form` → `website-contact-form@domain`, numbered if that's taken.
async fn free_login(name: &str, domain: &Domain) -> laravel::Result<Address> {
    let mut slug = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    let base = if slug.is_empty() {
        "sender"
    } else {
        &slug[..slug.len().min(56)]
    };
    for n in 1..100 {
        let local = if n == 1 { base.to_owned() } else { format!("{base}-{n}") };
        if let Ok(address) = addresses::new_address(&local, domain).await {
            return Ok(address);
        }
    }
    invalid!(name => "Pick a different name; every login made from this one is taken.");
}
