use app::models::Domain;
use laravel::model::create;
use laravel::testing::prelude::*;

const OUTLOOK_REQUEST: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<Autodiscover xmlns="http://schemas.microsoft.com/exchange/autodiscover/outlook/requestschema/2006">
  <Request>
    <EMailAddress>rudo@kopje-dental.co.zw</EMailAddress>
    <AcceptableResponseSchema>http://schemas.microsoft.com/exchange/autodiscover/outlook/responseschema/2006a</AcceptableResponseSchema>
  </Request>
</Autodiscover>"#;

async fn kopje() -> laravel::Result<Domain> {
    create!(Domain {
        name: "kopje-dental.co.zw",
        quota_gb: 10,
    })
    .await
}

#[laravel::test]
async fn thunderbird_gets_imap_and_smtp_with_the_address_as_username(app: Application) -> laravel::Result<()> {
    kopje().await?;

    let answer = app
        .get("/mail/config-v1.1.xml?emailaddress=rudo@kopje-dental.co.zw")
        .header("host", "autoconfig.kopje-dental.co.zw")
        .await;
    answer
        .assert_ok()
        .assert_header_contains("content-type", "application/xml");
    let xml = answer.text();
    assert!(xml.contains("<domain>kopje-dental.co.zw</domain>"));
    assert!(xml.contains(r#"<incomingServer type="imap">"#));
    assert!(xml.contains("<port>993</port>") && xml.contains("<socketType>SSL</socketType>"));
    assert!(xml.contains(r#"<outgoingServer type="smtp">"#));
    assert!(xml.contains("<port>587</port>") && xml.contains("<socketType>STARTTLS</socketType>"));
    assert_eq!(xml.matches("<username>%EMAILADDRESS%</username>").count(), 2);
    assert_eq!(
        xml.matches("<hostname>mail.chiteshe.co.zw</hostname>").count(),
        2,
        "the server from .env"
    );
    Ok(())
}

#[laravel::test]
async fn outlook_gets_imap_and_smtp(app: Application) -> laravel::Result<()> {
    kopje().await?;

    let answer = app
        .post("/Autodiscover/Autodiscover.xml")
        .header("host", "autodiscover.kopje-dental.co.zw")
        .header("content-type", "text/xml")
        .body(OUTLOOK_REQUEST)
        .await;
    answer.assert_ok();
    let xml = answer.text();
    assert!(xml.contains("<Type>IMAP</Type>") && xml.contains("<Port>993</Port>"));
    assert!(xml.contains("<Type>SMTP</Type>") && xml.contains("<Port>587</Port>"));
    assert!(
        !xml.contains("LoginName"),
        "Outlook then signs in with the full address"
    );
    Ok(())
}

#[laravel::test]
async fn a_domain_this_dashboard_does_not_manage_gets_nothing(app: Application) -> laravel::Result<()> {
    kopje().await?;

    app.get("/mail/config-v1.1.xml?emailaddress=someone@elsewhere.example")
        .header("host", "autoconfig.elsewhere.example")
        .await
        .assert_not_found();
    app.post("/autodiscover/autodiscover.xml")
        .header("host", "autodiscover.elsewhere.example")
        .header("content-type", "text/xml")
        .body(OUTLOOK_REQUEST)
        .await
        .assert_not_found();
    Ok(())
}

/// No database: requests for a foreign host must be turned away before anything reads it.
fn production_app() -> Application {
    app::configure()
        .with_env("APP_ENV", "production")
        .with_env("APP_URL", "https://stamba.umbiro.com")
        .create()
}

#[laravel::test(app = production_app)]
async fn the_dashboard_still_answers_only_at_its_own_host(app: Application) {
    app.get("/login")
        .header("host", "autoconfig.kopje-dental.co.zw")
        .await
        .assert_status(400);
    app.get("/forgot-password")
        .header("host", "evil.example")
        .await
        .assert_status(400);
}
