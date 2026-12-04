use app::calendars::SealedPassword;
use app::jobs::{MailServerJob, SetUpCalendars};
use app::mailserver::crypt::Password;
use app::models::{Domain, JobRun, JobRunStatus, User};
use laravel::http::client::{self, Request};
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;

const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
const PASSWORD: &str = "granite-otter-violin-mbira-sunrise";
const ADDRESS: &str = "rudo@kopje-dental.co.zw";

fn with_radicale() -> Application {
    app::testing::configure()
        .with_env("RADICALE_URL", "http://radicale.test:5232/")
        .create()
}

async fn job() -> laravel::Result<SetUpCalendars> {
    let admin = User::factory().create().await?;
    let run = create!(JobRun {
        operation: "set_up_calendars",
        subject: ADDRESS,
        actor_id: Some(admin.id)
    })
    .await?;
    Ok(SetUpCalendars {
        run,
        address: ADDRESS.parse()?,
        password: SealedPassword::seal(&Password::new(PASSWORD))?,
    })
}

#[laravel::test(app = with_radicale)]
async fn the_new_user_gets_a_calendar_and_an_address_book(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("radicale.test*", 201);

    app.job(job().await?).await.assert_succeeded();

    http.assert_sent(|request: &Request| {
        request.method().as_str() == "MKCALENDAR"
            && request.url() == "http://radicale.test:5232/rudo@kopje-dental.co.zw/personal/"
            && request
                .header("authorization")
                .is_some_and(|value| value.starts_with("Basic "))
    });
    http.assert_sent(|request: &Request| {
        request.method().as_str() == "MKCOL" && request.url().ends_with("/rudo@kopje-dental.co.zw/contacts/")
    });
    assert_eq!(JobRun::query().first_or_fail().await?.status, JobRunStatus::Done);

    Ok(())
}

#[laravel::test(app = with_radicale)]
async fn collections_that_already_exist_are_fine(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("radicale.test*", 409);

    app.job(job().await?).await.assert_succeeded();

    Ok(())
}

#[laravel::test(app = with_radicale)]
async fn a_login_the_mail_server_has_not_loaded_yet_is_retried(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("radicale.test*", 401);

    app.job(job().await?).await.assert_failed();

    // Not marked failed until the last try runs out.
    assert_eq!(JobRun::query().first_or_fail().await?.status, JobRunStatus::Applying);

    Ok(())
}

#[laravel::test]
async fn without_radicale_configured_the_job_fails_clearly(app: Application) -> laravel::Result<()> {
    let http = client::fake();

    app.job(job().await?).await.assert_failed();

    http.assert_sent_count(0);

    Ok(())
}

#[laravel::test]
async fn a_new_mailbox_queues_its_calendars_with_the_password_sealed(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = User::factory().admin().with_two_factor(SECRET, &[]).create().await?;
    create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;

    app.post("/mailboxes")
        .acting_as(&admin)
        .from("/mailboxes")
        .form([
            ("local_part", "rudo"),
            ("domain", "kopje-dental.co.zw"),
            ("password", PASSWORD),
            ("quota_gb", "1"),
        ])
        .await
        .assert_redirect_to("/mailboxes");

    queue.assert_pushed::<MailServerJob>();
    queue.assert_pushed_where::<SetUpCalendars>(|job| {
        job.address.as_str() == ADDRESS
            && !format!("{job:?}").contains(PASSWORD)
            && job.password.open().is_ok_and(|password| password.expose() == PASSWORD)
    });

    Ok(())
}
