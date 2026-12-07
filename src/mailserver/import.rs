//! Reads what a mail server already has, for `mailserver:import`: accounts, aliases, quotas and
//! DKIM keys, from DMS's config folder. Reads only; nothing here writes to the mail server.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use super::dkim::{self, KeyPair, Selector};
use super::files::{AccountsFile, AliasSource, AliasesFile, QuotaSize, QuotasFile};
use super::{Address, ConfigDir, Domain};

#[derive(Debug)]
pub struct Found {
    /// Every domain named by an account, an alias or a DKIM key.
    pub domains: Vec<Domain>,
    pub mailboxes: Vec<FoundMailbox>,
    pub aliases: Vec<FoundAlias>,
    pub dkim_keys: Vec<FoundKey>,
    /// Files that exist but couldn't be read, such as root-only DKIM keys.
    pub unreadable: Vec<Unreadable>,
}

#[derive(Debug)]
pub struct FoundMailbox {
    pub address: Address,
    /// `None`: the mail server sets no limit for it.
    pub quota: Option<QuotaSize>,
    /// Signing in is turned off (`nologin`), as Stamba's suspend does.
    pub login_locked: bool,
}

#[derive(Debug)]
pub struct FoundAlias {
    pub source: AliasSource,
    pub targets: Vec<Address>,
}

#[derive(Debug)]
pub struct FoundKey {
    pub domain: Domain,
    pub selector: Selector,
    pub pair: KeyPair,
    pub bits: u32,
    /// Where it was found: `OpenDKIM` or `Rspamd`.
    pub signer: &'static str,
}

#[derive(Debug)]
pub struct Unreadable {
    pub path: PathBuf,
    pub reason: String,
}

/// Blocking file reads: call it on a blocking thread.
pub fn read(config: &ConfigDir) -> io::Result<Found> {
    let accounts = AccountsFile::load(&config.accounts())?;
    let quotas = QuotasFile::load(&config.quotas())?;
    let aliases = AliasesFile::load(&config.aliases())?;
    let quota_of: BTreeMap<&str, QuotaSize> = quotas
        .entries()
        .map(|quota| (quota.address().as_str(), quota.size()))
        .collect();

    let mailboxes: Vec<FoundMailbox> = accounts
        .entries()
        .map(|account| FoundMailbox {
            address: account.address().clone(),
            quota: quota_of.get(account.address().as_str()).copied(),
            login_locked: account.is_login_locked(),
        })
        .collect();
    let aliases: Vec<FoundAlias> = aliases
        .entries()
        .map(|alias| FoundAlias {
            source: alias.source().clone(),
            targets: alias.targets().to_vec(),
        })
        .collect();

    let mut unreadable = Vec::new();
    let mut keys = BTreeMap::new();
    // Rspamd last, so where a domain has both, the key it signs with now wins.
    for (location, signer) in opendkim_keys(config.root(), &mut unreadable)?
        .into_iter()
        .map(|location| (location, "OpenDKIM"))
        .chain(
            rspamd_keys(config, &mut unreadable)?
                .into_iter()
                .map(|location| (location, "Rspamd")),
        )
    {
        if let Some(key) = load_key(location, signer, &mut unreadable)? {
            keys.insert((key.domain.clone(), key.selector.to_string()), key);
        }
    }
    let dkim_keys: Vec<FoundKey> = keys.into_values().collect();

    let mut domains: Vec<Domain> = mailboxes
        .iter()
        .filter_map(|mailbox| mailbox.address.domain().parse().ok())
        .chain(aliases.iter().filter_map(|alias| match &alias.source {
            AliasSource::Address(address) => address.domain().parse().ok(),
            AliasSource::CatchAll(domain) => Some(domain.clone()),
        }))
        .chain(dkim_keys.iter().map(|key| key.domain.clone()))
        .collect();
    domains.sort();
    domains.dedup();

    Ok(Found {
        domains,
        mailboxes,
        aliases,
        dkim_keys,
        unreadable,
    })
}

#[derive(Debug)]
struct KeyLocation {
    domain: Domain,
    selector: Selector,
    path: PathBuf,
}

/// DMS before Rspamd: `opendkim/KeyTable` lines such as
/// `mail._domainkey.example.com example.com:mail:/etc/opendkim/keys/example.com/mail.private`.
/// `/etc/opendkim` inside DMS is `opendkim/` in the config folder.
fn opendkim_keys(root: &Path, unreadable: &mut Vec<Unreadable>) -> io::Result<Vec<KeyLocation>> {
    let table = root.join("opendkim/KeyTable");
    let Some(text) = read_optional(&table, unreadable)? else {
        return Ok(Vec::new());
    };
    Ok(text
        .lines()
        .filter_map(|line| {
            let (_, value) = line.trim().split_once(char::is_whitespace)?;
            let mut fields = value.trim().splitn(3, ':');
            let domain: Domain = fields.next()?.parse().ok()?;
            let selector: Selector = fields.next()?.parse().ok()?;
            let file = fields.next()?.strip_prefix("/etc/opendkim/")?;
            Some(KeyLocation {
                domain,
                selector,
                path: root.join("opendkim").join(file),
            })
        })
        .collect())
}

