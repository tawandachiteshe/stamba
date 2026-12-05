use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::{ValidRequest, invalid};

use super::{Change, members, record};
use crate::jobs::SyncCalendarSharing;
use crate::models::{CalendarShare, Mailbox, SharePermission, SharedCalendar, SharedCalendarPolicy, User};

#[laravel::input]
#[validate(authenticated)]
pub struct NewShare {
    #[transform(lowercase)]
    #[validate(required)]
    mailbox: String,
    permission: SharePermission,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ShareChange {
    permission: SharePermission,
}

/// Adds a person to a shared calendar.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    calendar: SharedCalendar,
    input: ValidRequest<NewShare>,
) -> laravel::Result<Redirect> {
    user.authorize(SharedCalendarPolicy::update, &calendar).await?;
    let (form, request) = input.into_parts();
    let owner = Mailbox::find_or_fail(calendar.mailbox_id).await?;
    let Some(person) = members(&user, std::slice::from_ref(&form.mailbox), &owner)
        .await?
        .into_iter()
        .next()
    else {
        invalid!(mailbox => "Pick a mailbox.");
    };
    let already = CalendarShare::query()
        .filter(CalendarShare::shared_calendar_id.eq(calendar.id))
        .filter(CalendarShare::mailbox_id.eq(person.id))
        .exists()
        .await?;
    if already {
        invalid!(mailbox => format!("{} already has {}.", person.address, calendar.name));
    }

    db::transaction(async |_tx| {
        create!(CalendarShare {
            shared_calendar_id: calendar.id,
            mailbox_id: person.id,
            permission: form.permission,
            created_by: Some(user.id),
        })
        .await?;
        record(
            &calendar,
            &owner,
            &person,
            Change::Added(form.permission),
            &user,
            request.ip(),
        )
        .await?;
        SyncCalendarSharing::start(&user).await?;
        Ok(())
    })
    .await?;
    Ok(Redirect::back())
}

/// Switches a person between "Can view" and "Can edit".
pub async fn update(
    Authenticated(user): Authenticated<User>,
    calendar: SharedCalendar,
    share: CalendarShare,
    input: ValidRequest<ShareChange>,
) -> laravel::Result<Redirect> {
    user.authorize(SharedCalendarPolicy::update, &calendar).await?;
    let (form, request) = input.into_parts();
    let mut share = share_of(&calendar, &share).await?;
    if share.permission == form.permission {
        return Ok(Redirect::back());
    }
    let owner = Mailbox::find_or_fail(calendar.mailbox_id).await?;
    let person = Mailbox::find_or_fail(share.mailbox_id).await?;

    db::transaction(async |_tx| {
        update!(share {
            permission: form.permission
        })
        .await?;
        record(
            &calendar,
            &owner,
            &person,
            Change::Now(form.permission),
            &user,
            request.ip(),
        )
        .await?;
        SyncCalendarSharing::start(&user).await?;
        Ok(())
    })
    .await?;
    Ok(Redirect::back())
}

/// Removes a person from a shared calendar; it disappears from their apps on the next sync.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    calendar: SharedCalendar,
    share: CalendarShare,
    request: Request,
) -> laravel::Result<Redirect> {
    user.authorize(SharedCalendarPolicy::update, &calendar).await?;
    let share = share_of(&calendar, &share).await?;
    let owner = Mailbox::find_or_fail(calendar.mailbox_id).await?;
    let person = Mailbox::find_or_fail(share.mailbox_id).await?;

    db::transaction(async |_tx| {
        share.clone().delete().await?;
        record(&calendar, &owner, &person, Change::Removed, &user, request.ip()).await?;
        SyncCalendarSharing::start(&user).await?;
        Ok(())
    })
    .await?;
    Ok(Redirect::back())
}

/// A share of another calendar is not found here, whatever its id.
async fn share_of(calendar: &SharedCalendar, share: &CalendarShare) -> laravel::Result<CalendarShare> {
    CalendarShare::query()
        .filter(CalendarShare::id.eq(share.id))
        .filter(CalendarShare::shared_calendar_id.eq(calendar.id))
        .first_or_fail()
        .await
}
