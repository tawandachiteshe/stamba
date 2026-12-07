use std::path::PathBuf;

use app::models::{Domain, JobRun, JobRunStatus, Mailbox};
use laravel::model::create;
use laravel::testing::prelude::*;

const NIGEL: &str = "nigel@umbiro.com";
const RUDO: &str = "rudo@umbiro.com";

fn radicale() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("calendars-set-up")
}

fn imported_app() -> Application {
    let dir = radicale();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    app::testing::configure()
        .with_env("RADICALE_DIR", dir.display().to_string())
        .create()
}

fn props(who: &str, collection: &str) -> String {
    std::fs::read_to_string(
        radicale()
            .join("collections/collection-root")
            .join(who)
            .join(collection)
            .join(".Radicale.props"),
    )
    .unwrap_or_default()
}

async fn mailbox(domain: &Domain, address: &str) -> laravel::Result<Mailbox> {
    create!(Mailbox {
        domain_id: domain.id,
        local_part: address.split('@').next().unwrap(),
        address,
        quota_gb: 5
    })
    .await
}

#[laravel::test(app = imported_app)]
async fn imported_mailboxes_get_their_calendar_and_address_book(app: Application) -> laravel::Result<()> {
    let umbiro = create!(Domain::factory() { name: "umbiro.com" }).await?;
    mailbox(&umbiro, NIGEL).await?;
    mailbox(&umbiro, RUDO).await?;
    // Rudo set up a calendar app already, and renamed their calendar there.
    let rudo_personal = radicale()
        .join("collections/collection-root")
        .join(RUDO)
        .join("personal");
    std::fs::create_dir_all(&rudo_personal).unwrap();
    std::fs::write(rudo_personal.join(".Radicale.props"), r#"{"D:displayname": "Rudo's"}"#).unwrap();

    app.command("calendars:set-up")
        .await
        .assert_successful()
        .assert_output_contains("Personal and Contacts");

    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&props(NIGEL, "personal")).unwrap(),
        serde_json::json!({"D:displayname": "Personal", "tag": "VCALENDAR"}),
        "as Radicale writes it on MKCALENDAR"
    );
    assert!(props(NIGEL, "contacts").contains(r#""tag":"VADDRESSBOOK""#));
    assert_eq!(props(RUDO, "personal"), r#"{"D:displayname": "Rudo's"}"#, "left alone");
    assert!(props(RUDO, "contacts").contains("Contacts"));
    assert!(
        std::fs::read_to_string(radicale().join("rights"))?.contains("[principal]"),
        "Radicale needs the rights file to start"
    );
    let done = JobRun::query()
        .filter(JobRun::status.eq(JobRunStatus::Done))
        .count()
        .await?;
    assert_eq!(done, 2, "the Calendars page shows both as ready");

    app.command("calendars:set-up")
        .await
        .assert_successful()
        .assert_error_output_contains("already has");
    Ok(())
}
