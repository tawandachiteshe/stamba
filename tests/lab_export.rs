//! Exports a real lab mailbox (`compose.lab.yml`): reads its Maildir and tells the owner through
//! the lab's submission port. Skipped by default; run while the lab is up with
//! `LAB_NOTICE_LOGIN=… LAB_NOTICE_PASSWORD=… LAB_EXPORT_MAILBOX=… cargo test --test lab_export -- --ignored`,
//! naming a lab account to send notices from and a lab mailbox that has mail.

use app::jobs::BuildExport;
use app::models::{Domain, ExportFormat, ExportStatus, MailExport, Mailbox, User};
use laravel::model::create;
use laravel::testing::prelude::*;

fn var(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("set {name}"))
}

fn lab_app() -> Application {
    let root = env!("CARGO_MANIFEST_DIR");
    app::testing::configure()
        .with_env("MAIL_DATA_DIR", format!("{root}/lab/dms/mail-data"))
        .with_env("EXPORTS_DIR", format!("{}/lab-export", env!("CARGO_TARGET_TMPDIR")))
        .with_env("MAILSERVER_SUBMISSION_HOST", "127.0.0.1")
        .with_env("MAILSERVER_SUBMISSION_PORT", "1587")
        .with_env("MAILSERVER_SUBMISSION_TLS", "false")
        .with_env("DASHBOARD_MAIL_LOGIN", var("LAB_NOTICE_LOGIN"))
        .with_env("DASHBOARD_MAIL_PASSWORD", var("LAB_NOTICE_PASSWORD"))
        .create()
}

#[laravel::test(app = lab_app)]
#[ignore = "needs the lab mail server"]
async fn exports_a_lab_mailbox_and_tells_its_owner(app: Application) -> laravel::Result<()> {
    let address = var("LAB_EXPORT_MAILBOX");
    let (local, domain_name) = address.split_once('@').unwrap();
    let admin = User::factory().admin().create().await?;
    let domain = create!(Domain::factory() { name: domain_name }).await?;
    let mailbox = create!(Mailbox {
        domain_id: domain.id,
        local_part: local,
        address: address.as_str(),
        quota_gb: 1
    })
    .await?;
    let export = create!(MailExport {
        mailbox_id: Some(mailbox.id),
        domain_id: Some(domain.id),
        address: address.as_str(),
        actor_id: Some(admin.id),
        format: ExportFormat::Mbox,
        folders: laravel::db::Json(vec!["INBOX".to_owned()]),
        since: None::<laravel::time::Timestamp>,
        status: ExportStatus::Queued,
    })
    .await?;

    app.job(BuildExport { export_id: export.id }).await.assert_succeeded();

    let built = MailExport::query().first_or_fail().await?;
    assert_eq!(built.status, ExportStatus::Ready, "{:?}", built.error);
    println!(
        "{} {} bytes, {}, sha256 {}",
        built.file_name.unwrap_or_default(),
        built.bytes.unwrap_or_default(),
        built.contents.unwrap_or_default(),
        built.sha256.unwrap_or_default()
    );
    Ok(())
}
