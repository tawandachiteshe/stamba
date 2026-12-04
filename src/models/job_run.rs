use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum JobRunStatus {
    #[default]
    Queued,
    Applying,
    Done,
    Failed,
}

/// One change sent to the mail server, so a page can show its progress (D1) and an admin can
/// see what failed and why.
#[model]
pub struct JobRun {
    pub id: u64,
    /// The `MailOp` name, such as `create_mailbox`.
    pub operation: String,
    /// What it acted on: an address, or `@domain` for a catch-all.
    pub subject: String,
    #[default]
    pub status: JobRunStatus,
    pub message: Option<String>,
    pub actor_id: Option<u64>,
    pub request_id: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
