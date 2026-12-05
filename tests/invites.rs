use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;

use app::jobs::{ReadInvites, SendAnswers};
use app::models::{
    AuditAction, AuditLog, Direction, Domain, InviteAnswer, InviteEvent, InviteResult, MailMessage, Mailbox,
};
use laravel::model::create;
use laravel::testing::prelude::*;

const FARAI: &str = "farai@nyamhunga-consulting.com";

fn root(test: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("invites").join(test)
}

fn app_for(test: &str) -> Application {
    let root = root(test);
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("dms/stamba-invites")).unwrap();
    // Radicale made Farai's Personal calendar when the mailbox was created.
    std::fs::create_dir_all(
        root.join("radicale/collections/collection-root")
            .join(FARAI)
            .join("personal"),
    )
    .unwrap();
    app::testing::configure()
        .with_env("MAILSERVER_CONFIG_DIR", root.join("dms").display().to_string())
        .with_env("RADICALE_DIR", root.join("radicale").display().to_string())
        .create()
}

/// Takes one SMTP conversation at a time and appends what it was sent to `smtp.log`.
fn fake_smtp(test: &str) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let log = root(test).join("smtp.log");
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut seen = String::new();
            stream.write_all(b"220 fake ESMTP\r\n").unwrap();
            let mut line = String::new();
            let mut in_data = false;
            while reader.read_line(&mut line).unwrap_or(0) > 0 {
                seen.push_str(&line);
                let command = line.trim_end().to_ascii_uppercase();
                let reply: &[u8] = if in_data {
                    if command == "." {
                        in_data = false;
                        b"250 2.0.0 Ok: queued as 5B1C3D4E5F\r\n"
                    } else {
                        b""
                    }
                } else if command.starts_with("EHLO") {
                    b"250-fake\r\n250-AUTH PLAIN LOGIN\r\n250 8BITMIME\r\n"
                } else if command.starts_with("AUTH") {
                    b"235 2.7.0 Authentication successful\r\n"
                } else if command == "DATA" {
                    in_data = true;
                    b"354 End data with <CR><LF>.<CR><LF>\r\n"
                } else if command == "QUIT" {
                    let _ = stream.write_all(b"221 2.0.0 Bye\r\n");
                    break;
                } else {
                    b"250 2.0.0 Ok\r\n"
                };
                if !reply.is_empty() {
                    stream.write_all(reply).unwrap();
                }
                line.clear();
            }
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&log)
                .unwrap();
            file.write_all(seen.as_bytes()).unwrap();
        }
    });
    port
}

fn answers_app() -> Application {
    let port = fake_smtp("answers");
    let root = root("answers");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(
        root.join("radicale/collections/collection-root")
            .join(FARAI)
            .join("personal"),
    )
    .unwrap();
    app::testing::configure()
        .with_env("RADICALE_DIR", root.join("radicale").display().to_string())
        .with_env("MAILSERVER_SUBMISSION_PORT", port.to_string())
        .with_env("MAILSERVER_SUBMISSION_TLS", "false")
        .with_env("DASHBOARD_MAIL_LOGIN", "dashboard@nyamhunga-consulting.com")
        .with_env("DASHBOARD_MAIL_PASSWORD", "fake-smtp-accepts-anything")
        .create()
}

fn added_app() -> Application {
    app_for("added")
}

fn spam_app() -> Application {
    app_for("spam")
}

fn waiting_app() -> Application {
    app_for("waiting")
}

fn drop_invite(test: &str, queue_id: &str) -> PathBuf {
    let calendar = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Zimfin//EN\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:budget-q1@zimfin.co.zw\r\nSEQUENCE:0\r\nDTSTAMP:20261205T070000Z\r\nDTSTART;TZID=Africa/Harare:20261208T140000\r\nSUMMARY:Q1 budget review\r\nORGANIZER:mailto:cfo@zimfin.co.zw\r\nATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:farai@nyamhunga-consulting.com\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let message = format!(
        "X-Stamba-Recipient: {FARAI}\r\nReceived: from mx.zimfin.co.zw\r\n\tby mail.chiteshe.co.zw (Postfix) with ESMTPS id {queue_id}\r\nFrom: CFO <cfo@zimfin.co.zw>\r\nTo: {FARAI}\r\nSubject: Invitation: Q1 budget review\r\nMIME-Version: 1.0\r\nContent-Type: text/calendar; method=REQUEST; charset=utf-8\r\n\r\n{calendar}"
    );
    let path = root(test).join("dms/stamba-invites/1796454189793452064-2e5d789f.eml");
    std::fs::write(&path, message).unwrap();
    path
}

async fn farai() -> laravel::Result<Mailbox> {
    let domain = create!(Domain::factory() { name: "nyamhunga-consulting.com" }).await?;
    create!(Mailbox {
        domain_id: domain.id,
        local_part: "farai",
        address: FARAI,
        quota_gb: 5
    })
    .await
}

async fn scanned(queue_id: &str, verdict: &str, checks: &str) -> laravel::Result<()> {
    create!(MailMessage {
        queue_id: Some(queue_id),
        received_at: laravel::now().timestamp(),
        direction: Direction::Incoming,
        sender: Some("cfo@zimfin.co.zw"),
        spam_verdict: Some(verdict),
        checks: Some(checks),
    })
    .await?;
    Ok(())
}

fn personal(test: &str) -> Vec<String> {
    std::fs::read_dir(
        root(test)
            .join("radicale/collections/collection-root")
            .join(FARAI)
            .join("personal"),
    )
    .unwrap()
    .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
    .filter(|name| !name.starts_with('.'))
    .collect()
}

