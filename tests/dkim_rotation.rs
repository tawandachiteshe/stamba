mod support;

use app::jobs::{MailServerJob, RecheckDns};
use app::mailserver::files::AliasSource;
use app::mailserver::ops::MailOp;
use app::models::{DkimKey, DkimKeyStatus, Domain, User};
use laravel::model::create;
use laravel::queue::{self, QueueFake};
use laravel::testing::prelude::*;
use support::{FakeDns, swap_dns};

const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
const DOMAIN: &str = "kopje-dental.co.zw";

async fn admin() -> laravel::Result<User> {
    User::factory().admin().with_two_factor(SECRET, &[]).create().await
}

async fn added_domain(app: &Application, admin: &User) -> laravel::Result<Domain> {
    app.post("/domains")
        .acting_as(admin)
        .form([("name", DOMAIN), ("catch_all", "rudo@kopje-dental.co.zw")])
        .await
        .assert_redirect();
    Domain::query().filter(Domain::name.eq(DOMAIN)).first_or_fail().await
}

async fn key(selector_prefix: &str) -> laravel::Result<DkimKey> {
    let keys = DkimKey::query().get().await?;
    Ok(keys
        .into_iter()
        .find(|key| key.selector.starts_with(selector_prefix) && key.selector != "mail")
        .unwrap())
}

async fn key_named(selector: &str) -> laravel::Result<DkimKey> {
    DkimKey::query()
        .filter(DkimKey::selector.eq(selector))
        .first_or_fail()
        .await
}

fn publishes(queue: &QueueFake, selector: &str, activate: bool) {
    queue.assert_pushed_where::<MailServerJob>(|job| {
        matches!(&job.op, MailOp::PutDkimKey { selector: s, activate: a, private_key: None, .. } if s.as_str() == selector && *a == activate)
    });
}

#[laravel::test]
async fn a_key_change_publishes_first_and_signs_only_once_dns_serves_it(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = admin().await?;
    added_domain(&app, &admin).await?;
    let dns = swap_dns(&app, FakeDns::default());

    let page = format!("/domains/{DOMAIN}");
    app.post(format!("{page}/dkim-keys"))
        .acting_as(&admin)
        .from(&page)
        .await
        .assert_redirect_to(&page);
    let new = key("mail2").await?;
    assert_eq!(new.status, DkimKeyStatus::Publishing);
    publishes(&queue, &new.selector, false);

    // Not in DNS yet: nothing changes.
    app.job(RecheckDns).await.assert_succeeded();
    assert_eq!(key_named(&new.selector).await?.status, DkimKeyStatus::Publishing);

    let record = new.record(&Domain::query().filter(Domain::name.eq(DOMAIN)).first_or_fail().await?)?;
    dns.publish(&record.fqdn, app::dns::lookup::Question::Txt, &[&record.value]);
    app.job(RecheckDns).await.assert_succeeded();

    assert_eq!(key_named(&new.selector).await?.status, DkimKeyStatus::Active);
    let old = key_named("mail").await?;
    assert_eq!(old.status, DkimKeyStatus::Retiring);
    assert!(old.retire_at.is_some());
    publishes(&queue, &new.selector, true);

    Ok(())
}

#[laravel::test]
async fn a_new_key_waits_while_public_resolvers_lag(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let admin = admin().await?;
    let domain = added_domain(&app, &admin).await?;
    let dns = swap_dns(&app, FakeDns::lagging());
    app.post(format!("/domains/{DOMAIN}/dkim-keys"))
        .acting_as(&admin)
        .await
        .assert_redirect();
    let new = key("mail2").await?;
    let record = new.record(&domain)?;
    dns.publish(&record.fqdn, app::dns::lookup::Question::Txt, &[&record.value]);

    app.job(RecheckDns).await.assert_succeeded();

    assert_eq!(key_named(&new.selector).await?.status, DkimKeyStatus::Publishing);
    Ok(())
}

