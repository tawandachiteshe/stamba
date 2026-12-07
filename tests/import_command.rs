use std::fs;
use std::path::{Path, PathBuf};

use app::mailserver::dkim;
use app::models::{Alias, DkimKey, DkimKeyStatus, Domain, Mailbox, MailboxStatus};
use laravel::testing::prelude::*;
use rsa::PrivateKey;
use rsa::pkcs1::EncodeRsaPrivateKey;
use rsa::pkcs8::{DecodePrivateKey, LineEnding};

const ACCOUNTS: &str = "\
nigel@umbiro.com|{SHA512-CRYPT}$6$abcdefghijklmnop$hash
noreply@mailer.umbiro.com|{SHA512-CRYPT}$6$abcdefghijklmnop$hash|nologin=y
";

/// A DMS 15 config folder like mail.umbiro.com's: `OpenDKIM` keys in `PKCS#1`, readable here.
fn dms15(name: &str) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("import").join(name);
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("opendkim/keys/umbiro.com")).unwrap();
    fs::write(root.join("postfix-accounts.cf"), ACCOUNTS).unwrap();
    fs::write(root.join("postfix-virtual.cf"), "info@umbiro.com nigel@umbiro.com\n").unwrap();
    fs::write(root.join("dovecot-quotas.cf"), "").unwrap();
    let pkcs8 = dkim::generate().unwrap().private_key;
    let pkcs1 = PrivateKey::from_pkcs8_pem(pkcs8.expose())
        .unwrap()
        .to_pkcs1_pem(LineEnding::LF)
        .unwrap();
    fs::write(root.join("opendkim/keys/umbiro.com/mail.private"), pkcs1.as_bytes()).unwrap();
    fs::write(
        root.join("opendkim/KeyTable"),
        "mail._domainkey.umbiro.com umbiro.com:mail:/etc/opendkim/keys/umbiro.com/mail.private\n",
    )
    .unwrap();
    root
}

fn app_reading(name: &str) -> Application {
    app::testing::configure()
        .with_env("MAILSERVER_CONFIG_DIR", dms15(name).to_string_lossy().into_owned())
        .create()
}

fn snapshot(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let bytes = fs::read(&path).unwrap();
                files.push((path, bytes));
            }
        }
    }
    files.sort();
    files
}

fn full_app() -> Application {
    app_reading("full")
}

#[laravel::test(app = full_app)]
async fn it_brings_an_existing_server_into_stamba_without_changing_it(app: Application) -> laravel::Result<()> {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("import/full");
    let before = snapshot(&root);

    app.command("mailserver:import")
        .expects_confirmation("Add these 6 to Stamba?", true)
        .await
        .assert_successful()
        .assert_output_contains("mail._domainkey.umbiro.com")
        .assert_error_output_contains("Stamba will show 5 GB");

    let umbiro = Domain::query()
        .filter(Domain::name.eq("umbiro.com"))
        .first_or_fail()
        .await?;
    assert_eq!(umbiro.quota_gb, 10);
    let nigel = Mailbox::query()
        .filter(Mailbox::address.eq("nigel@umbiro.com"))
        .first_or_fail()
        .await?;
    assert_eq!((nigel.local_part.as_str(), nigel.quota_gb), ("nigel", 5));
    let noreply = Mailbox::query()
        .filter(Mailbox::address.eq("noreply@mailer.umbiro.com"))
        .first_or_fail()
        .await?;
    assert_eq!(noreply.status, MailboxStatus::Suspended);
    let info = Alias::query()
        .filter(Alias::address.eq("info@umbiro.com"))
        .first_or_fail()
        .await?;
    assert_eq!(info.local_part.as_deref(), Some("info"));
    let key = DkimKey::query().first_or_fail().await?;
    assert_eq!(
        (key.domain_id, key.selector.as_str(), key.bits),
        (umbiro.id, "mail", 2048)
    );
    assert_eq!(key.status, DkimKeyStatus::Active);
    assert!(
        key.private_key.starts_with("-----BEGIN PRIVATE KEY-----"),
        "stored as PKCS#8"
    );

    app.command("mailserver:import")
        .await
        .assert_successful()
        .assert_error_output_contains("Stamba already has everything");
    assert_eq!(Mailbox::query().count().await?, 2);

    assert_eq!(snapshot(&root), before, "the mail server's files are untouched");
    Ok(())
}

fn declined_app() -> Application {
    app_reading("declined")
}

#[laravel::test(app = declined_app)]
async fn answering_no_adds_nothing(app: Application) -> laravel::Result<()> {
    app.command("mailserver:import")
        .expects_confirmation("Add these 6 to Stamba?", false)
        .await
        .assert_successful()
        .assert_error_output_contains("Nothing was added.");
    assert_eq!(Domain::query().count().await?, 0);
    Ok(())
}
