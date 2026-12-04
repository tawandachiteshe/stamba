use app::jobs::MailServerJob;
use app::mailserver::files::AliasSource;
use app::mailserver::ops::MailOp;
use app::models::{Alias, AuditAction, AuditLog, Domain, Mailbox, User};
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;
use serde::Serialize;

const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";

#[derive(Serialize)]
struct NewAlias<'a> {
    local_part: &'a str,
    domain: &'a str,
    destinations: &'a [&'a str],
}

#[derive(Serialize)]
struct ChangedAlias<'a> {
    destinations: &'a [&'a str],
}

#[derive(Serialize)]
struct FirstMailbox<'a> {
    local_part: &'a str,
    password: &'a str,
    quota_gb: i32,
}

async fn admin() -> laravel::Result<User> {
    User::factory().admin().with_two_factor(SECRET, &[]).create().await
}

async fn mailbox(domain: &Domain, local: &str) -> laravel::Result<Mailbox> {
    create!(Mailbox {
        domain_id: domain.id,
        local_part: local,
        address: format!("{local}@{}", domain.name),
        quota_gb: 1,
    })
    .await
}

fn alias(local: &'static str, destinations: &'static [&'static str]) -> NewAlias<'static> {
    NewAlias {
        local_part: local,
        domain: "kopje-dental.co.zw",
        destinations,
    }
}

#[laravel::test]
async fn an_alias_forwards_to_mailboxes_and_outside_addresses(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = admin().await?;
    let domain = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    mailbox(&domain, "rudo").await?;

    app.post("/aliases")
        .acting_as(&admin)
        .from("/aliases")
        .json(alias(
            "Info",
            &[
                "rudo@kopje-dental.co.zw",
                " Accounts@Gmail.com ",
                "rudo@kopje-dental.co.zw",
            ],
        ))
        .await
        .assert_redirect_to("/aliases");

    let saved = Alias::query().with(Alias::destinations).first_or_fail().await?;
    assert_eq!(saved.address, "info@kopje-dental.co.zw");
    assert_eq!(saved.targets(), ["rudo@kopje-dental.co.zw", "accounts@gmail.com"]);
    queue.assert_pushed_where::<MailServerJob>(|job| match &job.op {
        MailOp::PutAlias {
            source: AliasSource::Address(source),
            targets,
        } => source.as_str() == "info@kopje-dental.co.zw" && targets.len() == 2,
        _ => false,
    });
    assert_eq!(
        AuditLog::query().first_or_fail().await?.action,
        AuditAction::AliasCreated
    );

    app.get("/aliases")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Aliases/Index")
        .equals("aliases.0.address", "info@kopje-dental.co.zw")
        .equals("aliases.0.destinations.0.external", false)
        .equals("aliases.0.destinations.1.external", true)
        .equals("aliases.0.server.state", "applying");

    Ok(())
}

#[laravel::test]
async fn an_empty_local_part_makes_the_one_catch_all(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = admin().await?;
    let domain = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    mailbox(&domain, "rudo").await?;

    let post = |body| app.post("/aliases").acting_as(&admin).from("/aliases").json(body);
    post(alias("", &["rudo@kopje-dental.co.zw"]))
        .await
        .assert_redirect_to("/aliases");
    post(alias("", &["rudo@kopje-dental.co.zw"]))
        .await
        .assert_invalid(&["local_part"]);

    assert_eq!(Alias::query().first_or_fail().await?.address, "@kopje-dental.co.zw");
    queue.assert_pushed_where::<MailServerJob>(
        |job| matches!(&job.op, MailOp::PutAlias { source: AliasSource::CatchAll(d), .. } if d.as_str() == "kopje-dental.co.zw"),
    );

    Ok(())
}

#[laravel::test]
async fn bad_aliases_are_refused_with_a_reason(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = admin().await?;
    let domain = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    mailbox(&domain, "rudo").await?;

    let refused = async |body: NewAlias<'_>, field: &str| {
        app.post("/aliases")
            .acting_as(&admin)
            .from("/aliases")
            .json(body)
            .await
            .assert_invalid(&[field]);
    };
    refused(alias("info", &["nobody@kopje-dental.co.zw"]), "destinations").await;
    refused(alias("info", &["not an address"]), "destinations").await;
    refused(alias("info", &[]), "destinations").await;
    refused(alias("info", &["info@kopje-dental.co.zw"]), "destinations").await;
    refused(alias("rudo", &["someone@gmail.com"]), "local_part").await;
    refused(alias("in fo", &["someone@gmail.com"]), "local_part").await;

    queue.assert_nothing_pushed();
    assert_eq!(Alias::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_mailbox_cannot_take_an_aliases_address(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let admin = admin().await?;
    let domain = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    mailbox(&domain, "rudo").await?;
    app.post("/aliases")
        .acting_as(&admin)
        .json(alias("info", &["rudo@kopje-dental.co.zw"]))
        .await
        .assert_redirect();

    app.post("/mailboxes")
        .acting_as(&admin)
        .from("/mailboxes")
        .form([
            ("local_part", "info"),
            ("domain", "kopje-dental.co.zw"),
            ("password", "granite-otter-violin-mbira-sunrise"),
            ("quota_gb", "1"),
        ])
        .await
        .assert_redirect_back_with_errors(&["local_part"]);

    Ok(())
}

#[laravel::test]
async fn editing_replaces_the_destinations_and_deleting_removes_the_alias(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = admin().await?;
    let domain = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    mailbox(&domain, "rudo").await?;
    mailbox(&domain, "tendai").await?;
    app.post("/aliases")
        .acting_as(&admin)
        .json(alias("info", &["rudo@kopje-dental.co.zw"]))
        .await
        .assert_redirect();
    let id = Alias::query().first_or_fail().await?.id;

    app.put(format!("/aliases/{id}"))
        .acting_as(&admin)
        .from("/aliases")
        .json(ChangedAlias {
            destinations: &["tendai@kopje-dental.co.zw"],
        })
        .await
        .assert_redirect_to("/aliases");
    let changed = Alias::query().with(Alias::destinations).first_or_fail().await?;
    assert_eq!(changed.targets(), ["tendai@kopje-dental.co.zw"]);

    app.delete(format!("/aliases/{id}"))
        .acting_as(&admin)
        .from("/aliases")
        .await
        .assert_redirect_to("/aliases");
    assert_eq!(Alias::query().count().await?, 0);
    queue.assert_pushed_where::<MailServerJob>(|job| matches!(&job.op, MailOp::DeleteAlias { .. }));
    let actions: Vec<AuditAction> = AuditLog::query()
        .get()
        .await?
        .into_iter()
        .map(|entry| entry.action)
        .collect();
    assert_eq!(
        actions,
        [
            AuditAction::AliasCreated,
            AuditAction::AliasChanged,
            AuditAction::AliasDeleted
        ]
    );

    Ok(())
}

#[laravel::test]
async fn owners_manage_only_their_own_domains_aliases(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let admin = admin().await?;
    let own = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    create!(Domain::factory() { name: "harare-bakehouse.com" }).await?;
    let owner = User::factory().has(User::domains, &own).create().await?;
    app.post("/aliases")
        .acting_as(&admin)
        .json(NewAlias {
            local_part: "orders",
            domain: "harare-bakehouse.com",
            destinations: &["x@gmail.com"],
        })
        .await
        .assert_redirect();
    let id = Alias::query().first_or_fail().await?.id;

    app.post("/aliases")
        .acting_as(&owner)
        .json(NewAlias {
            local_part: "info",
            domain: "harare-bakehouse.com",
            destinations: &["x@gmail.com"],
        })
        .await
        .assert_forbidden();
    app.put(format!("/aliases/{id}"))
        .acting_as(&owner)
        .json(ChangedAlias {
            destinations: &["y@gmail.com"],
        })
        .await
        .assert_forbidden();
    app.delete(format!("/aliases/{id}"))
        .acting_as(&owner)
        .await
        .assert_forbidden();
    app.get("/aliases")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .has_count("aliases", 0);

    Ok(())
}

#[laravel::test]
async fn deleting_a_mailbox_respects_the_aliases_that_need_it(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = admin().await?;
    let domain = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    mailbox(&domain, "rudo").await?;
    mailbox(&domain, "tendai").await?;
    let post = |body| app.post("/aliases").acting_as(&admin).json(body);
    post(alias("info", &["rudo@kopje-dental.co.zw", "tendai@kopje-dental.co.zw"]))
        .await
        .assert_redirect();
    post(alias("postmaster", &["rudo@kopje-dental.co.zw"]))
        .await
        .assert_redirect();

    app.delete("/mailboxes/rudo@kopje-dental.co.zw")
        .acting_as(&admin)
        .from("/mailboxes")
        .await
        .assert_redirect_back_with_errors(&["mailbox"]);
    assert_eq!(Mailbox::query().count().await?, 2);

    app.put(format!(
        "/aliases/{}",
        Alias::query()
            .filter(Alias::local_part.eq("postmaster"))
            .first_or_fail()
            .await?
            .id
    ))
    .acting_as(&admin)
    .json(ChangedAlias {
        destinations: &["tendai@kopje-dental.co.zw"],
    })
    .await
    .assert_redirect();
    app.delete("/mailboxes/rudo@kopje-dental.co.zw")
        .acting_as(&admin)
        .await
        .assert_redirect_to("/mailboxes");

    let info = Alias::query()
        .with(Alias::destinations)
        .filter(Alias::local_part.eq("info"))
        .first_or_fail()
        .await?;
    assert_eq!(info.targets(), ["tendai@kopje-dental.co.zw"]);
    queue.assert_pushed_where::<MailServerJob>(|job| match &job.op {
        MailOp::PutAlias {
            source: AliasSource::Address(source),
            targets,
        } => source.as_str() == "info@kopje-dental.co.zw" && targets.len() == 1,
        _ => false,
    });

    Ok(())
}

#[laravel::test]
async fn the_first_mailbox_brings_postmaster_and_abuse(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = admin().await?;
    create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;

    app.get("/domains/kopje-dental.co.zw/first-mailbox")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Domains/FirstMailbox")
        .equals("freeGb", 10);

    app.post("/domains/kopje-dental.co.zw/first-mailbox")
        .acting_as(&admin)
        .json(FirstMailbox {
            local_part: "admin",
            password: "granite-otter-violin-mbira-sunrise",
            quota_gb: 5,
        })
        .await
        .assert_redirect_to("/domains/kopje-dental.co.zw");

    assert_eq!(
        Mailbox::query().first_or_fail().await?.address,
        "admin@kopje-dental.co.zw"
    );
    let aliases = Alias::query()
        .with(Alias::destinations)
        .order_by(Alias::address.asc())
        .get()
        .await?;
    let summary: Vec<(String, Vec<String>)> = aliases.iter().map(|a| (a.address.clone(), a.targets())).collect();
    assert_eq!(
        summary,
        [
            (
                "abuse@kopje-dental.co.zw".to_owned(),
                vec!["admin@kopje-dental.co.zw".to_owned()]
            ),
            (
                "postmaster@kopje-dental.co.zw".to_owned(),
                vec!["admin@kopje-dental.co.zw".to_owned()]
            ),
        ]
    );
    queue.assert_pushed_where::<MailServerJob>(|job| matches!(&job.op, MailOp::CreateMailbox { .. }));

    app.get("/domains/kopje-dental.co.zw/first-mailbox")
        .acting_as(&admin)
        .await
        .assert_redirect_to("/domains/kopje-dental.co.zw");

    Ok(())
}

#[laravel::test]
async fn a_domain_takes_its_aliases_with_it(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = admin().await?;
    create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    app.post("/aliases")
        .acting_as(&admin)
        .json(alias("info", &["rudo@gmail.com"]))
        .await
        .assert_redirect();

    app.delete("/domains/kopje-dental.co.zw")
        .acting_as(&admin)
        .await
        .assert_redirect_to("/domains");

    assert_eq!(Alias::query().count().await?, 0);
    queue.assert_pushed_where::<MailServerJob>(
        |job| matches!(&job.op, MailOp::DeleteAlias { source: AliasSource::Address(a) } if a.as_str() == "info@kopje-dental.co.zw"),
    );

    Ok(())
}
