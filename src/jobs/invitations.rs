use std::time::Duration;

use laravel::config::Section;
use laravel::model::update;
use laravel::queue::{Queueable, job};

use crate::config::mailserver::{DashboardMailbox, MailServer};
use crate::invitations::{Invitation, Token};
use crate::models::{Domain, User};
use crate::submission::{self, Envelope};

/// For each step of handing the email to the mail server.
const SUBMIT_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, thiserror::Error)]
#[error("the dashboard's own mailbox (DASHBOARD_MAIL_LOGIN) is not set, so invitations can't be emailed")]
struct NoDashboardMailbox;

/// Emails an invitation. The link's token is made here, not in the request, so it is never
/// stored in the queue; each send replaces the previous link.
#[derive(Debug, Queueable)]
pub struct SendInvitation {
    pub user_id: u64,
    /// Who invited them, for the email.
    pub by: String,
}

#[job(name = "invitations.send", tries = 3, backoff = [1.minutes(), 5.minutes()], timeout = 1.minutes())]
impl SendInvitation {
    async fn handle(self, server: Section<MailServer>, dashboard: Section<DashboardMailbox>) -> laravel::Result<()> {
        let Some(user) = User::query().filter(User::id.eq(self.user_id)).first().await? else {
            return Ok(());
        };
        if !user.is_invited() {
            return Ok(());
        }
        let (login, password) = dashboard.credentials().ok_or(NoDashboardMailbox)?;
        let invitation = Invitation {
            to: user.email.clone(),
            name: user.name.clone(),
            from: login.to_owned(),
            by: self.by,
            role: role_phrase(&user).await?,
            server: server.hostname.clone(),
        };
        let token = issue(user).await?;
        let body = invitation.to_bytes(&token.link(&laravel::config().app.url))?;
        let envelope = Envelope {
            from: login,
            to: vec![invitation.to.as_str()],
        };
        submission::submit_raw(&server.submission(SUBMIT_TIMEOUT), login, password, &envelope, &body)
            .await
            .map_err(|error| laravel::Error::msg(error.to_string()))?;
        Ok(())
    }
}

/// A new link for `user`: the old one stops working, and the week starts again.
pub async fn issue(mut user: User) -> laravel::Result<Token> {
    let token = Token::new().map_err(|error| laravel::Error::msg(error.to_string()))?;
    update!(user {
        invitation_token: Some(token.digest()),
        invited_at: Some(laravel::now()),
    })
    .await?;
    Ok(token)
}

/// `an admin`, or `the owner of kopje-dental.co.zw`.
async fn role_phrase(user: &User) -> laravel::Result<String> {
    if user.is_admin() {
        return Ok("an admin".to_owned());
    }
    let names: Vec<String> = user
        .domains()
        .query()
        .order_by(Domain::name.asc())
        .get()
        .await?
        .into_iter()
        .map(|domain| domain.name)
        .collect();
    Ok(if names.is_empty() {
        "a domain owner".to_owned()
    } else {
        format!("the owner of {}", names.join(", "))
    })
}
