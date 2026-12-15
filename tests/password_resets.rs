mod support;

use std::path::PathBuf;
use std::time::Duration;

use app::models::{AuditAction, AuditLog, User};
use laravel::testing::prelude::*;

const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
const SENT: &str = "If that address has a login here, a reset link is on its way. It works for 60 minutes.";

fn log_path() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("password-resets/smtp.log")
}

/// With the dashboard's own mailbox pointed at a fake mail server.
fn emailing_app() -> Application {
    let log = log_path();
    let _ = std::fs::remove_dir_all(log.parent().unwrap());
    std::fs::create_dir_all(log.parent().unwrap()).unwrap();
    let port = support::fake_smtp(log);
    app::testing::configure()
        .with_env("MAILSERVER_SUBMISSION_PORT", port.to_string())
        .with_env("MAILSERVER_SUBMISSION_TLS", "false")
        .with_env("DASHBOARD_MAIL_LOGIN", "dashboard@example.org")
        .with_env("DASHBOARD_MAIL_PASSWORD", "fake-smtp-accepts-anything")
        .create()
}

/// The reset link's path, once the background send has reached the fake mail server.
async fn emailed_path() -> String {
    for _ in 0..50 {
        // The body is quoted-printable: join its soft line breaks.
        let sent = std::fs::read_to_string(log_path())
            .unwrap_or_default()
            .replace("=\r\n", "");
        if let Some(at) = sent.find("/reset-password/") {
            let link = sent[at..].split_whitespace().next().unwrap();
            // `=3D` is quoted-printable for `=`.
            return link.replace("=3D", "=");
        }
        laravel::task::sleep(Duration::from_millis(100)).await;
    }
    panic!("no reset email reached the fake mail server");
}

#[laravel::test(app = emailing_app)]
async fn a_forgotten_password_is_reset_once_by_the_emailed_link(app: Application) -> laravel::Result<()> {
    let rudo = User::factory().with_two_factor(SECRET, &[]).create().await?;

    app.post("/forgot-password")
        .from("/forgot-password")
        .form([("email", "nobody@kopje-dental.co.zw")])
        .await
        .assert_redirect_to("/forgot-password")
        .assert_session_has("status", SENT);
    app.post("/forgot-password")
        .from("/forgot-password")
        .form([("email", rudo.email.as_str())])
        .await
        .assert_redirect_to("/forgot-password")
        .assert_session_has("status", SENT);

    let path = emailed_path().await;
    let sent = std::fs::read_to_string(log_path())?;
    assert!(sent.contains(&format!("RCPT TO:<{}>", rudo.email)));
    assert_eq!(
        sent.matches("RCPT TO:").count(),
        1,
        "nothing goes to an unknown address"
    );

    let (_, query) = path.split_once("?email=").expect("the link names the account");
    app.get(path.as_str())
        .await
        .assert_inertia()
        .component("Auth/ResetPassword")
        .equals("valid", true);
    let token = path
        .trim_start_matches("/reset-password/")
        .split('?')
        .next()
        .unwrap()
        .to_owned();
    let email = query.replace("%40", "@");
    let reset = [
        ("token", token.as_str()),
        ("email", email.as_str()),
        ("password", "granite-otter-violin"),
        ("password_confirmation", "granite-otter-violin"),
    ];
    app.post("/reset-password")
        .form(reset)
        .await
        .assert_redirect_to("/login");

    let changed = User::find_or_fail(rudo.id).await?;
    assert!(laravel::hash::check("granite-otter-violin", &changed.password).await);
    assert!(changed.has_two_factor(), "a reset leaves two-step sign-in as it was");

    app.post("/reset-password")
        .from(path.as_str())
        .form(reset)
        .await
        .assert_redirect_back_with_errors(&["email"]);
    Ok(())
}

#[laravel::test]
async fn without_email_the_page_says_to_ask_an_admin(app: Application) -> laravel::Result<()> {
    app.get("/forgot-password")
        .await
        .assert_inertia()
        .component("Auth/ForgotPassword")
        .equals("canEmail", false);
    Ok(())
}

#[laravel::test]
async fn an_admin_can_copy_a_reset_link_for_someone_else(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().with_two_factor(SECRET, &[]).create().await?;
    let rudo = User::factory().with_two_factor(SECRET, &[]).create().await?;
    let url = format!("/settings/people/{}/password-reset-link", rudo.id);

    app.post(url.as_str()).acting_as(&rudo).await.assert_forbidden();
    app.post(format!("/settings/people/{}/password-reset-link", admin.id))
        .acting_as(&admin)
        .await
        .assert_forbidden();

    let made = app.post(url.as_str()).acting_as(&admin).await;
    made.assert_ok();
    let link = made.json()["link"].as_str().unwrap().to_owned();
    let path = &link[link.find("/reset-password/").unwrap()..];
    app.get(path).await.assert_inertia().equals("valid", true);
    assert_eq!(
        AuditLog::query().first_or_fail().await?.action,
        AuditAction::PasswordResetLinkMade
    );

    app.post(url.as_str()).acting_as(&admin).await.assert_status(429);
    Ok(())
}
