//! The "Forgot password?" email. The framework makes the token (one use, 60 minutes, kept in the
//! cache); the dashboard's own mailbox sends it, as it sends invitations.

use mail_send::mail_builder::MessageBuilder;

/// How long a reset link works; the framework's fixed window.
pub const VALID_MINUTES: u32 = 60;

#[derive(Debug, Clone)]
pub struct ResetEmail {
    pub to: String,
    pub name: String,
    /// The dashboard's own address, the sender.
    pub from: String,
    /// The mail server's name, so they know which dashboard this is.
    pub server: String,
}

impl ResetEmail {
    #[must_use]
    pub fn subject(&self) -> String {
        format!("Reset your password for the mail dashboard on {}", self.server)
    }

    #[must_use]
    pub fn text(&self, link: &str) -> String {
        format!(
            "Hello {name},\r\n\
             \r\n\
             Someone asked to reset your password for the mail dashboard on {server}.\r\n\
             Choose a new one here (the link works once, for {VALID_MINUTES} minutes):\r\n\
             {link}\r\n\
             \r\n\
             You'll still need the code from your authenticator app if two-step sign-in is on.\r\n\
             If you didn't ask, ignore this email: your password stays as it is.\r\n",
            name = self.name,
            server = self.server,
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
            .message_id(format!("password-reset-{}@{domain}", laravel::str::random(24)))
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
    fn the_email_carries_the_link_and_says_two_step_still_applies() {
        let email = ResetEmail {
            to: "rudo@kopje-dental.co.zw".into(),
            name: "Rudo Moyo".into(),
            from: "dashboard@example.org".into(),
            server: "mail.example.org".into(),
        };
        let bytes = email.to_bytes("https://dash/reset-password/abc?email=rudo").unwrap();
        let message = MessageParser::default().parse(&bytes).unwrap();
        assert_eq!(
            message.subject(),
            Some("Reset your password for the mail dashboard on mail.example.org")
        );
        let body = message.body_text(0).unwrap();
        assert!(body.contains("https://dash/reset-password/abc?email=rudo"));
        assert!(body.contains("authenticator app"));
    }
}
