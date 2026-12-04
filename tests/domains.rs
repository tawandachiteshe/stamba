use app::jobs::MailServerJob;
use app::mailserver::files::AliasSource;
use app::mailserver::ops::MailOp;
use app::models::{Alias, DkimKey, DkimKeyStatus, Domain, User};
use laravel::db::{self, col};
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;

const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";

async fn admin() -> laravel::Result<User> {
    User::factory().admin().with_two_factor(SECRET, &[]).create().await
}

async fn owner_of(domain: &Domain) -> laravel::Result<User> {
    User::factory().has(User::domains, domain).create().await
}

#[laravel::test]
async fn admins_see_every_domain_and_owners_only_their_own(app: Application) -> laravel::Result<()> {
    let own = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    create!(Domain::factory() { name: "harare-bakehouse.com" }).await?;
    let owner = owner_of(&own).await?;

    app.get("/domains")
        .acting_as(&admin().await?)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Domains/Index")
        .has_count("domains", 2)
        .equals("canCreate", true);

    app.get("/domains")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("domains", 1)
        .equals("domains.0.name", "kopje-dental.co.zw")
        .equals("domains.0.owners.0", owner.name.as_str())
        .equals("canCreate", false);

    Ok(())
}

#[laravel::test]
async fn owners_cannot_add_domains_or_open_someone_elses(app: Application) -> laravel::Result<()> {
    let own = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    create!(Domain::factory() { name: "harare-bakehouse.com" }).await?;
    let owner = owner_of(&own).await?;

    app.get("/domains/new").acting_as(&owner).await.assert_forbidden();
    app.post("/domains")
        .acting_as(&owner)
        .form([("name", "new.co.zw")])
        .await
        .assert_forbidden();
    app.get("/domains/harare-bakehouse.com/records")
        .acting_as(&owner)
        .await
        .assert_forbidden();
    app.get("/domains/harare-bakehouse.com/records/zone")
        .acting_as(&owner)
        .await
        .assert_forbidden();
    app.get("/domains/harare-bakehouse.com")
        .acting_as(&owner)
        .await
        .assert_forbidden();
    app.get("/domains/kopje-dental.co.zw/records")
        .acting_as(&owner)
        .await
        .assert_ok();
    assert_eq!(Domain::query().count().await?, 2);

    Ok(())
}

#[laravel::test]
async fn a_bad_or_duplicate_domain_name_is_refused(app: Application) -> laravel::Result<()> {
    create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    let admin = admin().await?;
    let queue = queue::fake();

    for name in ["https://example.co.zw/", "no-dot", "Kopje-Dental.co.zw"] {
        app.post("/domains")
            .acting_as(&admin)
            .from("/domains/new")
            .form([("name", name)])
            .await
            .assert_redirect_back_with_errors(&["name"]);
    }
    app.post("/domains")
        .acting_as(&admin)
        .from("/domains/new")
        .form([("name", "new.co.zw"), ("catch_all", "not an address")])
        .await
        .assert_redirect_back_with_errors(&["catch_all"]);

    queue.assert_nothing_pushed();
    assert_eq!(Domain::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn adding_a_domain_stores_its_key_and_queues_the_install(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    let queue = queue::fake();

    app.post("/domains")
        .acting_as(&admin)
        .form([("name", " Kopje-Dental.co.zw "), ("catch_all", "rudo@gmail.com")])
        .await
        .assert_redirect_to("/domains/kopje-dental.co.zw/records");

    let domain = Domain::query()
        .filter(Domain::name.eq("kopje-dental.co.zw"))
        .first_or_fail()
        .await?;
    let catch_all = Alias::query()
        .with(Alias::destinations)
        .filter(Alias::domain_id.eq(domain.id))
        .first_or_fail()
        .await?;
    assert_eq!(
        (catch_all.address.as_str(), catch_all.targets()),
        ("@kopje-dental.co.zw", vec!["rudo@gmail.com".to_owned()])
    );
    let key = DkimKey::query()
        .filter(DkimKey::domain_id.eq(domain.id))
        .first_or_fail()
        .await?;
    assert_eq!(
        (key.selector.as_str(), key.bits, key.status),
        ("mail", 2048, DkimKeyStatus::Active)
    );
    assert!(key.private_key.starts_with("-----BEGIN PRIVATE KEY-----"));

    let stored: Option<String> = db::table("dkim_keys")
        .filter(col("id").eq(key.id))
        .value("private_key")
        .await?;
    let stored = stored.unwrap();
    assert!(!stored.contains("PRIVATE KEY"), "the private key is stored encrypted");

    queue.assert_pushed_where::<MailServerJob>(|job| {
        matches!(&job.op, MailOp::PutDkimKey { domain, activate: true, private_key: None, .. } if domain.as_str() == "kopje-dental.co.zw")
    });
    queue.assert_pushed_where::<MailServerJob>(|job| {
        matches!(&job.op, MailOp::PutAlias { source: AliasSource::CatchAll(domain), targets } if domain.as_str() == "kopje-dental.co.zw" && targets[0].as_str() == "rudo@gmail.com")
    });

    Ok(())
}

#[laravel::test]
async fn the_records_page_lists_what_to_publish(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    let queue = queue::fake();
    app.post("/domains")
        .acting_as(&admin)
        .form([("name", "kopje-dental.co.zw")])
        .await;
    drop(queue);
    let domain = Domain::query()
        .filter(Domain::name.eq("kopje-dental.co.zw"))
        .first_or_fail()
        .await?;
    let key = DkimKey::query()
        .filter(DkimKey::domain_id.eq(domain.id))
        .first_or_fail()
        .await?;

    let page = app.get("/domains/kopje-dental.co.zw/records").acting_as(&admin).await;
    page.assert_ok()
        .assert_inertia()
        .component("Domains/Records")
        .equals("records.0.type", "MX")
        .equals("records.2.host", "mail._domainkey")
        .equals(
            "records.2.value",
            format!("v=DKIM1; h=sha256; k=rsa; p={}", key.public_key).as_str(),
        )
        .has("reverseDns.hostname");

    let owner = owner_of(&domain).await?;
    app.get("/domains/kopje-dental.co.zw/records")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("reverseDns", serde_json::Value::Null);

    let zone = app
        .get("/domains/kopje-dental.co.zw/records/zone")
        .acting_as(&admin)
        .await;
    zone.assert_ok().assert_download("kopje-dental.co.zw.zone");
    assert!(
        zone.text()
            .contains("$ORIGIN kopje-dental.co.zw.\n@\t3600\tIN\tMX\t10 ")
    );
    assert!(zone.text().contains("mail._domainkey\t3600\tIN\tTXT\t\"v=DKIM1;"));

    Ok(())
}
