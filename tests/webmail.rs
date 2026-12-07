use std::sync::{Arc, Mutex};

use app::webmail::Login;
use app::webmail::folders::Folder;
use app::webmail::imap::{FolderPage, MailStore, StoreError};
use app::webmail::message::Summary;
use async_trait::async_trait;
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
}

fn fake_mailbox(app: &Application) -> Arc<FakeStore> {
    let store = Arc::new(FakeStore {
        password: Mutex::new("right"),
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
