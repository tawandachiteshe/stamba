use laravel::inertia::{self, Props, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::models::{Role, User};

pub struct HandleInertiaRequests;

/// What every page may know about the signed-in user. Never the password hash or two-factor secret.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SignedInUser {
    name: String,
    email: String,
    role: Role,
    two_factor_enabled: bool,
}

impl From<&User> for SignedInUser {
    fn from(user: &User) -> Self {
        Self {
            name: user.name.clone(),
            email: user.email.clone(),
            role: user.role,
            two_factor_enabled: user.has_two_factor(),
        }
    }
}

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let user: Option<User> = request.user().await?;

        Ok(props! {
            name => laravel::config().app.name.clone(),
            user => user.as_ref().map(SignedInUser::from),
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }

    fn configure(&self, config: inertia::Config) -> inertia::Config {
        config.encrypt_history(true)
    }
}
