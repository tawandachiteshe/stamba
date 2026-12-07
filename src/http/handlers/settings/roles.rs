use laravel::db;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::ValidRequest;

use super::{admin_only, not_yourself};
use crate::models::{AuditAction, AuditLog, Role, User};

#[laravel::input]
#[validate(authenticated)]
pub struct RoleChange {
    role: Role,
}

/// Makes someone an admin or a domain owner. A new admin must turn on two-step sign-in before
/// they see anything else.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    person: User,
    input: ValidRequest<RoleChange>,
) -> laravel::Result<Redirect> {
    admin_only(&user)?;
    not_yourself(&user, &person)?;
    let (form, request) = input.into_parts();
    if person.role == form.role {
        return Ok(Redirect::back());
    }
    let email = person.email.clone();
    let mut person = person;
    db::transaction(async |_tx| {
        update!(person { role: form.role }).await?;
        AuditLog::record(AuditAction::RoleChanged, &email, None, &user, request.ip()).await?;
        Ok(())
    })
    .await?;
    let toast = match form.role {
        Role::Admin => format!("{email} is now an admin. They'll be asked to turn on two-step sign-in."),
        Role::DomainOwner => format!("{email} now manages only the domains listed for them."),
    };
    laravel::inertia::flash("toast", toast)?;
    Ok(Redirect::back())
}
