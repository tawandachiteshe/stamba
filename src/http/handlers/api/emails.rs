//! `POST /api/v1/emails`: an app sends one email with its API key (HANDOFF §5). The key, then
//! the body, then the sender's limits, then the From address are checked; the email is queued
//! and submitted as the sender, so the mail server applies the same rules as over SMTP.

use laravel::http::StatusCode;
use laravel::model::create;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::str;
use laravel::validation::invalid;
use serde::Serialize;

use crate::jobs::SubmitEmail;
use crate::mailserver::Address;
use crate::models::{SendEvent, SendStatus, Sender};
use crate::submission::Outgoing;

/// More than this goes as several emails, or a mailing list.
const MAX_RECIPIENTS: usize = 50;
/// Text and HTML bodies each; anything bigger is better linked than mailed.
const MAX_BODY_BYTES: usize = 1_000_000;
const PUBLIC_ID_CHARS: usize = 24;

#[laravel::input]
#[validate(anyone)]
pub struct NewEmail {
    /// `hello@x.com` or `Harare Bakehouse <hello@x.com>`.
    #[validate(required, max_length(320))]
    from: String,
    to: Vec<String>,
    cc: Option<Vec<String>>,
    bcc: Option<Vec<String>>,
    reply_to: Option<String>,
    #[validate(required, max_length(500))]
    subject: String,
    text: Option<String>,
    html: Option<String>,
}

#[derive(Serialize)]
struct Queued {
    id: String,
    status: SendStatus,
}

pub async fn store(request: Request) -> laravel::Result<Response> {
    let Some(sender) = sender_for(&request).await? else {
        return Err(laravel::abort_with(401, "Invalid or revoked API key."));
    };
    let form: NewEmail = request.parse()?;
    let email = outgoing(form)?;
    let limits = [
        (
            format!("send:{}:hour", sender.id),
            Limit::per_hour(limit(sender.limit_hour)),
        ),
        (
            format!("send:{}:day", sender.id),
            Limit::per_day(limit(sender.limit_day)),
        ),
    ];
    for (key, limit) in &limits {
        rate_limit::check(key, *limit).await??;
    }
    let allowed = sender.froms_now().await?;
    if !allowed.iter().any(|from| from == email.from.as_str()) {
        invalid!(from => format!("This sender may only send as {}.", allowed.join(", ")));
    }
    for (key, limit) in &limits {
        rate_limit::hit(key, *limit).await?;
    }

    let recipients: Vec<&str> = email.recipients().map(Address::as_str).collect();
    let event = create!(SendEvent {
        public_id: email.public_id.as_str(),
        sender_id: sender.id,
        from_address: email.from.as_str(),
        recipients: recipients.join(", "),
        subject: email.subject.as_str(),
        status: SendStatus::Queued,
        attempts: 0,
    })
    .await?;
    let id = event.public_id.clone();
    SubmitEmail {
        send_event_id: event.id,
        email,
    }
    .dispatch()
    .await?;

    Ok(Json(Queued {
        id,
        status: SendStatus::Queued,
    })
    .with_status(StatusCode::ACCEPTED))
}

async fn sender_for(request: &Request) -> laravel::Result<Option<Sender>> {
    match request.bearer_token() {
        Some(key) => Sender::by_api_key(key).await,
        None => Ok(None),
    }
}

/// Limits are stored as `i32` and validated to be positive.
fn limit(value: i32) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

fn outgoing(form: NewEmail) -> laravel::Result<Outgoing> {
    let (from_name, from) = split_from(&form.from);
    let Ok(from) = from.parse::<Address>() else {
        invalid!(from => "Use an address like hello@example.com, or Name <hello@example.com>.");
    };
    if from_name.as_deref().is_some_and(has_line_breaks) || has_line_breaks(&form.subject) {
        invalid!(subject => "The subject and From name can't contain line breaks.");
    }
    let to = match list(&form.to) {
        Ok(to) => to,
        Err(value) => invalid!(to => format!("{value} isn't an email address.")),
    };
    let cc = match list(form.cc.as_deref().unwrap_or_default()) {
        Ok(cc) => cc,
        Err(value) => invalid!(cc => format!("{value} isn't an email address.")),
    };
    let bcc = match list(form.bcc.as_deref().unwrap_or_default()) {
        Ok(bcc) => bcc,
        Err(value) => invalid!(bcc => format!("{value} isn't an email address.")),
    };
    if to.is_empty() {
        invalid!(to => "Add at least one recipient.");
    }
    if to.len() + cc.len() + bcc.len() > MAX_RECIPIENTS {
        invalid!(to => format!("Send to at most {MAX_RECIPIENTS} addresses at once."));
    }
    let reply_to = form
        .reply_to
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let reply_to = match reply_to.map(|value| (value, value.parse::<Address>())) {
        None => None,
        Some((_, Ok(address))) => Some(address),
        Some((value, Err(_))) => invalid!(reply_to => format!("{value} isn't an email address.")),
    };
    let text = form.text.filter(|body| !body.is_empty());
    let html = form.html.filter(|body| !body.is_empty());
    if text.is_none() && html.is_none() {
        invalid!(text => "Give a text body, an HTML body, or both.");
    }
    if text.iter().chain(&html).any(|body| body.len() > MAX_BODY_BYTES) {
        invalid!(text => "Each body can be at most 1 MB.");
    }

    Ok(Outgoing {
        public_id: format!("em_{}", str::random(PUBLIC_ID_CHARS)),
        from,
        from_name,
        to,
        cc,
        bcc,
        reply_to,
        subject: form.subject.trim().to_owned(),
        text,
        html,
    })
}

/// `Harare Bakehouse <hello@x.com>` → (`Some("Harare Bakehouse")`, `hello@x.com`).
fn split_from(value: &str) -> (Option<String>, &str) {
    let value = value.trim();
    match value.strip_suffix('>').and_then(|rest| rest.rsplit_once('<')) {
        Some((name, address)) => {
            let name = name.trim().trim_matches('"').trim();
            ((!name.is_empty()).then(|| name.to_owned()), address.trim())
        }
        None => (None, value),
    }
}

fn has_line_breaks(value: &str) -> bool {
    value.contains(['\r', '\n'])
}

/// The addresses, without duplicates, or the first value that isn't one.
fn list(values: &[String]) -> Result<Vec<Address>, &str> {
    let mut addresses = Vec::with_capacity(values.len());
    for value in values {
        let address = value.parse::<Address>().map_err(|_| value.as_str())?;
        if !addresses.contains(&address) {
            addresses.push(address);
        }
    }
    Ok(addresses)
}

#[cfg(test)]
mod tests {
    use super::split_from;

    #[test]
    fn reads_a_display_name_from_the_from_field() {
        assert_eq!(
            split_from("Harare Bakehouse <hello@x.com>"),
            (Some("Harare Bakehouse".to_owned()), "hello@x.com")
        );
        assert_eq!(
            split_from("\"Orders\" <orders@x.com>"),
            (Some("Orders".to_owned()), "orders@x.com")
        );
        assert_eq!(split_from(" hello@x.com "), (None, "hello@x.com"));
    }
}
