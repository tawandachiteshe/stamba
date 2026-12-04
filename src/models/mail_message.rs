use laravel::model::{HasMany, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Incoming,
    /// Sent by a signed-in mailbox or sender, or handed in on the server itself.
    Outgoing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryStatus {
    Sent,
    Deferred,
    Bounced,
    Expired,
    Rejected,
}

/// A message the mail server handled, as its logs tell it. Kept for 30 days.
#[model]
pub struct MailMessage {
    pub id: u64,
    pub queue_id: Option<String>,
    pub received_at: Timestamp,
    pub direction: Direction,
    pub sender: Option<String>,
    pub subject: Option<String>,
    pub size: Option<i64>,
    pub client: Option<String>,
    pub sasl_username: Option<String>,
    pub spam_verdict: Option<String>,
    pub checks: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_many]
    pub deliveries: HasMany<MailDelivery>,
}

/// What happened for one recipient: the latest attempt, and how many there were.
#[model]
pub struct MailDelivery {
    pub id: u64,
    pub mail_message_id: u64,
    pub recipient: String,
    pub status: DeliveryStatus,
    pub relay: Option<String>,
    pub reply: Option<String>,
    pub attempts: i32,
    pub attempted_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A refused IMAP/POP3 sign-in. Kept for 30 days.
#[model]
pub struct FailedLogin {
    pub id: u64,
    pub at: Timestamp,
    pub address: String,
    pub protocol: String,
    pub ip: Option<String>,
    pub attempts: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
