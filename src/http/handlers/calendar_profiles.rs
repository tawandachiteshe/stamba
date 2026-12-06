use laravel::config::Section;
use laravel::http::Download;
use laravel::task;
use serde::Serialize;

use crate::calendars::profile;
use crate::calendars::profile_signing::Signer;
use crate::config::mailserver::{MailServer, ProfileSigning};
use crate::models::Mailbox;

/// The profile behind the 30-minute signed link the Calendars page gives for a phone, so the
/// phone needs no dashboard login. `ValidateSignature` guards the route.
pub async fn show(
    mailbox: Mailbox,
    server: Section<MailServer>,
    signing: Section<ProfileSigning>,
) -> laravel::Result<Download> {
    download(&server, &signing, &mailbox).await
}

pub(crate) async fn download(
    server: &MailServer,
    signing: &ProfileSigning,
    mailbox: &Mailbox,
) -> laravel::Result<Download> {
    let Some(dav_host) = server.dav_hostname.as_deref().filter(|host| !host.is_empty()) else {
        return Err(laravel::abort(404));
    };
    let name = format!("{}.mobileconfig", mailbox.address.replace('@', "-at-"));
    let unsigned = profile::apple(dav_host, &mailbox.address);
    let body = match signing.paths() {
        None => unsigned.into_bytes(),
        Some((certificate, key)) => {
            task::spawn_blocking(move || {
                match Signer::load(&certificate, &key).and_then(|signer| signer.sign(unsigned.as_bytes())) {
                    Ok(signed) => signed,
                    Err(error) => {
                        // A phone can still be set up; the Calendars page tells admins what's wrong.
                        tracing::warn!(%error, "calendar profile sent unsigned");
                        unsigned.into_bytes()
                    }
                }
            })
            .await?
        }
    };
    Ok(Download::new(name, body).content_type(profile::CONTENT_TYPE))
}

/// Whether profiles go out signed, for the Calendars page.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum SigningState {
    Off,
    Signed {
        name: String,
    },
    /// Only admins get the reason: it names server paths.
    Failed {
        problem: Option<String>,
    },
}

pub(crate) async fn signing_state(signing: &ProfileSigning, admin: bool) -> laravel::Result<SigningState> {
    let Some((certificate, key)) = signing.paths() else {
        return Ok(SigningState::Off);
    };
    let loaded = task::spawn_blocking(move || Signer::load(&certificate, &key)).await?;
    Ok(match loaded {
        Ok(signer) => SigningState::Signed { name: signer.name() },
        Err(error) => SigningState::Failed {
            problem: admin.then(|| error.to_string()),
        },
    })
}
