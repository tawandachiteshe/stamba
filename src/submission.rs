//! Hands an email sent through the API to the mail server over SMTP submission, signed in as
//! its sender (HANDOFF §5). The mail server then treats it exactly like mail from the sender's
//! own SMTP client: it checks the From address, counts it against the sender's limits,
//! DKIM-signs it and logs it.

use std::time::Duration;

use mail_send::SmtpClientBuilder;
use mail_send::mail_builder::MessageBuilder;
use mail_send::smtp::message::Message;
use serde::{Deserialize, Serialize};

use crate::mailserver::Address;

/// What the API accepted, ready to become a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outgoing {
    /// `em_…`, also used as the Message-ID's left part so the two can be matched up.
    pub public_id: String,
    pub from: Address,
    pub from_name: Option<String>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    /// Envelope only: never written into the headers.
    pub bcc: Vec<Address>,
    pub reply_to: Option<Address>,
    pub subject: String,
    pub text: Option<String>,
    pub html: Option<String>,
}

impl Outgoing {
    /// Every address the message goes to, for the envelope.
    pub fn recipients(&self) -> impl Iterator<Item = &Address> {
        self.to.iter().chain(&self.cc).chain(&self.bcc)
    }

    /// The RFC 5322 message: headers and a text, HTML or alternative body.
    ///
    /// # Errors
    ///
    /// Fails only if the message can't be written to memory.
    pub fn to_bytes(&self) -> std::io::Result<Vec<u8>> {
        let mut message = MessageBuilder::new()
            .message_id(format!("{}@{}", self.public_id, self.from.domain()))
            .from(match &self.from_name {
                Some(name) => (name.as_str(), self.from.as_str()).into(),
                None => mail_send::mail_builder::headers::address::Address::from(self.from.as_str()),
            })
            .to(addresses(&self.to))
            .subject(self.subject.as_str());
        if !self.cc.is_empty() {
            message = message.cc(addresses(&self.cc));
        }
        if let Some(reply_to) = &self.reply_to {
            message = message.reply_to(reply_to.as_str());
        }
        if let Some(text) = &self.text {
            message = message.text_body(text.as_str());
        }
        if let Some(html) = &self.html {
            message = message.html_body(html.as_str());
        }
        message.write_to_vec()
    }
}

fn addresses(list: &[Address]) -> mail_send::mail_builder::headers::address::Address<'_> {
    list.iter().map(Address::as_str).collect::<Vec<_>>().into()
}

/// Where and how to submit.
#[derive(Debug, Clone)]
pub struct Server {
    pub host: String,
    pub port: u16,
    /// STARTTLS; off only for a mail server without a certificate on the same machine.
    pub tls: bool,
    pub allow_invalid_certs: bool,
    /// For each step of the conversation, not the whole of it.
    pub timeout: Duration,
}

/// The mail server took the message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accepted {
    pub reply: String,
    pub queue_id: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum SubmitError {
    /// A 4xx reply, or a failed sign-in (DMS may not have loaded a new password yet): try later.
    #[error("the mail server asked to try again later: {0}")]
    TryLater(String),
    /// A 5xx reply: sending it again won't help.
    #[error("the mail server refused the message: {0}")]
    Refused(String),
    #[error("couldn't reach the mail server: {0}")]
    Unreachable(String),
    #[error("couldn't write the message: {0}")]
    Message(#[from] std::io::Error),
}

impl SubmitError {
    /// The server's reply or the connection problem, for the send's row.
    #[must_use]
    pub fn reply(&self) -> &str {
        match self {
            Self::TryLater(reply) | Self::Refused(reply) | Self::Unreachable(reply) => reply,
            Self::Message(_) => "the message could not be written",
        }
    }

    #[must_use]
    pub fn is_permanent(&self) -> bool {
        matches!(self, Self::Refused(_) | Self::Message(_))
    }
}

impl SubmitError {
    fn from_reply(code: u16, reply: String) -> Self {
        if code >= 500 {
            Self::Refused(reply)
        } else {
            Self::TryLater(reply)
        }
    }
}

impl From<mail_send::Error> for SubmitError {
    fn from(error: mail_send::Error) -> Self {
        match error {
            mail_send::Error::UnexpectedReply(reply) => {
                Self::from_reply(reply.code, line(reply.code, reply.esc, &reply.message))
            }
            mail_send::Error::AuthenticationFailed(reply) => {
                Self::TryLater(line(reply.code, reply.esc, &reply.message))
            }
            other => Self::Unreachable(other.to_string()),
        }
    }
}

/// Signs in as `login` with STARTTLS and submits `email`.
///
/// # Errors
///
/// See [`SubmitError`]: whether to retry depends on the variant.
pub async fn submit(server: &Server, login: &str, password: &str, email: &Outgoing) -> Result<Accepted, SubmitError> {
    let body = email.to_bytes()?;
    let envelope = Envelope {
        from: email.from.as_str(),
        to: email.recipients().map(Address::as_str).collect(),
    };
    submit_raw(server, login, password, &envelope, &body).await
}

/// Who a message is from and to as the mail server routes it, whatever its headers say.
#[derive(Debug, Clone)]
pub struct Envelope<'a> {
    /// Where bounces go.
    pub from: &'a str,
    pub to: Vec<&'a str>,
}

