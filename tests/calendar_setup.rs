use app::http::handlers::calendar_profiles;
use app::models::{Domain, JobRun, JobRunStatus, Mailbox, User};
use laravel::model::create;
use laravel::prelude::*;
use laravel::testing::prelude::*;
use laravel::url;

const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";

fn with_dav_host() -> Application {
    app::testing::configure()
        .with_env("MAILSERVER_DAV_HOSTNAME", "dav.chiteshe.co.zw")
        .create()
}

/// Let's Encrypt-style files for `mail.chiteshe.co.zw`: a P-256 key and its certificate.
fn with_signing() -> Application {
    use openssl::asn1::Asn1Time;
    use openssl::ec::{EcGroup, EcKey};
    use openssl::hash::MessageDigest;
    use openssl::nid::Nid;
    use openssl::pkey::PKey;
    use openssl::x509::{X509Builder, X509NameBuilder};

    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("profile-signing");
    std::fs::create_dir_all(&dir).unwrap();
    let key =
        PKey::from_ec_key(EcKey::generate(&EcGroup::from_curve_name(Nid::X9_62_PRIME256V1).unwrap()).unwrap()).unwrap();
    let mut name = X509NameBuilder::new().unwrap();
    name.append_entry_by_nid(Nid::COMMONNAME, "mail.chiteshe.co.zw")
        .unwrap();
    let name = name.build();
    let mut certificate = X509Builder::new().unwrap();
    certificate.set_version(2).unwrap();
    certificate.set_subject_name(&name).unwrap();
    certificate.set_issuer_name(&name).unwrap();
    certificate.set_pubkey(&key).unwrap();
    certificate
        .set_not_before(&Asn1Time::days_from_now(0).unwrap())
        .unwrap();
    certificate
        .set_not_after(&Asn1Time::days_from_now(90).unwrap())
        .unwrap();
    certificate.sign(&key, MessageDigest::sha256()).unwrap();
    std::fs::write(dir.join("fullchain.pem"), certificate.build().to_pem().unwrap()).unwrap();
    std::fs::write(dir.join("privkey.pem"), key.private_key_to_pem_pkcs8().unwrap()).unwrap();

    app::testing::configure()
        .with_env("MAILSERVER_DAV_HOSTNAME", "dav.chiteshe.co.zw")
        .with_env(
            "MOBILECONFIG_SIGNING_CERT",
            dir.join("fullchain.pem").display().to_string(),
        )
        .with_env(
            "MOBILECONFIG_SIGNING_KEY",
            dir.join("privkey.pem").display().to_string(),
        )
        .create()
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

/// The path and query of an absolute URL, which is what the test client requests.
fn path_of(link: &str) -> &str {
    let after_scheme = link.split_once("://").map_or(link, |(_, rest)| rest);
    after_scheme.find('/').map_or("/", |at| &after_scheme[at..])
}

#[laravel::test(app = with_dav_host)]
async fn owners_get_setup_details_for_their_mailboxes(app: Application) -> laravel::Result<()> {
    let own = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    let other = create!(Domain::factory() { name: "harare-bakehouse.com" }).await?;
    mailbox(&own, "rudo").await?;
    mailbox(&own, "reception").await?;
    mailbox(&other, "orders").await?;
    create!(JobRun {
        operation: "set_up_calendars",
        subject: "rudo@kopje-dental.co.zw",
        status: JobRunStatus::Failed,
        message: Some("Calendar not created: the calendar server didn't answer"),
    })
    .await?;
    let owner = User::factory().has(User::domains, &own).create().await?;

    app.get("/calendars")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Calendars/Index")
        .equals("davHost", "dav.chiteshe.co.zw")
        .has_count("mailboxes", 2)
        .equals("mailboxes.0.address", "reception@kopje-dental.co.zw")
        .equals("mailboxes.0.collections.state", "missing")
        .equals("mailboxes.1.collections.state", "failed")
        .has("mailboxes.1.phoneLink");

    Ok(())
}

#[laravel::test(app = with_dav_host)]
async fn the_profile_downloads_for_people_who_manage_the_mailbox(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().with_two_factor(SECRET, &[]).create().await?;
    let domain = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    mailbox(&domain, "rudo").await?;
    let stranger = User::factory().create().await?;

    app.get("/mailboxes/rudo@kopje-dental.co.zw/calendar-profile")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_download("rudo-at-kopje-dental.co.zw.mobileconfig")
        .assert_header_contains("content-type", "application/x-apple-aspen-config")
        .assert_see("<string>/rudo@kopje-dental.co.zw/</string>");
    app.get("/mailboxes/rudo@kopje-dental.co.zw/calendar-profile")
        .acting_as(&stranger)
        .await
        .assert_forbidden();
    app.get("/mailboxes/rudo@kopje-dental.co.zw/calendar-profile/qr")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_header_contains("content-type", "image/svg+xml")
        .assert_see("<svg");
    app.get("/mailboxes/rudo@kopje-dental.co.zw/calendar-profile/qr")
        .acting_as(&stranger)
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test(app = with_dav_host)]
async fn the_phone_link_needs_its_signature_not_a_login(app: Application) -> laravel::Result<()> {
    let domain = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    let rudo = mailbox(&domain, "rudo").await?;
    mailbox(&domain, "reception").await?;
    let link = url::temporary_signed_route(calendar_profiles::show, 30.minutes(), &rudo)?;

    app.get(path_of(&link))
        .await
        .assert_ok()
        .assert_see("<string>rudo@kopje-dental.co.zw</string>");
    app.get("/calendar-profiles/rudo@kopje-dental.co.zw")
        .await
        .assert_forbidden();
    // Pointing a valid link at someone else's mailbox breaks the signature.
    let tampered = path_of(&link).replace("rudo", "reception");
    assert_ne!(tampered, path_of(&link));
    app.get(tampered).await.assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn without_a_dav_host_the_page_says_what_to_set(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().with_two_factor(SECRET, &[]).create().await?;

    app.get("/calendars")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("davHost", serde_json::Value::Null);

    Ok(())
}

#[laravel::test(app = with_signing)]
async fn with_a_certificate_the_profile_is_signed(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().with_two_factor(SECRET, &[]).create().await?;
    let domain = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    mailbox(&domain, "rudo").await?;

    let response = app
        .get("/mailboxes/rudo@kopje-dental.co.zw/calendar-profile")
        .acting_as(&admin)
        .await;
    response
        .assert_ok()
        .assert_header_contains("content-type", "application/x-apple-aspen-config")
        // Signed data carries the profile and the signer's certificate inside it.
        .assert_see("<string>/rudo@kopje-dental.co.zw/</string>")
        .assert_see("mail.chiteshe.co.zw");
    assert!(
        !response.text().starts_with("<?xml"),
        "wrapped in a signature, not plain XML"
    );

    app.get("/calendars")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("profileSigning.state", "signed")
        .equals("profileSigning.name", "mail.chiteshe.co.zw");
    Ok(())
}
