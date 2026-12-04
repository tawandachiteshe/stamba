use laravel::inertia;
use laravel::prelude::*;

use crate::jobs::RecheckDns;
use crate::models::{DomainPolicy, User};

/// "Recheck all" on the domains list: the same job the scheduler runs, started now.
pub async fn store(user: Authenticated<User>) -> laravel::Result<Redirect> {
    user.authorize(DomainPolicy::create, ()).await?;
    RecheckDns.dispatch().await?;
    inertia::flash(
        "toast",
        "Checking every domain's DNS. Results show here within a minute.",
    )?;

    Ok(Redirect::back())
}
