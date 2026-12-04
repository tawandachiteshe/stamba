//! The allow-list of changes the dashboard may make to DMS (HANDOFF §2). Each one edits the files
//! it needs and nothing else; anything not listed here cannot be done.

use std::io;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::apply::{self, ApplyError, Clock, LogSource};
use super::crypt::PasswordHash;
use super::dkim::{PrivateKeyPem, Selector, SelectorLine, SelectorMap};
use super::files::{
    AccessFile, AccessRule, Account, AccountsFile, Alias, AliasSource, AliasesFile, Quota, QuotaSize, QuotasFile,
};
use super::senders::{self, SenderRule, SenderRuleError};
use super::{Address, ConfigDir, Domain, atomic};

/// What the sender sees when a mailbox is suspended or its sending is paused.
const SUSPENDED: &str = "This mailbox is suspended";
const SENDING_PAUSED: &str = "Sending is paused for this mailbox";
/// What senders see when a mailbox is not receiving.
const RECEIVING_PAUSED: &str = "This mailbox is not receiving mail";
/// What senders see when they write to a sender's (app's) login, which has no inbox.
const SEND_ONLY: &str = "This address only sends mail";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum MailOp {
    CreateMailbox {
        address: Address,
        hash: PasswordHash,
        quota: Option<QuotaSize>,
    },
    SetPassword {
        address: Address,
        hash: PasswordHash,
    },
    DeleteMailbox {
        address: Address,
    },
    /// `None` removes the limit.
    SetQuota {
        address: Address,
        quota: Option<QuotaSize>,
    },
    /// Blocks reading mail (IMAP/POP) and sending; mail still arrives (S2).
    LockLogin {
        address: Address,
    },
    UnlockLogin {
        address: Address,
    },
    SetSendAccess {
        address: Address,
        allowed: bool,
    },
    SetReceiveAccess {
        address: Address,
        allowed: bool,
    },
    PutAlias {
        source: AliasSource,
        targets: Vec<Address>,
    },
    DeleteAlias {
        source: AliasSource,
    },
    /// Installs a DKIM key; with `activate`, the domain signs with it from now on. The key is
    /// never queued: the worker loads it from the database into `private_key` just before running.
    PutDkimKey {
        domain: Domain,
        selector: Selector,
        activate: bool,
        #[serde(skip)]
        private_key: Option<PrivateKeyPem>,
    },
    RemoveDkimKey {
        domain: Domain,
        selector: Selector,
    },
    /// A send-only login for an app: it can sign in and send, and mail to it is refused.
    CreateSender {
        address: Address,
        hash: PasswordHash,
    },
    /// Rewrites every sender's From addresses and limits (S5). The rules are never queued: the
    /// worker reads the current ones from the database just before running, so a later change
    /// can never be overwritten by an older one.
    SyncSenders {
        #[serde(skip)]
        rules: Option<Vec<SenderRule>>,
    },
}

impl MailOp {
    /// Stored on the job run, matching the serialised tag.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::CreateMailbox { .. } => "create_mailbox",
            Self::SetPassword { .. } => "set_password",
            Self::DeleteMailbox { .. } => "delete_mailbox",
            Self::SetQuota { .. } => "set_quota",
            Self::LockLogin { .. } => "lock_login",
            Self::UnlockLogin { .. } => "unlock_login",
            Self::SetSendAccess { .. } => "set_send_access",
            Self::SetReceiveAccess { .. } => "set_receive_access",
            Self::PutAlias { .. } => "put_alias",
            Self::DeleteAlias { .. } => "delete_alias",
            Self::PutDkimKey { .. } => "put_dkim_key",
            Self::RemoveDkimKey { .. } => "remove_dkim_key",
            Self::CreateSender { .. } => "create_sender",
            Self::SyncSenders { .. } => "sync_senders",
        }
    }

    /// The address (or `@domain`) the operation acts on.
    #[must_use]
    pub fn subject(&self) -> String {
        match self {
            Self::CreateMailbox { address, .. }
            | Self::SetPassword { address, .. }
            | Self::DeleteMailbox { address }
            | Self::SetQuota { address, .. }
            | Self::LockLogin { address }
            | Self::UnlockLogin { address }
            | Self::SetSendAccess { address, .. }
            | Self::SetReceiveAccess { address, .. }
            | Self::CreateSender { address, .. } => address.to_string(),
            Self::SyncSenders { .. } => SENDERS_SUBJECT.to_owned(),
            Self::PutAlias { source, .. } | Self::DeleteAlias { source } => Alias::key_for(source),
            Self::PutDkimKey { domain, selector, .. } | Self::RemoveDkimKey { domain, selector } => {
                format!("{selector}._domainkey.{domain}")
            }
        }
    }
}

