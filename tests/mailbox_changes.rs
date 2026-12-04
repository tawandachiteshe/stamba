use app::jobs::{MailServerJob, SetUpCalendars};
use app::mailserver::crypt::{Password, verify};
use app::mailserver::ops::MailOp;
use app::models::{AuditAction, AuditLog, Domain, Mailbox, MailboxStatus, User};
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;

const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
const RUDO: &str = "/mailboxes/rudo@kopje-dental.co.zw";

async fn admin() -> laravel::Result<User> {
    User::factory().admin().with_two_factor(SECRET, &[]).create().await
}

async fn rudo(quota_gb: i32) -> laravel::Result<(Domain, Mailbox)> {
    let domain = create!(Domain::factory() { name: "kopje-dental.co.zw", quota_gb: 10 }).await?;
    let mailbox = create!(Mailbox {
        domain_id: domain.id,
        local_part: "rudo",
        address: "rudo@kopje-dental.co.zw",
        quota_gb,
    })
    .await?;
    Ok((domain, mailbox))
}

async fn audited() -> laravel::Result<Vec<AuditAction>> {
    Ok(AuditLog::query()
        .get()
        .await?
        .into_iter()
        .map(|entry| entry.action)
        .collect())
}

#[laravel::test]
async fn a_new_password_is_queued_as_a_hash(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = admin().await?;
    rudo(1).await?;

    app.put(format!("{RUDO}/password"))
        .acting_as(&admin)
        .from("/mailboxes")
        .form([("password", "short")])
        .await
        .assert_redirect_back_with_errors(&["password"]);
    queue.assert_nothing_pushed();

    app.put(format!("{RUDO}/password"))
        .acting_as(&admin)
        .from("/mailboxes")
        .form([("password", "granite-otter-violin-mbira-sunrise")])
        .await
        .assert_redirect_to("/mailboxes");

    queue.assert_pushed_where::<MailServerJob>(|job| match &job.op {
        MailOp::SetPassword { address, hash } => {
            address.as_str() == "rudo@kopje-dental.co.zw"
                && verify(&Password::new("granite-otter-violin-mbira-sunrise"), hash)
        }
        _ => false,
    });
    queue.assert_pushed::<SetUpCalendars>();
    assert_eq!(audited().await?, [AuditAction::PasswordReset]);

    Ok(())
}

#[laravel::test]
async fn a_quota_can_grow_only_into_the_domains_free_storage(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = admin().await?;
    let (domain, _) = rudo(2).await?;
    create!(Mailbox {
        domain_id: domain.id,
        local_part: "tendai",
        address: "tendai@kopje-dental.co.zw",
        quota_gb: 5
    })
    .await?;

    // 10 GB plan, 5 GB to tendai: rudo may have up to 5.
    app.put(format!("{RUDO}/quota"))
        .acting_as(&admin)
        .from("/mailboxes")
        .form([("quota_gb", "10")])
        .await
        .assert_redirect_back_with_errors(&["quota_gb"]);
    app.put(format!("{RUDO}/quota"))
        .acting_as(&admin)
        .from("/mailboxes")
        .form([("quota_gb", "5")])
        .await
        .assert_redirect_to("/mailboxes");

    let rudo = Mailbox::query()
        .filter(Mailbox::local_part.eq("rudo"))
        .first_or_fail()
        .await?;
    assert_eq!(rudo.quota_gb, 5);
    queue.assert_pushed_where::<MailServerJob>(
        |job| matches!(&job.op, MailOp::SetQuota { quota: Some(q), .. } if q.to_string() == "5G"),
    );
    assert_eq!(audited().await?, [AuditAction::QuotaChanged]);

    Ok(())
}

#[laravel::test]
async fn suspending_locks_the_login_and_enabling_unlocks_it(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = admin().await?;
    rudo(1).await?;

    app.post(format!("{RUDO}/suspension"))
        .acting_as(&admin)
        .from("/mailboxes")
        .form([("reason", "Left the practice")])
        .await
        .assert_redirect_to("/mailboxes");
    let suspended = Mailbox::query().first_or_fail().await?;
    assert_eq!(suspended.status, MailboxStatus::Suspended);
    assert_eq!(suspended.suspended_reason.as_deref(), Some("Left the practice"));
    assert!(suspended.suspended_at.is_some());
    queue.assert_pushed_where::<MailServerJob>(|job| matches!(&job.op, MailOp::LockLogin { .. }));

    app.delete(format!("{RUDO}/suspension"))
        .acting_as(&admin)
        .from("/mailboxes")
        .await
        .assert_redirect_to("/mailboxes");
    let enabled = Mailbox::query().first_or_fail().await?;
    assert_eq!(
        (enabled.status, enabled.suspended_reason, enabled.suspended_at),
        (MailboxStatus::Active, None, None)
    );
    queue.assert_pushed_where::<MailServerJob>(|job| matches!(&job.op, MailOp::UnlockLogin { .. }));
    assert_eq!(
        audited().await?,
        [AuditAction::MailboxSuspended, AuditAction::MailboxEnabled]
    );

    Ok(())
}

#[laravel::test]
async fn owners_cannot_change_another_domains_mailbox(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    rudo(1).await?;
    let own = create!(Domain::factory() { name: "harare-bakehouse.com" }).await?;
    let owner = User::factory().has(User::domains, &own).create().await?;

    app.put(format!("{RUDO}/password"))
        .acting_as(&owner)
        .form([("password", "granite-otter-violin-mbira-sunrise")])
        .await
        .assert_forbidden();
    app.put(format!("{RUDO}/quota"))
        .acting_as(&owner)
        .form([("quota_gb", "1")])
        .await
        .assert_forbidden();
    app.post(format!("{RUDO}/suspension"))
        .acting_as(&owner)
        .await
        .assert_forbidden();
    app.delete(format!("{RUDO}/suspension"))
        .acting_as(&owner)
        .await
        .assert_forbidden();

    queue.assert_nothing_pushed();

    Ok(())
}
