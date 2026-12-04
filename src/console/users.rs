use laravel::console::{Console, command};
use laravel::model::create;

use crate::models::{Role, User};

/// Fewest characters a dashboard password may have when made from the terminal.
const MIN_PASSWORD_LENGTH: usize = 12;

/// Create a dashboard login. There is no sign-up page, so the first admin starts here.
#[command("users:create")]
pub async fn create_user(
    /// Their email address; also their sign-in name.
    email: String,
    /// The name shown in the dashboard.
    name: String,
    /// Make them an admin (two-step sign-in is then required). Without it they are a domain owner.
    #[arg(long)]
    admin: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let email = email.trim().to_lowercase();

    if User::query().filter(User::email.eq(&email)).exists().await? {
        console.error(format!("A login for {email} already exists."));

        return Ok(1);
    }

    let password = console
        .password("Choose a password")
        .required(true)
        .validate(|password: &String| {
            if password.chars().count() >= MIN_PASSWORD_LENGTH {
                Ok(())
            } else {
                Err("Use at least 12 characters.")
            }
        })
        .await?;
    let again = console.password("Type it again").required(true).await?;

    if password != again {
        console.error("The passwords don't match. Nothing was created.");

        return Ok(1);
    }

    let role = if admin { Role::Admin } else { Role::DomainOwner };
    create!(User {
        name: &name,
        email: &email,
        password: &password,
        role: role,
    })
    .await?;

    console.success(format!("Created {email}."));
    if admin {
        console.line("Sign in, then scan the QR code to turn on two-step sign-in.");
    }

    Ok(0)
}
