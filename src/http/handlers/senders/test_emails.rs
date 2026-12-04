use std::time::{Duration, Instant};

use laravel::config::Section;
use laravel::inertia;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::str;
use laravel::validation::{ValidRequest, invalid};

use crate::config::mailserver::MailServer;
use crate::mailserver::Address;
use crate::models::{SendEvent, SendStatus, SendVia, Sender, SenderPolicy, User};
use crate::submission::{self, Outgoing};

/// Someone is waiting on the page, so give up sooner than the worker would.
const TIMEOUT: Duration = Duration::from_secs(15);
/// Enough to try a few addresses, not enough to use the page as a mail cannon.
const TESTS_PER_MINUTE: u32 = 5;
const PUBLIC_ID_CHARS: usize = 24;

#[laravel::input]
#[validate(authenticated)]
pub struct TestEmail {
    #[transform(lowercase)]
    #[validate(required, email, max_length(254))]
    to: String,
}

/// Sends a short test email right away, signed in as the sender, and shows the server's reply.
/// Logs then fills in delivery and the DKIM check on the page.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    sender: Sender,
    server: Section<MailServer>,
    input: ValidRequest<TestEmail>,
) -> laravel::Result<Redirect> {
    user.authorize(SenderPolicy::update, &sender).await?;
    let (form, _) = input.into_parts();
    if sender.is_revoked() {
        invalid!(to => "This sender is revoked.");
    }
    let Some(password) = sender.smtp_password.clone() else {
        invalid!(to => "Rotate this sender's keys first: its password was set before test emails existed.");
    };
    let Ok(to) = form.to.trim().parse::<Address>() else {
        invalid!(to => "Enter an email address.");
    };
    let Some(from) = sender.froms_now().await?.into_iter().next() else {
        invalid!(to => "Give this sender a From address first.");
    };
    rate_limit::attempt(
        &format!("test-email:{}", sender.id),
        Limit::per_minute(TESTS_PER_MINUTE),
    )
    .await??;

    let email = Outgoing {
        public_id: format!("em_{}", str::random(PUBLIC_ID_CHARS)),
        from: from.parse()?,
        from_name: Some(sender.name.clone()),
        to: vec![to.clone()],
        cc: Vec::new(),
        bcc: Vec::new(),
        reply_to: None,
        subject: format!("Test email from {}", sender.name),
        text: Some(format!(
            "This is a test sent from the Stamba dashboard as {}, through {}.\n\nIf you can read it, {} can send mail.\n",
            sender.login, server.hostname, sender.name
        )),
        html: None,
    };
    let mut event = create!(SendEvent {
        public_id: email.public_id.as_str(),
        sender_id: sender.id,
        from_address: email.from.as_str(),
        recipients: to.as_str(),
        subject: email.subject.as_str(),
        status: SendStatus::Queued,
        attempts: 1,
        via: SendVia::Test,
    })
    .await?;

    let started = Instant::now();
    let result = submission::submit(&server.submission(TIMEOUT), &sender.login, &password, &email).await;
    let took_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    match result {
        Ok(accepted) => {
            update!(event {
                status: SendStatus::Submitted,
                queue_id: accepted.queue_id,
                reply: Some(accepted.reply),
                submitted_at: Some(laravel::now().timestamp())
            })
            .await?;
        }
        Err(error) => {
            update!(event {
                status: SendStatus::Failed,
                reply: Some(error.reply().chars().take(500).collect::<String>())
            })
            .await?;
        }
    }
    inertia::flash("testTookMs", took_ms)?;
    Ok(Redirect::back())
}
