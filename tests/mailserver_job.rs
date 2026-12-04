use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

use app::jobs::MailServerJob;
use app::mailserver::crypt::{Password, hash};
use app::mailserver::ops::MailOp;
use app::models::{JobRun, JobRunStatus, User};
use laravel::queue;
use laravel::testing::prelude::*;

/// Reload lines from the lab's `mail.log` (DMS 17.0.0).
const RELOAD_LINES: &str = "2026-12-04T10:18:18.461356+00:00 mail postfix/master[1054]: reload -- version 3.10.13, configuration /etc/postfix\n\
2026-12-04T10:18:18.490436+00:00 mail dovecot: master: Warning: SIGHUP received - reloading configuration\n";

/// A fresh fake DMS: config folder (with the access files setup creates) and log folder.
fn fake_dms(name: &str) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("dms").join(name);
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("config")).unwrap();
    fs::create_dir_all(root.join("logs")).unwrap();
    fs::write(root.join("config/postfix-send-access.cf"), "").unwrap();
    fs::write(root.join("config/postfix-receive-access.cf"), "").unwrap();
    fs::write(root.join("logs/mail.log"), RELOAD_LINES).unwrap();
    root
}

fn app_for(name: &str) -> Application {
    let root = fake_dms(name);
    app::testing::configure()
        .with_env(
            "MAILSERVER_CONFIG_DIR",
            root.join("config").to_string_lossy().into_owned(),
        )
        .with_env("MAIL_LOG_DIR", root.join("logs").to_string_lossy().into_owned())
        .with_env("MAILSERVER_APPLY_TIMEOUT", "2")
        .create()
}

fn root(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("dms").join(name)
}

/// Plays DMS: appends the reload lines a moment after the job starts waiting.
fn reload_soon(name: &str) {
    let log = root(name).join("logs/mail.log");
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(600));
        OpenOptions::new()
            .append(true)
            .open(log)
            .unwrap()
            .write_all(RELOAD_LINES.as_bytes())
            .unwrap();
    });
}

fn create_mailbox(address: &str) -> MailOp {
    MailOp::CreateMailbox {
        address: address.parse().unwrap(),
        hash: hash(&Password::new("long-enough-1")).unwrap(),
        quota: None,
    }
}

fn applied_app() -> Application {
    app_for("applied")
}

#[laravel::test(app = applied_app)]
async fn a_change_is_done_once_the_mail_server_reloads(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let queue = queue::fake();
    let run = MailServerJob::start(create_mailbox("alice@kopje-dental.co.zw"), &admin).await?;
    queue.assert_pushed_where::<MailServerJob>(|job| job.queue() == "mailserver" && job.run.id == run.id);
    assert_eq!(run.status, JobRunStatus::Queued);

    reload_soon("applied");
    app.job(MailServerJob {
        run: run.clone(),
        op: create_mailbox("alice@kopje-dental.co.zw"),
    })
    .await
    .assert_succeeded();

    let run = JobRun::find_or_fail(run.id).await?;
    assert_eq!(run.status, JobRunStatus::Done);
    assert_eq!(
        (run.operation.as_str(), run.subject.as_str()),
        ("create_mailbox", "alice@kopje-dental.co.zw")
    );
    let accounts = fs::read_to_string(root("applied").join("config/postfix-accounts.cf"))?;
    assert!(accounts.starts_with("alice@kopje-dental.co.zw|{SHA512-CRYPT}$6$"));

    Ok(())
}

fn silent_app() -> Application {
    app_for("silent")
}

#[laravel::test(app = silent_app)]
async fn a_change_the_mail_server_never_reloads_for_fails(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let queue = queue::fake();
    let run = MailServerJob::start(create_mailbox("bob@kopje-dental.co.zw"), &admin).await?;
    drop(queue);

    app.job(MailServerJob {
        run: run.clone(),
        op: create_mailbox("bob@kopje-dental.co.zw"),
    })
    .await
    .assert_failed();

    let run = JobRun::find_or_fail(run.id).await?;
    assert_eq!(run.status, JobRunStatus::Failed);
    assert_eq!(run.message.as_deref(), Some("the mail server did not reload within 2s"));

    Ok(())
}

fn refused_app() -> Application {
    app_for("refused")
}

#[laravel::test(app = refused_app)]
async fn a_refused_change_fails_with_a_reason_and_writes_nothing(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let queue = queue::fake();
    let op = MailOp::LockLogin {
        address: "ghost@chiteshe.co.zw".parse().unwrap(),
    };
    let run = MailServerJob::start(op.clone(), &admin).await?;
    drop(queue);

    app.job(MailServerJob { run: run.clone(), op }).await.assert_failed();

    let run = JobRun::find_or_fail(run.id).await?;
    assert_eq!(run.status, JobRunStatus::Failed);
    assert_eq!(run.message.as_deref(), Some("ghost@chiteshe.co.zw has no mailbox"));
    assert!(!root("refused").join("config/postfix-accounts.cf").exists());

    Ok(())
}

#[laravel::test]
async fn without_the_folders_configured_the_run_fails_clearly(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let queue = queue::fake();
    let op = create_mailbox("carol@chiteshe.co.zw");
    let run = MailServerJob::start(op.clone(), &admin).await?;
    drop(queue);

    app.job(MailServerJob { run: run.clone(), op }).await.assert_failed();

    let run = JobRun::find_or_fail(run.id).await?;
    assert!(
        run.message
            .unwrap_or_default()
            .starts_with("MAILSERVER_CONFIG_DIR is not set")
    );

    Ok(())
}
