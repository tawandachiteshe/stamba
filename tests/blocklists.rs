mod support;

use std::path::PathBuf;

use app::dns::blocklists;
use app::dns::lookup::Question;
use app::jobs::CheckBlocklists;
use app::models::{BlocklistCheck, User};
use laravel::testing::prelude::*;
use support::{FakeDns, swap_dns};

const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
const OURS_AT_SPAMHAUS: &str = "224.238.199.138.zen.spamhaus.org";

fn smtp_log() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("blocklists/smtp.log")
}

fn emailing_app() -> Application {
    let _ = std::fs::remove_dir_all(smtp_log().parent().unwrap());
    std::fs::create_dir_all(smtp_log().parent().unwrap()).unwrap();
    let port = support::fake_smtp(smtp_log());
    app::testing::configure()
        .with_env("MAILSERVER_PUBLIC_IP", "138.199.238.224")
        .with_env("MAILSERVER_SUBMISSION_PORT", port.to_string())
        .with_env("MAILSERVER_SUBMISSION_TLS", "false")
        .with_env("DASHBOARD_MAIL_LOGIN", "dashboard@chiteshe.co.zw")
        .with_env("DASHBOARD_MAIL_PASSWORD", "fake-smtp-accepts-anything")
        .create()
}

fn emails(about: &str) -> usize {
    std::fs::read_to_string(smtp_log())
        .unwrap_or_default()
        .lines()
        .filter(|line| line.starts_with("Subject:") && line.contains(about))
        .count()
}

#[laravel::test(app = emailing_app)]
async fn admins_hear_once_when_a_blacklist_adds_the_server_and_once_when_it_is_off(
    app: Application,
) -> laravel::Result<()> {
    let admin = User::factory().admin().with_two_factor(SECRET, &[]).create().await?;
    let dns = swap_dns(&app, FakeDns::default());
    for list in &blocklists::ALL {
        dns.publish(&format!("2.0.0.127.{}", list.zone), Question::A, &["127.0.0.2"]);
    }

    app.job(CheckBlocklists).await.assert_succeeded();
    assert_eq!(BlocklistCheck::query().count().await?, 6);
    assert_eq!(emails("blacklist"), 0, "clean is not news");

    dns.publish(OURS_AT_SPAMHAUS, Question::A, &["127.0.0.4"]);
    app.job(CheckBlocklists).await.assert_succeeded();
    app.job(CheckBlocklists).await.assert_succeeded();
    assert_eq!(emails("is on the Spamhaus blacklist"), 1);
    app.get("/settings/server")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("checks.2.label", "Blacklists")
        .equals("checks.2.status", "Listed");

    // Spamhaus refusing to answer is not the same as being off its list.
    dns.publish("2.0.0.127.zen.spamhaus.org", Question::A, &["127.255.255.254"]);
    dns.publish(OURS_AT_SPAMHAUS, Question::A, &[]);
    app.job(CheckBlocklists).await.assert_succeeded();
    assert_eq!(emails("is off the Spamhaus blacklist"), 0);

    dns.publish("2.0.0.127.zen.spamhaus.org", Question::A, &["127.0.0.2"]);
    app.job(CheckBlocklists).await.assert_succeeded();
    assert_eq!(emails("is off the Spamhaus blacklist"), 1);
    Ok(())
}

fn silent_app() -> Application {
    app::testing::configure()
        .with_env("MAILSERVER_PUBLIC_IP", "138.199.238.224")
        .create()
}

#[laravel::test(app = silent_app)]
async fn a_list_that_refuses_us_says_nothing(app: Application) -> laravel::Result<()> {
    let dns = swap_dns(&app, FakeDns::default());
    dns.publish("2.0.0.127.zen.spamhaus.org", Question::A, &["127.255.255.254"]);
    dns.publish(OURS_AT_SPAMHAUS, Question::A, &["127.255.255.254"]);

    app.job(CheckBlocklists).await.assert_succeeded();

    assert_eq!(BlocklistCheck::query().count().await?, 0);
    Ok(())
}
