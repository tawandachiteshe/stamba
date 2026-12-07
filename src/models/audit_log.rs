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
    AliasCreated,
    AliasChanged,
    AliasDeleted,
    MailboxDeleted,
    MailboxSuspended,
    MailboxEnabled,
    PasswordReset,
    QuotaChanged,
    MailExported,
    SenderCreated,
    SenderChanged,
    KeyRotated,
    KeyRevoked,
    RoleChanged,
    /// The domains a domain owner may manage changed.
    DomainsAssigned,
    PersonInvited,
    PersonRemoved,
    InviteAddedToCalendar,
    /// A person added to or removed from a shared calendar, or their permission changed.
    CalendarShareChanged,
    /// Someone turned off their own two-step sign-in, to set it up again on a new phone.
    TwoFactorTurnedOff,
    RecoveryCodesReplaced,
    /// An admin cleared someone else's two-step sign-in after they lost their phone.
    TwoFactorReset,
    /// An admin copied a password reset link for someone to pass on by hand.
    PasswordResetLinkMade,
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

impl AuditLog {
    /// Writes one audit entry for something the dashboard did by itself, such as adding an invite.
    pub async fn record_automatic(action: AuditAction, subject: &str, domain_id: Option<u64>) -> laravel::Result<Self> {
        laravel::model::create!(AuditLog {
            actor_id: None::<u64>,
            action,
            subject,
            domain_id,
            ip_address: None::<IpAddr>,
        })
        .await
    }

    /// Writes one audit entry for an action a signed-in user took.
    pub async fn record(
        action: AuditAction,
        subject: &str,
        domain_id: Option<u64>,
        actor: &crate::models::User,
        ip_address: IpAddr,
    ) -> laravel::Result<Self> {
        laravel::model::create!(AuditLog {
            actor_id: Some(actor.id),
            action,
            subject,
            domain_id,
            ip_address: Some(ip_address),
        })
        .await
    }
}
