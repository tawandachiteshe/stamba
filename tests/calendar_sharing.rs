use std::path::{Path, PathBuf};

use app::jobs::MailServerJob;
use app::models::{
    AuditAction, AuditLog, CalendarShare, Domain, JobRun, JobRunStatus, Mailbox, SharePermission, SharedCalendar, User,
};
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;
use serde::Serialize;

const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
const OWNER: &str = "tawanda@chiteshe.co.zw";
const FARAI: &str = "farai@nyamhunga-consulting.com";

fn radicale(test: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("calendar-sharing")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn app_with(test: &str) -> Application {
    app::testing::configure()
        .with_env("RADICALE_DIR", radicale(test).display().to_string())
        .create()
}

fn sharing_app() -> Application {
    app_with("sharing")
}

fn taken_app() -> Application {
    app_with("taken")
}

fn deleted_app() -> Application {
    app_with("deleted")
}

fn page_app() -> Application {
    app_with("page")
}

fn dir(test: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("calendar-sharing")
        .join(test)
}

fn link(test: &str, who: &str, calendar: &SharedCalendar) -> PathBuf {
    dir(test)
        .join("collections/collection-root")
        .join(who)
        .join(format!("shared-{}", calendar.id))
}

fn rights(test: &str) -> String {
    std::fs::read_to_string(dir(test).join("rights")).unwrap_or_default()
}

#[derive(Serialize)]
struct NewCalendar<'a> {
    name: &'a str,
    owner: &'a str,
    people: &'a [&'a str],
    permission: SharePermission,
}

#[derive(Serialize)]
struct Permission {
    permission: SharePermission,
}

