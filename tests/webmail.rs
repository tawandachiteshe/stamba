mod support;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use app::webmail::Login;
use app::webmail::folders::Folder;
use app::webmail::imap::{FolderPage, MailStore, Place, StoreError};
use app::webmail::message::Summary;
use async_trait::async_trait;
use laravel::http::client::Attachment;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

const HOST: &str = "webmail.test";
const RUDO: &str = "rudo@kopje-dental.co.zw";
const INVOICE: &str = concat!(
    "From: Tendai <tendai@supplier.test>\r\nTo: rudo@kopje-dental.co.zw\r\nSubject: Invoice 42\r\n",
    "MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n",
    "--b\r\nContent-Type: text/html\r\n\r\n<p>Attached.</p><script>alert(1)</script><img src=\"https://track.test/p.gif\">\r\n",
    "--b\r\nContent-Type: text/html; name=\"../invoice.html\"\r\nContent-Disposition: attachment; filename=\"../invoice.html\"\r\n\r\n",
    "<script>alert(2)</script>\r\n--b--\r\n",
);

/// One mailbox whose inbox holds [`INVOICE`] as message 7.
struct FakeStore {
    password: Mutex<&'static str>,
    /// What was filed in Sent or Drafts, and the message it answered or the draft it replaced.
    filed: Mutex<Vec<(String, Option<u32>)>>,
}

impl FakeStore {
    fn check(&self, login: &Login) -> Result<(), StoreError> {
        if login.address.as_str() == RUDO && login.password.expose() == *self.password.lock().unwrap() {
            Ok(())
        } else {
            Err(StoreError::WrongPassword)
        }
    }
}

#[async_trait]
impl MailStore for FakeStore {
    async fn sign_in(&self, login: &Login) -> Result<(), StoreError> {
        self.check(login)
    }

    async fn folder(&self, login: &Login, folder: &str, _page: u32) -> Result<FolderPage, StoreError> {
        self.check(login)?;
        if folder != "INBOX" {
            return Err(StoreError::NoSuchFolder);
        }
        Ok(FolderPage {
            folders: vec![Folder::new("INBOX", None, 1)],
            messages: vec![Summary::parse(7, INVOICE.as_bytes(), None, true, false)],
            total: 1,
        })
    }

    async fn open(&self, login: &Login, folder: &str, uid: u32) -> Result<Option<(Vec<Folder>, Vec<u8>)>, StoreError> {
        let raw = self.raw(login, folder, uid).await?;
        Ok(raw.map(|raw| (vec![Folder::new("INBOX", None, 0)], raw)))
    }

    async fn raw(&self, login: &Login, _folder: &str, uid: u32) -> Result<Option<Vec<u8>>, StoreError> {
        self.check(login)?;
        Ok((uid == 7).then(|| INVOICE.as_bytes().to_vec()))
    }

    async fn folders(&self, login: &Login) -> Result<Vec<Folder>, StoreError> {
        self.check(login)?;
        Ok(vec![Folder::new("INBOX", None, 1)])
    }

    async fn sent(
        &self,
        login: &Login,
        copy: &[u8],
        answers: Option<Place>,
        draft: Option<Place>,
    ) -> Result<(), StoreError> {
        self.check(login)?;
        let touched = answers.or(draft).map(|place| place.uid);
        self.filed
            .lock()
            .unwrap()
            .push((String::from_utf8_lossy(copy).into_owned(), touched));
        Ok(())
    }

    async fn save_draft(
        &self,
        login: &Login,
        copy: &[u8],
        _id: &str,
        replaces: Option<Place>,
    ) -> Result<Place, StoreError> {
        self.sent(login, copy, None, replaces).await?;
        Ok(Place {
            folder: "Drafts".to_owned(),
            uid: 9,
        })
    }
}

fn fake_mailbox(app: &Application) -> Arc<FakeStore> {
    let store = Arc::new(FakeStore {
        password: Mutex::new("right"),
        filed: Mutex::default(),
    });
    app.swap_as(Arc::clone(&store) as Arc<dyn MailStore>);
    store
}

#[derive(serde::Serialize)]
struct SignIn {
    email: &'static str,
    password: &'static str,
}