/// Stamba's own layout: `rspamd/dkim_selectors.map` names each domain's selector.
fn rspamd_keys(config: &ConfigDir, unreadable: &mut Vec<Unreadable>) -> io::Result<Vec<KeyLocation>> {
    let Some(text) = read_optional(&config.dkim_selectors(), unreadable)? else {
        return Ok(Vec::new());
    };
    Ok(text
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let domain: Domain = fields.next()?.parse().ok()?;
            let selector: Selector = fields.next()?.parse().ok()?;
            let path = config.dkim_key(&domain, selector.as_str());
            Some(KeyLocation { domain, selector, path })
        })
        .collect())
}

fn load_key(
    location: KeyLocation,
    signer: &'static str,
    unreadable: &mut Vec<Unreadable>,
) -> io::Result<Option<FoundKey>> {
    let Some(pem) = read_optional(&location.path, unreadable)? else {
        return Ok(None);
    };
    match dkim::from_pem(&pem) {
        Ok((pair, bits)) => Ok(Some(FoundKey {
            domain: location.domain,
            selector: location.selector,
            pair,
            bits,
            signer,
        })),
        Err(error) => {
            unreadable.push(Unreadable {
                path: location.path,
                reason: error.to_string(),
            });
            Ok(None)
        }
    }
}

/// A missing file is `None`; one we may not read is noted and also `None`.
fn read_optional(path: &Path, unreadable: &mut Vec<Unreadable>) -> io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            unreadable.push(Unreadable {
                path: path.to_owned(),
                reason: "permission denied".to_owned(),
            });
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    const ACCOUNTS: &str = "\
ben@kopje-dental.co.zw|{SHA512-CRYPT}$6$abcdefghijklmnop$hash
rudo@kopje-dental.co.zw|{SHA512-CRYPT}$6$abcdefghijklmnop$hash|nologin=y reason=This-mailbox-is-suspended
";

    fn folder(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("stamba-import-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("opendkim/keys/kopje-dental.co.zw")).unwrap();
        root
    }

    #[test]
    fn it_reads_accounts_quotas_aliases_and_opendkim_keys() {
        let root = folder("all");
        fs::write(root.join("postfix-accounts.cf"), ACCOUNTS).unwrap();
        fs::write(root.join("dovecot-quotas.cf"), "ben@kopje-dental.co.zw:1500M\n").unwrap();
        fs::write(
            root.join("postfix-virtual.cf"),
            "info@kopje-dental.co.zw ben@kopje-dental.co.zw,rudo@kopje-dental.co.zw\n@moyo.co.zw ben@kopje-dental.co.zw\n",
        )
        .unwrap();
        let pair = dkim::generate().unwrap();
        fs::write(
            root.join("opendkim/keys/kopje-dental.co.zw/mail.private"),
            pair.private_key.expose(),
        )
        .unwrap();
        fs::write(
            root.join("opendkim/KeyTable"),
            "mail._domainkey.kopje-dental.co.zw kopje-dental.co.zw:mail:/etc/opendkim/keys/kopje-dental.co.zw/mail.private\n",
        )
        .unwrap();

        let found = read(&ConfigDir::new(&root)).unwrap();

        let domains: Vec<&str> = found.domains.iter().map(Domain::as_str).collect();
        assert_eq!(domains, ["kopje-dental.co.zw", "moyo.co.zw"]);
        assert_eq!(found.mailboxes.len(), 2);
        assert_eq!(found.mailboxes[0].quota.map(|size| size.whole_gigabytes()), Some(2));
        assert!(found.mailboxes[1].quota.is_none());
        assert!(found.mailboxes[1].login_locked);
        assert_eq!(found.aliases.len(), 2);
        assert_eq!(found.dkim_keys.len(), 1);
        assert_eq!(found.dkim_keys[0].pair.public_key, pair.public_key);
        assert_eq!(found.dkim_keys[0].bits, 2048);
        assert!(found.unreadable.is_empty());
    }

    #[test]
    fn a_missing_config_folder_reads_as_empty() {
        let root = folder("empty");
        let found = read(&ConfigDir::new(&root)).unwrap();
        assert!(found.domains.is_empty() && found.mailboxes.is_empty() && found.dkim_keys.is_empty());
    }
}
