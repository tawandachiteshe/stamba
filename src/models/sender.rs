use std::fmt;

use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::model::{HasMany, model};
use laravel::prelude::*;
use laravel::str;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::models::{Domain, User};

/// API keys start with this, so a leaked one is easy to recognise (and to scan for).
const API_KEY_PREFIX: &str = "msk_live_";
/// 40 letters and digits: about 238 bits.
const API_KEY_RANDOM_CHARS: usize = 40;
/// The SMTP password: 5 groups of 4 (`Kq7v-mR2x-...`) from 54 characters, about 115 bits.
const PASSWORD_GROUPS: usize = 5;
const PASSWORD_GROUP_CHARS: usize = 4;
/// Characters people mix up when they read a password aloud or copy it by hand.
const LOOK_ALIKES: &str = "01ILOlo";

/// One app or website that sends mail through the server, with its own SMTP login and API key.
#[model(route_key = "id")]
pub struct Sender {
    pub id: u64,
    pub domain_id: u64,
    pub name: String,
    pub login: String,
    #[serde(skip)]
    pub api_key_hash: String,
    pub api_key_last4: String,
    pub keys_rotated_at: Timestamp,
    /// The SMTP password, so API sends can sign in as this sender. `None` only for rows
    /// created before the API existed; rotating the keys sets it.
    #[serde(skip)]
    pub smtp_password: Option<Encrypted<String>>,
    pub limit_hour: i32,
    pub limit_day: i32,
    pub revoked_at: Option<Timestamp>,
    pub created_by: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_many]
    pub from_addresses: HasMany<SenderFromAddress>,
}

/// An address a sender may put in From. It needn't be a mailbox.
#[model]
pub struct SenderFromAddress {
    pub id: u64,
    pub sender_id: u64,
    pub address: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Sender {
    #[must_use]
    pub fn is_revoked(&self) -> bool {
        self.revoked_at.is_some()
    }

    /// From addresses in the order they were added.
    #[must_use]
    pub fn froms(&self) -> Vec<String> {
        let mut froms: Vec<&SenderFromAddress> = self.from_addresses.iter().collect();
        froms.sort_by_key(|from| from.id);
        froms.into_iter().map(|from| from.address.clone()).collect()
    }

    /// The From addresses as they are now in the database.
    pub async fn froms_now(&self) -> laravel::Result<Vec<String>> {
        Ok(SenderFromAddress::query()
            .filter(SenderFromAddress::sender_id.eq(self.id))
            .get()
            .await?
            .into_iter()
            .map(|from| from.address)
            .collect())
    }

    /// The sender that owns this API key, unless it was revoked.
    pub async fn by_api_key(key: &str) -> laravel::Result<Option<Self>> {
        Self::query()
            .filter(Self::api_key_hash.eq(ApiKey::hash_of(key)))
            .filter(Self::revoked_at.is_null())
            .first()
            .await
    }
}

/// Where an email sent through the API has got to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum SendStatus {
    /// Accepted by the API, waiting for the worker.
    Queued,
    /// The mail server accepted it; Logs takes over from here.
    Submitted,
    /// The mail server said "try later" (such as the sender's hourly limit); the worker will.
    Retrying,
    /// The mail server refused it for good, or every retry failed.
    Failed,
}

/// How an email reached the worker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum SendVia {
    #[default]
    Api,
    /// "Send a test email" on the sender's page.
    Test,
}

/// One email accepted by `POST /api/v1/emails`, or a test sent from the sender's page.
#[model]
pub struct SendEvent {
    pub id: u64,
    /// `em_…`, the ID the API answers with.
    pub public_id: String,
    pub sender_id: u64,
    pub from_address: String,
    /// Every To, Cc and Bcc address, comma-separated.
    pub recipients: String,
    pub subject: String,
    pub status: SendStatus,
    pub queue_id: Option<String>,
    pub reply: Option<String>,
    pub attempts: i32,
    pub submitted_at: Option<Timestamp>,
    #[default]
    pub via: SendVia,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A new API key, shown to the person once; only its hash and last 4 characters are kept.
pub struct ApiKey(String);

impl ApiKey {
    #[must_use]
    pub fn generate() -> Self {
        Self(format!("{API_KEY_PREFIX}{}", str::random(API_KEY_RANDOM_CHARS)))
    }

    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn hash(&self) -> String {
        Self::hash_of(&self.0)
    }

    #[must_use]
    pub fn last4(&self) -> String {
        self.0[self.0.len() - 4..].to_owned()
    }

    #[must_use]
    pub fn hash_of(key: &str) -> String {
        hex::encode(Sha256::digest(key.as_bytes()))
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey(<redacted>)")
    }
}

/// A new SMTP password for a sender, grouped so it reads back over the phone.
#[must_use]
pub fn sender_password() -> String {
    let mut chars = String::new();
    while chars.len() < PASSWORD_GROUPS * PASSWORD_GROUP_CHARS {
        chars.extend(str::random(32).chars().filter(|c| !LOOK_ALIKES.contains(*c)));
    }
    chars
        .as_bytes()
        .chunks(PASSWORD_GROUP_CHARS)
        .take(PASSWORD_GROUPS)
        .map(|group| String::from_utf8_lossy(group).into_owned())
        .collect::<Vec<_>>()
        .join("-")
}

/// Admins may do everything; a domain owner manages the senders of their own domains.
pub struct SenderPolicy;

#[policy]
impl SenderPolicy {
    fn before(user: &User) -> Option<bool> {
        user.is_admin().then_some(true)
    }

    pub async fn view(user: &User, sender: &Sender) -> laravel::Result<bool> {
        Self::owns_domain(user, sender).await
    }

    pub async fn update(user: &User, sender: &Sender) -> laravel::Result<bool> {
        Self::owns_domain(user, sender).await
    }
}

impl SenderPolicy {
    async fn owns_domain(user: &User, sender: &Sender) -> laravel::Result<bool> {
        user.domains()
            .query()
            .filter(Domain::id.eq(sender.domain_id))
            .exists()
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_keys_are_recognisable_and_only_their_hash_is_kept() {
        let key = ApiKey::generate();

        assert!(key.expose().starts_with("msk_live_"));
        assert_eq!(key.expose().len(), 9 + 40);
        assert_eq!(key.hash(), ApiKey::hash_of(key.expose()));
        assert_eq!(key.hash().len(), 64);
        assert!(key.expose().ends_with(&key.last4()));
        assert_eq!(format!("{key:?}"), "ApiKey(<redacted>)");
    }

    #[test]
    fn passwords_come_in_five_groups_of_four() {
        let password = sender_password();
        let groups: Vec<&str> = password.split('-').collect();

        assert_eq!(groups.len(), 5);
        assert!(
            groups
                .iter()
                .all(|group| group.len() == 4 && group.chars().all(|c| c.is_ascii_alphanumeric()))
        );
        assert_ne!(password, sender_password());
        for _ in 0..50 {
            assert!(
                !sender_password().contains(|c| LOOK_ALIKES.contains(c)),
                "no look-alike characters"
            );
        }
    }
}