async fn sign_in(app: &Application, password: &'static str) -> TestResponse {
    app.post("/login")
        .header("host", HOST)
        .form(&SignIn { email: RUDO, password })
        .await
}

/// A webmail page, opened with the cookies of an earlier answer.
async fn open(app: &Application, path: &str, earlier: &TestResponse) -> TestResponse {
    app.get(path).header("host", HOST).with_cookies_from(earlier).await
}

#[laravel::test]
async fn people_read_their_mail_and_anything_that_runs_is_removed(app: Application) -> laravel::Result<()> {
    fake_mailbox(&app);
    app.get("/").header("host", HOST).await.assert_redirect_to("/login");
    let rudo = sign_in(&app, "right").await;
    rudo.assert_redirect_to("/");

    open(&app, "/", &rudo)
        .await
        .assert_inertia()
        .component("Webmail/Folder")
        .equals("messages.0.subject", "Invoice 42")
        .equals("messages.0.attachments", true);
    open(&app, "/messages/7?folder=INBOX", &rudo)
        .await
        .assert_inertia()
        .component("Webmail/Message")
        .equals("message.remotePictures", true)
        .equals("message.attachments.0.name", "invoice.html");

    let body = open(&app, "/messages/7/body?folder=INBOX", &rudo).await;
    body.assert_ok()
        .assert_header_contains("content-security-policy", "default-src 'none'")
        .assert_header_contains("cache-control", "no-transform");
    assert!(body.text().contains("Attached."));
    assert!(!body.text().contains("alert") && !body.text().contains("track.test"));

    open(&app, "/messages/7/attachments/0?folder=INBOX", &rudo)
        .await
        .assert_ok()
        .assert_header_contains("content-disposition", "attachment");
    open(&app, "/messages/8?folder=INBOX", &rudo).await.assert_not_found();
    open(&app, "/?folder=Nope", &rudo).await.assert_not_found();

    let out = app.post("/logout").header("host", HOST).with_cookies_from(&rudo).await;
    out.assert_redirect_to("/login");
    open(&app, "/", &rudo).await.assert_redirect_to("/login");
    Ok(())
}

#[laravel::test]
async fn the_password_is_not_readable_in_the_session(app: Application) -> laravel::Result<()> {
    fake_mailbox(&app);
    sign_in(&app, "right")
        .await
        .assert_session_where("webmail.password", |sealed: String| !sealed.contains("right"));
    Ok(())
}

#[laravel::test]
async fn guessing_passwords_is_paused(app: Application) -> laravel::Result<()> {
    fake_mailbox(&app);
    for _ in 0..5 {
        sign_in(&app, "wrong").await.assert_session_missing("webmail");
    }
    sign_in(&app, "right").await.assert_session_missing("webmail");
    Ok(())
}

#[laravel::test]
async fn a_changed_password_signs_webmail_out(app: Application) -> laravel::Result<()> {
    let store = fake_mailbox(&app);
    let rudo = sign_in(&app, "right").await;
    open(&app, "/", &rudo).await.assert_ok();

    *store.password.lock().unwrap() = "new";
    open(&app, "/", &rudo).await.assert_redirect_to("/login");

    *store.password.lock().unwrap() = "right";
    open(&app, "/", &rudo).await.assert_redirect_to("/login");
    Ok(())
}

#[laravel::test]
async fn a_mailbox_sign_in_does_not_open_the_dashboard(app: Application) -> laravel::Result<()> {
    fake_mailbox(&app);
    let rudo = sign_in(&app, "right").await;

    app.get("/mailboxes")
        .with_cookies_from(&rudo)
        .await
        .assert_redirect_to("/login");
    Ok(())
}

fn smtp_log() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("webmail/smtp.log")
}

fn sending_app() -> Application {
    let _ = std::fs::remove_dir_all(smtp_log().parent().unwrap());
    std::fs::create_dir_all(smtp_log().parent().unwrap()).unwrap();
    let port = support::fake_smtp(smtp_log());
    app::testing::configure()
        .with_env("MAILSERVER_SUBMISSION_PORT", port.to_string())
        .with_env("MAILSERVER_SUBMISSION_TLS", "false")
        .create()
}

