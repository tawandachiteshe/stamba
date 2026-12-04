//! Rules shared by mailboxes and aliases: which addresses are free, where an alias may forward,
//! and the changes that keep the database and the mail server's alias file in step.

use std::net::IpAddr;

use laravel::model::create;
use laravel::task;
use laravel::validation::invalid;

use crate::calendars::SealedPassword;
use crate::jobs::{MailServerJob, SetUpCalendars};
use crate::mailserver::crypt::{self, Password};
use crate::mailserver::files::{AliasSource, QuotaSize};
use crate::mailserver::ops::MailOp;
use crate::mailserver::{self as ms, Address};
use crate::models::{Alias, AliasDestination, AuditAction, AuditLog, Domain, Mailbox, Sender, User};

/// Shorter than this and a generated five-word phrase is the better choice.
pub const MIN_PASSWORD_CHARS: usize = 12;
/// More than this and it is a mailing list, which this dashboard doesn't try to be.
const MAX_DESTINATIONS: usize = 50;
/// The addresses other mail servers expect every domain to answer (RFC 2142).
pub const ROLE_ADDRESSES: [&str; 2] = ["postmaster", "abuse"];

/// Letters, digits, dots, hyphens and underscores; no dot at either end or twice in a row.
#[must_use]
pub fn valid_local_part(local: &str) -> bool {
    !local.is_empty()
        && local
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '_'))
        && !local.starts_with('.')
        && !local.ends_with('.')
        && !local.contains("..")
}

/// The address `local@domain`, refused on `local_part` when malformed or already in use.
pub async fn new_address(local: &str, domain: &Domain) -> laravel::Result<Address> {
    let address: Address = match format!("{local}@{}", domain.name).parse() {
        Ok(address) if valid_local_part(local) => address,
        _ => {
            invalid!(local_part => "Use letters, digits, dots, hyphens or underscores, like rudo or accounts.payable.")
        }
    };
    if Mailbox::query()
        .filter(Mailbox::address.eq(address.as_str()))
        .exists()
        .await?
    {
        invalid!(local_part => format!("{address} is already a mailbox."));
    }
    if Alias::query()
        .filter(Alias::address.eq(address.as_str()))
        .exists()
        .await?
    {
        invalid!(local_part => format!("{address} is already an alias."));
    }
    // Revoked senders keep their login, so their history in Logs stays theirs.
    if Sender::query()
        .filter(Sender::login.eq(address.as_str()))
        .exists()
        .await?
    {
        invalid!(local_part => format!("{address} is the login of a sender (an app)."));
    }
    Ok(address)
}

/// What the New mailbox forms ask for, before it is checked.
pub struct MailboxRequest {
    pub local: String,
    pub display_name: Option<String>,
    pub password: Password,
    pub quota_gb: i32,
}

/// A mailbox that passed every check; only the hash of its password is left.
pub struct CheckedMailbox {
    pub address: Address,
    display_name: Option<String>,
    hash: crypt::PasswordHash,
    /// For the follow-up job that signs in to Radicale as the new user (HANDOFF §4).
    sealed: SealedPassword,
    quota_gb: i32,
}

pub async fn check_mailbox(domain: &Domain, request: MailboxRequest) -> laravel::Result<CheckedMailbox> {
    let address = new_address(request.local.trim(), domain).await?;
    if request.password.expose().chars().count() < MIN_PASSWORD_CHARS {
        invalid!(password => format!("Use at least {MIN_PASSWORD_CHARS} characters, or the generated password."));
    }
    let free = i64::from(domain.quota_gb) - Mailbox::allocated_gb(domain.id).await?;
    if i64::from(request.quota_gb) > free {
        invalid!(quota_gb => format!("{} has {free} GB unallocated of its {} GB plan.", domain.name, domain.quota_gb));
    }
    let sealed = SealedPassword::seal(&request.password)?;
    let password = request.password;
    let hash = task::spawn_blocking(move || crypt::hash(&password)).await??;

    Ok(CheckedMailbox {
        address,
        display_name: request.display_name.filter(|name| !name.trim().is_empty()),
        hash,
        sealed,
        quota_gb: request.quota_gb,
    })
}

/// Saves the mailbox and queues it for the mail server. Run inside the caller's transaction.
pub async fn create_mailbox(
    domain: &Domain,
    mailbox: CheckedMailbox,
    actor: &User,
    ip: IpAddr,
) -> laravel::Result<Mailbox> {
    let quota = QuotaSize::gigabytes(u32::try_from(mailbox.quota_gb)?)?;
    let local = mailbox
        .address
        .as_str()
        .split('@')
        .next()
        .unwrap_or_default()
        .to_owned();
    let saved = create!(Mailbox {
        domain_id: domain.id,
        local_part: local,
        address: mailbox.address.as_str(),
        display_name: mailbox.display_name,
        quota_gb: mailbox.quota_gb,
        created_by: Some(actor.id),
    })
    .await?;
    let op = MailOp::CreateMailbox {
        address: mailbox.address.clone(),
        hash: mailbox.hash,
        quota: Some(quota),
    };
    MailServerJob::start(op, actor).await?;
    SetUpCalendars::start(mailbox.address.clone(), mailbox.sealed, actor).await?;
    AuditLog::record(
        AuditAction::MailboxCreated,
        mailbox.address.as_str(),
        Some(domain.id),
        actor,
        ip,
    )
    .await?;
    Ok(saved)
}

