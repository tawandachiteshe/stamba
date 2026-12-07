//! The real IMAP code against a throwaway docker-mailserver, never a live one. Needs `LAB_IMAP_HOST`,
//! `LAB_IMAP_LOGIN` and `LAB_IMAP_PASSWORD`, and an inbox with over 50 messages, the newest one unread.

use app::config::mailserver::{MailServer, Webmail};
use app::mailserver::crypt::Password;
use app::webmail::Login;
use app::webmail::folders::Kind;
use app::webmail::imap::{LiveStore, MailStore, Place, StoreError};
use app::webmail::message;
use laravel::testing::prelude::*;

#[laravel::test]
#[ignore = "needs a throwaway mail server"]
async fn reads_a_real_mailbox(_app: Application) -> laravel::Result<()> {
    let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("set {name}"));
    let config = laravel::config();
    let webmail = Webmail {
        host: None,
        imap_host: Some(var("LAB_IMAP_HOST")),
        imap_port: 993,
        imap_allow_invalid_certs: true,
        message_size_limit: 10_240_000,
    };
    let store = LiveStore::new(&webmail, config.section::<MailServer>());
    let login = Login {
        address: var("LAB_IMAP_LOGIN").parse()?,
        password: Password::new(var("LAB_IMAP_PASSWORD")),
    };

    store.sign_in(&login).await?;
    let wrong = Login {
        password: Password::new("not-it"),
        ..login.clone()
    };
    assert!(matches!(store.sign_in(&wrong).await, Err(StoreError::WrongPassword)));
    assert!(matches!(
        store.folder(&login, "Nope", 1).await,
        Err(StoreError::NoSuchFolder)
    ));

    let first = store.folder(&login, "INBOX", 1).await?;
    println!("{:#?}", first.folders);
    println!("{:#?}", &first.messages[..3]);
    assert_eq!(first.folders[0].kind, Kind::Inbox);
    assert_eq!(first.messages.len(), 50);
    assert!(first.messages[0].uid > first.messages[49].uid, "newest first");
    let second = store.folder(&login, "INBOX", 2).await?;
    assert!(second.messages[0].uid < first.messages[49].uid);

    let newest = &first.messages[0];
    assert!(newest.unread);
    assert!(store.raw(&login, "INBOX", newest.uid).await?.is_some());
    assert!(
        store.folder(&login, "INBOX", 1).await?.messages[0].unread,
        "raw leaves it unread"
    );
    let (folders, raw) = store.open(&login, "INBOX", newest.uid).await?.expect("it exists");
    assert_eq!(folders[0].unread + 1, first.folders[0].unread);
    println!("{:#?}", message::open(&raw));
    assert!(!store.folder(&login, "INBOX", 1).await?.messages[0].unread);
    assert!(store.open(&login, "INBOX", 999_999).await?.is_none());

    let letter = |id: &str| format!("Message-ID: <{id}>\r\nSubject: {id}\r\n\r\nhi\r\n").into_bytes();
    let one = store.save_draft(&login, &letter("one@x"), "one@x", None).await?;
    let two = store.save_draft(&login, &letter("two@x"), "two@x", Some(one)).await?;
    let drafts = store.folder(&login, &two.folder, 1).await?;
    assert_eq!(drafts.total, 1, "the new draft replaced the old one");
    assert_eq!(drafts.messages[0].uid, two.uid);
    let answered = Place {
        folder: "INBOX".into(),
        uid: newest.uid,
    };
    store
        .sent(&login, &letter("three@x"), Some(answered.clone()), Some(two.clone()))
        .await?;
    assert_eq!(store.folder(&login, &two.folder, 1).await?.total, 0);
    assert_eq!(store.folder(&login, "Sent", 1).await?.total, 1);
    assert!(store.folder(&login, "INBOX", 1).await?.messages[0].answered);

    store.sent(&login, &letter("four@x"), None, Some(answered)).await?;
    assert_eq!(
        store.folder(&login, "INBOX", 1).await?.total,
        first.total,
        "only drafts are ever removed"
    );
    Ok(())
}
