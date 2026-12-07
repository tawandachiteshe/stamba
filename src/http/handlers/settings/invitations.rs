use laravel::config::Section;
use laravel::prelude::*;

use super::admin_only;
use crate::config::mailserver::DashboardMailbox;
use crate::jobs::SendInvitation;
use crate::models::User;

/// Emails a new invitation link; the old one stops working.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    person: User,
    dashboard: Section<DashboardMailbox>,
) -> laravel::Result<Redirect> {
    admin_only(&user)?;
    if !person.is_invited() {
        return Err(laravel::abort(409));
    }
    if dashboard.credentials().is_none() {
        return Err(laravel::abort(409));
    }
    SendInvitation {
        user_id: person.id,
        by: user.name.clone(),
    }
    .dispatch()
    .await?;
    laravel::inertia::flash("toast", format!("A new invitation is on its way to {}.", person.email))?;
    Ok(Redirect::back())
}
