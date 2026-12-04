use laravel::inertia;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::dkim_rotation;
use crate::models::{DkimKey, DkimKeyStatus, Domain, DomainPolicy, User};

/// Starts a key change: a new key to publish next to the current one.
pub async fn store(Authenticated(user): Authenticated<User>, domain: Domain) -> laravel::Result<Redirect> {
    user.authorize(DomainPolicy::update, &domain).await?;
    let in_progress = DkimKey::query()
        .filter(DkimKey::domain_id.eq(domain.id))
        .filter(DkimKey::status.eq(DkimKeyStatus::Publishing))
        .exists()
        .await?;
    if in_progress {
        invalid!(key => "A key change is already under way. Finish or cancel it first.");
    }

    let key = dkim_rotation::start(&domain, &user).await?;
    inertia::flash(
        "toast",
        format!("New key {} made. Publish its record to continue.", key.selector),
    )?;

    Ok(Redirect::back())
}

/// Cancels a key change before the new key signs anything.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    domain: Domain,
    key: DkimKey,
) -> laravel::Result<Redirect> {
    user.authorize(DomainPolicy::update, &domain).await?;
    // A key of another domain is not found here, whatever its id.
    let key = DkimKey::query()
        .filter(DkimKey::id.eq(key.id))
        .filter(DkimKey::domain_id.eq(domain.id))
        .first_or_fail()
        .await?;
    if key.status != DkimKeyStatus::Publishing {
        invalid!(key => "Only a key that hasn't started signing can be cancelled.");
    }

    dkim_rotation::cancel(key, &domain, &user).await?;
    inertia::flash("toast", "Key change cancelled. The current key keeps signing.")?;

    Ok(Redirect::back())
}