#[laravel::test(app = added_app)]
async fn a_signed_invite_lands_in_the_personal_calendar(app: Application) -> laravel::Result<()> {
    let mailbox = farai().await?;
    scanned(
        "4C39C2C91134",
        "no action, spam score 0.4 of 11",
        "SPF pass, DKIM pass, DMARC pass",
    )
    .await?;
    let dropped = drop_invite("added", "4C39C2C91134");

    app.job(ReadInvites).await.assert_succeeded();

    assert!(!dropped.exists(), "handled drops are removed");
    assert_eq!(personal("added").len(), 1);
    let event = InviteEvent::query().first_or_fail().await?;
    assert_eq!(event.result, InviteResult::Added);
    assert_eq!(event.mailbox_id, Some(mailbox.id));
    assert_eq!(event.summary.as_deref(), Some("Q1 budget review"));
    assert_eq!(event.starts.as_deref(), Some("Tue 8 Dec 2026, 14:00 Africa/Harare"));
    assert_eq!(event.organizer.as_deref(), Some("cfo@zimfin.co.zw"));
    let audited = AuditLog::query()
        .filter(AuditLog::action.eq(AuditAction::InviteAddedToCalendar))
        .first_or_fail()
        .await?;
    assert_eq!(audited.actor_id, None);
    let followed = InviteAnswer::query().first_or_fail().await?;
    assert_eq!(followed.partstat, "NEEDS-ACTION");
    assert_eq!(followed.attendee, FARAI);
    Ok(())
}

#[laravel::test(app = answers_app)]
async fn an_answer_given_in_an_app_goes_to_the_organiser(app: Application) -> laravel::Result<()> {
    let mailbox = farai().await?;
    let personal = root("answers")
        .join("radicale/collections/collection-root")
        .join(FARAI)
        .join("personal");
    let event = |partstat: &str| {
        format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Apple Inc.//iPhone OS 26//EN\r\nBEGIN:VEVENT\r\nUID:budget-q1@zimfin.co.zw\r\nSEQUENCE:0\r\nDTSTAMP:20261205T070000Z\r\nDTSTART;TZID=Africa/Harare:20261208T140000\r\nSUMMARY:Q1 budget review\r\nORGANIZER:mailto:cfo@zimfin.co.zw\r\nATTENDEE;PARTSTAT={partstat}:mailto:{FARAI}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    };
    std::fs::write(personal.join("invite-1.ics"), event("NEEDS-ACTION")).unwrap();
    for uid in ["budget-q1@zimfin.co.zw", "deleted-in-the-app@zimfin.co.zw"] {
        create!(InviteAnswer {
            mailbox_id: mailbox.id,
            uid,
            attendee: FARAI,
            organizer: "cfo@zimfin.co.zw",
            summary: Some("Q1 budget review"),
            partstat: "NEEDS-ACTION",
        })
        .await?;
    }

    app.job(SendAnswers).await.assert_succeeded();
    assert_eq!(InviteEvent::query().count().await?, 0, "no answer yet");
    assert_eq!(
        InviteAnswer::query().count().await?,
        1,
        "the deleted event is no longer followed"
    );

    std::fs::write(personal.join("invite-1.ics"), event("ACCEPTED")).unwrap();
    app.job(SendAnswers).await.assert_succeeded();
    app.job(SendAnswers).await.assert_succeeded();

    let sent = std::fs::read_to_string(root("answers").join("smtp.log")).unwrap();
    assert_eq!(
        sent.matches("MAIL FROM:<dashboard@nyamhunga-consulting.com>").count(),
        1,
        "sent once"
    );
    assert!(sent.contains("RCPT TO:<cfo@zimfin.co.zw>"));
    assert!(sent.contains(&format!("From: <{FARAI}>")));
    assert!(sent.contains("Subject: Accepted: Q1 budget review"));
    assert!(sent.contains("METHOD:REPLY"));
    let logged = InviteEvent::query().first_or_fail().await?;
    assert_eq!(logged.result, InviteResult::Answered);
    assert_eq!(logged.note.as_deref(), Some("Accepted"));
    assert_eq!(logged.queue_id.as_deref(), Some("5B1C3D4E5F"));
    assert_eq!(InviteAnswer::query().first_or_fail().await?.partstat, "ACCEPTED");
    Ok(())
}

#[laravel::test(app = spam_app)]
async fn spam_is_not_added_but_is_logged(app: Application) -> laravel::Result<()> {
    farai().await?;
    scanned(
        "7D21AA0B33F0",
        "add header, spam score 9.2 of 11",
        "SPF fail, DKIM pass",
    )
    .await?;
    drop_invite("spam", "7D21AA0B33F0");

    app.job(ReadInvites).await.assert_succeeded();

    assert_eq!(personal("spam"), Vec::<String>::new());
    let event = InviteEvent::query().first_or_fail().await?;
    assert_eq!(event.result, InviteResult::NotAdded);
    assert_eq!(event.note.as_deref(), Some("Marked as spam"));
    Ok(())
}

#[laravel::test(app = waiting_app)]
async fn an_invite_waits_for_the_mail_log(app: Application) -> laravel::Result<()> {
    farai().await?;
    let dropped = drop_invite("waiting", "9F00BB11C2D3");

    app.job(ReadInvites).await.assert_succeeded();

    assert!(dropped.exists(), "kept until Rspamd's verdict is in the mail log");
    assert_eq!(InviteEvent::query().count().await?, 0);
    Ok(())
}
