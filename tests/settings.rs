mod support;

use std::path::PathBuf;

use app::jobs::SendInvitation;
use app::models::{AuditAction, AuditLog, Domain, Role, User};
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::prelude::*;

const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
const RUDO: &str = "rudo@kopje-dental.co.zw";

fn root(test: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("settings").join(test)
}

/// With the dashboard's own mailbox pointed at a fake mail server.
fn emailing_app(test: &str) -> Application {
    let root = root(test);
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let port = support::fake_smtp(root.join("smtp.log"));
    app::testing::configure()
        .with_env("APP_URL", "https://dash.example.com")
        .with_env("MAILSERVER_SUBMISSION_PORT", port.to_string())
        .with_env("MAILSERVER_SUBMISSION_TLS", "false")
        .with_env("DASHBOARD_MAIL_LOGIN", "dashboard@example.com")
        .with_env("DASHBOARD_MAIL_PASSWORD", "fake-smtp-accepts-anything")
        .create()
}

fn invite_app() -> Application {
    emailing_app("invite")
}

fn accept_app() -> Application {
    emailing_app("accept")
}

async fn admin() -> laravel::Result<User> {
    User::factory().admin().with_two_factor(SECRET, &[]).create().await
}

async fn kopje() -> laravel::Result<Domain> {
    create!(Domain::factory() { name: "kopje-dental.co.zw" }).await
}

#[derive(serde::Serialize)]
struct NewPerson<'a> {
    name: &'a str,
    email: &'a str,
    role: Role,
    domains: &'a [&'a str],
}

const RUDO_OWNER: NewPerson<'static> = NewPerson {
    name: "Rudo Moyo",
    email: RUDO,
    role: Role::DomainOwner,
    domains: &["kopje-dental.co.zw"],
};

#[laravel::test]
async fn domain_owners_never_see_settings(app: Application) -> laravel::Result<()> {
    let domain = kopje().await?;
    let owner = User::factory()
        .has(User::domains, &domain)
        .with_two_factor(SECRET, &[])
        .create()
        .await?;
    for page in ["/settings", "/settings/people", "/settings/exports", "/settings/server"] {
        app.get(page).acting_as(&owner).await.assert_forbidden();
    }
    app.post("/settings/people")
        .acting_as(&owner)
        .json(RUDO_OWNER)
        .await
        .assert_forbidden();
    assert_eq!(User::query().count().await?, 1);
    Ok(())
}

#[laravel::test(app = invite_app)]
async fn an_invited_owner_gets_their_domains_and_an_email(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = admin().await?;
    kopje().await?;

    app.post("/settings/people")
        .acting_as(&admin)
        .from("/settings/people")
        .json(NewPerson {
            domains: &[],
            ..RUDO_OWNER
        })
        .await
        .assert_invalid(&["domains"]);
    app.post("/settings/people")
        .acting_as(&admin)
        .from("/settings/people")
        .json(RUDO_OWNER)
        .await
        .assert_redirect_to("/settings/people");

    let rudo = User::query().filter(User::email.eq(RUDO)).first_or_fail().await?;
    assert!(rudo.is_invited());
    assert_eq!(rudo.role, Role::DomainOwner);
    assert_eq!(rudo.domains().get().await?.len(), 1);
    queue.assert_pushed_where::<SendInvitation>(|job| job.user_id == rudo.id);
    let audit = AuditLog::query().first_or_fail().await?;
    assert_eq!(
        (audit.action, audit.subject.as_str()),
        (AuditAction::PersonInvited, RUDO)
    );

    app.post("/settings/people")
        .acting_as(&admin)
        .from("/settings/people")
        .json(RUDO_OWNER)
        .await
        .assert_invalid(&["email"]);

    app.get("/settings/people")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .component("Settings/People")
        .equals("canEmail", true)
        .has_count("people", 2);
    Ok(())
}

/// The link in the last invitation the fake mail server took.
fn emailed_link(test: &str) -> String {
    // The body is quoted-printable: join its soft line breaks.
    let sent = std::fs::read_to_string(root(test).join("smtp.log"))
        .unwrap()
        .replace("=\r\n", "");
    let at = sent.rfind("https://dash.example.com/invitations/").unwrap();
    sent[at..].split_whitespace().next().unwrap().to_owned()
}

