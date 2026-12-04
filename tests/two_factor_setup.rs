use app::models::User;
use laravel::testing::prelude::*;
use laravel_two_factor::{Secret, TwoFactor};

#[laravel::test]
async fn an_admin_without_two_step_must_set_it_up_first(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;

    app.get("/")
        .acting_as(&admin)
        .await
        .assert_redirect_to("/settings/two-factor");

    Ok(())
}

#[laravel::test]
async fn a_domain_owner_may_use_the_dashboard_without_two_step(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;

    app.get("/")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Overview")
        .equals("user.role", "domain_owner")
        .missing("user.password")
        .missing("user.twoFactorSecret");

    Ok(())
}

#[laravel::test]
async fn setup_shows_the_same_key_until_it_is_confirmed(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;

    let first = app.get("/settings/two-factor").acting_as(&admin).await;
    let first_key = first
        .assert_ok()
        .assert_inertia()
        .component("Settings/TwoFactor")
        .prop("setupKey")
        .cloned();

    let admin = User::find_or_fail(admin.id).await?;
    let second_key = app
        .get("/settings/two-factor")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .prop("setupKey")
        .cloned();

    assert!(first_key.is_some());
    assert_eq!(first_key, second_key);

    Ok(())
}

#[laravel::test]
async fn confirming_with_a_code_turns_two_step_on_and_shows_recovery_codes(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    app.get("/settings/two-factor").acting_as(&admin).await.assert_ok();

    let admin = User::find_or_fail(admin.id).await?;
    let secret: Secret = admin
        .two_factor_secret
        .as_deref()
        .expect("setup stored a secret")
        .parse()?;
    let code = TwoFactor::default().code(&secret);

    let confirmed = app
        .post("/settings/two-factor")
        .acting_as(&admin)
        .form([("code", code.as_str())])
        .await;
    confirmed.assert_redirect_to("/settings/two-factor");

    let admin = User::find_or_fail(admin.id).await?;
    assert!(admin.has_two_factor());
    assert_eq!(admin.two_factor_recovery_codes.as_deref().map(Vec::len), Some(8));

    app.get("/settings/two-factor")
        .acting_as(&admin)
        .with_cookies_from(&confirmed)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("enabled", true)
        .has_flash("recoveryCodes");

    app.get("/").acting_as(&admin).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn a_wrong_setup_code_leaves_two_step_off(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    app.get("/settings/two-factor").acting_as(&admin).await.assert_ok();
    let admin = User::find_or_fail(admin.id).await?;

    app.post("/settings/two-factor")
        .acting_as(&admin)
        .from("/settings/two-factor")
        .form([("code", "000000")])
        .await
        .assert_redirect_back_with_errors(&["code"]);

    assert!(!User::find_or_fail(admin.id).await?.has_two_factor());

    Ok(())
}
