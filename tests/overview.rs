use app::models::{
    DeliveryStatus, Direction, DnsCheck, DnsCheckStatus, Domain, FailedLogin, MailDelivery, MailMessage, Mailbox,
    MailboxStatus, User,
};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{SignedDuration, Timestamp};

const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";

async fn admin() -> laravel::Result<User> {
    User::factory().admin().with_two_factor(SECRET, &[]).create().await
}

fn hours_ago(hours: i64) -> Timestamp {
    let now = laravel::now().timestamp();
    now.checked_sub(SignedDuration::from_hours(hours)).unwrap_or(now)
}

async fn mailbox(domain: &Domain, local: &str, quota_gb: i32) -> laravel::Result<Mailbox> {
    create!(Mailbox {
        domain_id: domain.id,
        local_part: local,
        address: format!("{local}@{}", domain.name),
        quota_gb,
    })
    .await
}

/// Rows of one DNS check share its `checked_at`, as `save_report` writes them.
const CHECKED_AT: &str = "2026-12-01T09:00:00Z";

async fn check(domain: &Domain, purpose: &str, required: bool, status: DnsCheckStatus) -> laravel::Result<()> {
    create!(DnsCheck {
        domain_id: domain.id,
        purpose,
        record_type: "TXT",
        host: domain.name.clone(),
        required,
        expected: "v=spf1 mx -all",
        status,
        hint: Some(format!("{purpose} is not right yet.")),
        checked_at: CHECKED_AT.parse::<Timestamp>().unwrap(),
    })
    .await?;
    Ok(())
}

async fn delivery(hours: i64, from: &str, to: &str, status: DeliveryStatus) -> laravel::Result<()> {
    let message = create!(MailMessage {
        received_at: hours_ago(hours),
        direction: Direction::Outgoing,
        sender: Some(from),
    })
    .await?;
    create!(MailDelivery {
        mail_message_id: message.id,
        recipient: to,
        status,
        reply: Some("451 4.7.500 Server busy"),
        attempts: 2,
        attempted_at: hours_ago(hours),
    })
    .await?;
    Ok(())
}

async fn failed(hours: i64, address: &str, ip: &str) -> laravel::Result<()> {
    create!(FailedLogin {
        at: hours_ago(hours),
        address,
        protocol: "IMAP",
        ip: Some(ip),
        attempts: 1,
    })
    .await?;
    Ok(())
}

#[laravel::test]
async fn the_overview_counts_what_needs_attention(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    let dental = create!(Domain::factory() { name: "kopje-dental.co.zw", quota_gb: 20 }).await?;
    let bakery = create!(Domain::factory() { name: "harare-bakehouse.com", quota_gb: 10 }).await?;
    let mut rudo = mailbox(&dental, "rudo", 5).await?;
    mailbox(&bakery, "orders", 2).await?;
    laravel::model::update!(rudo {
        status: MailboxStatus::Suspended
    })
    .await?;

    // The bakery's DNS is fine apart from an optional record; the clinic's SPF is wrong.
    check(&bakery, "mx", true, DnsCheckStatus::Found).await?;
    check(&bakery, "autoconfig", false, DnsCheckStatus::Pending).await?;
    check(&dental, "mx", true, DnsCheckStatus::Found).await?;
    check(&dental, "spf", true, DnsCheckStatus::Mismatch).await?;
    check(&dental, "caldav", false, DnsCheckStatus::Pending).await?;

    delivery(
        1,
        "orders@harare-bakehouse.com",
        "farai@outlook.com",
        DeliveryStatus::Deferred,
    )
    .await?;
    delivery(
        2,
        "orders@harare-bakehouse.com",
        "tendai@gmail.com",
        DeliveryStatus::Sent,
    )
    .await?;
    delivery(
        3,
        "orders@harare-bakehouse.com",
        "rumbi@gmial.com",
        DeliveryStatus::Bounced,
    )
    .await?;
    delivery(30, "orders@harare-bakehouse.com", "old@gmail.com", DeliveryStatus::Sent).await?;

    app.get("/")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Overview")
        .equals("stats.domains", 2)
        .equals("stats.domainsWithProblems", 1)
        .equals("stats.mailboxes", 2)
        .equals("stats.suspended", 1)
        .equals("stats.allocatedGb", 7)
        .equals("stats.planGb", 30)
        .equals("stats.deferred", 1)
        .equals("stats.sent", 1)
        .equals("stats.bounced", 1)
        .has_count("problems", 1)
        .equals("problems.0.domain", "kopje-dental.co.zw")
        .equals("problems.0.failing", serde_json::json!(["spf"]))
        .has_count("queue", 1)
        .equals("queue.0.to", "farai@outlook.com")
        .has("server.hostname");

    Ok(())
}

#[laravel::test]
async fn failed_sign_ins_are_grouped_with_what_happened_next(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    let dental = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    let mut rudo = mailbox(&dental, "rudo", 1).await?;
    mailbox(&dental, "reception", 1).await?;
    laravel::model::update!(rudo {
        last_login_at: Some(hours_ago(1))
    })
    .await?;

    failed(3, "rudo@kopje-dental.co.zw", "196.27.1.1").await?;
    failed(2, "rudo@kopje-dental.co.zw", "196.27.1.1").await?;
    failed(4, "reception@kopje-dental.co.zw", "41.174.12.90").await?;
    failed(5, "admin@kopje-dental.co.zw", "45.141.87.12").await?;
    failed(30, "rudo@kopje-dental.co.zw", "196.27.1.1").await?;

    app.get("/")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has_count("failedSignIns", 3)
        .equals("failedSignIns.0.account", "rudo@kopje-dental.co.zw")
        .equals("failedSignIns.0.tries", 2)
        .equals("failedSignIns.0.outcome", "signed_in_later")
        .equals("failedSignIns.1.outcome", "still_failing")
        .equals("failedSignIns.2.outcome", "no_such_mailbox");

    Ok(())
}

#[laravel::test]
async fn owners_see_their_own_domains_and_no_server_details(app: Application) -> laravel::Result<()> {
    let dental = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    let bakery = create!(Domain::factory() { name: "harare-bakehouse.com" }).await?;
    mailbox(&dental, "rudo", 1).await?;
    mailbox(&bakery, "orders", 1).await?;
    failed(1, "rudo@kopje-dental.co.zw", "196.27.1.1").await?;
    failed(1, "orders@harare-bakehouse.com", "196.27.1.2").await?;
    delivery(
        1,
        "orders@harare-bakehouse.com",
        "farai@outlook.com",
        DeliveryStatus::Deferred,
    )
    .await?;
    let owner = User::factory().has(User::domains, &dental).create().await?;

    app.get("/")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("stats.domains", 1)
        .equals("stats.mailboxes", 1)
        .equals("stats.deferred", 0)
        .has_count("failedSignIns", 1)
        .equals("failedSignIns.0.account", "rudo@kopje-dental.co.zw")
        .equals("server", serde_json::Value::Null);

    Ok(())
}
