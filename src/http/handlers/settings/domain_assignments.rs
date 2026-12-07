use laravel::db;
use laravel::prelude::*;
use laravel::validation::{ValidRequest, invalid};

use super::admin_only;
use crate::models::{AuditAction, AuditLog, Domain, User};

#[laravel::input]
#[validate(authenticated)]
pub struct Assignment {
    #[validate(max_items(500))]
    domains: Vec<String>,
}

/// Sets the domains a domain owner manages.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    person: User,
    input: ValidRequest<Assignment>,
) -> laravel::Result<Redirect> {
    admin_only(&user)?;
    let (form, request) = input.into_parts();
    if person.is_admin() {
        invalid!(domains => "Admins manage every domain.");
    }
    let ids = domain_ids(&form.domains).await?;
    let email = person.email.clone();
    db::transaction(async |_tx| {
        person.domains().sync(ids.as_slice()).await?;
        AuditLog::record(AuditAction::DomainsAssigned, &email, None, &user, request.ip()).await?;
        Ok(())
    })
    .await?;
    laravel::inertia::flash("toast", format!("Domains for {email} saved."))?;
    Ok(Redirect::back())
}

/// The ids of the named domains; an unknown name is a validation error.
pub(crate) async fn domain_ids(names: &[String]) -> laravel::Result<Vec<u64>> {
    let mut ids = Vec::with_capacity(names.len());
    for name in names {
        let Some(domain) = Domain::query().filter(Domain::name.eq(name.as_str())).first().await? else {
            invalid!(domains => format!("{name} isn't a domain here."));
        };
        if !ids.contains(&domain.id) {
            ids.push(domain.id);
        }
    }
    Ok(ids)
}
