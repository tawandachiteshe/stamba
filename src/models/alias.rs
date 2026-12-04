use laravel::auth::policy;
use laravel::model::{HasMany, model};
use laravel::time::Timestamp;

use crate::models::{Domain, User};

/// An address with no inbox of its own that forwards to one or more destinations.
#[model]
pub struct Alias {
    pub id: u64,
    pub domain_id: u64,
    /// `None` for the domain's catch-all.
    pub local_part: Option<String>,
    /// `info@example.com`, or `@example.com` for a catch-all: the mail server's key.
    pub address: String,
    pub created_by: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_many]
    pub destinations: HasMany<AliasDestination>,
}

#[model]
pub struct AliasDestination {
    pub id: u64,
    pub alias_id: u64,
    pub address: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Alias {
    #[must_use]
    pub fn is_catch_all(&self) -> bool {
        self.local_part.is_none()
    }

    /// Destinations in the order they were added.
    #[must_use]
    pub fn targets(&self) -> Vec<String> {
        let mut destinations: Vec<&AliasDestination> = self.destinations.iter().collect();
        destinations.sort_by_key(|destination| destination.id);
        destinations
            .into_iter()
            .map(|destination| destination.address.clone())
            .collect()
    }
}

/// Admins may do everything; a domain owner manages the aliases of their own domains.
pub struct AliasPolicy;

#[policy]
impl AliasPolicy {
    fn before(user: &User) -> Option<bool> {
        user.is_admin().then_some(true)
    }

    pub async fn update(user: &User, alias: &Alias) -> laravel::Result<bool> {
        Self::owns_domain(user, alias).await
    }

    pub async fn delete(user: &User, alias: &Alias) -> laravel::Result<bool> {
        Self::owns_domain(user, alias).await
    }
}

impl AliasPolicy {
    async fn owns_domain(user: &User, alias: &Alias) -> laravel::Result<bool> {
        user.domains()
            .query()
            .filter(Domain::id.eq(alias.domain_id))
            .exists()
            .await
    }
}
