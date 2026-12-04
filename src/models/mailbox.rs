use laravel::auth::policy;
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{Domain, User};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum MailboxStatus {
    #[default]
    Active,
    Suspended,
}

/// Routes find a mailbox by its address: `/mailboxes/rudo@kopje-dental.co.zw`.
#[model(route_key = "address")]
pub struct Mailbox {
    pub id: u64,
    pub domain_id: u64,
    pub local_part: String,
    pub address: String,
    pub display_name: Option<String>,
    pub quota_gb: i32,
    #[default]
    pub status: MailboxStatus,
    pub last_login_at: Option<Timestamp>,
    pub last_client: Option<String>,
    pub created_by: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Mailbox {
    /// Storage already promised to the domain's mailboxes, in GB.
    pub async fn allocated_gb(domain_id: u64) -> laravel::Result<i64> {
        let quotas: Vec<i32> = Self::query()
            .filter(Self::domain_id.eq(domain_id))
            .get()
            .await?
            .into_iter()
            .map(|mailbox| mailbox.quota_gb)
            .collect();
        Ok(quotas.into_iter().map(i64::from).sum())
    }
}

/// Admins may do everything; a domain owner manages the mailboxes of their own domains.
pub struct MailboxPolicy;

#[policy]
impl MailboxPolicy {
    fn before(user: &User) -> Option<bool> {
        user.is_admin().then_some(true)
    }

    pub async fn update(user: &User, mailbox: &Mailbox) -> laravel::Result<bool> {
        Self::owns_domain(user, mailbox).await
    }

    pub async fn delete(user: &User, mailbox: &Mailbox) -> laravel::Result<bool> {
        Self::owns_domain(user, mailbox).await
    }
}

impl MailboxPolicy {
    async fn owns_domain(user: &User, mailbox: &Mailbox) -> laravel::Result<bool> {
        user.domains()
            .query()
            .filter(Domain::id.eq(mailbox.domain_id))
            .exists()
            .await
    }
}
