mod support;

use std::path::PathBuf;

use app::jobs::{BuildExport, ExpireExports};
use app::models::{AuditAction, AuditLog, Domain, ExportStatus, MailExport, Mailbox, User};
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::prelude::*;

const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
const FARAI: &str = "farai@nyamhunga-consulting.com";

fn root(test: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("exports").join(test)
}

/// Farai's Maildir with an Inbox of two messages and a Sent folder of one, and Radicale's
/// folder with a Personal calendar.
fn app_for(test: &str, with_dashboard_mailbox: bool) -> Application {
    let root = root(test);
    let _ = std::fs::remove_dir_all(&root);
    let mail = root.join("mail/nyamhunga-consulting.com/farai");
    let write = |path: PathBuf, body: &str| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    };
    write(
        mail.join("cur/1796000000.M1P1.mail:2,S"),
        "Return-Path: <cfo@zimfin.co.zw>\nFrom: cfo@zimfin.co.zw\nSubject: Budget\n\nFrom the top.\n",
    );
    write(
        mail.join("new/1796100000.M2P1.mail"),
        "From: ana@zimfin.co.zw\nSubject: Hi\n\nHello\n",
    );
    write(
        mail.join(".Sent/cur/1796050000.M3P1.mail:2,S"),
        "Subject: Re: Budget\n\nYes\n",
    );
    let personal = root
        .join("radicale/collections/collection-root")
        .join(FARAI)
        .join("personal");
    write(personal.join(".Radicale.props"), r#"{"tag": "VCALENDAR"}"#);
    write(
        personal.join("a.ics"),
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:a@x\r\nSUMMARY:Board\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
    );

    let port = support::fake_smtp(root.join("smtp.log"));
    let mut app = app::testing::configure()
        .with_env("MAIL_DATA_DIR", root.join("mail").display().to_string())
        .with_env("EXPORTS_DIR", root.join("exports").display().to_string())
        .with_env("RADICALE_DIR", root.join("radicale").display().to_string())
        .with_env("MAILSERVER_SUBMISSION_PORT", port.to_string())
        .with_env("MAILSERVER_SUBMISSION_HOST", "127.0.0.1")
        .with_env("MAILSERVER_SUBMISSION_TLS", "false");
    if with_dashboard_mailbox {
        app = app
            .with_env("DASHBOARD_MAIL_LOGIN", "dashboard@chiteshe.co.zw")
            .with_env("DASHBOARD_MAIL_PASSWORD", "fake-smtp-accepts-anything");
    }
    app.create()
}

fn start_app() -> Application {
    app_for("start", true)
}

fn forbidden_app() -> Application {
    app_for("forbidden", true)
}

fn build_app() -> Application {
    app_for("build", true)
}

fn untold_app() -> Application {
    app_for("untold", false)
}

fn download_app() -> Application {
    app_for("download", true)
}

fn expire_app() -> Application {
    app_for("expire", true)
}

async fn admin() -> laravel::Result<User> {
    User::factory().admin().with_two_factor(SECRET, &[]).create().await
}

async fn farai() -> laravel::Result<Mailbox> {
    let domain = create!(Domain::factory() { name: "nyamhunga-consulting.com" }).await?;
    create!(Mailbox {
        domain_id: domain.id,
        local_part: "farai",
        address: FARAI,
        quota_gb: 5
    })
    .await
}

fn files(dir: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(dir).map_or_else(
        |_| Vec::new(),
        |entries| {
            entries
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        },
    )
}

#[derive(serde::Serialize)]
struct NewExport<'a> {
    format: &'a str,
    folders: &'a [&'a str],
    range: &'a str,
    calendars: bool,
    contacts: bool,
}

const INBOX_AND_SENT: NewExport<'static> = NewExport {
    format: "mbox",
    folders: &["INBOX", ".Sent"],
    range: "all",
    calendars: true,
    contacts: false,
};

#[laravel::test(app = start_app)]
async fn the_dialog_lists_folders_and_starting_is_audited(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = admin().await?;
    farai().await?;

    let form = app
        .get(format!("/mailboxes/{FARAI}/exports/create"))
        .acting_as(&admin)
        .await;
    form.assert_ok();
    let json = form.json();
    assert_eq!(json["problem"], serde_json::Value::Null);
    assert_eq!(json["folders"][0]["name"], "Inbox");
    assert_eq!(json["folders"][0]["messages"], 2);
    assert_eq!(json["folders"][1]["id"], ".Sent");

    app.post(format!("/mailboxes/{FARAI}/exports"))
        .acting_as(&admin)
        .from("/mailboxes")
        .json(NewExport {
            folders: &["INBOX", "../../../etc"],
            ..INBOX_AND_SENT
        })
        .await
        .assert_invalid(&["folders"]);
    app.post(format!("/mailboxes/{FARAI}/exports"))
        .acting_as(&admin)
        .from("/mailboxes")
        .json(NewExport {
            range: "last_year",
            ..INBOX_AND_SENT
        })
        .await
        .assert_redirect_to("/mailboxes");

    let export = MailExport::query().first_or_fail().await?;
    assert_eq!(export.status, ExportStatus::Queued);
    // Regression: a range in days once panicked when taken from a timestamp.
    let since = export.since.expect("a year back");
    assert!(laravel::now().timestamp().as_second() - since.as_second() >= 364 * 24 * 60 * 60);
    assert_eq!(export.folders.0, ["INBOX", ".Sent"]);
    assert_eq!(export.actor_id, Some(admin.id));
    queue.assert_pushed_where::<BuildExport>(|job| job.export_id == export.id);
    let audit = AuditLog::query().first_or_fail().await?;
    assert_eq!(
        (audit.action, audit.subject.as_str()),
        (AuditAction::MailExported, FARAI)
    );

    app.get("/mailboxes")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("exports.0.status", "queued");
    Ok(())
}

