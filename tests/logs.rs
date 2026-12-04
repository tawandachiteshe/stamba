use app::models::{DeliveryStatus, Direction, Domain, MailDelivery, MailMessage, User};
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

async fn logged(
    hours: i64,
    direction: Direction,
    from: &str,
    to: &str,
    subject: &str,
    status: DeliveryStatus,
) -> laravel::Result<MailMessage> {
    let message = create!(MailMessage {
        queue_id: Some(format!("A{hours:011}")),
        received_at: hours_ago(hours),
        direction,
        sender: Some(from),
        subject: Some(subject),
        size: Some(2048),
    })
    .await?;
    create!(MailDelivery {
        mail_message_id: message.id,
        recipient: to,
        status,
        reply: Some("250 2.0.0 Ok"),
        attempts: 1,
        attempted_at: hours_ago(hours),
    })
    .await?;
    Ok(message)
}

async fn traffic() -> laravel::Result<()> {
    create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    create!(Domain::factory() { name: "harare-bakehouse.com" }).await?;
    logged(
        1,
        Direction::Incoming,
        "cfo@zimfin.co.zw",
        "rudo@kopje-dental.co.zw",
        "Q1 budget review",
        DeliveryStatus::Sent,
    )
    .await?;
    logged(
        2,
        Direction::Outgoing,
        "hello@harare-bakehouse.com",
        "rumbi@gmial.com",
        "We got your message",
        DeliveryStatus::Bounced,
    )
    .await?;
    logged(
        3,
        Direction::Incoming,
        "promo@cheap-meds.top",
        "rudo@kopje-dental.co.zw",
        "=HYPERLINK(\"x\")",
        DeliveryStatus::Rejected,
    )
    .await?;
    logged(
        72,
        Direction::Outgoing,
        "rudo@kopje-dental.co.zw",
        "farai@outlook.com",
        "Old news",
        DeliveryStatus::Sent,
    )
    .await?;
    Ok(())
}

#[laravel::test]
async fn the_log_lists_recent_mail_newest_first(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    traffic().await?;

    app.get("/logs")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Logs/Index")
        .has_count("rows", 3)
        .equals("total", 3)
        .equals("rows.0.subject", "Q1 budget review")
        .equals("rows.0.status", "delivered")
        .equals("rows.1.status", "bounced")
        .equals("rows.2.status", "rejected");

    Ok(())
}

#[laravel::test]
async fn filters_narrow_the_log(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    traffic().await?;
    let page = |url: &'static str| app.get(url).acting_as(&admin);

    page("/logs?period=7d").await.assert_inertia().has_count("rows", 4);
    page("/logs?period=7d&direction=outgoing")
        .await
        .assert_inertia()
        .has_count("rows", 2);
    page("/logs?status=bounced").await.assert_inertia().has_count("rows", 1);
    page("/logs?q=BUDGET").await.assert_inertia().has_count("rows", 1);
    page("/logs?domain=harare-bakehouse.com")
        .await
        .assert_inertia()
        .has_count("rows", 1)
        .equals("rows.0.from", "hello@harare-bakehouse.com");
    // A stale bookmark keeps working: unknown values fall back to the defaults.
    page("/logs?period=1y&status=lost")
        .await
        .assert_inertia()
        .has_count("rows", 3);

    Ok(())
}

#[laravel::test]
async fn owners_see_only_mail_for_their_domains(app: Application) -> laravel::Result<()> {
    traffic().await?;
    let own = Domain::query()
        .filter(Domain::name.eq("harare-bakehouse.com"))
        .first_or_fail()
        .await?;
    let owner = User::factory().has(User::domains, &own).create().await?;

    app.get("/logs?period=30d")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .has_count("rows", 1)
        .equals("rows.0.to", "rumbi@gmial.com");
    // Asking for someone else's domain doesn't widen the view.
    app.get("/logs?period=30d&domain=kopje-dental.co.zw")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .has_count("rows", 1);

    let nobody = User::factory().create().await?;
    app.get("/logs")
        .acting_as(&nobody)
        .await
        .assert_inertia()
        .has_count("rows", 0);

    Ok(())
}

#[laravel::test]
async fn the_export_is_a_csv_of_the_same_filters(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    traffic().await?;

    app.get("/logs/export?status=rejected")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_download("mail-log.csv")
        .assert_see("promo@cheap-meds.top")
        // A subject that looks like a formula is defused for spreadsheets.
        .assert_see("\"'=HYPERLINK(\"\"x\"\")\"")
        .assert_dont_see("Q1 budget review");

    Ok(())
}
