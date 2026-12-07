mod support;

use app::dns::lookup::Question;
use app::dns::web::Reply;
use app::models::{DkimKey, DnsCheck, Domain, User};
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;
use support::{FakeDns, swap_dns};

const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
const DOMAIN: &str = "kopje-dental.co.zw";

async fn admin() -> laravel::Result<User> {
    User::factory().admin().with_two_factor(SECRET, &[]).create().await
}

/// Adds the domain the way an admin does and returns its DKIM public key.
async fn add_domain(app: &Application, admin: &User) -> laravel::Result<String> {
    let queue = queue::fake();
    app.post("/domains")
        .acting_as(admin)
        .form([("name", DOMAIN)])
        .await
        .assert_redirect();
    drop(queue);
    let domain = Domain::query().filter(Domain::name.eq(DOMAIN)).first_or_fail().await?;
    let key = DkimKey::query()
        .filter(DkimKey::domain_id.eq(domain.id))
        .first_or_fail()
        .await?;
    Ok(key.public_key)
}

fn publish_required(dns: &FakeDns, public_key: &str) {
    dns.publish(DOMAIN, Question::Mx, &["10 mail.chiteshe.co.zw."]);
    dns.publish(
        DOMAIN,
        Question::Txt,
        &["google-site-verification=abc", "v=spf1 mx -all"],
    );
    dns.publish(
        &format!("mail._domainkey.{DOMAIN}"),
        Question::Txt,
        &[&format!("v=DKIM1; h=sha256; k=rsa; p={public_key}")],
    );
}

