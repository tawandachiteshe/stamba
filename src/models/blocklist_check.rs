use laravel::model::model;
use laravel::time::Timestamp;

/// The last real answer from one blacklist about this server's address.
#[model]
pub struct BlocklistCheck {
    pub id: u64,
    pub zone: String,
    pub address: String,
    pub listed_since: Option<Timestamp>,
    /// Whether the admins' last email about this list said it was listed.
    #[default]
    pub alerted: bool,
    pub answered_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
