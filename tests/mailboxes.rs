use app::jobs::{MailServerJob, RetireCalendars};
use app::mailserver::crypt::{Password, verify};
use app::mailserver::ops::MailOp;
use app::models::{AuditAction, AuditLog, Domain, JobRun, Mailbox, User};
use laravel::db::{self, col};
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;

const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
const PASSWORD: &str = "granite-otter-violin-mbira-sunrise";

async fn admin() -> laravel::Result<User> {
    User::factory().admin().with_two_factor(SECRET, &[]).create().await
}

fn form<'a>(local: &'a str, domain: &'a str, quota: &'a str) -> [(&'a str, &'a str); 5] {
    [
        ("local_part", local),
        ("domain", domain),
        ("display_name", "Rudo Moyo"),
        ("password", PASSWORD),
        ("quota_gb", quota),
    ]
}

#[laravel::test]
async fn creating_a_mailbox_queues_only_the_hash(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = admin().await?;
    let domain = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;

    app.post("/mailboxes")
        .acting_as(&admin)
        .from("/mailboxes")
        .form(form("Rudo", "kopje-dental.co.zw", "5"))
        .await
        .assert_redirect_to("/mailboxes");

    let mailbox = Mailbox::query().first_or_fail().await?;
    assert_eq!(
        (mailbox.address.as_str(), mailbox.quota_gb, mailbox.domain_id),
        ("rudo@kopje-dental.co.zw", 5, domain.id)
    );

    queue.assert_pushed_where::<MailServerJob>(|job| match &job.op {
        MailOp::CreateMailbox { address, hash, quota } => {
            address.as_str() == "rudo@kopje-dental.co.zw"
                && verify(&Password::new(PASSWORD), hash)
                && quota.is_some_and(|q| q.to_string() == "5G")
                && !serde_json::to_string(&job.op).unwrap().contains(PASSWORD)
        }
        _ => false,
    });

    let audit = AuditLog::query().first_or_fail().await?;
    assert_eq!(
        (audit.action, audit.subject.as_str(), audit.actor_id),
        (AuditAction::MailboxCreated, "rudo@kopje-dental.co.zw", Some(admin.id))
    );

    // Nowhere the dashboard stores things holds the plaintext.
    for (table, column) in [
        ("mailboxes", "address"),
        ("job_runs", "subject"),
        ("audit_logs", "subject"),
    ] {
        let rows: Vec<String> = db::table(table).pluck(column).await?;
        assert!(rows.iter().all(|row| !row.contains(PASSWORD)), "{table}");
    }
    let messages: Vec<Option<String>> = db::table("job_runs").filter(col("id").gt(0)).pluck("message").await?;
    assert!(messages.iter().flatten().all(|m| !m.contains(PASSWORD)));

    Ok(())
}

#[laravel::test]
async fn bad_mailboxes_are_refused_with_a_reason(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = admin().await?;
    let domain = create!(Domain::factory() { name: "kopje-dental.co.zw", quota_gb: 10 }).await?;
    create!(Mailbox {
        domain_id: domain.id,
        local_part: "rudo",
        address: "rudo@kopje-dental.co.zw",
        quota_gb: 8
    })
    .await?;

    let refused = async |fields: &[(&str, &str)], field: &str| {
        app.post("/mailboxes")
            .acting_as(&admin)
            .from("/mailboxes")
            .form(fields.to_vec())
            .await
            .assert_redirect_back_with_errors(&[field]);
    };
    refused(&form("rudo moyo", "kopje-dental.co.zw", "1"), "local_part").await;
    refused(&form(".rudo", "kopje-dental.co.zw", "1"), "local_part").await;
    refused(&form("rudo", "kopje-dental.co.zw", "1"), "local_part").await;
    refused(&form("tendai", "kopje-dental.co.zw", "5"), "quota_gb").await;
    refused(&form("tendai", "nowhere.test", "1"), "domain").await;
    refused(
        &[
            ("local_part", "tendai"),
            ("domain", "kopje-dental.co.zw"),
            ("password", "short"),
            ("quota_gb", "1"),
        ],
        "password",
    )
    .await;

    queue.assert_nothing_pushed();
    assert_eq!(Mailbox::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn owners_manage_only_their_own_domains_mailboxes(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let own = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    let other = create!(Domain::factory() { name: "harare-bakehouse.com" }).await?;
    create!(Mailbox {
        domain_id: other.id,
        local_part: "nyasha",
        address: "nyasha@harare-bakehouse.com",
        quota_gb: 1
    })
    .await?;
    let owner = User::factory().has(User::domains, &own).create().await?;

    app.post("/mailboxes")
        .acting_as(&owner)
        .form(form("orders", "harare-bakehouse.com", "1"))
        .await
        .assert_forbidden();
    app.delete("/mailboxes/nyasha@harare-bakehouse.com")
        .acting_as(&owner)
        .await
        .assert_forbidden();
    app.post("/mailboxes")
        .acting_as(&owner)
        .from("/mailboxes")
        .form(form("rudo", "kopje-dental.co.zw", "1"))
        .await
        .assert_redirect();

    app.get("/mailboxes")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Mailboxes/Index")
        .has_count("mailboxes", 1)
        .equals("mailboxes.0.address", "rudo@kopje-dental.co.zw")
        .equals("mailboxes.0.server.state", "applying")
        .has_count("domains", 1);
    assert_eq!(Mailbox::query().count().await?, 2);
    drop(queue);

    Ok(())
}

#[laravel::test]
async fn deleting_a_mailbox_removes_the_login(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = admin().await?;
    let domain = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    create!(Mailbox {
        domain_id: domain.id,
        local_part: "rudo",
        address: "rudo@kopje-dental.co.zw",
        quota_gb: 1
    })
    .await?;

    app.delete("/domains/kopje-dental.co.zw")
        .acting_as(&admin)
        .from("/domains/kopje-dental.co.zw")
        .await
        .assert_redirect_back_with_errors(&["domain"]);

    app.delete("/mailboxes/rudo@kopje-dental.co.zw")
        .acting_as(&admin)
        .await
        .assert_redirect_to("/mailboxes");
    assert_eq!(Mailbox::query().count().await?, 0);
    queue.assert_pushed_where::<MailServerJob>(
        |job| matches!(&job.op, MailOp::DeleteMailbox { address } if address.as_str() == "rudo@kopje-dental.co.zw"),
    );
    queue.assert_pushed_where::<RetireCalendars>(|job| job.address.as_str() == "rudo@kopje-dental.co.zw");
    assert_eq!(
        AuditLog::query().first_or_fail().await?.action,
        AuditAction::MailboxDeleted
    );
    assert_eq!(JobRun::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn the_panel_gets_a_fresh_five_word_password(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;

    let first = app.post("/password-suggestions").acting_as(&admin).await;
    first.assert_ok();
    let password = first.json()["password"].as_str().unwrap().to_owned();
    assert_eq!(password.split('-').count(), 5);

    let second = app.post("/password-suggestions").acting_as(&admin).await;
    assert_ne!(second.json()["password"].as_str().unwrap(), password);

    Ok(())
}
