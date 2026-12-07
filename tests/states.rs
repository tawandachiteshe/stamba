use app::models::{ExportFormat, ExportStatus, JobRun, JobRunStatus, MailExport, User};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;

const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";

/// As in production: failures get the Error page, not the debug page.
fn production_app() -> Application {
    app::testing::configure().with_env("APP_DEBUG", "false").create()
}

async fn admin() -> laravel::Result<User> {
    User::factory().admin().with_two_factor(SECRET, &[]).create().await
}

#[laravel::test(app = production_app)]
async fn a_failing_page_names_the_cause_and_the_request(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    // Ready, but its file is gone, as when EXPORTS_DIR isn't shared between web and workers.
    let export = create!(MailExport {
        address: "farai@kopje-dental.co.zw",
        actor_id: Some(admin.id),
        format: ExportFormat::Mbox,
        folders: db::Json(vec!["INBOX".to_owned()]),
        since: None::<laravel::time::Timestamp>,
        status: ExportStatus::Ready,
        file_name: Some("never-written.zip"),
        expires_at: Some(laravel::now().plus(1.hours()).timestamp()),
    })
    .await?;
    let url = format!("/exports/{}/download", export.id);

    let page = app.get(url.as_str()).acting_as(&admin).await;
    page.assert_status(500);
    let request_id = page.header("x-request-id").expect("every response has one").to_owned();
    page.assert_inertia()
        .component("Error")
        .equals("error.kind", "file_missing")
        .equals("error.message", "A shared file or folder is missing")
        .equals("error.requestId", request_id.as_str())
        .equals("error.detail", "the export file isn't in EXPORTS_DIR on the web server");
    let still = MailExport::query().first_or_fail().await?;
    assert_eq!(
        still.status,
        ExportStatus::Ready,
        "left to download once the volume is shared"
    );

    app.get(url.as_str())
        .acting_as(&admin)
        .header("accept", "application/json")
        .await
        .assert_status(500)
        .assert_json_path("message", "Server Error");
    Ok(())
}

#[laravel::test(app = production_app)]
async fn a_missing_page_is_still_a_plain_404(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    app.get("/no-such-page")
        .acting_as(&admin)
        .await
        .assert_status(404)
        .assert_inertia()
        .component("Error")
        .equals("error.status", 404);
    Ok(())
}

#[laravel::test]
async fn pages_list_the_changes_their_user_is_waiting_for(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    let owner = User::factory().with_two_factor(SECRET, &[]).create().await?;
    let mine = create!(JobRun {
        operation: "put_alias",
        subject: "info@kopje-dental.co.zw",
        actor_id: Some(admin.id),
    })
    .await?;
    create!(JobRun {
        operation: "put_alias",
        subject: "sales@kopje-dental.co.zw",
        actor_id: Some(owner.id),
    })
    .await?;
    // Calendars are set up minutes later, with retries: not a toast.
    create!(JobRun {
        operation: app::jobs::SET_UP_CALENDARS,
        subject: "info@kopje-dental.co.zw",
        actor_id: Some(admin.id),
    })
    .await?;

    app.get("/aliases")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has_count("pendingJobs", 1)
        .equals("pendingJobs.0", mine.id);

    let url = format!("/job-runs/{}", mine.id);
    app.get(url.as_str())
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_json_path("status", "queued");

    let mut failed = mine.clone();
    update!(failed {
        status: JobRunStatus::Failed,
        message: Some("Mail server didn't reload postfix-virtual.cf within 30 s"),
    })
    .await?;
    app.get(url.as_str())
        .acting_as(&admin)
        .await
        .assert_json_path("title", "Alias not saved")
        .assert_json_path("detail", "Mail server didn't reload postfix-virtual.cf within 30 s");
    app.get("/aliases")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has_count("pendingJobs", 0);

    app.get(url.as_str()).acting_as(&owner).await.assert_not_found();
    Ok(())
}