/// Signs in as `login` and submits a message already written.
///
/// # Errors
///
/// See [`SubmitError`]: whether to retry depends on the variant.
pub async fn submit_raw(
    server: &Server,
    login: &str,
    password: &str,
    envelope: &Envelope<'_>,
    body: &[u8],
) -> Result<Accepted, SubmitError> {
    let mut builder = SmtpClientBuilder::new(server.host.as_str(), server.port)
        .map_err(SubmitError::Unreachable)?
        .implicit_tls(false)
        .credentials((login, password))
        .timeout(server.timeout);
    if server.allow_invalid_certs {
        builder = builder.allow_invalid_certs();
    }
    if server.tls {
        send(builder.connect().await?, envelope, body).await
    } else {
        send(builder.connect_plain().await?, envelope, body).await
    }
}

async fn send<T>(
    mut client: mail_send::SmtpClient<T>,
    envelope: &Envelope<'_>,
    body: &[u8],
) -> Result<Accepted, SubmitError>
where
    T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let message = Message::new(envelope.from, envelope.to.iter().copied(), body);
    let reply = client.send(message).await?;
    let reply = line(reply.code, reply.esc, &reply.message);
    // The message is already queued; a failed QUIT changes nothing.
    let _ = client.quit().await;
    Ok(Accepted {
        queue_id: queue_id(&reply),
        reply,
    })
}

/// An SMTP reply as servers write it: `250 2.0.0 Ok: queued as 4QmL2x0Zr7z9`.
fn line(code: u16, esc: [u8; 3], message: &str) -> String {
    if esc == [0, 0, 0] {
        format!("{code} {message}")
    } else {
        format!("{code} {}.{}.{} {message}", esc[0], esc[1], esc[2])
    }
}

/// Postfix ends its final reply with `queued as 4QmL2x0Zr7z9`.
fn queue_id(reply: &str) -> Option<String> {
    let (_, rest) = reply.rsplit_once("queued as ")?;
    let id: String = rest.chars().take_while(char::is_ascii_alphanumeric).collect();
    (!id.is_empty()).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn email() -> Outgoing {
        Outgoing {
            public_id: "em_7Hq2".into(),
            from: "hello@harare-bakehouse.com".parse().unwrap(),
            from_name: Some("Harare Bakehouse".into()),
            to: vec!["farai@gmail.com".parse().unwrap()],
            cc: vec!["orders@harare-bakehouse.com".parse().unwrap()],
            bcc: vec!["archive@harare-bakehouse.com".parse().unwrap()],
            reply_to: Some("orders@harare-bakehouse.com".parse().unwrap()),
            subject: "Your order is ready".into(),
            text: Some("Collect it from 9am.".into()),
            html: None,
        }
    }

    #[test]
    fn writes_headers_but_keeps_bcc_in_the_envelope_only() {
        let email = email();
        let message = String::from_utf8(email.to_bytes().unwrap()).unwrap();

        assert!(message.contains("From: \"Harare Bakehouse\" <hello@harare-bakehouse.com>\r\n"));
        assert!(message.contains("To: <farai@gmail.com>\r\n"));
        assert!(message.contains("Cc: <orders@harare-bakehouse.com>\r\n"));
        assert!(message.contains("Message-ID: <em_7Hq2@harare-bakehouse.com>\r\n"));
        assert!(message.contains("Subject: Your order is ready\r\n"));
        assert!(!message.contains("archive@"), "Bcc never reaches the headers");
        assert_eq!(email.recipients().count(), 3);
    }

    #[test]
    fn writes_replies_the_way_servers_do() {
        assert_eq!(
            line(250, [2, 0, 0], "Ok: queued as 4QmL2x0Zr7z9"),
            "250 2.0.0 Ok: queued as 4QmL2x0Zr7z9"
        );
        assert_eq!(
            line(421, [0, 0, 0], "Service not available"),
            "421 Service not available"
        );
    }

    #[test]
    fn reads_the_queue_id_from_postfixs_reply() {
        assert_eq!(
            queue_id("250 2.0.0 Ok: queued as 4QmL2x0Zr7z9").as_deref(),
            Some("4QmL2x0Zr7z9")
        );
        assert_eq!(queue_id("250 2.0.0 Ok"), None);
    }

    #[test]
    fn only_5xx_replies_are_final() {
        let limited = SubmitError::from_reply(451, "451 4.7.1 Ratelimit exceeded".into());

        assert!(!limited.is_permanent());
        assert_eq!(limited.reply(), "451 4.7.1 Ratelimit exceeded");
        assert!(SubmitError::from_reply(553, "553 5.7.1 not owned by user".into()).is_permanent());
        assert!(!SubmitError::from(mail_send::Error::Timeout).is_permanent());
    }
}
