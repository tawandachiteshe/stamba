use laravel::config::Section;
use laravel::db;
use laravel::inertia;
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::{ValidRequest, invalid};

use super::{Change, members, record, shareable};
use crate::calendars::sharing::{CalendarPath, RadicaleDir};
use crate::config::mailserver::MailServer;
use crate::jobs::SyncCalendarSharing;
use crate::mailserver::Address;
use crate::models::{CalendarShare, Mailbox, SharePermission, SharedCalendar, SharedCalendarPolicy, User};

/// Enough to find a free folder name without looping for ever.
const MAX_PATH_TRIES: u32 = 50;

#[laravel::input]
#[validate(authenticated)]
pub struct NewSharedCalendar {
    #[validate(required, max_length(60))]
    name: String,
    #[transform(lowercase)]
    #[validate(required)]
    owner: String,
    people: Vec<String>,
    permission: SharePermission,
}

/// Creates a calendar in the owner's Radicale storage and shares it.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    server: Section<MailServer>,
    input: ValidRequest<NewSharedCalendar>,
) -> laravel::Result<Redirect> {
    let (form, request) = input.into_parts();
    let name = form.name.trim();
    if name.chars().any(char::is_control) {
        invalid!(name => "Keep the name on one line.");
    }
    let Some(owner) = shareable(&user, &form.owner).await? else {
        invalid!(owner => "Pick one of your mailboxes.");
    };
    let people = members(&user, &form.people, &owner).await?;
    let path = free_path(name, &owner, &server).await?;

    db::transaction(async |_tx| {
        let calendar = create!(SharedCalendar {
            mailbox_id: owner.id,
            name,
            path: path.as_str(),
            created_by: Some(user.id),
        })
        .await?;
        for person in &people {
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
                person,
                Change::Added(form.permission),
                &user,
                request.ip(),
            )
            .await?;
        }
        SyncCalendarSharing::start(&user).await?;
        Ok(())
    })
    .await?;

    let toast = if people.is_empty() {
        format!("{name} created for {}. Add people to share it.", owner.address)
    } else {
        format!("{name} created. It shows up in each person's app on their next sync.")
    };
    inertia::flash("toast", toast)?;
    Ok(Redirect::back())
}

/// Stops sharing the calendar with everyone. The calendar and its events stay with the owner.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    calendar: SharedCalendar,
    request: Request,
) -> laravel::Result<Redirect> {
    user.authorize(SharedCalendarPolicy::update, &calendar).await?;
    let owner = Mailbox::find_or_fail(calendar.mailbox_id).await?;
    let shares = CalendarShare::query()
        .filter(CalendarShare::shared_calendar_id.eq(calendar.id))
        .get()
        .await?;

    db::transaction(async |_tx| {
        for share in &shares {
            let person = Mailbox::find_or_fail(share.mailbox_id).await?;
            record(&calendar, &owner, &person, Change::Removed, &user, request.ip()).await?;
        }
        calendar.clone().delete().await?;
        SyncCalendarSharing::start(&user).await?;
        Ok(())
    })
    .await?;

    inertia::flash(
        "toast",
        format!(
            "Stopped sharing {}. It stays in {}'s calendars.",
            calendar.name, owner.address
        ),
    )?;
    Ok(Redirect::back())
}

/// `team`, or `team-2` when the owner already has a calendar there, in the dashboard or in
/// Radicale (one they made in their app).
async fn free_path(name: &str, owner: &Mailbox, server: &MailServer) -> laravel::Result<CalendarPath> {
    let Some(first) = CalendarPath::from_name(name) else {
        invalid!(name => "Use a name with letters or digits, other than Personal or Contacts.");
    };
    let address: Address = owner.address.parse()?;
    let storage = server
        .radicale_dir
        .as_deref()
        .filter(|dir| !dir.is_empty())
        .map(RadicaleDir::new);
    for n in 1..=MAX_PATH_TRIES {
        let path = if n == 1 { first.clone() } else { first.numbered(n) };
        let in_dashboard = SharedCalendar::query()
            .filter(SharedCalendar::mailbox_id.eq(owner.id))
            .filter(SharedCalendar::path.eq(path.as_str()))
            .exists()
            .await?;
        let in_radicale = storage
            .as_ref()
            .is_some_and(|dir| dir.calendar(&address, &path).exists());
        if !in_dashboard && !in_radicale {
            return Ok(path);
        }
    }
    invalid!(name => "That name is taken many times over. Pick another.");
}
