use app::jobs::MailServerJob;
use app::mailserver::ops::MailOp;
use app::models::{
    AuditAction, AuditLog, Direction, Domain, MailMessage, Mailbox, SendEvent, SendStatus, SendVia, Sender, User,
};
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::SignedDuration;
use serde::Serialize;

const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";

#[derive(Serialize)]
struct NewSender<'a> {
    domain: &'a str,
    name: &'a str,
    froms: &'a [&'a str],
    limit_hour: i32,
}

#[derive(Serialize)]
struct ChangedSender<'a> {
    froms: &'a [&'a str],
    limit_hour: i32,
    limit_day: i32,
}

async fn admin() -> laravel::Result<User> {
    User::factory().admin().with_two_factor(SECRET, &[]).create().await
}

fn contact_form() -> NewSender<'static> {
    NewSender {
        domain: "harare-bakehouse.com",
        name: "Website contact form",
        froms: &["hello@harare-bakehouse.com", " Orders@Harare-Bakehouse.com "],
        limit_hour: 200,
    }
}

#[laravel::test]
async fn a_new_sender_gets_a_send_only_login_and_keys_shown_once(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = admin().await?;
    create!(Domain::factory() { name: "harare-bakehouse.com" }).await?;

    app.post("/sending")
        .acting_as(&admin)
        .json(contact_form())
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .component("Sending/Show")
        .has_flash("credentials.password")
        .has_flash("credentials.apiKey")
        .equals("sender.login", "website-contact-form@harare-bakehouse.com")
        .equals(
            "sender.froms",
            serde_json::json!(["hello@harare-bakehouse.com", "orders@harare-bakehouse.com"]),
        )
        .equals("sender.limitDay", 2000);

    let sender = Sender::query().first_or_fail().await?;
    assert_eq!(sender.api_key_hash.len(), 64, "only the hash is stored");
    queue.assert_pushed_where::<MailServerJob>(|job| match &job.op {
        MailOp::CreateSender { address, .. } => address.as_str() == "website-contact-form@harare-bakehouse.com",
        _ => false,
    });
    queue.assert_pushed_where::<MailServerJob>(|job| matches!(job.op, MailOp::SyncSenders { rules: None }));
    assert_eq!(
        AuditLog::query().first_or_fail().await?.action,
        AuditAction::SenderCreated
    );

    Ok(())
}

#[laravel::test]
async fn froms_stay_on_the_domain_and_logins_avoid_taken_addresses(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let admin = admin().await?;
    let domain = create!(Domain::factory() { name: "harare-bakehouse.com" }).await?;
    create!(Mailbox {
        domain_id: domain.id,
        local_part: "orders",
        address: "orders@harare-bakehouse.com",
        quota_gb: 1,
    })
    .await?;

    app.post("/sending")
        .acting_as(&admin)
        .json(NewSender {
            froms: &["hello@gmail.com"],
            ..contact_form()
        })
        .await
        .assert_invalid(&["froms"]);
    app.post("/sending")
        .acting_as(&admin)
        .json(NewSender {
            name: "Orders!",
            ..contact_form()
        })
        .await
        .assert_redirect();

    assert_eq!(
        Sender::query().first_or_fail().await?.login,
        "orders-2@harare-bakehouse.com"
    );

    Ok(())
}

#[laravel::test]
async fn rotating_keys_replaces_the_password_and_api_key(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = admin().await?;
    create!(Domain::factory() { name: "harare-bakehouse.com" }).await?;
    app.post("/sending")
        .acting_as(&admin)
        .json(contact_form())
        .await
        .assert_redirect();
    let before = Sender::query().first_or_fail().await?;

    app.post(format!("/sending/{}/keys", before.id))
        .acting_as(&admin)
        .from(&format!("/sending/{}", before.id))
        .follow_redirects()
        .await
        .assert_inertia()
        .has_flash("credentials.apiKey");

    let after = Sender::query().first_or_fail().await?;
    assert_ne!(after.api_key_hash, before.api_key_hash);
    queue.assert_pushed_where::<MailServerJob>(
        |job| matches!(&job.op, MailOp::SetPassword { address, .. } if address.as_str() == after.login),
    );
    assert!(
        AuditLog::query()
            .filter(AuditLog::action.eq(AuditAction::KeyRotated))
            .exists()
            .await?
    );

    Ok(())
}

