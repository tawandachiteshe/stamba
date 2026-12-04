use std::net::IpAddr;

use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

/// The actions HANDOFF §3 requires an audit entry for. Stored as text, so adding one needs no migration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum AuditAction {
    MailboxCreated,
    MailboxDeleted,
    MailboxSuspended,
    MailboxEnabled,
    PasswordReset,
    MailExported,
    KeyRotated,
    KeyRevoked,
    RoleChanged,
    InviteAddedToCalendar,
}

#[model]
pub struct AuditLog {
    pub id: u64,
    pub actor_id: Option<u64>,
    pub action: AuditAction,
    pub subject: String,
    pub domain_id: Option<u64>,
    pub ip_address: Option<IpAddr>,
    pub request_id: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
