use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

/// What one check saw for one record, judged against what the records page asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum DnsCheckStatus {
    Found,
    /// Nothing there yet, which is normal for a few minutes after adding it.
    #[default]
    Pending,
    /// Something is there, but not what this server needs.
    Mismatch,
}

/// One row per record per check; every row of one check shares its `checked_at`. Kept as history.
#[model]
pub struct DnsCheck {
    pub id: u64,
    pub domain_id: u64,
    pub purpose: String,
    pub record_type: String,
    pub host: String,
    pub required: bool,
    pub expected: String,
    pub found: Option<String>,
    #[default]
    pub status: DnsCheckStatus,
    pub hint: Option<String>,
    pub checked_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl DnsCheck {
    /// The rows of the domain's most recent check, in the order the records page lists them.
    pub async fn latest(domain_id: u64) -> laravel::Result<Vec<Self>> {
        let Some(last) = Self::query()
            .filter(Self::domain_id.eq(domain_id))
            .order_by(Self::checked_at.desc())
            .first()
            .await?
        else {
            return Ok(Vec::new());
        };

        Self::query()
            .filter(Self::domain_id.eq(domain_id))
            .filter(Self::checked_at.eq(last.checked_at))
            .order_by(Self::id.asc())
            .get()
            .await
    }
}

/// What the latest check found wrong with a domain: purposes (`spf`, `dkim`, ...) whose record
/// is required but missing, or present with the wrong value. Optional records still pending
/// (autoconfig, `CalDAV`) are not problems. `None` when the domain was never checked.
pub async fn failing_purposes(domain_id: u64) -> laravel::Result<Option<(Vec<DnsCheck>, Vec<String>)>> {
    let checks = DnsCheck::latest(domain_id).await?;
    if checks.is_empty() {
        return Ok(None);
    }
    let failing = checks
        .iter()
        .filter(|check| match check.status {
            DnsCheckStatus::Found => false,
            DnsCheckStatus::Mismatch => true,
            DnsCheckStatus::Pending => check.required,
        })
        .map(|check| check.purpose.clone())
        .collect();
    Ok(Some((checks, failing)))
}

/// Saves one check's rows and remembers who hosts the domain's DNS.
pub async fn save_report(
    domain: &mut crate::models::Domain,
    report: &crate::dns::check::Report,
) -> laravel::Result<()> {
    use laravel::db;
    use laravel::model::{create, update};

    let checked_at = laravel::now();
    let domain_id = domain.id;
    let dns_host = crate::dns::providers::dns_host(&report.nameservers.hosts)
        .map(str::to_owned)
        .or_else(|| {
            report
                .nameservers
                .hosts
                .first()
                .map(|host| host.trim_end_matches('.').to_owned())
        });

    db::transaction(async |_tx| {
        for (record, verdict) in &report.results {
            create!(DnsCheck {
                domain_id,
                purpose: record.purpose.as_str(),
                record_type: record.kind.as_str(),
                host: record.host.as_str(),
                required: record.required,
                expected: record.value.as_str(),
                found: verdict.found.clone(),
                status: verdict.status,
                hint: verdict.hint.clone(),
                checked_at: checked_at.clone(),
            })
            .await?;
        }
        update!(domain {
            dns_host: dns_host.clone()
        })
        .await?;
        Ok(())
    })
    .await
}
