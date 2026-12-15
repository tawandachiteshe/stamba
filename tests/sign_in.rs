use app::models::User;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_two_factor::{Secret, TwoFactor};

const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";

fn current_code() -> String {
    let secret: Secret = SECRET.parse().expect("a valid base32 test secret");

    TwoFactor::default().code(&secret)
}

#[laravel::test]
async fn guests_are_sent_to_sign_in(app: Application) {
    app.get("/").await.assert_redirect_to("/login");

    app.get("/login")
        .await
        .assert_ok()
        .assert_inertia()
        .component("Auth/Login");
}

#[laravel::test]
async fn a_domain_owner_without_two_step_signs_in_with_a_password(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { email: "rudo@example.com", password: "correct horse" }).await?;

    app.post("/login")
        .form([("email", "Rudo@Example.com"), ("password", "correct horse")])
        .await
        .assert_redirect_to("/")
        .assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test]
async fn a_wrong_password_says_how_many_tries_are_left(app: Application) -> laravel::Result<()> {
    create!(User::factory() { email: "rudo@example.com", password: "correct horse" }).await?;

    app.post("/login")
        .from("/login")
        .form([("email", "rudo@example.com"), ("password", "wrong")])
        .follow_redirects()
        .await
        .assert_guest()
        .assert_inertia()
        .equals(
            "errors.email",
            "That email and password don't match. 4 tries left before a 1-minute pause.",
        );

    Ok(())
}

#[laravel::test]
async fn five_wrong_passwords_pause_sign_in_even_for_the_right_one(app: Application) -> laravel::Result<()> {
    create!(User::factory() { email: "rudo@example.com", password: "correct horse" }).await?;

    for _ in 0..5 {
        app.post("/login")
            .from("/login")
            .form([("email", "rudo@example.com"), ("password", "wrong")])
            .await
            .assert_redirect_back_with_errors(&["email"]);
    }

    app.post("/login")
        .from("/login")
        .form([("email", "rudo@example.com"), ("password", "correct horse")])
        .follow_redirects()
        .await
        .assert_guest()
        .assert_inertia()
        .satisfies("errors.email", |message: String| {
            message.starts_with("Too many wrong passwords.")
        });

    Ok(())
}

#[laravel::test]
async fn with_two_step_on_the_password_alone_does_not_sign_in(app: Application) -> laravel::Result<()> {
    create!(User::factory().with_two_factor(SECRET, &[]) { email: "tatenda@example.com", password: "pw-123456" })
        .await?;

    let response = app
        .post("/login")
        .form([("email", "tatenda@example.com"), ("password", "pw-123456")])
        .await;
    response.assert_redirect_to("/two-factor").assert_guest();

    app.get("/two-factor")
        .with_cookies_from(&response)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Auth/TwoFactorChallenge");

    Ok(())
}

#[laravel::test]
async fn the_right_code_finishes_sign_in(app: Application) -> laravel::Result<()> {
    let user =
        create!(User::factory().with_two_factor(SECRET, &[]) { email: "tatenda@example.com", password: "pw-123456" })
            .await?;

    let password_step = app
        .post("/login")
        .form([("email", "tatenda@example.com"), ("password", "pw-123456")])
        .await;

    app.post("/two-factor")
        .with_cookies_from(&password_step)
        .form([("code", current_code().as_str())])
        .await
        .assert_redirect_to("/")
        .assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test]
async fn a_wrong_code_does_not_sign_in(app: Application) -> laravel::Result<()> {
    create!(User::factory().with_two_factor(SECRET, &[]) { email: "tatenda@example.com", password: "pw-123456" })
        .await?;

    let password_step = app
        .post("/login")
        .form([("email", "tatenda@example.com"), ("password", "pw-123456")])
        .await;

    app.post("/two-factor")
        .with_cookies_from(&password_step)
        .from("/two-factor")
        .form([("code", "000000")])
        .await
        .assert_redirect_back_with_errors(&["code"])
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn a_recovery_code_works_once(app: Application) -> laravel::Result<()> {
    let user = create!(
        User::factory().with_two_factor(SECRET, &["aaaaaaaaaa-bbbbbbbbbb"])
            { email: "tatenda@example.com", password: "pw-123456" }
    )
    .await?;

    let first = app
        .post("/login")
        .form([("email", "tatenda@example.com"), ("password", "pw-123456")])
        .await;
    app.post("/two-factor")
        .with_cookies_from(&first)
        .form([("recovery_code", "aaaaaaaaaa-bbbbbbbbbb")])
        .await
        .assert_authenticated_as(&user);

    let second = app
        .post("/login")
        .form([("email", "tatenda@example.com"), ("password", "pw-123456")])
        .await;
    app.post("/two-factor")
        .with_cookies_from(&second)
        .from("/two-factor")
        .form([("recovery_code", "aaaaaaaaaa-bbbbbbbbbb")])
        .await
        .assert_redirect_back_with_errors(&["recovery_code"])
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn the_code_page_needs_the_password_step_first(app: Application) {
    app.get("/two-factor").await.assert_redirect_to("/login");
}

#[laravel::test]
async fn signing_out_ends_the_session(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/logout")
        .acting_as(&user)
        .await
        .assert_redirect_to("/login")
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn keep_me_signed_in_sets_a_remember_cookie(app: Application) -> laravel::Result<()> {
    create!(User::factory() { email: "rudo@example.com", password: "correct horse" }).await?;

    let response = app
        .post("/login")
        .form([
            ("email", "rudo@example.com"),
            ("password", "correct horse"),
            ("remember", "true"),
        ])
        .await;

    response.assert_redirect_to("/").assert_authenticated();
    assert!(
        response
            .headers()
            .get_all("set-cookie")
            .iter()
            .any(|cookie| cookie.to_str().is_ok_and(|cookie| cookie.starts_with("remember_"))),
        "expected a remember-me cookie"
    );

    Ok(())
}
