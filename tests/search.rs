use app::models::{Alias, AliasDestination, ApiKey, Domain, Mailbox, Sender, SenderFromAddress, User};
use laravel::model::create;
use laravel::testing::prelude::*;

const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";

async fn mailbox(domain: &Domain, local: &str, name: Option<&str>) -> laravel::Result<Mailbox> {
    let address = format!("{local}@{}", domain.name);
    create!(Mailbox {
        domain_id: domain.id,
        local_part: local,
        address: address.as_str(),
        display_name: name,
        quota_gb: 1,
    })
    .await
}

/// Two clients' domains: Kopje Dental, which Rudo owns, and Harare Bakehouse.
async fn two_domains() -> laravel::Result<(Domain, Domain)> {
    let kopje = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    let bakehouse = create!(Domain::factory() { name: "harare-bakehouse.com" }).await?;
    mailbox(&kopje, "rudo", Some("Rudo Moyo")).await?;
    mailbox(&bakehouse, "nyasha", Some("Nyasha Dube")).await?;
    let info = create!(Alias {
        domain_id: kopje.id,
        local_part: Some("info"),
        address: "info@kopje-dental.co.zw",
    })
    .await?;
    create!(AliasDestination {
        alias_id: info.id,
        address: "rudo@kopje-dental.co.zw",
    })
    .await?;
    let key = ApiKey::generate();
    let shop = create!(Sender {
        domain_id: bakehouse.id,
        name: "Bakehouse shop",
        login: "shop@harare-bakehouse.com",
        api_key_hash: key.hash(),
        api_key_last4: key.last4(),
        keys_rotated_at: laravel::now().timestamp(),
        smtp_password: Some("Kq7v-mR2x-9pLw-Tz4a-Hn8e"),
        limit_hour: 100,
        limit_day: 1000,
    })
    .await?;
    create!(SenderFromAddress {
        sender_id: shop.id,
        address: "orders@harare-bakehouse.com",
    })
    .await?;
    Ok((kopje, bakehouse))
}

#[laravel::test]
async fn an_admin_finds_addresses_names_and_where_mail_goes(app: Application) -> laravel::Result<()> {
    two_domains().await?;
    let admin = User::factory().admin().with_two_factor(SECRET, &[]).create().await?;

    // A name, and the alias that delivers to that mailbox.
    app.get("/search?q=Rudo")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_json_path("mailboxes.0.address", "rudo@kopje-dental.co.zw")
        .assert_json_path("mailboxes.0.displayName", "Rudo Moyo")
        .assert_json_path("aliases.0.address", "info@kopje-dental.co.zw")
        .assert_json_path("aliases.0.destinations.0", "rudo@kopje-dental.co.zw");

    // A sender by a From address it may use, and the domain by part of its name.
    app.get("/search?q=orders@")
        .acting_as(&admin)
        .await
        .assert_json_path("senders.0.name", "Bakehouse shop");
    app.get("/search?q=bakehouse")
        .acting_as(&admin)
        .await
        .assert_json_path("domains.0.name", "harare-bakehouse.com");

    // One letter matches nearly everything, so it finds nothing.
    let answer = app.get("/search?q=r").acting_as(&admin).await;
    assert_eq!(answer.json()["mailboxes"].as_array().map(Vec::len), Some(0));
    Ok(())
}

#[laravel::test]
async fn a_domain_owner_never_finds_another_clients_mail(app: Application) -> laravel::Result<()> {
    let (kopje, _) = two_domains().await?;
    let rudo = User::factory()
        .has(User::domains, &kopje)
        .with_two_factor(SECRET, &[])
        .create()
        .await?;

    let answer = app.get("/search?q=a").acting_as(&rudo).await;
    assert_eq!(answer.json()["domains"].as_array().map(Vec::len), Some(0));

    let theirs = app.get("/search?q=bakehouse").acting_as(&rudo).await;
    theirs.assert_ok();
    let found = theirs.json();
    for group in ["domains", "mailboxes", "aliases", "senders"] {
        assert_eq!(found[group].as_array().map(Vec::len), Some(0), "{group}");
    }

    app.get("/search?q=kopje")
        .acting_as(&rudo)
        .await
        .assert_json_path("domains.0.name", "kopje-dental.co.zw")
        .assert_json_path("mailboxes.0.address", "rudo@kopje-dental.co.zw");
    Ok(())
}
