use app::jobs::SubmitEmail;
use app::models::{ApiKey, Domain, SendEvent, SendStatus, Sender, SenderFromAddress};
use app::submission::Outgoing;
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::prelude::*;
use serde::Serialize;

#[derive(Serialize)]
struct Email<'a> {
    from: &'a str,
    to: &'a [&'a str],
    #[serde(skip_serializing_if = "Option::is_none")]
    bcc: Option<&'a [&'a str]>,
    subject: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<&'a str>,
}

fn order_ready() -> Email<'static> {
    Email {
        from: "Harare Bakehouse <orders@harare-bakehouse.com>",
        to: &["farai@gmail.com"],
        bcc: Some(&["archive@harare-bakehouse.com"]),
        subject: "Your order is ready",
        text: Some("Collect it from 9am."),
    }
}

/// A sender that may send as orders@, with its API key.
async fn shop(limit_hour: i32) -> laravel::Result<(Sender, ApiKey)> {
    let domain = create!(Domain::factory() { name: "harare-bakehouse.com" }).await?;
    let key = ApiKey::generate();
    let sender = create!(Sender {
        domain_id: domain.id,
        name: "Shop",
        login: "shop@harare-bakehouse.com",
        api_key_hash: key.hash(),
        api_key_last4: key.last4(),
        keys_rotated_at: laravel::now().timestamp(),
        smtp_password: Some("Kq7v-mR2x-9pLw-Tz4a-Hn8e"),
        limit_hour,
        limit_day: limit_hour * 10,
    })
    .await?;
    create!(SenderFromAddress {
        sender_id: sender.id,
        address: "orders@harare-bakehouse.com",
    })
    .await?;
    Ok((sender, key))
}

#[laravel::test]
async fn an_email_is_queued_and_answered_with_its_id(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let (sender, key) = shop(200).await?;

    app.post("/api/v1/emails")
        .token(key.expose())
        .json(order_ready())
        .await
        .assert_status(202)
        .assert_json_path("status", "queued")
        .assert_json_path_where("id", |id: String| id.starts_with("em_"));

    let event = SendEvent::query().first_or_fail().await?;
    assert_eq!(event.sender_id, sender.id);
    assert_eq!(event.status, SendStatus::Queued);
    assert_eq!(event.recipients, "farai@gmail.com, archive@harare-bakehouse.com");
    queue.assert_pushed_where::<SubmitEmail>(|job| {
        job.send_event_id == event.id
            && job.email.from_name.as_deref() == Some("Harare Bakehouse")
            && job.email.bcc.len() == 1
    });

    Ok(())
}

#[laravel::test]
async fn a_missing_wrong_or_revoked_key_is_refused(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let (mut sender, key) = shop(200).await?;

    app.post("/api/v1/emails").json(order_ready()).await.assert_status(401);
    app.post("/api/v1/emails")
        .token("msk_live_not-a-real-key")
        .json(order_ready())
        .await
        .assert_status(401);
    update!(sender {
        revoked_at: Some(laravel::now().timestamp())
    })
    .await?;
    app.post("/api/v1/emails")
        .token(key.expose())
        .json(order_ready())
        .await
        .assert_status(401)
        .assert_json_path("message", "Invalid or revoked API key.");

    queue.assert_nothing_pushed();
    Ok(())
}

#[laravel::test]
async fn only_the_senders_from_addresses_are_allowed(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let (_, key) = shop(200).await?;

    app.post("/api/v1/emails")
        .token(key.expose())
        .json(Email {
            from: "boss@harare-bakehouse.com",
            ..order_ready()
        })
        .await
        .assert_status(422)
        .assert_invalid_messages(&[("from", "orders@harare-bakehouse.com")]);
    app.post("/api/v1/emails")
        .token(key.expose())
        .json(Email {
            to: &["not an address"],
            text: None,
            ..order_ready()
        })
        .await
        .assert_status(422)
        .assert_invalid(&["to"]);
    app.post("/api/v1/emails")
        .token(key.expose())
        .json(Email {
            subject: "Hi\r\nBcc: everyone@example.com",
            ..order_ready()
        })
        .await
        .assert_status(422)
        .assert_invalid(&["subject"]);

    queue.assert_nothing_pushed();
    Ok(())
}

#[laravel::test]
async fn going_over_the_hourly_limit_answers_429(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let (_, key) = shop(2).await?;
    // A refused From doesn't use up the allowance.
    app.post("/api/v1/emails")
        .token(key.expose())
        .json(Email {
            from: "boss@harare-bakehouse.com",
            ..order_ready()
        })
        .await
        .assert_status(422);

    for _ in 0..2 {
        app.post("/api/v1/emails")
            .token(key.expose())
            .json(order_ready())
            .await
            .assert_status(202);
    }
    app.post("/api/v1/emails")
        .token(key.expose())
        .json(order_ready())
        .await
        .assert_status(429)
        .assert_header_present("retry-after");
    assert_eq!(SendEvent::query().count().await?, 2, "the refused one wasn't queued");

    app.travel(61.minutes());
    app.post("/api/v1/emails")
        .token(key.expose())
        .json(order_ready())
        .await
        .assert_status(202);

    Ok(())
}

fn job_for(event: &SendEvent) -> SubmitEmail {
    SubmitEmail {
        send_event_id: event.id,
        email: Outgoing {
            public_id: event.public_id.clone(),
            from: "orders@harare-bakehouse.com".parse().unwrap(),
            from_name: None,
            to: vec!["farai@gmail.com".parse().unwrap()],
            cc: Vec::new(),
            bcc: Vec::new(),
            reply_to: None,
            subject: "Your order is ready".into(),
            text: Some("Collect it from 9am.".into()),
            html: None,
        },
    }
}

async fn queued(sender: &Sender) -> laravel::Result<SendEvent> {
    create!(SendEvent {
        public_id: "em_test",
        sender_id: sender.id,
        from_address: "orders@harare-bakehouse.com",
        recipients: "farai@gmail.com",
        subject: "Your order is ready",
        status: SendStatus::Queued,
        attempts: 0,
    })
    .await
}

#[laravel::test]
async fn the_worker_retries_when_the_mail_server_is_unreachable(app: Application) -> laravel::Result<()> {
    let (sender, _) = shop(200).await?;
    let event = queued(&sender).await?;

    app.job(job_for(&event)).await.assert_failed();

    let event = SendEvent::query().first_or_fail().await?;
    assert_eq!(event.status, SendStatus::Retrying);
    assert_eq!(event.attempts, 1);
    assert!(event.reply.is_some_and(|reply| !reply.is_empty()));

    Ok(())
}

#[laravel::test]
async fn the_worker_gives_up_on_mail_from_a_revoked_sender(app: Application) -> laravel::Result<()> {
    let (mut sender, _) = shop(200).await?;
    let event = queued(&sender).await?;
    update!(sender {
        revoked_at: Some(laravel::now().timestamp())
    })
    .await?;

    app.job(job_for(&event)).await.assert_succeeded();

    let event = SendEvent::query().first_or_fail().await?;
    assert_eq!(event.status, SendStatus::Failed);
    assert_eq!(
        event.reply.as_deref(),
        Some("the sender was revoked before the email went out")
    );

    Ok(())
}