async fn admin() -> laravel::Result<User> {
    User::factory().admin().with_two_factor(SECRET, &[]).create().await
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

/// Two domains with one mailbox each.
async fn two_mailboxes() -> laravel::Result<(Domain, Domain)> {
    let chiteshe = create!(Domain::factory() { name: "chiteshe.co.zw" }).await?;
    let nyamhunga = create!(Domain::factory() { name: "nyamhunga-consulting.com" }).await?;
    mailbox(&chiteshe, OWNER).await?;
    mailbox(&nyamhunga, FARAI).await?;
    Ok((chiteshe, nyamhunga))
}

#[laravel::test(app = sharing_app)]
async fn sharing_a_calendar_writes_radicale_and_unsharing_keeps_the_events(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    two_mailboxes().await?;

    app.post("/calendars/shared")
        .acting_as(&admin)
        .json(NewCalendar {
            name: "Team",
            owner: OWNER,
            people: &[FARAI],
            permission: SharePermission::Edit,
        })
        .from("/calendars")
        .await
        .assert_redirect_to("/calendars");

    let calendar = SharedCalendar::query().first_or_fail().await?;
    assert_eq!(calendar.path, "team");
    let folder = dir("sharing")
        .join("collections/collection-root")
        .join(OWNER)
        .join("team");
    assert!(
        folder.join(".Radicale.props").exists(),
        "the calendar exists in Radicale"
    );
    assert_eq!(
        std::fs::canonicalize(link("sharing", FARAI, &calendar))?,
        std::fs::canonicalize(&folder)?
    );
    assert!(rights("sharing").contains(&format!(
        "collection: farai@nyamhunga-consulting\\.com/shared-{}\npermissions: rw\n",
        calendar.id
    )));
    let run = JobRun::query().order_by(JobRun::id.desc()).first_or_fail().await?;
    assert_eq!(run.status, JobRunStatus::Done);

    let share = CalendarShare::query().first_or_fail().await?;
    app.put(format!("/calendars/shared/{}/shares/{}", calendar.id, share.id))
        .acting_as(&admin)
        .json(Permission {
            permission: SharePermission::View,
        })
        .await
        .assert_redirect();
    assert!(rights("sharing").contains(&format!("/shared-{}\npermissions: r\n", calendar.id)));

    app.delete(format!("/calendars/shared/{}/shares/{}", calendar.id, share.id))
        .acting_as(&admin)
        .await
        .assert_redirect();
    assert!(!link("sharing", FARAI, &calendar).exists());
    assert!(!rights("sharing").contains("[share-"));

    std::fs::write(folder.join("standup.ics"), "BEGIN:VCALENDAR")?;
    app.delete(format!("/calendars/shared/{}", calendar.id))
        .acting_as(&admin)
        .await
        .assert_redirect();
    assert_eq!(SharedCalendar::query().count().await?, 0);
    assert!(folder.join("standup.ics").exists(), "the owner keeps the calendar");

    let audited = AuditLog::query()
        .filter(AuditLog::action.eq(AuditAction::CalendarShareChanged))
        .count()
        .await?;
    assert_eq!(audited, 3, "added, changed and removed");
    Ok(())
}

#[laravel::test(app = taken_app)]
async fn a_folder_the_owner_already_has_is_not_reused(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    two_mailboxes().await?;
    let theirs = dir("taken")
        .join("collections/collection-root")
        .join(OWNER)
        .join("team");
    std::fs::create_dir_all(&theirs)?;

    app.post("/calendars/shared")
        .acting_as(&admin)
        .json(NewCalendar {
            name: "Team",
            owner: OWNER,
            people: &[],
            permission: SharePermission::View,
        })
        .await
        .assert_redirect();
    assert_eq!(SharedCalendar::query().first_or_fail().await?.path, "team-2");
    assert!(
        std::fs::read_dir(&theirs)?.next().is_none(),
        "their own calendar is untouched"
    );

    app.post("/calendars/shared")
        .acting_as(&admin)
        .json(NewCalendar {
            name: "Personal",
            owner: OWNER,
            people: &[],
            permission: SharePermission::View,
        })
        .await
        .assert_invalid(&["name"]);
    Ok(())
}

#[laravel::test]
async fn a_domain_owner_shares_only_between_their_own_mailboxes(app: Application) -> laravel::Result<()> {
    let (chiteshe, _) = two_mailboxes().await?;
    let owner = User::factory()
        .has(User::domains, &chiteshe)
        .with_two_factor(SECRET, &[])
        .create()
        .await?;
    mailbox(&chiteshe, "mum@chiteshe.co.zw").await?;

    app.post("/calendars/shared")
        .acting_as(&owner)
        .json(NewCalendar {
            name: "Family",
            owner: FARAI,
            people: &["mum@chiteshe.co.zw"],
            permission: SharePermission::View,
        })
        .await
        .assert_invalid(&["owner"]);
    app.post("/calendars/shared")
        .acting_as(&owner)
        .json(NewCalendar {
            name: "Family",
            owner: OWNER,
            people: &[FARAI],
            permission: SharePermission::View,
        })
        .await
        .assert_invalid(&["people"]);

    let farai = Mailbox::query()
        .filter(Mailbox::address.eq(FARAI))
        .first_or_fail()
        .await?;
    let theirs = create!(SharedCalendar {
        mailbox_id: farai.id,
        name: "Clients",
        path: "clients"
    })
    .await?;
    app.delete(format!("/calendars/shared/{}", theirs.id))
        .acting_as(&owner)
        .await
        .assert_forbidden();
    assert_eq!(SharedCalendar::query().count().await?, 1);
    Ok(())
}

#[laravel::test(app = page_app)]
async fn the_page_lists_shared_calendars_and_what_each_person_sees(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    two_mailboxes().await?;
    app.post("/calendars/shared")
        .acting_as(&admin)
        .json(NewCalendar {
            name: "Team",
            owner: OWNER,
            people: &[FARAI],
            permission: SharePermission::Edit,
        })
        .await
        .assert_redirect();
    let folder: &Path = &dir("page").join("collections/collection-root").join(OWNER).join("team");
    std::fs::write(folder.join("standup.ics"), "BEGIN:VCALENDAR")?;

    app.get("/calendars")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Calendars/Index")
        .equals("sharedCalendars.0.path", "/tawanda@chiteshe.co.zw/team/")
        .equals("sharedCalendars.0.events", 1)
        .equals("sharedCalendars.0.shares.0.address", FARAI)
        .equals("sharedCalendars.0.shares.0.permission", "edit")
        .equals("sharing.state", "ready");
    Ok(())
}

#[laravel::test(app = deleted_app)]
async fn deleting_the_owner_takes_their_calendars_out_of_radicale(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    two_mailboxes().await?;
    app.post("/calendars/shared")
        .acting_as(&admin)
        .json(NewCalendar {
            name: "Team",
            owner: OWNER,
            people: &[FARAI],
            permission: SharePermission::View,
        })
        .from("/calendars")
        .await
        .assert_redirect_to("/calendars");
    let calendar = SharedCalendar::query().first_or_fail().await?;
    assert!(link("deleted", FARAI, &calendar).is_symlink());

    // DMS isn't here; the calendar jobs run for real.
    let queue = queue::fake().only::<MailServerJob>();
    app.delete(format!("/mailboxes/{OWNER}"))
        .acting_as(&admin)
        .await
        .assert_redirect_to("/mailboxes");

    let tree = dir("deleted").join("collections/collection-root");
    assert!(
        !tree.join(OWNER).exists(),
        "a new mailbox with this address starts empty"
    );
    assert!(
        !link("deleted", FARAI, &calendar).is_symlink(),
        "Farai loses the shared calendar"
    );
    assert!(
        !rights("deleted").contains(&format!("[share-{}-", calendar.id)),
        "no rule is left for it"
    );
    let kept: Vec<String> = std::fs::read_dir(dir("deleted").join("collections/.stamba-deleted"))?
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(kept.len(), 1);
    assert!(kept[0].ends_with(&format!("-{OWNER}")), "kept for 30 days");
    drop(queue);
    Ok(())
}
