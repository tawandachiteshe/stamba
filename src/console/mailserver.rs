use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

use laravel::config::Section;
use laravel::console::{Console, command};
use laravel::db;
use laravel::model::create;
use laravel::task;

use crate::config::mailserver::MailServer;
use crate::mailserver::ConfigDir;
use crate::mailserver::files::{Alias as AliasLine, AliasSource};
use crate::mailserver::import::{self, Found};
use crate::models::{Alias, AliasDestination, DkimKey, DkimKeyStatus, Domain, Mailbox, MailboxStatus};

/// A mailbox the mail server sets no limit for. Stamba needs a size; this is what it shows until
/// someone sets one, which then writes it to the mail server too.
const UNLIMITED_MAILBOX_GB: u32 = 5;
/// The plan of a newly made domain, as when one is added in the dashboard, unless its mailboxes
/// already need more.
const DOMAIN_PLAN_GB: u32 = 10;
const SUSPENDED_REASON: &str = "Sign-in was off on the mail server before Stamba managed it.";

/// Read the domains, mailboxes, aliases and DKIM keys the mail server already has into Stamba.
/// Changes only Stamba's database, never the mail server. Safe to run again: what Stamba
/// already has is skipped.
#[command("mailserver:import")]
pub async fn import_existing(console: &mut Console, server: Section<MailServer>) -> laravel::Result<u8> {
    let Some(dir) = server.config_dir.clone().filter(|dir| !dir.is_empty()) else {
        console.error("MAILSERVER_CONFIG_DIR isn't set, so there is nothing to read.");
        return Ok(1);
    };
    let found = task::spawn_blocking(move || import::read(&ConfigDir::new(PathBuf::from(dir)))).await??;
    let plan = Plan::of(&found).await?;

    console.table(["What", "Address", "In Stamba"], plan.rows(&found));
    for unreadable in &found.unreadable {
        console.warn(format!(
            "Couldn't read {} ({}). Run the import as root to include it: docker exec -u 0 …",
            unreadable.path.display(),
            unreadable.reason
        ));
    }
    let unlimited = plan
        .new_mailboxes(&found)
        .filter(|mailbox| mailbox.quota.is_none())
        .count();
    if unlimited > 0 {
        console.note(
            "Storage",
            format!(
                "{unlimited} new mailbox(es) have no limit on the mail server. Stamba will show {UNLIMITED_MAILBOX_GB} GB for them; nothing is enforced until you change a size in the dashboard."
            ),
        );
    }
    if plan.is_empty() {
        console.info("Stamba already has everything the mail server has.");
        return Ok(0);
    }
    if !console
        .confirm(format!("Add these {} to Stamba?", plan.count()))
        .default(false)
        .await?
    {
        console.info("Nothing was added.");
        return Ok(0);
    }

    plan.save(&found).await?;
    console.success(format!(
        "Added {} to Stamba. The mail server was not changed.",
        plan.count()
    ));
    Ok(0)
}

/// What the mail server has that Stamba doesn't yet.
#[derive(Debug)]
struct Plan {
    domains: HashSet<String>,
    mailboxes: HashSet<String>,
    aliases: HashSet<String>,
    dkim_keys: HashSet<(String, String)>,
}

impl Plan {
    async fn of(found: &Found) -> laravel::Result<Self> {
        let known_domains: BTreeMap<String, u64> = Domain::query()
            .get()
            .await?
            .into_iter()
            .map(|domain| (domain.name, domain.id))
            .collect();
        let known_mailboxes: HashSet<String> = Mailbox::query()
            .get()
            .await?
            .into_iter()
            .map(|mailbox| mailbox.address)
            .collect();
        let known_aliases: HashSet<String> = Alias::query()
            .get()
            .await?
            .into_iter()
            .map(|alias| alias.address)
            .collect();
        let names: BTreeMap<u64, &String> = known_domains.iter().map(|(name, id)| (*id, name)).collect();
        let known_keys: HashSet<(String, String)> = DkimKey::query()
            .get()
            .await?
            .into_iter()
            .filter_map(|key| Some(((*names.get(&key.domain_id)?).clone(), key.selector)))
            .collect();

        Ok(Self {
            domains: found
                .domains
                .iter()
                .map(|domain| domain.as_str().to_owned())
                .filter(|name| !known_domains.contains_key(name))
                .collect(),
            mailboxes: found
                .mailboxes
                .iter()
                .map(|mailbox| mailbox.address.as_str().to_owned())
                .filter(|address| !known_mailboxes.contains(address))
                .collect(),
            aliases: found
                .aliases
                .iter()
                .map(|alias| AliasLine::key_for(&alias.source))
                .filter(|address| !known_aliases.contains(address))
                .collect(),
            dkim_keys: found
                .dkim_keys
                .iter()
                .map(|key| (key.domain.as_str().to_owned(), key.selector.to_string()))
                .filter(|key| !known_keys.contains(key))
                .collect(),
        })
    }

