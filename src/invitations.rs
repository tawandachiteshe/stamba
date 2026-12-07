//! Invitations to the dashboard (Settings › People and roles). An admin invites someone by
//! email; the link lets them choose their own password once, within [`VALID_DAYS`]. Only the
//! token's SHA-256 is stored, and a new link replaces the old one.

use std::fmt;

use mail_send::mail_builder::MessageBuilder;
use sha2::{Digest, Sha256};

/// How long an invitation link works.
pub const VALID_DAYS: i64 = 7;
/// Fewest characters a dashboard password may have (as `users:create` asks).
pub const MIN_PASSWORD_LENGTH: usize = 12;

#[derive(Debug, thiserror::Error)]
#[error("the system's random number generator failed: {0}")]
pub struct RandomFailed(getrandom::Error);

/// The secret in an invitation link. Shown once, in the link; stored only as [`Token::digest`].
pub struct Token(String);

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token([redacted])")
    }
}

impl Token {
    /// 32 random bytes from the operating system, as hex.
    pub fn new() -> Result<Self, RandomFailed> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(RandomFailed)?;
        Ok(Self(hex::encode(bytes)))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// What the users table keeps.
    #[must_use]
    pub fn digest(&self) -> String {
        digest(&self.0)
    }

    /// The link to send: `https://dash.example.com/invitations/<token>`.
    #[must_use]
    pub fn link(&self, app_url: &str) -> String {
        format!("{}/invitations/{}", app_url.trim_end_matches('/'), self.0)
    }
}

/// The SHA-256 of a token from a link, to look it up.
#[must_use]
pub fn digest(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// The invitation email.
#[derive(Debug, Clone)]
pub struct Invitation {
    pub to: String,
    pub name: String,
    /// The dashboard's own address, the sender.
    pub from: String,
    /// Who invited them: `Tawanda Chiteshe`.
    pub by: String,
    /// `an admin` or `the owner of kopje-dental.co.zw`.
    pub role: String,
    /// The mail server's name, so they know which dashboard this is.
    pub server: String,
}

impl Invitation {
    #[must_use]
    pub fn subject(&self) -> String {
        format!("You're invited to the mail dashboard for {}", self.server)
    }

    #[must_use]
    pub fn text(&self, link: &str) -> String {
        format!(
            "Hello {name},\r\n\
             \r\n\
             {by} invited you to the mail dashboard for {server}, as {role}.\r\n\
             \r\n\
             Choose your password here (the link works once, for {VALID_DAYS} days):\r\n\
             {link}\r\n\
             \r\n\
             This is separate from any mailbox password. If you didn't expect it, ignore this\r\n\
             email and the link will stop working.\r\n",
            name = self.name,
            by = self.by,
            server = self.server,
            role = self.role,
        )
    }

    /// The message, ready to submit.
    ///
    /// # Errors
    ///
    /// Fails only if the message can't be written to memory.
    pub fn to_bytes(&self, link: &str) -> std::io::Result<Vec<u8>> {
        let domain = self.from.rsplit_once('@').map_or("localhost", |(_, domain)| domain);
        MessageBuilder::new()
            .message_id(format!("invitation-{}@{domain}", laravel::str::random(24)))
            .from(("Mail dashboard", self.from.as_str()))
            .to((self.name.as_str(), self.to.as_str()))
            .subject(self.subject())
            .text_body(self.text(link))
            .write_to_vec()
    }
}

#[cfg(test)]
mod tests {
    use mail_parser::MessageParser;

    use super::*;

    #[test]
    fn tokens_are_random_and_only_their_digest_is_kept() {
        let (one, two) = (Token::new().unwrap(), Token::new().unwrap());
        assert_ne!(one.as_str(), two.as_str());
        assert_eq!(one.as_str().len(), 64);
        assert_eq!(digest(one.as_str()), one.digest());
        assert_ne!(one.digest(), one.as_str());
        assert_eq!(format!("{one:?}"), "Token([redacted])");
        assert_eq!(
            one.link("https://dash.chiteshe.co.zw/"),
            format!("https://dash.chiteshe.co.zw/invitations/{}", one.as_str())
        );
    }

    #[test]
    fn the_email_carries_the_link_and_who_sent_it() {
        let invitation = Invitation {
            to: "rudo@kopje-dental.co.zw".into(),
            name: "Rudo Moyo".into(),
            from: "dashboard@chiteshe.co.zw".into(),
            by: "Tawanda Chiteshe".into(),
            role: "the owner of kopje-dental.co.zw".into(),
            server: "mail.chiteshe.co.zw".into(),
        };
        let bytes = invitation.to_bytes("https://dash/invitations/abc").unwrap();
        let message = MessageParser::default().parse(&bytes).unwrap();
        assert_eq!(
            message.subject(),
            Some("You're invited to the mail dashboard for mail.chiteshe.co.zw")
        );
        let body = message.body_text(0).unwrap();
        assert!(body.contains("Tawanda Chiteshe invited you"));
        assert!(body.contains("https://dash/invitations/abc"));
    }
}
