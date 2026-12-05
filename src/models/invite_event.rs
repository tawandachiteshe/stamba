use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

/// What was done with one meeting invite for one mailbox.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum InviteResult {
    /// Put in the Personal calendar, waiting for an answer.
    #[default]
    Added,
    Updated,
    /// The organiser cancelled it; removed from the calendar.
    Cancelled,
    /// Refused by a check; `note` says which.
    NotAdded,
    /// Nothing to do, such as a repeat of an invite already in the calendar.
    Ignored,
}

#[model]
pub struct InviteEvent {
    pub id: u64,
    pub mailbox_id: Option<u64>,
    pub recipient: String,
    pub sender: Option<String>,
    pub organizer: Option<String>,
    pub uid: Option<String>,
    pub method: Option<String>,
    pub summary: Option<String>,
    /// As the organiser wrote it: `Tue 8 Dec 2026, 14:00 Africa/Harare`.
    pub starts: Option<String>,
    pub result: InviteResult,
    pub note: Option<String>,
    pub queue_id: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