#[laravel::test(app = accept_app)]
async fn the_emailed_link_sets_a_password_once(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    let domain = kopje().await?;
    let rudo = create!(User {
        name: "Rudo Moyo",
        email: RUDO,
        password: "not-usable-0123456789",
        role: Role::DomainOwner,
        invitation_token: Some("placeholder"),
        invited_at: Some(laravel::now()),
    })
    .await?;
    rudo.domains().attach(&domain).await?;

    app.job(SendInvitation {
        user_id: rudo.id,
        by: admin.name.clone(),
    })
    .await
    .assert_succeeded();
    let sent = std::fs::read_to_string(root("accept").join("smtp.log"))?.replace("=\r\n", "");
    assert!(sent.contains(&format!("RCPT TO:<{RUDO}>")));
    assert!(sent.contains("as the owner of kopje-dental.co.zw"));
    let link = emailed_link("accept");
    let path = link.trim_start_matches("https://dash.example.com");
    let token = path.trim_start_matches("/invitations/");
    let stored = User::query().filter(User::email.eq(RUDO)).first_or_fail().await?;
    assert_eq!(
        stored.invitation_token.as_deref(),
        Some(app::invitations::digest(token).as_str())
    );
    assert_ne!(
        stored.invitation_token.as_deref(),
        Some(token),
        "only the digest is kept"
    );

    app.get(path)
        .await
        .assert_inertia()
        .component("Auth/Invitation")
        .equals("valid", true)
        .equals("email", RUDO);
    app.post(path)
        .from(path)
        .form([("password", "short"), ("password_confirmation", "short")])
        .await
        .assert_invalid(&["password"]);
    app.post(path)
        .form([
            ("password", "granite-otter-violin"),
            ("password_confirmation", "granite-otter-violin"),
        ])
        .await
        .assert_redirect_to("/");

    let accepted = User::query().filter(User::email.eq(RUDO)).first_or_fail().await?;
    assert!(!accepted.is_invited());
    assert!(laravel::hash::check("granite-otter-violin", &accepted.password).await);

    app.get(path).await.assert_inertia().equals("valid", false);
    app.post(path)
        .form([
            ("password", "someone-else-entirely"),
            ("password_confirmation", "someone-else-entirely"),
        ])
        .await
        .assert_status(410);
    Ok(())
}

#[laravel::test]
async fn a_new_link_replaces_the_old_and_links_expire(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    let rudo = create!(User {
        name: "Rudo Moyo",
        email: RUDO,
        password: "not-usable-0123456789",
        role: Role::Admin,
        invitation_token: Some("placeholder"),
        invited_at: Some(laravel::now()),
    })
    .await?;
    let link = |answer: &laravel::testing::TestResponse| {
        let json = answer.json();
        json["link"].as_str().unwrap().to_owned()
    };
    let url = format!("/settings/people/{}/invitation-link", rudo.id);
    let first = link(&app.post(url.as_str()).acting_as(&admin).await);
    let second = link(&app.post(url.as_str()).acting_as(&admin).await);
    let path = |link: &str| {
        link.split_once("/invitations/")
            .map(|(_, token)| format!("/invitations/{token}"))
            .unwrap()
    };

    app.get(path(&first)).await.assert_inertia().equals("valid", false);
    app.get(path(&second)).await.assert_inertia().equals("valid", true);

    let mut stale = User::query().filter(User::email.eq(RUDO)).first_or_fail().await?;
    update!(stale {
        invited_at: Some(laravel::now().minus(8.days()).timestamp())
    })
    .await?;
    app.get(path(&second)).await.assert_inertia().equals("valid", false);
    Ok(())
}

#[laravel::test]
async fn roles_and_domains_change_with_an_audit_entry(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    let domain = kopje().await?;
    let farai = User::factory().with_two_factor(SECRET, &[]).create().await?;

    app.put(format!("/settings/people/{}/domains", farai.id))
        .acting_as(&admin)
        .from("/settings/people")
        .json(serde_json::json!({ "domains": ["kopje-dental.co.zw"] }))
        .await
        .assert_redirect_to("/settings/people");
    assert_eq!(farai.domains().get().await?[0].id, domain.id);

    app.put(format!("/settings/people/{}/role", farai.id))
        .acting_as(&admin)
        .from("/settings/people")
        .json(serde_json::json!({ "role": "admin" }))
        .await
        .assert_redirect_to("/settings/people");
    let promoted = User::query().filter(User::id.eq(farai.id)).first_or_fail().await?;
    assert_eq!(promoted.role, Role::Admin);
    app.put(format!("/settings/people/{}/domains", farai.id))
        .acting_as(&admin)
        .from("/settings/people")
        .json(serde_json::json!({ "domains": [] }))
        .await
        .assert_invalid(&["domains"]);

    let actions: Vec<AuditAction> = AuditLog::query()
        .order_by(AuditLog::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|entry| entry.action)
        .collect();
    assert_eq!(actions, [AuditAction::DomainsAssigned, AuditAction::RoleChanged]);

    app.put(format!("/settings/people/{}/role", admin.id))
        .acting_as(&admin)
        .json(serde_json::json!({ "role": "domain_owner" }))
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn removing_someone_ends_their_login_but_not_yours(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    let farai = User::factory().with_two_factor(SECRET, &[]).create().await?;

    app.delete(format!("/settings/people/{}", admin.id))
        .acting_as(&admin)
        .await
        .assert_forbidden();
    app.delete(format!("/settings/people/{}", farai.id))
        .acting_as(&admin)
        .from("/settings/people")
        .await
        .assert_redirect_to("/settings/people");
    assert_eq!(User::query().count().await?, 1);
    let audit = AuditLog::query().first_or_fail().await?;
    assert_eq!(audit.action, AuditAction::PersonRemoved);
    Ok(())
}

#[laravel::test]
async fn server_and_exports_tabs_render_and_activity_is_recorded(app: Application) -> laravel::Result<()> {
    let admin = admin().await?;
    assert!(admin.last_active_at.is_none());

    app.get("/settings/server")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .component("Settings/Server")
        .equals("checks.0.label", "Mail server hostname")
        .equals("checks.2.label", "Blacklists")
        .equals("checks.3.status", "Not set");
    app.get("/settings/exports")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .component("Settings/Exports")
        .has_count("exports", 0);

    let seen = User::query().filter(User::id.eq(admin.id)).first_or_fail().await?;
    assert!(seen.last_active_at.is_some());
    Ok(())
}
