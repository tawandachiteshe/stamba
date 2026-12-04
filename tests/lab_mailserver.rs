//! Runs real jobs against the lab mail server (`compose.lab.yml`). Skipped by default; run with
//! `cargo test --test lab_mailserver -- --ignored` while the lab is up.

use app::jobs::MailServerJob;
use app::mailserver::crypt::{Password, hash};
use app::mailserver::ops::MailOp;
use app::models::{JobRun, JobRunStatus, User};
use laravel::queue;
use laravel::testing::prelude::*;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

/// The lab's IMAP port on this machine.
const LAB_IMAP: &str = "127.0.0.1:1143";
const ADDRESS: &str = "job-check@lab.test";
const PASSWORD: &str = "job-check-password-1";

fn lab_app() -> Application {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/lab/dms");
    app::testing::configure()
        .with_env("MAILSERVER_CONFIG_DIR", format!("{root}/config"))
        .with_env("MAIL_LOG_DIR", format!("{root}/mail-logs"))
        .create()
}

/// `a1 LOGIN` over plain IMAP; the lab allows it on localhost.
async fn imap_login(address: &str, password: &str) -> std::io::Result<bool> {
    let stream = TcpStream::connect(LAB_IMAP).await?;
    let (read, mut write) = stream.into_split();
    let mut lines = BufReader::new(read).lines();
    lines.next_line().await?;
    write
        .write_all(format!("a1 LOGIN \"{address}\" \"{password}\"\r\n").as_bytes())
        .await?;
    while let Some(line) = lines.next_line().await? {
        if let Some(status) = line.strip_prefix("a1 ") {
            return Ok(status.starts_with("OK"));
        }
    }
    Ok(false)
}

async fn apply(app: &Application, admin: &User, op: MailOp) -> laravel::Result<JobRun> {
    let queue = queue::fake();
    let run = MailServerJob::start(op.clone(), admin).await?;
    drop(queue);
    app.job(MailServerJob { run: run.clone(), op }).await.assert_succeeded();
    JobRun::find_or_fail(run.id).await
}

#[laravel::test(app = lab_app)]
#[ignore = "needs the lab mail server: docker --context default compose -f compose.lab.yml up -d"]
async fn a_mailbox_created_by_a_job_can_log_in_until_it_is_deleted(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let address = ADDRESS.parse()?;

    let created = apply(
        &app,
        &admin,
        MailOp::CreateMailbox {
            address: ADDRESS.parse()?,
            hash: hash(&Password::new(PASSWORD))?,
            quota: None,
        },
    )
    .await?;
    assert_eq!(created.status, JobRunStatus::Done);
    assert!(imap_login(ADDRESS, PASSWORD).await?);

    apply(
        &app,
        &admin,
        MailOp::LockLogin {
            address: ADDRESS.parse()?,
        },
    )
    .await?;
    assert!(!imap_login(ADDRESS, PASSWORD).await?);

    apply(
        &app,
        &admin,
        MailOp::UnlockLogin {
            address: ADDRESS.parse()?,
        },
    )
    .await?;
    assert!(imap_login(ADDRESS, PASSWORD).await?);

    apply(&app, &admin, MailOp::DeleteMailbox { address }).await?;
    assert!(!imap_login(ADDRESS, PASSWORD).await?);

    Ok(())
}

fn lab_app_syncing() -> Application {
    lab_app()
}

