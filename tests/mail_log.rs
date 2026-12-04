use std::io::Write;
use std::path::PathBuf;

use app::jobs::ReadMailLog;
use app::models::{Domain, LogCursor, Mailbox};
use laravel::model::create;
use laravel::testing::prelude::*;

fn log_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("mail-log-test")
}

fn with_log() -> Application {
    app::testing::configure()
        .with_env("MAIL_LOG_DIR", log_dir().display().to_string())
        .create()
}

fn append(lines: &[&str]) {
    std::fs::create_dir_all(log_dir()).unwrap();
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_dir().join("mail.log"))
        .unwrap();
    for line in lines {
        writeln!(file, "{line}").unwrap();
    }
}

fn sign_in(at: &str, who: &str, ip: &str) -> String {
    format!(
        "{at} mail dovecot: imap-login: Logged in: user=<{who}>, method=PLAIN, rip={ip}, lip=172.19.0.2, mpid=1, session=<s>"
    )
}

#[laravel::test(app = with_log)]
async fn the_latest_sign_in_lands_on_the_mailbox(app: Application) -> laravel::Result<()> {
    let _ = std::fs::remove_dir_all(log_dir());
    let domain = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    create!(Mailbox {
        domain_id: domain.id,
        local_part: "rudo",
        address: "rudo@kopje-dental.co.zw",
        quota_gb: 1
    })
    .await?;

    append(&[
        &sign_in("2026-12-04T08:00:00+00:00", "rudo@kopje-dental.co.zw", "196.27.1.1"),
        &sign_in("2026-12-04T09:30:00+00:00", "Rudo@Kopje-Dental.co.zw", "196.27.1.2"),
        &sign_in("2026-12-04T10:00:00+00:00", "nobody@elsewhere.test", "10.0.0.1"),
        "2026-12-04T11:00:00+00:00 mail dovecot: imap-login: Login aborted: Connection closed (auth failed, 1 attempts in 2 secs) (auth_failed): user=<rudo@kopje-dental.co.zw>, method=PLAIN, rip=6.6.6.6, lip=172.19.0.2, session=<x>",
    ]);
    app.job(ReadMailLog).await.assert_succeeded();

    let rudo = Mailbox::query().first_or_fail().await?;
    assert_eq!(
        rudo.last_login_at.map(|at| at.to_string()).as_deref(),
        Some("2026-12-04T09:30:00Z")
    );
    assert_eq!(rudo.last_client.as_deref(), Some("IMAP from 196.27.1.2"));

    // The next run reads only what was added since.
    append(&[&sign_in(
        "2026-12-04T12:00:00+00:00",
        "rudo@kopje-dental.co.zw",
        "196.27.1.3",
    )]);
    app.job(ReadMailLog).await.assert_succeeded();
    let rudo = Mailbox::query().first_or_fail().await?;
    assert_eq!(rudo.last_client.as_deref(), Some("IMAP from 196.27.1.3"));
    assert!(LogCursor::position("mail.log").await?.is_some());

    Ok(())
}

#[laravel::test]
async fn without_the_log_mounted_there_is_nothing_to_do(app: Application) -> laravel::Result<()> {
    app.job(ReadMailLog).await.assert_succeeded();
    assert!(LogCursor::position("mail.log").await?.is_none());

    Ok(())
}
