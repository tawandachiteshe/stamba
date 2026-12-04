use laravel::config::Section;
use laravel::http::Download;
use laravel::prelude::*;

use crate::config::mailserver::MailServer;
use crate::http::handlers::calendar_profiles;
use crate::models::{Mailbox, MailboxPolicy, User};

pub async fn show(
    Authenticated(user): Authenticated<User>,
    mailbox: Mailbox,
    server: Section<MailServer>,
) -> laravel::Result<Download> {
    user.authorize(MailboxPolicy::update, &mailbox).await?;
    calendar_profiles::download(&server, &mailbox)
}
