//! The DNS records a domain needs to send and receive mail through this server (HANDOFF §6).

pub mod check;
pub mod lookup;
pub mod providers;
mod records;

pub use records::{DkimRecord, DnsRecord, Purpose, RecordType, Servers, records, zone_file};
