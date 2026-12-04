use super::{ConfigFile, Entry};
use crate::mailserver::Address;
use crate::mailserver::crypt::PasswordHash;

/// Dovecot refuses IMAP/POP for an account carrying this field (S2). It does not stop SMTP,
/// so suspending a mailbox also adds a send-access rule.
const NOLOGIN: &str = "nologin=y";
/// Shown to the mail app after `[CONTACTADMIN]`. Dovecot splits fields on spaces, hence the hyphens.
const SUSPENDED_REASON: &str = "reason=This-mailbox-is-suspended";

/// `postfix-accounts.cf`: `address|{SCHEME}hash[|dovecot fields]`.
pub type AccountsFile = ConfigFile<Account>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    address: Address,
    hash: PasswordHash,
    /// Dovecot extra fields, kept in order. DMS adds quota fields itself, never here.
    attributes: Vec<String>,
}

impl Account {
    #[must_use]
    pub fn new(address: Address, hash: PasswordHash) -> Self {
        Self {
            address,
            hash,
            attributes: Vec::new(),
        }
    }

    #[must_use]
    pub fn address(&self) -> &Address {
        &self.address
    }

    #[must_use]
    pub fn hash(&self) -> &PasswordHash {
        &self.hash
    }

    pub fn set_hash(&mut self, hash: PasswordHash) {
        self.hash = hash;
    }

    #[must_use]
    pub fn is_login_locked(&self) -> bool {
        self.attributes.iter().any(|field| field.starts_with("nologin="))
    }

    pub fn lock_login(&mut self) {
        self.unlock_login();
        self.attributes.push(NOLOGIN.to_owned());
        self.attributes.push(SUSPENDED_REASON.to_owned());
    }

    pub fn unlock_login(&mut self) {
        self.attributes
            .retain(|field| !field.starts_with("nologin=") && !field.starts_with("reason="));
    }
}

impl Entry for Account {
    fn parse(line: &str) -> Option<Self> {
        let mut fields = line.splitn(3, '|');
        let address = fields.next()?.parse().ok()?;
        let hash = PasswordHash::from_stored(fields.next()?)?;
        let attributes = fields
            .next()
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_owned)
            .collect();

        Some(Self {
            address,
            hash,
            attributes,
        })
    }

    fn key(&self) -> &str {
        self.address.as_str()
    }

    fn render(&self) -> String {
        let mut line = format!("{}|{}", self.address, self.hash.as_str());
        if !self.attributes.is_empty() {
            line.push('|');
            line.push_str(&self.attributes.join(" "));
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mailserver::crypt::{Password, hash};

    const FIXTURE: &str = include_str!("../../../tests/fixtures/dms/postfix-accounts.cf");

    fn address(value: &str) -> Address {
        value.parse().unwrap()
    }

    #[test]
    fn round_trips_unchanged() {
        assert_eq!(AccountsFile::parse(FIXTURE).to_string(), FIXTURE);
    }

    #[test]
    fn reads_accounts_and_skips_lines_it_does_not_own() {
        let file = AccountsFile::parse(FIXTURE);
        let keys: Vec<_> = file.entries().map(Entry::key).collect();

        assert_eq!(
            keys,
            [
                "alice@kopje-dental.co.zw",
                "bob@kopje-dental.co.zw",
                "carol@chiteshe.co.zw"
            ]
        );
        assert!(file.get("carol@chiteshe.co.zw").unwrap().is_login_locked());
    }

    #[test]
    fn a_new_account_is_appended_and_nothing_else_moves() {
        let mut file = AccountsFile::parse(FIXTURE);
        let new = Account::new(
            address("dan@chiteshe.co.zw"),
            hash(&Password::new("long-enough-1")).unwrap(),
        );

        file.upsert(new.clone());

        let text = file.to_string();
        assert!(text.starts_with(FIXTURE));
        assert_eq!(text.lines().last().unwrap(), new.render());
    }

    #[test]
    fn changing_a_password_rewrites_only_that_line() {
        let mut file = AccountsFile::parse(FIXTURE);
        let new_hash = hash(&Password::new("long-enough-2")).unwrap();

        assert!(file.update("bob@kopje-dental.co.zw", |account| account.set_hash(new_hash.clone())));

        let before: Vec<_> = FIXTURE.lines().collect();
        let after: Vec<_> = file.to_string().lines().map(str::to_owned).collect();
        let changed: Vec<_> = (0..before.len()).filter(|&i| before[i] != after[i]).collect();
        assert_eq!(changed, [3]);
        assert_eq!(
            after[3],
            format!("bob@kopje-dental.co.zw|{}|userdb_mail_plugins=quota", new_hash.as_str())
        );
    }

    #[test]
    fn locking_keeps_other_fields_and_unlocking_removes_only_the_lock() {
        let mut file = AccountsFile::parse(FIXTURE);

        file.update("bob@kopje-dental.co.zw", Account::lock_login);
        let bob = file.get("bob@kopje-dental.co.zw").unwrap();
        assert!(bob.is_login_locked());
        assert!(
            bob.render()
                .ends_with("|userdb_mail_plugins=quota nologin=y reason=This-mailbox-is-suspended")
        );

        file.update("bob@kopje-dental.co.zw", Account::unlock_login);
        assert_eq!(
            file.to_string(),
            FIXTURE.replace("Bob@Kopje-Dental.co.zw", "bob@kopje-dental.co.zw")
        );
    }

    #[test]
    fn deleting_removes_only_that_account() {
        let mut file = AccountsFile::parse(FIXTURE);

        assert!(file.remove("alice@kopje-dental.co.zw"));
        assert!(!file.remove("alice@kopje-dental.co.zw"));
        assert!(!file.to_string().contains("alice@"));
        assert!(file.to_string().contains("not a valid line at all"));
    }
}