/// The job-run subject for [`MailOp::SyncSenders`], which acts on all senders at once.
pub const SENDERS_SUBJECT: &str = "senders";

#[derive(Debug, thiserror::Error)]
pub enum MailServerError {
    #[error("{0} already has a mailbox")]
    MailboxExists(Address),
    #[error("{0} has no mailbox")]
    NoMailbox(Address),
    #[error("{0} is an alias, so it cannot also be a mailbox")]
    IsAlias(String),
    #[error("{0} is a mailbox, so it cannot also be an alias")]
    IsMailbox(String),
    #[error("an alias needs at least one target")]
    NoTargets,
    #[error("the DKIM key for {0} was not loaded before running")]
    KeyNotLoaded(Domain),
    #[error("the sender rules were not loaded before running")]
    RulesNotLoaded,
    #[error(transparent)]
    SenderRule(#[from] SenderRuleError),
    #[error("could not update the mail server files: {0}")]
    Io(#[from] io::Error),
    #[error(transparent)]
    Apply(#[from] ApplyError),
}

/// Edits the files, then waits until DMS has reloaded. Blocking: run on a blocking thread.
pub fn run(
    op: &MailOp,
    dir: &ConfigDir,
    log: &mut impl LogSource,
    clock: &impl Clock,
    timeout: Duration,
) -> Result<(), MailServerError> {
    if perform(op, dir)? {
        apply::wait_for_apply(log, clock, timeout)?;
    }
    Ok(())
}

/// Edits the files. Returns whether anything changed; when nothing did, DMS will not reload.
pub fn perform(op: &MailOp, dir: &ConfigDir) -> Result<bool, MailServerError> {
    match op {
        MailOp::CreateMailbox { address, hash, quota } => create_mailbox(dir, address, hash, *quota),
        MailOp::SetPassword { address, hash } => {
            edit_account(dir, address, |account| account.set_hash(hash.clone()))?;
            Ok(true)
        }
        MailOp::DeleteMailbox { address } => {
            let mut accounts = AccountsFile::load(&dir.accounts())?;
            if !accounts.remove(address.as_str()) {
                return Ok(false);
            }
            set_quota(dir, address, None)?;
            set_access(dir, &dir.send_access(), address, None)?;
            set_access(dir, &dir.receive_access(), address, None)?;
            accounts.save(&dir.accounts())?;
            Ok(true)
        }
        MailOp::SetQuota { address, quota } => {
            require_mailbox(dir, address)?;
            set_quota(dir, address, *quota)
        }
        MailOp::LockLogin { address } => {
            edit_account(dir, address, Account::lock_login)?;
            set_access(dir, &dir.send_access(), address, Some(SUSPENDED))?;
            Ok(true)
        }
        MailOp::UnlockLogin { address } => {
            edit_account(dir, address, Account::unlock_login)?;
            let send = AccessFile::load(&dir.send_access())?;
            let suspended = AccessRule::reject(address.clone(), SUSPENDED);
            if send.get(address.as_str()) == Some(&suspended) {
                set_access(dir, &dir.send_access(), address, None)?;
            }
            Ok(true)
        }
        MailOp::SetSendAccess { address, allowed } => {
            require_mailbox(dir, address)?;
            set_access(dir, &dir.send_access(), address, (!allowed).then_some(SENDING_PAUSED))
        }
        MailOp::SetReceiveAccess { address, allowed } => {
            require_mailbox(dir, address)?;
            set_access(
                dir,
                &dir.receive_access(),
                address,
                (!allowed).then_some(RECEIVING_PAUSED),
            )
        }
        MailOp::PutAlias { source, targets } => {
            let key = Alias::key_for(source);
            if AccountsFile::load(&dir.accounts())?.get(&key).is_some() {
                return Err(MailServerError::IsMailbox(key));
            }
            let alias = Alias::new(source.clone(), targets.clone()).ok_or(MailServerError::NoTargets)?;
            let mut aliases = AliasesFile::load(&dir.aliases())?;
            if aliases.get(&key) == Some(&alias) {
                return Ok(false);
            }
            aliases.upsert(alias);
            aliases.save(&dir.aliases())?;
            Ok(true)
        }
        MailOp::PutDkimKey {
            domain,
            selector,
            activate,
            private_key,
        } => put_dkim_key(dir, domain, selector, *activate, private_key.as_ref()),
        MailOp::RemoveDkimKey { domain, selector } => remove_dkim_key(dir, domain, selector),
        MailOp::CreateSender { address, hash } => {
            create_mailbox(dir, address, hash, None)?;
            set_access(dir, &dir.receive_access(), address, Some(SEND_ONLY))?;
            Ok(true)
        }
        MailOp::SyncSenders { rules } => {
            let rules = rules.as_ref().ok_or(MailServerError::RulesNotLoaded)?;
            Ok(senders::write(dir, rules)?)
        }
        MailOp::DeleteAlias { source } => {
            let mut aliases = AliasesFile::load(&dir.aliases())?;
            if !aliases.remove(&Alias::key_for(source)) {
                return Ok(false);
            }
            aliases.save(&dir.aliases())?;
            Ok(true)
        }
    }
}

fn create_mailbox(
    dir: &ConfigDir,
    address: &Address,
    hash: &PasswordHash,
    quota: Option<QuotaSize>,
) -> Result<bool, MailServerError> {
    let mut accounts = AccountsFile::load(&dir.accounts())?;
    if accounts.get(address.as_str()).is_some() {
        return Err(MailServerError::MailboxExists(address.clone()));
    }
    if AliasesFile::load(&dir.aliases())?.get(address.as_str()).is_some() {
        return Err(MailServerError::IsAlias(address.to_string()));
    }
    // Quota first: DMS reads it while creating the account.
    if quota.is_some() {
        set_quota(dir, address, quota)?;
    }
    accounts.upsert(Account::new(address.clone(), hash.clone()));
    accounts.save(&dir.accounts())?;
    Ok(true)
}

fn put_dkim_key(
    dir: &ConfigDir,
    domain: &Domain,
    selector: &Selector,
    activate: bool,
    private_key: Option<&PrivateKeyPem>,
) -> Result<bool, MailServerError> {
    let key = private_key.ok_or_else(|| MailServerError::KeyNotLoaded(domain.clone()))?;
    atomic::write_secret(&dir.dkim_key(domain, selector.as_str()), key.expose())?;
    if activate {
        let mut map = SelectorMap::load(&dir.dkim_selectors())?;
        map.upsert(SelectorLine::new(domain.clone(), selector.clone()));
        map.save(&dir.dkim_selectors())?;
    }
    Ok(true)
}

fn remove_dkim_key(dir: &ConfigDir, domain: &Domain, selector: &Selector) -> Result<bool, MailServerError> {
    let mut map = SelectorMap::load(&dir.dkim_selectors())?;
    if map.get(domain.as_str()) == Some(&SelectorLine::new(domain.clone(), selector.clone())) {
        map.remove(domain.as_str());
        map.save(&dir.dkim_selectors())?;
    }
    match std::fs::remove_file(dir.dkim_key(domain, selector.as_str())) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn require_mailbox(dir: &ConfigDir, address: &Address) -> Result<(), MailServerError> {
    AccountsFile::load(&dir.accounts())?
        .get(address.as_str())
        .map(|_| ())
        .ok_or_else(|| MailServerError::NoMailbox(address.clone()))
}

fn edit_account(dir: &ConfigDir, address: &Address, edit: impl FnOnce(&mut Account)) -> Result<(), MailServerError> {
    let mut accounts = AccountsFile::load(&dir.accounts())?;
    if !accounts.update(address.as_str(), edit) {
        return Err(MailServerError::NoMailbox(address.clone()));
    }
    accounts.save(&dir.accounts())?;
    Ok(())
}

fn set_quota(dir: &ConfigDir, address: &Address, quota: Option<QuotaSize>) -> Result<bool, MailServerError> {
    let mut quotas = QuotasFile::load(&dir.quotas())?;
    let current = quotas.get(address.as_str()).map(Quota::size);
    if current == quota {
        return Ok(false);
    }
    match quota {
        Some(size) => quotas.upsert(Quota::new(address.clone(), size)),
        None => {
            quotas.remove(address.as_str());
        }
    }
    quotas.save(&dir.quotas())?;
    Ok(true)
}

/// `Some(message)` refuses mail with that message; `None` lifts the rule. DMS does not watch the
/// access files, so a change also bumps the revision comment in the aliases file (S2).
fn set_access(
    dir: &ConfigDir,
    path: &std::path::Path,
    address: &Address,
    refusal: Option<&str>,
) -> Result<bool, MailServerError> {
    let mut rules = AccessFile::load(path)?;
    let wanted = refusal.map(|message| AccessRule::reject(address.clone(), message));
    if rules.get(address.as_str()) == wanted.as_ref() {
        return Ok(false);
    }
    match wanted {
        Some(rule) => rules.upsert(rule),
        None => {
            rules.remove(address.as_str());
        }
    }
    rules.save(path)?;

    let mut aliases = AliasesFile::load(&dir.aliases())?;
    aliases.bump_revision();
    aliases.save(&dir.aliases())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::mailserver::crypt::{Password, hash};

    struct Lab {
        _dir: tempfile::TempDir,
        config: ConfigDir,
    }

    impl Lab {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            // Production has both access files from setup (S2).
            fs::write(dir.path().join("postfix-send-access.cf"), "").unwrap();
            fs::write(dir.path().join("postfix-receive-access.cf"), "").unwrap();
            let config = ConfigDir::new(dir.path());
            Self { _dir: dir, config }
        }

        fn read(&self, name: &str) -> String {
            fs::read_to_string(self.config.root().join(name)).unwrap_or_default()
        }
    }

    fn address(value: &str) -> Address {
        value.parse().unwrap()
    }

    fn create(lab: &Lab, who: &str) {
        let op = MailOp::CreateMailbox {
            address: address(who),
            hash: hash(&Password::new("long-enough-1")).unwrap(),
            quota: Some(QuotaSize::gigabytes(5).unwrap()),
        };
        assert!(perform(&op, &lab.config).unwrap());
    }

    #[test]
    fn creating_a_mailbox_writes_the_account_and_its_quota() {
        let lab = Lab::new();

        create(&lab, "alice@kopje-dental.co.zw");

        assert!(
            lab.read("postfix-accounts.cf")
                .starts_with("alice@kopje-dental.co.zw|{SHA512-CRYPT}$6$")
        );
        assert_eq!(lab.read("dovecot-quotas.cf"), "alice@kopje-dental.co.zw:5G\n");
    }

    #[test]
    fn a_mailbox_cannot_be_created_twice_or_over_an_alias() {
        let lab = Lab::new();
        create(&lab, "alice@kopje-dental.co.zw");
        let alias = MailOp::PutAlias {
            source: AliasSource::Address(address("info@kopje-dental.co.zw")),
            targets: vec![address("alice@kopje-dental.co.zw")],
        };
        perform(&alias, &lab.config).unwrap();

        for who in ["alice@kopje-dental.co.zw", "info@kopje-dental.co.zw"] {
            let op = MailOp::CreateMailbox {
                address: address(who),
                hash: hash(&Password::new("long-enough-1")).unwrap(),
                quota: None,
            };
            assert!(perform(&op, &lab.config).is_err(), "{who}");
        }
    }

    #[test]
    fn locking_blocks_login_and_sending_and_unlocking_lifts_both() {
        let lab = Lab::new();
        create(&lab, "bob@kopje-dental.co.zw");
        let bob = address("bob@kopje-dental.co.zw");

        perform(&MailOp::LockLogin { address: bob.clone() }, &lab.config).unwrap();
        assert!(lab.read("postfix-accounts.cf").contains("|nologin=y"));
        assert_eq!(
            lab.read("postfix-send-access.cf"),
            "bob@kopje-dental.co.zw REJECT This mailbox is suspended\n"
        );
        assert_eq!(lab.read("postfix-virtual.cf"), "# managed-by: stamba revision 1\n");

        perform(&MailOp::UnlockLogin { address: bob }, &lab.config).unwrap();
        assert!(!lab.read("postfix-accounts.cf").contains("nologin"));
        assert_eq!(lab.read("postfix-send-access.cf"), "");
        assert_eq!(lab.read("postfix-virtual.cf"), "# managed-by: stamba revision 2\n");
    }

    #[test]
    fn a_sender_login_signs_in_but_receives_nothing() {
        let lab = Lab::new();
        let op = MailOp::CreateSender {
            address: address("contact-form@harare-bakehouse.com"),
            hash: hash(&Password::new("Kq7v-mR2x-9pLw")).unwrap(),
        };

        assert!(perform(&op, &lab.config).unwrap());
        assert!(
            lab.read("postfix-accounts.cf")
                .starts_with("contact-form@harare-bakehouse.com|{SHA512-CRYPT}")
        );
        assert_eq!(lab.read("dovecot-quotas.cf"), "", "no mailbox, so no quota");
        assert!(
            lab.read("postfix-receive-access.cf")
                .contains("contact-form@harare-bakehouse.com REJECT This address only sends mail")
        );
        assert_eq!(lab.read("postfix-send-access.cf"), "");
    }

    #[test]
    fn sender_rules_must_be_loaded_before_running() {
        let lab = Lab::new();

        assert!(matches!(
            perform(&MailOp::SyncSenders { rules: None }, &lab.config),
            Err(MailServerError::RulesNotLoaded)
        ));
    }

    #[test]
    fn a_new_password_keeps_a_suspended_mailbox_locked() {
        let lab = Lab::new();
        create(&lab, "bob@kopje-dental.co.zw");
        let bob = address("bob@kopje-dental.co.zw");
        perform(&MailOp::LockLogin { address: bob.clone() }, &lab.config).unwrap();

        let hash = hash(&Password::new("another-long-one")).unwrap();
        perform(
            &MailOp::SetPassword {
                address: bob,
                hash: hash.clone(),
            },
            &lab.config,
        )
        .unwrap();

        let line = lab.read("postfix-accounts.cf");
        assert!(line.contains(hash.as_str()));
        assert!(line.contains("|nologin=y"));
    }

    #[test]
    fn unlocking_keeps_a_separate_sending_pause() {
        let lab = Lab::new();
        create(&lab, "bob@kopje-dental.co.zw");
        let bob = address("bob@kopje-dental.co.zw");
        perform(
            &MailOp::SetSendAccess {
                address: bob.clone(),
                allowed: false,
            },
            &lab.config,
        )
        .unwrap();

        perform(&MailOp::UnlockLogin { address: bob }, &lab.config).unwrap();

        assert!(lab.read("postfix-send-access.cf").contains("Sending is paused"));
    }

    #[test]
    fn pausing_twice_changes_nothing_the_second_time() {
        let lab = Lab::new();
        create(&lab, "carol@chiteshe.co.zw");
        let op = MailOp::SetReceiveAccess {
            address: address("carol@chiteshe.co.zw"),
            allowed: false,
        };

        assert!(perform(&op, &lab.config).unwrap());
        assert!(!perform(&op, &lab.config).unwrap());
        assert_eq!(lab.read("postfix-virtual.cf"), "# managed-by: stamba revision 1\n");
    }

    #[test]
    fn deleting_a_mailbox_clears_its_quota_and_rules() {
        let lab = Lab::new();
        create(&lab, "dan@chiteshe.co.zw");
        create(&lab, "erin@chiteshe.co.zw");
        let dan = address("dan@chiteshe.co.zw");
        perform(
            &MailOp::SetSendAccess {
                address: dan.clone(),
                allowed: false,
            },
            &lab.config,
        )
        .unwrap();

        assert!(perform(&MailOp::DeleteMailbox { address: dan.clone() }, &lab.config).unwrap());
        assert!(!perform(&MailOp::DeleteMailbox { address: dan }, &lab.config).unwrap());

        assert!(!lab.read("postfix-accounts.cf").contains("dan@"));
        assert_eq!(lab.read("dovecot-quotas.cf"), "erin@chiteshe.co.zw:5G\n");
        assert_eq!(lab.read("postfix-send-access.cf"), "");
    }

    #[test]
    fn editing_a_missing_mailbox_is_an_error_and_writes_nothing() {
        let lab = Lab::new();
        let ghost = address("ghost@chiteshe.co.zw");

        for op in [
            MailOp::SetPassword {
                address: ghost.clone(),
                hash: hash(&Password::new("long-enough-1")).unwrap(),
            },
            MailOp::SetQuota {
                address: ghost.clone(),
                quota: None,
            },
            MailOp::LockLogin { address: ghost.clone() },
            MailOp::SetSendAccess {
                address: ghost.clone(),
                allowed: false,
            },
        ] {
            assert!(
                matches!(perform(&op, &lab.config), Err(MailServerError::NoMailbox(_))),
                "{op:?}"
            );
        }
        assert_eq!(lab.read("postfix-accounts.cf"), "");
        assert_eq!(lab.read("postfix-send-access.cf"), "");
    }

    #[test]
    fn a_catch_all_alias_is_written_with_its_at_sign() {
        let lab = Lab::new();
        let source = AliasSource::CatchAll("chiteshe.co.zw".parse().unwrap());
        let op = MailOp::PutAlias {
            source: source.clone(),
            targets: vec![address("carol@chiteshe.co.zw")],
        };

        assert!(perform(&op, &lab.config).unwrap());
        assert!(!perform(&op, &lab.config).unwrap());
        assert_eq!(lab.read("postfix-virtual.cf"), "@chiteshe.co.zw carol@chiteshe.co.zw\n");

        assert!(perform(&MailOp::DeleteAlias { source }, &lab.config).unwrap());
        assert_eq!(lab.read("postfix-virtual.cf"), "");
    }

    #[test]
    fn queued_operations_carry_no_plaintext_and_print_no_hash() {
        let op = MailOp::SetPassword {
            address: address("bob@kopje-dental.co.zw"),
            hash: hash(&Password::new("my-secret-password")).unwrap(),
        };
        let json = serde_json::to_string(&op).unwrap();

        assert!(!json.contains("my-secret-password"));
        assert_eq!(serde_json::from_str::<MailOp>(&json).unwrap(), op);
        assert!(format!("{op:?}").contains("PasswordHash(<redacted>)"));
    }

    fn dkim(activate: bool, key: Option<&str>) -> MailOp {
        MailOp::PutDkimKey {
            domain: "kopje-dental.co.zw".parse().unwrap(),
            selector: Selector::default(),
            activate,
            private_key: key.map(|pem| PrivateKeyPem::new(pem.to_owned())),
        }
    }

    #[test]
    fn a_dkim_key_is_written_privately_and_activated_in_the_map() {
        use std::os::unix::fs::PermissionsExt;
        let lab = Lab::new();
        fs::create_dir_all(lab.config.root().join("rspamd/dkim")).unwrap();
        fs::write(lab.config.dkim_selectors(), "lab.test mail\n").unwrap();

        assert!(perform(&dkim(true, Some("-----BEGIN PRIVATE KEY-----\n")), &lab.config).unwrap());

        let key = lab.config.dkim_key(&"kopje-dental.co.zw".parse().unwrap(), "mail");
        assert_eq!(fs::read_to_string(&key).unwrap(), "-----BEGIN PRIVATE KEY-----\n");
        assert_eq!(fs::metadata(&key).unwrap().permissions().mode() & 0o777, 0o640);
        assert_eq!(
            lab.read("rspamd/dkim_selectors.map"),
            "lab.test mail\nkopje-dental.co.zw mail\n"
        );

        let remove = MailOp::RemoveDkimKey {
            domain: "kopje-dental.co.zw".parse().unwrap(),
            selector: Selector::default(),
        };
        assert!(perform(&remove, &lab.config).unwrap());
        assert!(!key.exists());
        assert_eq!(lab.read("rspamd/dkim_selectors.map"), "lab.test mail\n");
    }

    #[test]
    fn the_private_key_never_reaches_the_queue() {
        let op = dkim(true, Some("-----BEGIN PRIVATE KEY-----SECRET"));
        let json = serde_json::to_string(&op).unwrap();

        assert!(!json.contains("SECRET"));
        assert!(!format!("{op:?}").contains("SECRET"));
        let Lab { config, .. } = Lab::new();
        let queued: MailOp = serde_json::from_str(&json).unwrap();
        assert!(matches!(
            perform(&queued, &config),
            Err(MailServerError::KeyNotLoaded(_))
        ));
    }

    #[test]
    fn the_stored_name_matches_the_queued_tag() {
        let op = MailOp::LockLogin {
            address: address("bob@kopje-dental.co.zw"),
        };
        let json = serde_json::to_value(&op).unwrap();

        assert_eq!(json["op"], op.name());
        assert_eq!(op.subject(), "bob@kopje-dental.co.zw");
    }

    #[test]
    fn a_bad_address_in_a_queued_job_is_refused() {
        let json = r#"{"op":"delete_mailbox","address":"bob|evil@x.co"}"#;

        assert!(serde_json::from_str::<MailOp>(json).is_err());
    }
}
