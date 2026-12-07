//! Ctrl K: domains, mailboxes, aliases and senders matching what was typed, limited to the
//! domains the person may see (Dialogs.dc.html).

use std::collections::HashMap;

use laravel::db::Condition;
use laravel::http::Json;
use laravel::prelude::*;
use serde::Serialize;

use crate::models::{Alias, AliasDestination, Domain, Mailbox, Sender, SenderFromAddress, User, failing_purposes};

/// A palette shows a handful per group; more means the query should be longer.
const PER_GROUP: u64 = 5;
/// One letter matches nearly everything.
const MIN_QUERY_CHARS: usize = 2;

#[laravel::query]
pub struct Search {
    #[default]
    q: String,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Results {
    domains: Vec<DomainHit>,
    mailboxes: Vec<MailboxHit>,
    aliases: Vec<AliasHit>,
    senders: Vec<SenderHit>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DomainHit {
    name: String,
    /// What its last DNS check found wrong: `dkim`, `dmarc`.
    failing: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct MailboxHit {
    address: String,
    display_name: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AliasHit {
    address: String,
    destinations: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SenderHit {
    id: u64,
    name: String,
    login: String,
    revoked: bool,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(search): Query<Search>,
) -> laravel::Result<Json<Results>> {
    let needle = search.q.trim().to_lowercase();
    if needle.chars().count() < MIN_QUERY_CHARS {
        return Ok(Json(Results::default()));
    }
    let visible = visible_domains(&user).await?;
    if visible.is_empty() {
        return Ok(Json(Results::default()));
    }
    let ids: Vec<u64> = visible.keys().copied().collect();
    let needle = needle.as_str();

    let mut domains = Vec::new();
    for domain in Domain::query()
        .filter(Domain::id.is_in(&ids))
        .filter(Domain::name.contains(needle))
        .order_by(Domain::name.asc())
        .limit(PER_GROUP)
        .get()
        .await?
    {
        let failing = failing_purposes(domain.id)
            .await?
            .map_or_else(Vec::new, |(_, failing)| failing);
        domains.push(DomainHit {
            name: domain.name,
            failing,
        });
    }

    let mailboxes = Mailbox::query()
        .filter(Mailbox::domain_id.is_in(&ids))
        .filter(Mailbox::address.contains(needle) | Mailbox::display_name.contains(needle))
        .order_by(Mailbox::address.asc())
        .limit(PER_GROUP)
        .get()
        .await?
        .into_iter()
        .map(|mailbox| MailboxHit {
            address: mailbox.address,
            display_name: mailbox.display_name,
        })
        .collect();

    Ok(Json(Results {
        domains,
        mailboxes,
        aliases: aliases(&ids, needle).await?,
        senders: senders(&ids, needle).await?,
    }))
}

/// Every domain for an admin; a domain owner's own otherwise.
async fn visible_domains(user: &User) -> laravel::Result<HashMap<u64, String>> {
    let domains = if user.is_admin() {
        Domain::query().get().await?
    } else {
        user.domains().get().await?
    };
    Ok(domains.into_iter().map(|domain| (domain.id, domain.name)).collect())
}

/// By its own address or any address it delivers to.
async fn aliases(domain_ids: &[u64], needle: &str) -> laravel::Result<Vec<AliasHit>> {
    let via_destination: Vec<u64> = AliasDestination::query()
        .filter(AliasDestination::address.contains(needle))
        .get()
        .await?
        .into_iter()
        .map(|destination| destination.alias_id)
        .collect();
    let mut matches: Condition = Alias::address.contains(needle);
    if !via_destination.is_empty() {
        matches |= Alias::id.is_in(&via_destination);
    }
    let found = Alias::query()
        .filter(Alias::domain_id.is_in(domain_ids))
        .filter(matches)
        .order_by(Alias::address.asc())
        .limit(PER_GROUP)
        .get()
        .await?;

    let mut hits = Vec::with_capacity(found.len());
    for alias in found {
        let destinations = AliasDestination::query()
            .filter(AliasDestination::alias_id.eq(alias.id))
            .order_by(AliasDestination::address.asc())
            .get()
            .await?
            .into_iter()
            .map(|destination| destination.address)
            .collect();
        hits.push(AliasHit {
            address: alias.address,
            destinations,
        });
    }
    Ok(hits)
}

/// By name, SMTP login or a From address it may use.
async fn senders(domain_ids: &[u64], needle: &str) -> laravel::Result<Vec<SenderHit>> {
    let via_from: Vec<u64> = SenderFromAddress::query()
        .filter(SenderFromAddress::address.contains(needle))
        .get()
        .await?
        .into_iter()
        .map(|from| from.sender_id)
        .collect();
    let mut matches = Sender::name.contains(needle) | Sender::login.contains(needle);
    if !via_from.is_empty() {
        matches |= Sender::id.is_in(&via_from);
    }
    Ok(Sender::query()
        .filter(Sender::domain_id.is_in(domain_ids))
        .filter(matches)
        .order_by(Sender::name.asc())
        .limit(PER_GROUP)
        .get()
        .await?
        .into_iter()
        .map(|sender| SenderHit {
            id: sender.id,
            name: sender.name,
            login: sender.login,
            revoked: sender.revoked_at.is_some(),
        })
        .collect())
}
