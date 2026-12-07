use laravel::prelude::*;
use serde::Serialize;

use super::admin_only;
use crate::jobs::issue_invitation;
use crate::models::User;

#[derive(Debug, Serialize)]
pub struct InvitationLink {
    link: String,
}

/// A new invitation link to pass on by hand, for when email isn't set up. Any link sent
/// before stops working.
pub async fn store(Authenticated(user): Authenticated<User>, person: User) -> laravel::Result<Json<InvitationLink>> {
    admin_only(&user)?;
    if !person.is_invited() {
        return Err(laravel::abort(409));
    }
    let token = issue_invitation(person).await?;
    Ok(Json(InvitationLink {
        link: token.link(&laravel::config().app.url),
    }))
}