#[derive(Default, serde::Serialize)]
struct Letter {
    start: &'static str,
    folder: &'static str,
    uid: u32,
    to: &'static str,
    bcc: &'static str,
    subject: &'static str,
    text: &'static str,
    /// As the browser names the first of a list.
    #[serde(rename = "keep[0]", skip_serializing_if = "Option::is_none")]
    keep: Option<usize>,
}

const ANSWER: Letter = Letter {
    start: "reply",
    folder: "INBOX",
    uid: 7,
    to: "Tendai <tendai@supplier.test>",
    bcc: "boss@kopje-dental.co.zw",
    subject: "Re: Invoice 42",
    text: "Paid today.",
    keep: None,
};

#[laravel::test(app = sending_app)]
async fn an_answer_is_sent_filed_and_marked(app: Application) -> laravel::Result<()> {
    let store = fake_mailbox(&app);
    let rudo = sign_in(&app, "right").await;
    open(&app, "/compose?start=reply&folder=INBOX&uid=7", &rudo)
        .await
        .assert_inertia()
        .component("Webmail/Compose")
        .equals("letter.to", "Tendai <tendai@supplier.test>")
        .equals("letter.subject", "Re: Invoice 42");

    app.post("/letters")
        .header("host", HOST)
        .with_cookies_from(&rudo)
        .form(&ANSWER)
        .attach("files[0]", Attachment::fake("receipt.pdf", 100))
        .await
        .assert_redirect_to("/")
        .assert_session_has("status", "Message sent.");

    let wire = std::fs::read_to_string(smtp_log()).unwrap();
    assert!(wire.contains("MAIL FROM:<rudo@kopje-dental.co.zw>"));
    assert!(wire.contains("RCPT TO:<boss@kopje-dental.co.zw>"));
    assert!(!wire.contains("Bcc:"), "{wire}");
    assert!(wire.contains("Paid today.") && wire.contains("receipt.pdf"));
    let filed = store.filed.lock().unwrap().clone();
    assert_eq!((filed.len(), filed[0].1), (1, Some(7)));
    assert!(filed[0].0.contains("Bcc:"));
    Ok(())
}

#[laravel::test]
async fn a_letter_that_cannot_go_is_not_filed_as_sent(app: Application) -> laravel::Result<()> {
    let store = fake_mailbox(&app);
    let rudo = sign_in(&app, "right").await;
    for (to, field) in [("", "to"), ("tendai", "to"), ("tendai@supplier.test", "send")] {
        app.post("/letters")
            .header("host", HOST)
            .with_cookies_from(&rudo)
            .form(&Letter { to, bcc: "", ..ANSWER })
            .await
            .assert_invalid(&[field]);
    }
    assert!(store.filed.lock().unwrap().is_empty());
    Ok(())
}

#[laravel::test]
async fn forwarding_keeps_the_files_left_on(app: Application) -> laravel::Result<()> {
    let store = fake_mailbox(&app);
    let rudo = sign_in(&app, "right").await;
    for keep in [None, Some(0)] {
        let letter = Letter {
            start: "forward",
            keep,
            ..ANSWER
        };
        app.post("/drafts")
            .header("host", HOST)
            .with_cookies_from(&rudo)
            .form(&letter)
            .await;
    }
    let filed = store.filed.lock().unwrap();
    assert!(!filed[0].0.contains("invoice.html") && filed[1].0.contains("invoice.html"));
    Ok(())
}

#[laravel::test]
async fn a_draft_is_kept_in_place_of_the_old_one(app: Application) -> laravel::Result<()> {
    let store = fake_mailbox(&app);
    let rudo = sign_in(&app, "right").await;
    app.post("/drafts")
        .header("host", HOST)
        .with_cookies_from(&rudo)
        .form(&Letter {
            start: "draft",
            to: "",
            ..ANSWER
        })
        .await
        .assert_redirect_to("/compose?start=draft&folder=Drafts&uid=9");
    assert_eq!(store.filed.lock().unwrap()[0].1, Some(7));
    Ok(())
}