#[laravel::test]
async fn limits_and_froms_can_change_until_revoked(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = admin().await?;
    create!(Domain::factory() { name: "harare-bakehouse.com" }).await?;
    app.post("/sending")
        .acting_as(&admin)
        .json(contact_form())
        .await
        .assert_redirect();
    let sender = Sender::query().first_or_fail().await?;
    let url = format!("/sending/{}", sender.id);

    app.put(&url)
        .acting_as(&admin)
        .json(ChangedSender {
            froms: &["news@harare-bakehouse.com"],
            limit_hour: 500,
            limit_day: 100,
        })
        .await
        .assert_invalid(&["limit_day"]);
    app.put(&url)
        .acting_as(&admin)
        .json(ChangedSender {
            froms: &["news@harare-bakehouse.com"],
            limit_hour: 60,
            limit_day: 400,
        })
        .await
        .assert_redirect();
    let changed = Sender::query().with(Sender::from_addresses).first_or_fail().await?;
    assert_eq!((changed.limit_hour, changed.limit_day), (60, 400));
    assert_eq!(changed.froms(), ["news@harare-bakehouse.com"]);

    app.delete(&url).acting_as(&admin).await.assert_redirect_to("/sending");
    let revoked = Sender::query().first_or_fail().await?;
    assert!(revoked.is_revoked());
    queue.assert_pushed_where::<MailServerJob>(
        |job| matches!(&job.op, MailOp::DeleteMailbox { address } if address.as_str() == revoked.login),
    );
    app.put(&url)
        .acting_as(&admin)
        .json(ChangedSender {
            froms: &["news@harare-bakehouse.com"],
            limit_hour: 60,
            limit_day: 400,
        })
        .await
        .assert_invalid(&["froms"]);
    app.post(format!("{url}/keys"))
        .acting_as(&admin)
        .json(serde_json::json!({}))
        .await
        .assert_invalid(&["sender"]);

    Ok(())
}

#[laravel::test]
async fn owners_manage_only_their_own_senders(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let admin = admin().await?;
    let own = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    create!(Domain::factory() { name: "harare-bakehouse.com" }).await?;
    let owner = User::factory().has(User::domains, &own).create().await?;
    app.post("/sending")
        .acting_as(&admin)
        .json(contact_form())
        .await
        .assert_redirect();
    let id = Sender::query().first_or_fail().await?.id;

    app.post("/sending")
        .acting_as(&owner)
        .json(contact_form())
        .await
        .assert_forbidden();
    app.get(format!("/sending/{id}"))
        .acting_as(&owner)
        .await
        .assert_forbidden();
    app.post(format!("/sending/{id}/keys"))
        .acting_as(&owner)
        .await
        .assert_forbidden();
    app.delete(format!("/sending/{id}"))
        .acting_as(&owner)
        .await
        .assert_forbidden();
    app.get("/sending")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .has_count("senders", 0)
        .equals("domains", serde_json::json!(["kopje-dental.co.zw"]));

    Ok(())
}

#[derive(Serialize)]
struct TestEmailTo<'a> {
    to: &'a str,
}

#[laravel::test]
async fn a_test_email_records_the_servers_answer(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let admin = admin().await?;
    create!(Domain::factory() { name: "harare-bakehouse.com" }).await?;
    app.post("/sending")
        .acting_as(&admin)
        .json(contact_form())
        .await
        .assert_redirect();
    let sender = Sender::query().first_or_fail().await?;
    let page = format!("/sending/{}", sender.id);

    // The test environment's mail server address has nothing listening.
    app.post(format!("{page}/test-emails"))
        .acting_as(&admin)
        .from(&page)
        .json(TestEmailTo { to: "Farai@Gmail.com" })
        .follow_redirects()
        .await
        .assert_inertia()
        .equals("lastTest.to", "farai@gmail.com")
        .equals("lastTest.status", "failed")
        .has("lastTest.reply")
        .equals("lastTest.log", serde_json::Value::Null);

    let test = SendEvent::query().first_or_fail().await?;
    assert_eq!(test.via, SendVia::Test);
    assert_eq!(test.from_address, "hello@harare-bakehouse.com");

    let owner = User::factory().create().await?;
    app.post(format!("{page}/test-emails"))
        .acting_as(&owner)
        .json(TestEmailTo { to: "farai@gmail.com" })
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn recent_sends_say_how_they_came_in(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let admin = admin().await?;
    create!(Domain::factory() { name: "harare-bakehouse.com" }).await?;
    app.post("/sending")
        .acting_as(&admin)
        .json(contact_form())
        .await
        .assert_redirect();
    let sender = Sender::query().first_or_fail().await?;

    for (queue_id, minutes_ago) in [("API1", 1), ("SMTP1", 2)] {
        let now = laravel::now().timestamp();
        create!(MailMessage {
            queue_id: Some(queue_id),
            received_at: now.checked_sub(SignedDuration::from_mins(minutes_ago)).unwrap_or(now),
            direction: Direction::Outgoing,
            sender: Some("hello@harare-bakehouse.com"),
            sasl_username: Some(sender.login.as_str()),
        })
        .await?;
    }
    create!(SendEvent {
        public_id: "em_api",
        sender_id: sender.id,
        from_address: "hello@harare-bakehouse.com",
        recipients: "farai@gmail.com",
        subject: "Your order",
        status: SendStatus::Submitted,
        queue_id: Some("API1"),
        attempts: 1,
    })
    .await?;

    app.get(format!("/sending/{}", sender.id))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has_count("recent", 2)
        .equals("recent.0.via", "api")
        .equals("recent.1.via", "smtp");

    Ok(())
}
