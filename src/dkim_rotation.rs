//! Changing a domain's DKIM key without a gap (DomainDetail.dc.html): make a new key under a new
//! selector, wait until DNS everywhere serves it, sign with it, and remove the old key a week later.

use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::task;

use crate::dns::check::visible_everywhere;
use crate::dns::lookup::Dns;
use crate::dns::{DkimRecord, DnsRecord, dkim_record};
use crate::jobs::MailServerJob;
use crate::mailserver::dkim::{self, Selector};
use crate::mailserver::ops::MailOp;
use crate::mailserver::{self as ms};
use crate::models::{DkimKey, DkimKeyStatus, Domain, User};

/// Mail signed with the old key can wait in queues for days and is checked when it arrives.
const RETIRE_AFTER_DAYS: i64 = 7;

impl DkimKey {
    /// The TXT record that publishes this key.
    pub fn record(&self, domain: &Domain) -> laravel::Result<DnsRecord> {
        let name: ms::Domain = domain.name.parse()?;
        let selector: Selector = self.selector.parse()?;
        Ok(dkim_record(
            &name,
            &DkimRecord {
                selector: &selector,
                public_key: &self.public_key,
            },
        ))
    }
}

/// Step 1: a new key under a dated selector, written to the mail server but not yet signing.
pub async fn start(domain: &Domain, actor: &User) -> laravel::Result<DkimKey> {
    let name: ms::Domain = domain.name.parse()?;
    let selector = free_selector(domain).await?;
    let pair = task::spawn_blocking(dkim::generate).await??;

    db::transaction(async |_tx| {
        let key = create!(DkimKey {
            domain_id: domain.id,
            selector: selector.as_str(),
            bits: i32::from(dkim::KEY_BITS),
            status: DkimKeyStatus::Publishing,
            public_key: pair.public_key.as_str(),
            private_key: pair.private_key.expose(),
        })
        .await?;
        let install = MailOp::PutDkimKey {
            domain: name.clone(),
            selector: selector.clone(),
            activate: false,
            private_key: None,
        };
        MailServerJob::start(install, actor).await?;
        Ok(key)
    })
    .await
}

/// `mail20261204`, or `mail20261204b` for a second change on the same day.
async fn free_selector(domain: &Domain) -> laravel::Result<Selector> {
    let base = format!("{}{}", dkim::DEFAULT_SELECTOR, laravel::now().format("%Y%m%d"));
    let taken: Vec<String> = DkimKey::query()
        .filter(DkimKey::domain_id.eq(domain.id))
        .get()
        .await?
        .into_iter()
        .map(|key| key.selector)
        .collect();
    let selector = std::iter::once(base.clone())
        .chain(('b'..='z').map(|suffix| format!("{base}{suffix}")))
        .find(|candidate| !taken.contains(candidate))
        .unwrap_or(base);
    Ok(selector.parse()?)
}

/// Drops a key that never signed anything.
pub async fn cancel(key: DkimKey, domain: &Domain, actor: &User) -> laravel::Result<()> {
    let remove = MailOp::RemoveDkimKey {
        domain: domain.name.parse()?,
        selector: key.selector.parse()?,
    };
    db::transaction(async |_tx| {
        key.delete().await?;
        MailServerJob::start(remove, actor).await?;
        Ok(())
    })
    .await
}

/// Steps 3–5, run by the scheduler and by "Recheck DNS": sign with every new key DNS now serves
/// everywhere, and remove old keys whose week is up. `only` limits it to one domain.
pub async fn advance(dns: &dyn Dns, only: Option<u64>) -> laravel::Result<()> {
    let mut publishing = DkimKey::query().filter(DkimKey::status.eq(DkimKeyStatus::Publishing));
    let mut retiring = DkimKey::query()
        .filter(DkimKey::status.eq(DkimKeyStatus::Retiring))
        .filter(DkimKey::retire_at.le(laravel::now()));
    if let Some(domain_id) = only {
        publishing = publishing.filter(DkimKey::domain_id.eq(domain_id));
        retiring = retiring.filter(DkimKey::domain_id.eq(domain_id));
    }

    for key in publishing.get().await? {
        let domain = Domain::find_or_fail(key.domain_id).await?;
        if visible_everywhere(dns, &domain.name.parse()?, &key.record(&domain)?).await {
            activate(key, &domain).await?;
        }
    }
    for key in retiring.get().await? {
        retire(key).await?;
    }
    Ok(())
}

async fn activate(mut key: DkimKey, domain: &Domain) -> laravel::Result<()> {
    let sign = MailOp::PutDkimKey {
        domain: domain.name.parse()?,
        selector: key.selector.parse()?,
        activate: true,
        private_key: None,
    };
    db::transaction(async |_tx| {
        let current = DkimKey::query()
            .filter(DkimKey::domain_id.eq(domain.id))
            .filter(DkimKey::status.eq(DkimKeyStatus::Active))
            .get()
            .await?;
        for mut old in current {
            update!(old {
                status: DkimKeyStatus::Retiring,
                retire_at: Some(laravel::now().plus(RETIRE_AFTER_DAYS.days()))
            })
            .await?;
        }
        update!(key {
            status: DkimKeyStatus::Active,
            activated_at: Some(laravel::now())
        })
        .await?;
        MailServerJob::start_scheduled(sign).await?;
        Ok(())
    })
    .await
}

async fn retire(mut key: DkimKey) -> laravel::Result<()> {
    let domain = Domain::find_or_fail(key.domain_id).await?;
    let remove = MailOp::RemoveDkimKey {
        domain: domain.name.parse()?,
        selector: key.selector.parse()?,
    };
    db::transaction(async |_tx| {
        // A retired key is never needed again, so its secret half is not kept either.
        update!(key {
            status: DkimKeyStatus::Retired,
            private_key: String::new()
        })
        .await?;
        MailServerJob::start_scheduled(remove).await?;
        Ok(())
    })
    .await
}
