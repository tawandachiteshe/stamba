//! The DNS records a domain needs to send and receive mail through this server (HANDOFF §6).

pub mod blocklists;
pub mod check;
pub mod lookup;
pub mod providers;
mod records;
pub mod web;

pub use records::{DkimRecord, DnsRecord, Purpose, RecordType, Servers, dkim_record, records, zone_file};

use crate::config::mailserver::MailServer;
use crate::mailserver::dkim::Selector;
use crate::models::{DkimKey, DkimKeyStatus, Domain};

/// The records this domain should publish, with its signing DKIM key if it has one.
pub async fn expected_records(domain: &Domain, server: &MailServer) -> laravel::Result<Vec<DnsRecord>> {
    let name: crate::mailserver::Domain = domain.name.parse()?;
    let key = DkimKey::query()
        .filter(DkimKey::domain_id.eq(domain.id))
        .filter(DkimKey::status.eq(DkimKeyStatus::Active))
        .first()
        .await?;
    let selector = key.as_ref().map(|key| key.selector.parse::<Selector>()).transpose()?;
    let dkim = key.as_ref().zip(selector.as_ref()).map(|(key, selector)| DkimRecord {
        selector,
        public_key: &key.public_key,
    });
    let servers = Servers {
        mail: &server.hostname,
        dav: server.dav_hostname.as_deref(),
    };

    Ok(records(&name, &servers, dkim.as_ref()))
}
