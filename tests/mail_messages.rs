use std::path::PathBuf;

use app::jobs::{PruneMailLog, ReadMailLog};
use app::models::{DeliveryStatus, Direction, FailedLogin, MailDelivery, MailMessage};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;

/// Each test has its own folder: tests run at the same time.
fn log_dir(test: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("mail-messages")
        .join(test)
}

fn with_lab_logs() -> Application {
    app::testing::configure()
        .with_env("MAIL_LOG_DIR", log_dir("lab").display().to_string())
        .create()
}

fn with_retries_log() -> Application {
    app::testing::configure()
        .with_env("MAIL_LOG_DIR", log_dir("retries").display().to_string())
        .create()
}

/// The lines DMS wrote in the lab for a delivered message, an unknown recipient, a GTUBE spam
/// test, a bounce and a signed-in submission.
fn copy_lab_logs() {
    let dir = log_dir("lab");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    for name in ["mail.log", "rspamd.log"] {
        std::fs::copy(fixtures.join(name), dir.join(name)).unwrap();
    }
}

async fn message(queue_id: &str) -> laravel::Result<(MailMessage, Vec<MailDelivery>)> {
    let message = MailMessage::query()
        .filter(MailMessage::queue_id.eq(queue_id))
        .first_or_fail()
        .await?;
    let deliveries = MailDelivery::query()
        .filter(MailDelivery::mail_message_id.eq(message.id))
        .get()
        .await?;
    Ok((message, deliveries))
}

#[laravel::test(app = with_lab_logs)]
async fn each_message_becomes_one_row_with_its_deliveries(app: Application) -> laravel::Result<()> {
    copy_lab_logs();
    app.job(ReadMailLog).await.assert_succeeded();

    let (delivered, to) = message("CFBCD2C788D7").await?;
    assert_eq!(delivered.direction, Direction::Incoming);
    assert_eq!(delivered.sender.as_deref(), Some("fixture.sender@gmail.com"));
    assert_eq!(delivered.subject.as_deref(), Some("Fixture: quarterly report"));
    assert_eq!(delivered.size, Some(318));
    assert_eq!(
        delivered.spam_verdict.as_deref(),
        Some("no action, spam score 3.9 of 11")
    );
    assert_eq!(
        (to.len(), to[0].recipient.as_str(), to[0].status),
        (1, "carol@lab.test", DeliveryStatus::Sent)
    );

    let (spam, to) = message("A8EF92C788E4").await?;
    assert_eq!(spam.subject.as_deref(), Some("Fixture: spam"));
    assert_eq!(to[0].status, DeliveryStatus::Rejected);
    assert_eq!(to[0].reply.as_deref(), Some("5.7.1 Gtube pattern"));

    let (submitted, _) = message("12A382C6CCBE").await?;
    assert_eq!(submitted.direction, Direction::Outgoing);
    assert_eq!(submitted.sasl_username.as_deref(), Some("dan@shop.test"));
    assert_eq!(submitted.checks.as_deref(), Some("DKIM signed"));

    let (bounced, to) = message("06D412C78896").await?;
    assert_eq!(bounced.direction, Direction::Outgoing);
    assert_eq!(to[0].status, DeliveryStatus::Bounced);

    let refused = MailMessage::query()
        .filter(MailMessage::queue_id.is_null())
        .first_or_fail()
        .await?;
    let to = MailDelivery::query()
        .filter(MailDelivery::mail_message_id.eq(refused.id))
        .first_or_fail()
        .await?;
    assert_eq!(to.recipient, "nobody-here@lab.test");
    assert!(to.reply.as_deref().unwrap_or_default().starts_with("550 5.1.1"));

    let failed = FailedLogin::query().first_or_fail().await?;
    assert_eq!(failed.address, "calendar-check@lab.test");

    // Reading again adds nothing: the cursors are at the end of both files.
    let before = MailMessage::query().count().await?;
    app.job(ReadMailLog).await.assert_succeeded();
    assert_eq!(MailMessage::query().count().await?, before);

    Ok(())
}

#[laravel::test(app = with_retries_log)]
async fn repeated_attempts_update_one_delivery(app: Application) -> laravel::Result<()> {
    let dir = log_dir("retries");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let attempt = |at: &str, status: &str| {
        format!(
            "{at} mail postfix/smtp[1]: 4C1A2B3C4D5E: to=<farai@outlook.com>, relay=mx.outlook.com[52.101.68.20]:25, delay=1, delays=0/0/0/1, dsn=4.7.500, status={status} (451 4.7.500 Server busy)"
        )
    };
    let lines = [
        "2026-12-04T09:00:00+00:00 mail postfix/submission/smtpd[1]: 4C1A2B3C4D5E: client=unknown[10.0.0.1], sasl_method=PLAIN, sasl_username=rudo@kopje-dental.co.zw".to_owned(),
        attempt("2026-12-04T09:00:01+00:00", "deferred"),
        attempt("2026-12-04T09:10:01+00:00", "deferred"),
        attempt("2026-12-04T09:30:01+00:00", "sent"),
    ];
    std::fs::write(dir.join("mail.log"), lines.join("\n") + "\n").unwrap();

    app.job(ReadMailLog).await.assert_succeeded();

    let (_, to) = message("4C1A2B3C4D5E").await?;
    assert_eq!((to.len(), to[0].attempts, to[0].status), (1, 3, DeliveryStatus::Sent));

    Ok(())
}

#[laravel::test]
async fn rows_older_than_30_days_are_pruned(app: Application) -> laravel::Result<()> {
    let old: Timestamp = "2026-10-01T00:00:00Z".parse().unwrap();
    let now = laravel::now().timestamp();
    for at in [old, now] {
        create!(MailMessage {
            received_at: at,
            direction: Direction::Incoming
        })
        .await?;
        create!(FailedLogin {
            at,
            address: "x@y.z",
            protocol: "IMAP",
            attempts: 1
        })
        .await?;
    }

    app.job(PruneMailLog).await.assert_succeeded();

    assert_eq!(MailMessage::query().count().await?, 1);
    assert_eq!(FailedLogin::query().count().await?, 1);
    Ok(())
}
