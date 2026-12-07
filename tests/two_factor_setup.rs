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

const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";

fn current_code() -> String {
    TwoFactor::default().code(&SECRET.parse().expect("a valid base32 secret"))
}

#[laravel::test]
async fn new_recovery_codes_need_a_current_code_and_replace_the_old(app: Application) -> laravel::Result<()> {
    let admin = User::factory()
        .admin()
        .with_two_factor(SECRET, &["old-code-1", "old-code-2"])
        .create()
        .await?;

    app.get("/settings/two-factor")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("enabled", true)
        .equals("recoveryCodesLeft", 2);

    app.post("/settings/two-factor/recovery-codes")
        .acting_as(&admin)
        .from("/settings/two-factor")
        .form([("code", "000000")])
        .await
        .assert_redirect_back_with_errors(&["code"]);

    let replaced = app
        .post("/settings/two-factor/recovery-codes")
        .acting_as(&admin)
        .form([("code", current_code().as_str())])
        .await;
    replaced.assert_redirect_to("/settings/two-factor");

    let admin = User::find_or_fail(admin.id).await?;
    let codes = admin.two_factor_recovery_codes.as_deref().cloned().unwrap_or_default();
    assert_eq!(codes.len(), 8);
    assert!(!codes.iter().any(|code| code.starts_with("old-code")));
    assert!(admin.has_two_factor(), "replacing codes leaves two-step on");
    app.get("/settings/two-factor")
        .acting_as(&admin)
        .with_cookies_from(&replaced)
        .await
        .assert_inertia()
        .has_flash("recoveryCodes");
    Ok(())
}

#[laravel::test]
async fn turning_off_two_step_sends_an_admin_back_to_set_it_up(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().with_two_factor(SECRET, &[]).create().await?;

    app.delete("/settings/two-factor")
        .acting_as(&admin)
        .form([("code", current_code().as_str())])
        .await
        .assert_redirect_to("/settings/two-factor");

    let admin = User::find_or_fail(admin.id).await?;
    assert!(!admin.has_two_factor());
    assert!(admin.two_factor_secret.is_none(), "the next setup gets a new key");
    app.get("/")
        .acting_as(&admin)
        .await
        .assert_redirect_to("/settings/two-factor");
    Ok(())
}

#[laravel::test]
async fn an_admin_can_reset_someone_elses_two_step_but_not_their_own(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().with_two_factor(SECRET, &[]).create().await?;
    let owner = User::factory().with_two_factor(SECRET, &[]).create().await?;

    app.post(format!("/settings/people/{}/two-factor-reset", admin.id))
        .acting_as(&admin)
        .await
        .assert_forbidden();
    app.post(format!("/settings/people/{}/two-factor-reset", admin.id))
        .acting_as(&owner)
        .await
        .assert_forbidden();
    assert!(User::find_or_fail(admin.id).await?.has_two_factor());

    app.post(format!("/settings/people/{}/two-factor-reset", owner.id))
        .acting_as(&admin)
        .from("/settings/people")
        .await
        .assert_redirect_to("/settings/people");
    assert!(!User::find_or_fail(owner.id).await?.has_two_factor());
    let audit = app::models::AuditLog::query().first_or_fail().await?;
    assert_eq!(audit.action, app::models::AuditAction::TwoFactorReset);
    Ok(())
}
