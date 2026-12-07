//! The email the mailbox owner gets whenever their mail is exported (HANDOFF §3), so an export
//! never happens without them knowing. Sent before any mail is read.

use std::io;

use mail_send::mail_builder::MessageBuilder;

/// What the owner is told.
#[derive(Debug, Clone)]
pub struct Notice {
    /// The exported mailbox, which receives the notice.
    pub mailbox: String,
    /// The dashboard's own address, the notice's sender.
    pub from: String,
    /// Who asked for the export: their name and dashboard login.
    pub by: String,
    /// When, as people read it: `Mon 7 Dec 2026, 10:49 UTC`.
    pub when: String,
    /// `mbox .zip`.
    pub format: String,
    pub folders: Vec<String>,
    /// `all mail`, or `mail since 7 Nov 2026`.
    pub range: String,
    pub calendars: bool,
    pub contacts: bool,
}

impl Notice {
    #[must_use]
    pub fn subject(&self) -> String {
        format!("A copy of the mail in {} was exported", self.mailbox)
    }

    #[must_use]
    pub fn text(&self) -> String {
        let mut extras = Vec::new();
        if self.calendars {
            extras.push("calendars");
        }
        if self.contacts {
            extras.push("contacts");
        }
        let extras = if extras.is_empty() {
            String::new()
        } else {
            format!(", with {}", extras.join(" and "))
        };
        format!(
            "{by} exported a copy of the mail in {mailbox} on {when}.\r\n\
             \r\n\
             What: {range} in {folders}{extras}, as {format}.\r\n\
             \r\n\
             The file can be downloaded once, within 24 hours, and is then deleted.\r\n\
             If you didn't expect this, tell whoever runs your mail.\r\n",
            by = self.by,
            mailbox = self.mailbox,
            when = self.when,
            range = self.range,
            folders = self.folders.join(", "),
            format = self.format,
        )
    }

    /// The message, ready to submit.
    ///
    /// # Errors
    ///
    /// Fails only if the message can't be written to memory.
    pub fn to_bytes(&self) -> io::Result<Vec<u8>> {
        let domain = self.from.rsplit_once('@').map_or("localhost", |(_, domain)| domain);
        MessageBuilder::new()
            .message_id(format!("export-{}@{domain}", laravel::str::random(24)))
            .from(("Mail dashboard", self.from.as_str()))
            .to(self.mailbox.as_str())
            .subject(self.subject())
            .text_body(self.text())
            .write_to_vec()
    }
}

#[cfg(test)]
mod tests {
    use mail_parser::MessageParser;

    use super::*;

    #[test]
    fn tells_the_owner_who_exported_what() {
        let notice = Notice {
            mailbox: "farai@nyamhunga-consulting.com".into(),
            from: "dashboard@chiteshe.co.zw".into(),
            by: "Tawanda Chiteshe (tawanda@chiteshe.co.zw)".into(),
            when: "Mon 7 Dec 2026, 10:49 UTC".into(),
            format: "mbox .zip".into(),
            folders: vec!["Inbox".into(), "Sent".into()],
            range: "all mail".into(),
            calendars: true,
            contacts: false,
        };
        let bytes = notice.to_bytes().unwrap();
        let message = MessageParser::default().parse(&bytes).unwrap();
        assert_eq!(
            message.subject(),
            Some("A copy of the mail in farai@nyamhunga-consulting.com was exported")
        );
        let body = message.body_text(0).unwrap();
        assert!(body.starts_with("Tawanda Chiteshe (tawanda@chiteshe.co.zw) exported a copy"));
        assert!(body.contains("What: all mail in Inbox, Sent, with calendars, as mbox .zip."));
    }
}
