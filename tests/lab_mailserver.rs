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