/// Checks where an alias forwards, refusing on `destinations`. Addresses at a domain on this
/// server must be mailboxes; anything else is forwarded out (and passes SPF there thanks to SRS).
pub async fn destinations(raw: &[String]) -> laravel::Result<Vec<Address>> {
    let mut targets: Vec<Address> = Vec::new();
    for value in raw
        .iter()
        .map(|value| value.trim().to_lowercase())
        .filter(|value| !value.is_empty())
    {
        let Ok(address) = value.parse::<Address>() else {
            invalid!(destinations => format!("{value} is not an email address."));
        };
        if !targets.contains(&address) {
            targets.push(address);
        }
    }
    if targets.is_empty() {
        invalid!(destinations => "Add at least one destination.");
    }
    if targets.len() > MAX_DESTINATIONS {
        invalid!(destinations => format!("An alias can deliver to at most {MAX_DESTINATIONS} addresses."));
    }
    for address in &targets {
        let domain = address.as_str().rsplit('@').next().unwrap_or_default();
        let local_domain = Domain::query().filter(Domain::name.eq(domain)).exists().await?;
        if local_domain
            && !Mailbox::query()
                .filter(Mailbox::address.eq(address.as_str()))
                .exists()
                .await?
        {
            invalid!(destinations => format!("{address} is not a mailbox on this server. Create it first."));
        }
    }
    Ok(targets)
}

fn source_of(domain: &ms::Domain, local: Option<&str>) -> laravel::Result<AliasSource> {
    Ok(match local {
        None => AliasSource::CatchAll(domain.clone()),
        Some(local) => AliasSource::Address(format!("{local}@{domain}").parse()?),
    })
}

impl Alias {
    pub fn source(&self, domain: &Domain) -> laravel::Result<AliasSource> {
        source_of(&domain.name.parse()?, self.local_part.as_deref())
    }
}

/// Saves a new alias and queues it. `local: None` makes the domain's catch-all. Run inside the
/// caller's transaction, after [`destinations`] and (for an address) [`new_address`].
pub async fn create_alias(
    domain: &Domain,
    local: Option<&str>,
    targets: &[Address],
    actor: &User,
) -> laravel::Result<Alias> {
    let source = source_of(&domain.name.parse()?, local)?;
    let alias = create!(Alias {
        domain_id: domain.id,
        local_part: local,
        address: crate::mailserver::files::Alias::key_for(&source),
        created_by: Some(actor.id),
    })
    .await?;
    for target in targets {
        create!(AliasDestination {
            alias_id: alias.id,
            address: target.as_str()
        })
        .await?;
    }
    MailServerJob::start(
        MailOp::PutAlias {
            source,
            targets: targets.to_vec(),
        },
        actor,
    )
    .await?;
    Ok(alias)
}

/// Replaces where the alias forwards. Run inside the caller's transaction.
pub async fn set_destinations(
    alias: &Alias,
    domain: &Domain,
    targets: &[Address],
    actor: &User,
) -> laravel::Result<()> {
    AliasDestination::query()
        .filter(AliasDestination::alias_id.eq(alias.id))
        .delete()
        .await?;
    for target in targets {
        create!(AliasDestination {
            alias_id: alias.id,
            address: target.as_str()
        })
        .await?;
    }
    MailServerJob::start(
        MailOp::PutAlias {
            source: alias.source(domain)?,
            targets: targets.to_vec(),
        },
        actor,
    )
    .await?;
    Ok(())
}

/// Deletes the alias here and on the mail server. Run inside the caller's transaction.
pub async fn delete_alias(alias: Alias, domain: &Domain, actor: &User) -> laravel::Result<()> {
    let source = alias.source(domain)?;
    alias.delete().await?;
    MailServerJob::start(MailOp::DeleteAlias { source }, actor).await?;
    Ok(())
}

/// The aliases that forward to `address`, with their other destinations.
pub async fn aliases_forwarding_to(address: &str) -> laravel::Result<Vec<(Alias, Vec<Address>)>> {
    let ids: Vec<u64> = AliasDestination::query()
        .filter(AliasDestination::address.eq(address))
        .get()
        .await?
        .into_iter()
        .map(|destination| destination.alias_id)
        .collect();
    let mut found = Vec::new();
    for alias in Alias::query()
        .with(Alias::destinations)
        .filter(Alias::id.is_in(&ids))
        .get()
        .await?
    {
        let others = alias
            .targets()
            .into_iter()
            .filter(|target| target != address)
            .map(|t| t.parse())
            .collect::<Result<_, _>>()?;
        found.push((alias, others));
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::valid_local_part;

    #[test]
    fn local_parts_stay_simple() {
        for good in ["rudo", "accounts.payable", "no-reply", "info_2"] {
            assert!(valid_local_part(good), "{good}");
        }
        for bad in ["", ".rudo", "rudo.", "a..b", "rudo moyo", "rudo+tag", "Rudo"] {
            assert!(!valid_local_part(bad), "{bad}");
        }
    }
}