    fn count(&self) -> usize {
        self.domains.len() + self.mailboxes.len() + self.aliases.len() + self.dkim_keys.len()
    }

    fn is_empty(&self) -> bool {
        self.count() == 0
    }

    fn new_mailboxes<'a>(&'a self, found: &'a Found) -> impl Iterator<Item = &'a import::FoundMailbox> {
        found
            .mailboxes
            .iter()
            .filter(|mailbox| self.mailboxes.contains(mailbox.address.as_str()))
    }

    fn rows(&self, found: &Found) -> Vec<[String; 3]> {
        let status = |new: bool| if new { "new" } else { "already there" }.to_owned();
        let mut rows = Vec::new();
        for domain in &found.domains {
            rows.push([
                "Domain".to_owned(),
                domain.to_string(),
                status(self.domains.contains(domain.as_str())),
            ]);
        }
        for mailbox in &found.mailboxes {
            let what = if mailbox.login_locked {
                "Mailbox (sign-in off)"
            } else {
                "Mailbox"
            };
            let address = mailbox.address.as_str();
            rows.push([
                what.to_owned(),
                address.to_owned(),
                status(self.mailboxes.contains(address)),
            ]);
        }
        for alias in &found.aliases {
            let address = AliasLine::key_for(&alias.source);
            let new = self.aliases.contains(&address);
            rows.push(["Alias".to_owned(), address, status(new)]);
        }
        for key in &found.dkim_keys {
            let new = self
                .dkim_keys
                .contains(&(key.domain.as_str().to_owned(), key.selector.to_string()));
            rows.push([
                format!("DKIM key ({}, {} bits)", key.signer, key.bits),
                format!("{}._domainkey.{}", key.selector, key.domain),
                status(new),
            ]);
        }
        rows
    }

    async fn save(&self, found: &Found) -> laravel::Result<()> {
        db::transaction(async |_tx| {
            let mut domain_ids: BTreeMap<String, u64> = Domain::query()
                .get()
                .await?
                .into_iter()
                .map(|domain| (domain.name, domain.id))
                .collect();
            for domain in found
                .domains
                .iter()
                .filter(|domain| self.domains.contains(domain.as_str()))
            {
                let needed: u32 = self
                    .new_mailboxes(found)
                    .filter(|mailbox| mailbox.address.domain() == domain.as_str())
                    .map(|mailbox| mailbox_gb(mailbox.quota))
                    .sum();
                let created = create!(Domain {
                    name: domain.as_str(),
                    quota_gb: i32::try_from(needed.max(DOMAIN_PLAN_GB))?,
                })
                .await?;
                domain_ids.insert(created.name, created.id);
            }
            let id_of = |domain: &str| {
                domain_ids
                    .get(domain)
                    .copied()
                    .ok_or_else(|| laravel::Error::msg(format!("{domain} is missing from Stamba")))
            };

            for mailbox in self.new_mailboxes(found) {
                let address = &mailbox.address;
                let suspended = mailbox.login_locked;
                create!(Mailbox {
                    domain_id: id_of(address.domain())?,
                    local_part: address.local_part(),
                    address: address.as_str(),
                    quota_gb: i32::try_from(mailbox_gb(mailbox.quota))?,
                    status: if suspended {
                        MailboxStatus::Suspended
                    } else {
                        MailboxStatus::Active
                    },
                    suspended_at: suspended.then(laravel::now),
                    suspended_reason: suspended.then_some(SUSPENDED_REASON),
                })
                .await?;
            }

            for alias in &found.aliases {
                let address = AliasLine::key_for(&alias.source);
                if !self.aliases.contains(&address) {
                    continue;
                }
                let (domain, local_part) = match &alias.source {
                    AliasSource::Address(source) => (source.domain().to_owned(), Some(source.local_part().to_owned())),
                    AliasSource::CatchAll(domain) => (domain.to_string(), None),
                };
                let created = create!(Alias {
                    domain_id: id_of(&domain)?,
                    local_part: local_part,
                    address: address.as_str(),
                })
                .await?;
                for target in &alias.targets {
                    create!(AliasDestination {
                        alias_id: created.id,
                        address: target.as_str(),
                    })
                    .await?;
                }
            }

            for key in &found.dkim_keys {
                if !self
                    .dkim_keys
                    .contains(&(key.domain.as_str().to_owned(), key.selector.to_string()))
                {
                    continue;
                }
                create!(DkimKey {
                    domain_id: id_of(key.domain.as_str())?,
                    selector: key.selector.as_str(),
                    bits: i32::try_from(key.bits)?,
                    status: DkimKeyStatus::Active,
                    public_key: key.pair.public_key.as_str(),
                    private_key: key.pair.private_key.expose(),
                    activated_at: Some(laravel::now()),
                })
                .await?;
            }
            Ok(())
        })
        .await
    }
}

fn mailbox_gb(quota: Option<crate::mailserver::files::QuotaSize>) -> u32 {
    quota.map_or(UNLIMITED_MAILBOX_GB, |size| size.whole_gigabytes())
}