#[laravel::test(app = lab_app_syncing)]
#[ignore = "needs the lab mail server: docker --context default compose -f compose.lab.yml up -d"]
async fn adding_a_domain_installs_its_signing_key(app: Application) -> laravel::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    const DOMAIN: &str = "stamba-check.test";
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/lab/dms/config");
    let key = format!("{root}/rspamd/dkim/{DOMAIN}-mail.private");
    let admin = User::factory()
        .admin()
        .with_two_factor("JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP", &[])
        .create()
        .await?;

    // Tests run queued jobs at once, so this writes to the lab and waits for DMS to reload.
    app.post("/domains")
        .acting_as(&admin)
        .form([("name", DOMAIN)])
        .await
        .assert_redirect_to(format!("/domains/{DOMAIN}/records"));

    let run = JobRun::query().first_or_fail().await?;
    assert_eq!(
        (run.operation.as_str(), run.status),
        ("put_dkim_key", JobRunStatus::Done)
    );
    let mode = std::fs::metadata(&key)?.permissions().mode() & 0o777;
    assert_eq!(mode, 0o640);
    let map = std::fs::read_to_string(format!("{root}/rspamd/dkim_selectors.map"))?;
    assert!(map.lines().any(|line| line == format!("{DOMAIN} mail")));

    // Leave the lab as it was.
    let remove = MailOp::RemoveDkimKey {
        domain: DOMAIN.parse()?,
        selector: "mail".parse()?,
    };
    apply(&app, &admin, remove).await?;
    assert!(!std::path::Path::new(&key).exists());

    Ok(())
}

fn lab_app_with_radicale() -> Application {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/lab/dms");
    app::testing::configure()
        .with_env("MAILSERVER_CONFIG_DIR", format!("{root}/config"))
        .with_env("MAIL_LOG_DIR", format!("{root}/mail-logs"))
        .with_env("RADICALE_URL", LAB_RADICALE)
        .create()
}

/// The lab's Radicale on this machine.
const LAB_RADICALE: &str = "http://127.0.0.1:5232";

async fn dav_status(method: &str, address: &str, password: &str, path: &str) -> laravel::Result<u16> {
    let method = laravel::http::Method::from_bytes(method.as_bytes()).expect("a valid method token");
    let response = laravel::http::client::request(method, format!("{LAB_RADICALE}/{address}/{path}"))
        .basic_auth(address, password)
        .header("Depth", "0")
        .await?;
    Ok(response.status().as_u16())
}

#[laravel::test(app = lab_app_with_radicale)]
#[ignore = "needs the lab mail server and Radicale: docker --context default compose -f compose.lab.yml up -d"]
async fn a_new_mailbox_signs_in_to_radicale_with_its_own_collections(app: Application) -> laravel::Result<()> {
    const MAILBOX: &str = "calendar-check@lab.test";
    let admin = User::factory()
        .admin()
        .with_two_factor("JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP", &[])
        .create()
        .await?;
    laravel::model::create!(app::models::Domain::factory() { name: "lab.test", quota_gb: 10 }).await?;

    // Tests run queued jobs at once: the account is written and loaded, then Radicale is called.
    app.post("/mailboxes")
        .acting_as(&admin)
        .from("/mailboxes")
        .form([
            ("local_part", "calendar-check"),
            ("domain", "lab.test"),
            ("password", PASSWORD),
            ("quota_gb", "1"),
        ])
        .await
        .assert_redirect_to("/mailboxes");

    let runs: Vec<(String, JobRunStatus)> = JobRun::query()
        .get()
        .await?
        .into_iter()
        .map(|run| (run.operation, run.status))
        .collect();
    assert_eq!(
        runs,
        [
            ("create_mailbox".to_owned(), JobRunStatus::Done),
            ("set_up_calendars".to_owned(), JobRunStatus::Done)
        ]
    );
    assert_eq!(dav_status("PROPFIND", MAILBOX, PASSWORD, "personal/").await?, 207);
    assert_eq!(dav_status("PROPFIND", MAILBOX, PASSWORD, "contacts/").await?, 207);
    assert_eq!(
        dav_status("PROPFIND", MAILBOX, "wrong-password-here", "personal/").await?,
        401
    );

    // Leave the lab as it was.
    for path in ["personal/", "contacts/", ""] {
        dav_status("DELETE", MAILBOX, PASSWORD, path).await?;
    }
    app.delete(format!("/mailboxes/{MAILBOX}"))
        .acting_as(&admin)
        .await
        .assert_redirect_to("/mailboxes");
    assert!(!imap_login(MAILBOX, PASSWORD).await?);

    Ok(())
}
