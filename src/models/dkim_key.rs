use laravel::crypt::Encrypted;
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

/// Rotation runs publishing → active → retiring → retired (HANDOFF §7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum DkimKeyStatus {
    #[default]
    Publishing,
    Active,
    Retiring,
    Retired,
}

#[model]
pub struct DkimKey {
    pub id: u64,
    pub domain_id: u64,
    pub selector: String,
    pub bits: i32,
    #[default]
    pub status: DkimKeyStatus,
    /// Base64 DER, the `p=` of the DNS record.
    pub public_key: String,
    /// Kept (encrypted with the app key) so the key can be written to DMS again if its files are
    /// lost. Leaves the database only inside the mail-server worker.
    #[serde(skip)]
    pub private_key: Encrypted<String>,
    pub activated_at: Option<Timestamp>,
    pub retire_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
