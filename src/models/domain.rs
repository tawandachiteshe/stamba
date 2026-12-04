use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use laravel::model::{BelongsToMany, HasMany};

use crate::models::{DkimKey, User};

/// Routes find a domain by its name: `/domains/kopje-dental.co.zw`.
#[model(route_key = "name")]
pub struct Domain {
    pub id: u64,
    pub name: String,
    pub catch_all: Option<String>,
    pub quota_gb: i32,
    /// Where its DNS is hosted ("Cloudflare"), as the last DNS check found it.
    pub dns_host: Option<String>,
    pub created_by: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to_many(table = "domain_user", foreign_join_key = "domain_id", related_join_key = "user_id")]
    pub owners: BelongsToMany<User>,
    #[has_many]
    pub dkim_keys: HasMany<DkimKey>,
}

/// Admins may do everything; a domain owner only touches domains assigned to them.
pub struct DomainPolicy;

#[policy]
impl DomainPolicy {
    fn before(user: &User) -> Option<bool> {
        user.is_admin().then_some(true)
    }

    #[expect(
        clippy::used_underscore_binding,
        reason = "#[policy] forwards every argument, even ones this ability ignores"
    )]
    pub fn create(_user: &User) -> bool {
        false
    }

    pub async fn view(user: &User, domain: &Domain) -> laravel::Result<bool> {
        Self::owns(user, domain).await
    }

    pub async fn update(user: &User, domain: &Domain) -> laravel::Result<bool> {
        Self::owns(user, domain).await
    }

    #[expect(
        clippy::used_underscore_binding,
        reason = "#[policy] forwards every argument, even ones this ability ignores"
    )]
    pub fn delete(_user: &User, _domain: &Domain) -> bool {
        false
    }
}

impl DomainPolicy {
    async fn owns(user: &User, domain: &Domain) -> laravel::Result<bool> {
        user.domains().query().filter(Domain::id.eq(domain.id)).exists().await
    }
}

#[factory(Domain)]
pub struct DomainFactory;

impl DomainFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Domain> {
        create!(Domain {
            name: format!("{}.test", fake.unique().slug()),
            catch_all: None::<String>,
            quota_gb: 10,
            created_by: None::<u64>,
        })
    }
}
