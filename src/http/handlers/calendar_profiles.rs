use laravel::config::Section;
use laravel::http::Download;

use crate::calendars::profile;
use crate::config::mailserver::MailServer;
use crate::models::Mailbox;

/// The profile behind the 30-minute signed link the Calendars page gives for a phone, so the
/// phone needs no dashboard login. `ValidateSignature` guards the route.
pub async fn show(mailbox: Mailbox, server: Section<MailServer>) -> laravel::Result<Download> {
    download(&server, &mailbox)
}

pub(crate) fn download(server: &MailServer, mailbox: &Mailbox) -> laravel::Result<Download> {
    let Some(dav_host) = server.dav_hostname.as_deref().filter(|host| !host.is_empty()) else {
        return Err(laravel::abort(404));
    };
    let name = format!("{}.mobileconfig", mailbox.address.replace('@', "-at-"));
    Ok(Download::new(name, profile::apple(dav_host, &mailbox.address)).content_type(profile::CONTENT_TYPE))
}
