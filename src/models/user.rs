use laravel::auth::{Authenticatable, RememberToken};
use laravel::crypt::Encrypted;
use laravel::hash::PasswordHash;
use laravel::model::{BelongsToMany, Faker, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::Domain;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Admin,
    DomainOwner,
}

#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: u64,
    pub name: String,
    pub email: String,
    pub email_verified_at: Option<Timestamp>,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    #[default]
    pub role: Role,
    #[serde(skip)]
    pub two_factor_secret: Option<Encrypted<String>>,
    #[serde(skip)]
    pub two_factor_recovery_codes: Option<Encrypted<Vec<String>>>,
    pub two_factor_confirmed_at: Option<Timestamp>,
    /// SHA-256 of the open invitation link's token; `None` once accepted.
    #[serde(skip)]
    pub invitation_token: Option<String>,
    pub invited_at: Option<Timestamp>,
    /// Updated at most every few minutes while they use the dashboard.
    pub last_active_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to_many]
    pub domains: BelongsToMany<Domain>,
}

impl User {
    #[must_use]
    pub fn is_admin(&self) -> bool {
        self.role == Role::Admin
    }

    /// Invited, and hasn't chosen a password yet.
    #[must_use]
    pub fn is_invited(&self) -> bool {
        self.invitation_token.is_some()
    }

    /// Whether sign-in asks for a code: the secret is set and the user proved their app shows it.
    #[must_use]
    pub fn has_two_factor(&self) -> bool {
        self.two_factor_confirmed_at.is_some() && self.two_factor_secret.is_some()
    }
}

#[factory(User)]
pub struct UserFactory;

impl UserFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<User> {
        create!(User {
            name: fake.name(),
            email: fake.unique().email(),
            email_verified_at: laravel::now(),
            password: "password",
        })
    }

    #[must_use]
    pub fn unverified(self) -> Self {
        self.state(|user, _| user.email_verified_at(None::<Timestamp>))
    }

    #[must_use]
    pub fn admin(self) -> Self {
        self.state(|user, _| user.role(Role::Admin))
    }

    /// Two-step sign-in already confirmed with `secret` (base32), and the given recovery codes.
    #[must_use]
    pub fn with_two_factor(self, secret: &str, recovery_codes: &[&str]) -> Self {
        let secret = secret.to_owned();
        let codes: Vec<String> = recovery_codes.iter().map(|&code| code.to_owned()).collect();

        self.state(move |user, _| {
            user.two_factor_secret(secret.clone())
                .two_factor_recovery_codes(codes.clone())
                .two_factor_confirmed_at(laravel::now())
        })
    }
}
