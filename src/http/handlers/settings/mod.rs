//! Settings (Settings.dc.html): people and roles, mail exports, the server. Admins only;
//! domain owners never see this page (HANDOFF §3).

pub mod domain_assignments;
pub mod exports;
pub mod invitation_links;
pub mod invitations;
pub mod password_reset_links;
pub mod people;
pub mod roles;
pub mod server;
pub mod two_factor_resets;

use laravel::prelude::*;

use crate::models::User;

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    admin_only(&user)?;
    Ok(redirect!(people::index))
}

pub(crate) fn admin_only(user: &User) -> laravel::Result<()> {
    if user.is_admin() {
        Ok(())
    } else {
        Err(laravel::abort(403))
    }
}

/// No one changes their own role or removes themselves: so there is always an admin left.
pub(crate) fn not_yourself(user: &User, person: &User) -> laravel::Result<()> {
    if user.id == person.id {
        Err(laravel::abort(403))
    } else {
        Ok(())
    }
}