#[laravel::test(app = forbidden_app)]
async fn an_owner_of_another_domain_cannot_export(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    farai().await?;
    let elsewhere = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    let owner = User::factory()
        .has(User::domains, &elsewhere)
        .with_two_factor(SECRET, &[])
        .create()
        .await?;

    app.get(format!("/mailboxes/{FARAI}/exports/create"))
        .acting_as(&owner)
        .await
        .assert_forbidden();
    app.post(format!("/mailboxes/{FARAI}/exports"))
        .acting_as(&owner)
        .json(INBOX_AND_SENT)
        .await
        .assert_forbidden();
    assert_eq!(MailExport::query().count().await?, 0);
    Ok(())
}

async fn queued(mailbox: &Mailbox, actor: &User) -> laravel::Result<MailExport> {
    create!(MailExport {
        mailbox_id: Some(mailbox.id),
        domain_id: Some(mailbox.domain_id),
        address: FARAI,
        actor_id: Some(actor.id),
        format: app::models::ExportFormat::Mbox,
        folders: laravel::db::Json(vec!["INBOX".to_owned(), ".Sent".to_owned()]),
        since: None::<laravel::time::Timestamp>,
        calendars: true,
        status: ExportStatus::Queued,
    })
    .await
}

#[laravel::test(app = build_app)]
async fn the_owner_is_told_then_the_file_is_built(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    let mailbox = farai().await?;
    let export = queued(&mailbox, &admin).await?;

    app.job(BuildExport { export_id: export.id }).await.assert_succeeded();

    let built = MailExport::query().first_or_fail().await?;
    assert_eq!(built.status, ExportStatus::Ready, "{:?}", built.error);
    assert_eq!(built.percent, 100);
    assert_eq!(built.contents.as_deref(), Some("3 messages, 1 calendar"));
    assert!(built.expires_at.is_some());
    let name = built.file_name.clone().unwrap();
    assert!(
        name.starts_with("farai_at_nyamhunga-consulting.com-")
            && std::path::Path::new(&name).extension().is_some_and(|ext| ext == "zip")
    );
    let file = root("build").join("exports").join(&name);
    assert_eq!(
        std::fs::metadata(&file)?.len(),
        u64::try_from(built.bytes.unwrap()).unwrap()
    );
    assert_eq!(built.sha256.as_deref().map(str::len), Some(64));

    let sent = std::fs::read_to_string(root("build").join("smtp.log"))?;
    assert!(sent.contains(&format!("RCPT TO:<{FARAI}>")));
    assert!(sent.contains("Subject: A copy of the mail in farai@nyamhunga-consulting.com was exported"));
    Ok(())
}

#[laravel::test(app = untold_app)]
async fn without_a_way_to_tell_the_owner_nothing_is_exported(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    let mailbox = farai().await?;
    let export = queued(&mailbox, &admin).await?;

    app.job(BuildExport { export_id: export.id }).await.assert_succeeded();

    let failed = MailExport::query().first_or_fail().await?;
    assert_eq!(failed.status, ExportStatus::Failed);
    assert!(failed.error.unwrap().contains("DASHBOARD_MAIL_LOGIN"));
    assert_eq!(files(&root("untold").join("exports")), Vec::<String>::new());
    Ok(())
}

#[laravel::test(app = download_app)]
async fn the_file_downloads_once_then_is_gone(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    let mailbox = farai().await?;
    let export = queued(&mailbox, &admin).await?;
    app.job(BuildExport { export_id: export.id }).await.assert_succeeded();
    let url = format!("/exports/{}/download", export.id);

    let stranger = User::factory().with_two_factor(SECRET, &[]).create().await?;
    app.get(&url).acting_as(&stranger).await.assert_forbidden();

    let download = app.get(&url).acting_as(&admin).await;
    download.assert_ok();
    download.assert_header_contains("content-disposition", "farai_at_nyamhunga-consulting.com-");
    let done = MailExport::query().first_or_fail().await?;
    assert_eq!(done.status, ExportStatus::Downloaded);
    assert!(done.downloaded_at.is_some());
    assert_eq!(
        files(&root("download").join("exports")),
        Vec::<String>::new(),
        "deleted once sent"
    );

    app.get(&url).acting_as(&admin).await.assert_status(410);
    Ok(())
}

#[laravel::test(app = expire_app)]
async fn an_unclaimed_file_expires_after_a_day(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    let mailbox = farai().await?;
    let export = queued(&mailbox, &admin).await?;
    app.job(BuildExport { export_id: export.id }).await.assert_succeeded();

    app.job(ExpireExports).await.assert_succeeded();
    assert_eq!(MailExport::query().first_or_fail().await?.status, ExportStatus::Ready);

    let mut ready = MailExport::query().first_or_fail().await?;
    update!(ready {
        expires_at: Some(laravel::now().timestamp() - 1.minutes())
    })
    .await?;
    app.get(format!("/exports/{}/download", export.id))
        .acting_as(&admin)
        .await
        .assert_status(410);
    app.job(ExpireExports).await.assert_succeeded();
    assert_eq!(MailExport::query().first_or_fail().await?.status, ExportStatus::Expired);
    assert_eq!(files(&root("expire").join("exports")), Vec::<String>::new());
    Ok(())
}
