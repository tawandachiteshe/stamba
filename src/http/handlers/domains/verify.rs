use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::{DnsCheck, DnsCheckStatus, Domain, DomainPolicy, User};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CheckRow {
    #[serde(rename = "type")]
    kind: String,
    host: String,
    purpose: String,
    required: bool,
    status: DnsCheckStatus,
    expected: String,
    found: Option<String>,
    hint: Option<String>,
}

impl From<DnsCheck> for CheckRow {
    fn from(check: DnsCheck) -> Self {
        Self {
            kind: check.record_type,
            host: check.host,
            purpose: check.purpose,
            required: check.required,
            status: check.status,
            expected: check.expected,
            found: check.found,
            hint: check.hint,
        }
    }
}

/// The verify step: the latest check of each record. The page asks for a new check every 30 seconds.
pub async fn show(user: Authenticated<User>, domain: Domain) -> laravel::Result<Page> {
    user.authorize(DomainPolicy::view, &domain).await?;
    let checks = DnsCheck::latest(domain.id).await?;
    let checked_at: Option<Timestamp> = checks.first().map(|check| check.checked_at);
    let can_continue = !checks.is_empty()
        && checks
            .iter()
            .filter(|check| check.required)
            .all(|check| check.status == DnsCheckStatus::Found);
    let records: Vec<CheckRow> = checks.into_iter().map(CheckRow::from).collect();

    Ok(inertia::render(
        "Domains/Verify",
        props! { domain => domain.name, dnsHost => domain.dns_host, records, checkedAt => checked_at, canContinue => can_continue },
    ))
}
