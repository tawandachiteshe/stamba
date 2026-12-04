use app::models::User;
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn it_creates_an_admin_who_can_sign_in(app: Application) -> laravel::Result<()> {
    app.command_args(["users:create", "Tawanda@Example.com", "Tawanda", "--admin"])
        .expects_password("Choose a password", "a long enough password")
        .expects_password("Type it again", "a long enough password")
        .await
        .assert_successful();

    let user = User::query()
        .filter(User::email.eq("tawanda@example.com"))
        .first_or_fail()
        .await?;
    assert!(user.is_admin());

    app.post("/login")
        .form([("email", "tawanda@example.com"), ("password", "a long enough password")])
        .await
        .assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test]
async fn without_admin_it_creates_a_domain_owner(app: Application) -> laravel::Result<()> {
    app.command_args(["users:create", "rudo@example.com", "Rudo Moyo"])
        .expects_password("Choose a password", "a long enough password")
        .expects_password("Type it again", "a long enough password")
        .await
        .assert_successful();

    let user = User::query()
        .filter(User::email.eq("rudo@example.com"))
        .first_or_fail()
        .await?;
    assert!(!user.is_admin());

    Ok(())
}

#[laravel::test]
async fn mismatched_passwords_create_nothing(app: Application) -> laravel::Result<()> {
    app.command_args(["users:create", "rudo@example.com", "Rudo Moyo"])
        .expects_password("Choose a password", "a long enough password")
        .expects_password("Type it again", "a different long password")
        .await
        .assert_failed();

    assert!(
        !User::query()
            .filter(User::email.eq("rudo@example.com"))
            .exists()
            .await?
    );

    Ok(())
}

#[laravel::test]
async fn an_existing_email_is_refused(app: Application) -> laravel::Result<()> {
    create!(User::factory() { email: "rudo@example.com" }).await?;

    app.command_args(["users:create", "rudo@example.com", "Rudo Moyo"])
        .await
        .assert_failed()
        .assert_error_output_contains("already exists");

    Ok(())
}