#[laravel::test]
async fn the_old_key_is_removed_a_week_later(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = admin().await?;
    let domain = added_domain(&app, &admin).await?;
    let dns = swap_dns(&app, FakeDns::default());
    app.post(format!("/domains/{DOMAIN}/dkim-keys"))
        .acting_as(&admin)
        .await
        .assert_redirect();
    let new = key("mail2").await?;
    let record = new.record(&domain)?;
    dns.publish(&record.fqdn, app::dns::lookup::Question::Txt, &[&record.value]);
    app.job(RecheckDns).await.assert_succeeded();

    app.travel(6.days());
    app.job(RecheckDns).await.assert_succeeded();
    assert_eq!(key_named("mail").await?.status, DkimKeyStatus::Retiring);

    app.travel(2.days());
    app.job(RecheckDns).await.assert_succeeded();
    let old = key_named("mail").await?;
    assert_eq!(old.status, DkimKeyStatus::Retired);
    assert!(old.private_key.is_empty(), "a retired key keeps no secret");
    queue.assert_pushed_where::<MailServerJob>(
        |job| matches!(&job.op, MailOp::RemoveDkimKey { selector, .. } if selector.as_str() == "mail"),
    );

    Ok(())
}

#[laravel::test]
async fn one_key_change_at_a_time_and_only_unused_keys_cancel(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = admin().await?;
    added_domain(&app, &admin).await?;
    swap_dns(&app, FakeDns::default());
    let page = format!("/domains/{DOMAIN}");
    app.post(format!("{page}/dkim-keys"))
        .acting_as(&admin)
        .await
        .assert_redirect();

    app.post(format!("{page}/dkim-keys"))
        .acting_as(&admin)
        .from(&page)
        .await
        .assert_redirect_back_with_errors(&["key"]);

    let active = key_named("mail").await?;
    app.delete(format!("{page}/dkim-keys/{}", active.id))
        .acting_as(&admin)
        .from(&page)
        .await
        .assert_redirect_back_with_errors(&["key"]);

    let other = create!(Domain::factory() { name: "harare-bakehouse.com" }).await?;
    let new = key("mail2").await?;
    app.delete(format!("/domains/{}/dkim-keys/{}", other.name, new.id))
        .acting_as(&admin)
        .await
        .assert_not_found();

    app.delete(format!("{page}/dkim-keys/{}", new.id))
        .acting_as(&admin)
        .from(&page)
        .await
        .assert_redirect_to(&page);
    assert_eq!(DkimKey::query().count().await?, 1);
    queue.assert_pushed_where::<MailServerJob>(
        |job| matches!(&job.op, MailOp::RemoveDkimKey { selector, .. } if *selector.as_str() == new.selector),
    );

    Ok(())
}

#[laravel::test]
async fn the_domain_page_shows_keys_and_what_each_role_may_do(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let admin = admin().await?;
    let domain = added_domain(&app, &admin).await?;
    app.post(format!("/domains/{DOMAIN}/dkim-keys"))
        .acting_as(&admin)
        .await
        .assert_redirect();
    let owner = User::factory().has(User::domains, &domain).create().await?;

    app.get(format!("/domains/{DOMAIN}"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Domains/Show")
        .has_count("keys", 2)
        .equals("keys.0.status", "active")
        .equals("keys.1.status", "publishing")
        .has("keys.1.record.value")
        .equals("canDelete", true);

    app.get(format!("/domains/{DOMAIN}"))
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("canRotate", true)
        .equals("canDelete", false);

    Ok(())
}

#[laravel::test]
async fn deleting_a_domain_cleans_up_the_mail_server(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = admin().await?;
    let domain = added_domain(&app, &admin).await?;
    let owner = User::factory().has(User::domains, &domain).create().await?;

    app.delete(format!("/domains/{DOMAIN}"))
        .acting_as(&owner)
        .await
        .assert_forbidden();

    app.delete(format!("/domains/{DOMAIN}"))
        .acting_as(&admin)
        .await
        .assert_redirect_to("/domains");
    assert_eq!(Domain::query().count().await?, 0);
    assert_eq!(DkimKey::query().count().await?, 0);
    queue.assert_pushed_where::<MailServerJob>(
        |job| matches!(&job.op, MailOp::RemoveDkimKey { selector, .. } if selector.as_str() == "mail"),
    );
    queue.assert_pushed_where::<MailServerJob>(
        |job| matches!(&job.op, MailOp::DeleteAlias { source: AliasSource::CatchAll(d) } if d.as_str() == DOMAIN),
    );

    Ok(())
}

#[laravel::test]
async fn recheck_all_queues_the_scheduled_job(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = admin().await?;
    let owner = User::factory().create().await?;

    app.post("/dns-rechecks").acting_as(&owner).await.assert_forbidden();
    app.post("/dns-rechecks").acting_as(&admin).await.assert_redirect();
    queue.assert_pushed::<RecheckDns>();

    Ok(())
}
