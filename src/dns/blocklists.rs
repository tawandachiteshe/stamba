//! Asking the blacklists mail servers use whether this server's address is on them. A list is a
//! DNS zone: `224.238.199.138.zen.spamhaus.org` exists when 138.199.238.224 is listed.

use std::net::Ipv4Addr;

use super::lookup::{Dns, PublicResolver, Question, Server};
use crate::mailserver::Domain;

#[derive(Debug, PartialEq, Eq)]
pub struct Blocklist {
    pub name: &'static str,
    pub zone: &'static str,
    /// Where to see why, and ask to be taken off.
    pub removal: &'static str,
}

/// The lists big mail providers act on, most important first.
pub const ALL: [Blocklist; 6] = [
    Blocklist {
        name: "Spamhaus",
        zone: "zen.spamhaus.org",
        removal: "https://check.spamhaus.org",
    },
    Blocklist {
        name: "SpamCop",
        zone: "bl.spamcop.net",
        removal: "https://www.spamcop.net/bl.shtml",
    },
    Blocklist {
        name: "Barracuda",
        zone: "b.barracudacentral.org",
        removal: "https://www.barracudacentral.org/rbl/removal-request",
    },
    Blocklist {
        name: "PSBL",
        zone: "psbl.surriel.com",
        removal: "https://psbl.org",
    },
    Blocklist {
        name: "UCEPROTECT",
        zone: "dnsbl-1.uceprotect.net",
        removal: "https://www.uceprotect.net/en/rblcheck.php",
    },
    Blocklist {
        name: "Mailspike",
        zone: "bl.mailspike.net",
        removal: "https://mailspike.org",
    },
];

/// Every list keeps this address listed, to show that it is answering.
const ALWAYS_LISTED: Ipv4Addr = Ipv4Addr::new(127, 0, 0, 2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    Clean,
    Listed,
    /// The list didn't answer, or refuses to answer us. Says nothing about the address.
    Unknown,
}

/// Asks the list's own nameservers: Spamhaus and others refuse questions that come through a
/// public resolver. Lists that don't name any are asked through one.
pub async fn standing(dns: &dyn Dns, list: &Blocklist, address: Ipv4Addr) -> Standing {
    let Ok(zone) = list.zone.parse::<Domain>() else {
        return Standing::Unknown;
    };
    let server = match dns.nameservers(&zone).await {
        Ok(nameservers) if !nameservers.addresses.is_empty() => Server::Authoritative(nameservers.addresses),
        _ => Server::Public(PublicResolver::Cloudflare),
    };
    if listed(dns, &server, list, ALWAYS_LISTED).await != Some(true) {
        return Standing::Unknown;
    }
    match listed(dns, &server, list, address).await {
        Some(true) => Standing::Listed,
        Some(false) => Standing::Clean,
        None => Standing::Unknown,
    }
}

/// `None` when the list gave no usable answer.
async fn listed(dns: &dyn Dns, server: &Server, list: &Blocklist, address: Ipv4Addr) -> Option<bool> {
    let [a, b, c, d] = address.octets();
    let name = format!("{d}.{c}.{b}.{a}.{}", list.zone);
    let answers = dns
        .query(server, &name, Question::A)
        .await
        .inspect_err(|error| tracing::debug!(%error, list = list.name, "blacklist gave no answer"))
        .ok()?;
    if answers.is_empty() {
        return Some(false);
    }
    // 127.255.255.x is Spamhaus refusing the question; outside 127.0.0.0/8 is a hijacked answer.
    answers
        .iter()
        .filter_map(|answer| answer.parse::<Ipv4Addr>().ok())
        .any(|answer| answer.is_loopback() && answer.octets()[1..3] != [255, 255])
        .then_some(true)
}
