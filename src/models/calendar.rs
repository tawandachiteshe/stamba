use laravel::auth::policy;
use laravel::model::{HasMany, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{Domain, Mailbox, User};

/// A calendar made from the dashboard in its owner's Radicale storage, shared with other
/// mailboxes. Removing the row stops the sharing; the calendar and its events stay with the owner.
#[model(route_key = "id")]
pub struct SharedCalendar {
    pub id: u64,
    /// The owner.
    pub mailbox_id: u64,
    pub name: String,
    /// The folder under the owner in Radicale, such as `team`.
    pub path: String,
    pub created_by: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_many]
    pub shares: HasMany<CalendarShare>,
}

/// One mailbox that sees a shared calendar in its apps.
#[model(route_key = "id")]
pub struct CalendarShare {
    pub id: u64,
    pub shared_calendar_id: u64,
    pub mailbox_id: u64,
    pub permission: SharePermission,
    pub created_by: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum SharePermission {
    #[default]
    View,
    Edit,
}

/// Admins may do everything; a domain owner manages the shared calendars their mailboxes own.
pub struct SharedCalendarPolicy;

#[policy]
impl SharedCalendarPolicy {
    fn before(user: &User) -> Option<bool> {
        user.is_admin().then_some(true)
    }

    pub async fn update(user: &User, calendar: &SharedCalendar) -> laravel::Result<bool> {
        let owner = Mailbox::find_or_fail(calendar.mailbox_id).await?;
        user.domains()
            .query()
            .filter(Domain::id.eq(owner.domain_id))
            .exists()
            .await
    }
}