#[laravel::test]
async fn the_verify_step_waits_for_the_first_check(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    add_domain(&app, &admin).await?;

    app.get(format!("/domains/{DOMAIN}/verify"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Domains/Verify")
        .has_count("records", 0)
        .equals("checkedAt", serde_json::Value::Null)
        .equals("canContinue", false);

    Ok(())
}

#[laravel::test]
async fn checking_saves_what_each_record_shows(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    let public_key = add_domain(&app, &admin).await?;
    let dns = swap_dns(&app, FakeDns::default());
    publish_required(&dns, &public_key);
    dns.publish(
        &format!("_dmarc.{DOMAIN}"),
        Question::Txt,
        &["v=DMARC1; p=none; rua=mailto:postmaster@kopje-dental.co.zw.kopje-dental.co.zw"],
    );
    dns.publish(&format!("autodiscover.{DOMAIN}"), Question::A, &["104.21.48.11"]);

    let verify = format!("/domains/{DOMAIN}/verify");
    app.post(format!("/domains/{DOMAIN}/dns-checks"))
        .acting_as(&admin)
        .from(&verify)
        .await
        .assert_redirect_to(&verify);

    let page = app.get(&verify).acting_as(&admin).await;
    let page = page.assert_ok().assert_inertia();
    page.equals("dnsHost", "Cloudflare")
        .equals("canContinue", true)
        .equals("records.0.type", "MX")
        .equals("records.0.status", "found")
        .equals("records.1.status", "found")
        .equals("records.2.status", "found")
        .equals("records.3.status", "mismatch")
        .equals("records.4.status", "pending")
        .equals("records.5.status", "mismatch")
        .equals("records.5.found", "104.21.48.11 (an address, not a name)");

    app.get("/domains")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("domains.0.dns.found", 3)
        .equals("domains.0.dns.requiredOk", true);

    Ok(())
}

#[laravel::test]
async fn a_missing_dkim_record_blocks_the_next_step(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    add_domain(&app, &admin).await?;
    let dns = swap_dns(&app, FakeDns::default());
    dns.publish(DOMAIN, Question::Mx, &["10 mail.chiteshe.co.zw."]);
    dns.publish(DOMAIN, Question::Txt, &["v=spf1 mx -all"]);

    app.post(format!("/domains/{DOMAIN}/dns-checks"))
        .acting_as(&admin)
        .await
        .assert_redirect();

    app.get(format!("/domains/{DOMAIN}/verify"))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("records.2.status", "pending")
        .equals("canContinue", false);

    Ok(())
}

#[laravel::test]
async fn found_records_warn_while_public_resolvers_lag(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    let public_key = add_domain(&app, &admin).await?;
    let dns = swap_dns(&app, FakeDns::lagging());
    publish_required(&dns, &public_key);

    app.post(format!("/domains/{DOMAIN}/dns-checks"))
        .acting_as(&admin)
        .await
        .assert_redirect();

    let page = app.get(format!("/domains/{DOMAIN}/verify")).acting_as(&admin).await;
    let page = page.assert_inertia();
    let hint = page
        .prop("records.0.hint")
        .and_then(|hint| hint.as_str())
        .unwrap_or_default();
    assert_eq!(
        page.prop("records.0.status").and_then(|status| status.as_str()),
        Some("found")
    );
    assert!(hint.contains("1.1.1.1 and 8.8.8.8 still show the old answer"), "{hint}");

    Ok(())
}

#[laravel::test]
async fn every_check_is_kept(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    add_domain(&app, &admin).await?;
    swap_dns(&app, FakeDns::default());
    let domain = Domain::query().filter(Domain::name.eq(DOMAIN)).first_or_fail().await?;

    for _ in 0..2 {
        app.post(format!("/domains/{DOMAIN}/dns-checks"))
            .acting_as(&admin)
            .await
            .assert_redirect();
        app.travel(1.minutes());
    }

    let latest = DnsCheck::latest(domain.id).await?;
    assert_eq!(DnsCheck::query().count().await?, 2 * latest.len() as u64);

    Ok(())
}

#[laravel::test]
async fn owners_can_check_only_their_own_domains(app: Application) -> laravel::Result<()> {
    let theirs = create!(Domain::factory() { name: "harare-bakehouse.com" }).await?;
    let own = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    let owner = User::factory().has(User::domains, &own).create().await?;
    swap_dns(&app, FakeDns::default());

    app.post("/domains/harare-bakehouse.com/dns-checks")
        .acting_as(&owner)
        .await
        .assert_forbidden();
    app.get("/domains/harare-bakehouse.com/verify")
        .acting_as(&owner)
        .await
        .assert_forbidden();
    app.post("/domains/kopje-dental.co.zw/dns-checks")
        .acting_as(&owner)
        .await
        .assert_redirect();
    assert_eq!(
        DnsCheck::query()
            .filter(DnsCheck::domain_id.eq(theirs.id))
            .count()
            .await?,
        0
    );

    Ok(())
}

#[laravel::test]
async fn the_add_form_says_where_dns_and_mail_are_today(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    create!(Domain::factory() { name: "harare-bakehouse.com" }).await?;
    let dns = swap_dns(&app, FakeDns::default());
    dns.publish(
        "msasa-pharmacy.com",
        Question::Mx,
        &["1 aspmx.l.google.com.", "5 alt1.aspmx.l.google.com."],
    );

    let found = app
        .get("/domain-lookup?name=Msasa-Pharmacy.com")
        .acting_as(&admin)
        .await;
    found.assert_ok();
    let json = found.json();
    assert_eq!(json["state"], "registered");
    assert_eq!(json["dnsHost"], "Cloudflare");
    assert_eq!(json["nameserver"], "elsa.ns.cloudflare.com");
    assert_eq!(json["mailProvider"], "Google Workspace");
    assert_eq!(json["mx"][0], "aspmx.l.google.com");
    assert_eq!(json["mxIsHere"], false);

    let taken = app
        .get("/domain-lookup?name=harare-bakehouse.com")
        .acting_as(&admin)
        .await;
    assert_eq!(taken.json()["state"], "onServer");
    let invalid = app.get("/domain-lookup?name=https://x").acting_as(&admin).await;
    assert_eq!(invalid.json()["state"], "invalid");

    let owner = User::factory().create().await?;
    app.get("/domain-lookup?name=example.com")
        .acting_as(&owner)
        .await
        .assert_forbidden();

    Ok(())
}

fn with_calendars() -> Application {
    app::testing::configure()
        .with_env("MAILSERVER_DAV_HOSTNAME", "dav.chiteshe.co.zw")
        .create()
}

async fn check_status(purpose: &str) -> laravel::Result<(String, Option<String>)> {
    let row = DnsCheck::query()
        .filter(DnsCheck::purpose.eq(purpose))
        .order_by(DnsCheck::id.desc())
        .first_or_fail()
        .await?;
    Ok((
        serde_json::to_value(row.status)?
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        row.found,
    ))
}

/// Behind Cloudflare: no usable SRV records and proxied setup names, but apps get what they need.
#[laravel::test(app = with_calendars)]
async fn what_apps_get_on_the_web_counts_where_dns_cannot_show_it(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    let public_key = add_domain(&app, &admin).await?;
    let dns = swap_dns(&app, FakeDns::default());
    publish_required(&dns, &public_key);
    dns.publish(
        &format!("_carddavs._tcp.{DOMAIN}"),
        Question::Srv,
        &["0 1 443 _dc-srv.880c3b48f8b7._carddavs._tcp.kopje-dental.co.zw."],
    );
    dns.publish(&format!("autoconfig.{DOMAIN}"), Question::A, &["104.21.48.11"]);
    dns.publish(&format!("autodiscover.{DOMAIN}"), Question::A, &["104.21.48.11"]);
    let redirect = |to: &str| Reply {
        status: 301,
        location: Some(to.to_owned()),
        body: String::new(),
    };
    dns.serve(
        &format!("https://{DOMAIN}/.well-known/caldav"),
        redirect("https://dav.chiteshe.co.zw/"),
    );
    // A redirect somewhere else isn't the calendar server.
    dns.serve(
        &format!("https://{DOMAIN}/.well-known/carddav"),
        redirect("https://www.kopje-dental.co.zw/"),
    );
    dns.serve(
        &format!("https://autoconfig.{DOMAIN}/mail/config-v1.1.xml"),
        Reply {
            status: 200,
            location: None,
            body: r#"<?xml version="1.0"?><clientConfig version="1.1"></clientConfig>"#.to_owned(),
        },
    );
    // Proxied, but the proxy doesn't reach the dashboard: its own error page.
    dns.serve(
        &format!("https://autodiscover.{DOMAIN}/autodiscover/autodiscover.xml"),
        Reply {
            status: 404,
            location: None,
            body: "404 page not found".to_owned(),
        },
    );

    app.post(format!("/domains/{DOMAIN}/dns-checks"))
        .acting_as(&admin)
        .await
        .assert_redirect();

    let (status, found) = check_status("caldav").await?;
    assert_eq!(status, "found");
    assert_eq!(
        found.as_deref(),
        Some("https://kopje-dental.co.zw/.well-known/caldav → https://dav.chiteshe.co.zw/")
    );
    assert_eq!(check_status("carddav").await?.0, "mismatch");
    let (status, found) = check_status("autoconfig").await?;
    assert_eq!(status, "found");
    assert!(
        found
            .unwrap_or_default()
            .contains("answering with this server's settings")
    );
    assert_eq!(check_status("autodiscover").await?.0, "mismatch");
    Ok(())
}
