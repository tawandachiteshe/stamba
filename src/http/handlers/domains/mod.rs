pub mod dns_checks;
pub mod records;
pub mod verify;
pub mod zone_file;

use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::task;
use laravel::time::Timestamp;
use laravel::validation::invalid;
use serde::Serialize;

use crate::config::mailserver::MailServer;
use crate::dns::{self, DkimRecord, DnsRecord, Servers};
use crate::jobs::MailServerJob;
use crate::mailserver::dkim::{self, Selector};
use crate::mailserver::files::AliasSource;
use crate::mailserver::ops::MailOp;
use crate::mailserver::{self as ms, Address};
use crate::models::{DkimKey, DkimKeyStatus, DnsCheck, DnsCheckStatus, Domain, DomainPolicy, User};

/// Storage for a new domain's mailboxes together, until an admin changes it.
const DEFAULT_QUOTA_GB: i32 = 10;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DomainRow {
    name: String,
    owners: Vec<String>,
    quota_gb: i32,
    /// None until the first DNS check.
    dns: Option<DnsSummary>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DnsSummary {
    found: usize,
    total: usize,
    /// MX, SPF and DKIM are all found, so mail can flow.
    required_ok: bool,
    checked_at: Timestamp,
}

impl DnsSummary {
    fn of(checks: &[DnsCheck]) -> Option<Self> {
        let first = checks.first()?;
        let found = |check: &&DnsCheck| check.status == DnsCheckStatus::Found;
        Some(Self {
            found: checks.iter().filter(found).count(),
            total: checks.len(),
            required_ok: checks.iter().filter(|check| check.required).all(|check| found(&check)),
            checked_at: first.checked_at,
        })
    }
}

impl From<&Domain> for DomainRow {
    fn from(domain: &Domain) -> Self {
        Self {
            name: domain.name.clone(),
            owners: domain.owners.iter().map(|owner| owner.name.clone()).collect(),
            quota_gb: domain.quota_gb,
            dns: None,
        }
    }
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let domains = if user.is_admin() {
        Domain::query()
            .with(Domain::owners)
            .order_by(Domain::name.asc())
            .get()
            .await?
    } else {
        user.domains()
            .query()
            .with(Domain::owners)
            .order_by(Domain::name.asc())
            .get()
            .await?
    };
    let mut rows = Vec::with_capacity(domains.len());
    for domain in &domains {
        let mut row = DomainRow::from(domain);
        row.dns = DnsSummary::of(&DnsCheck::latest(domain.id).await?);
        rows.push(row);
    }

    Ok(inertia::render(
        "Domains/Index",
        props! { domains => rows, canCreate => user.is_admin() },
    ))
}

pub async fn create(user: Authenticated<User>) -> laravel::Result<Page> {
    user.authorize(DomainPolicy::create, ()).await?;

    Ok(inertia::render("Domains/Create", props! {}))
}

#[laravel::input]
#[validate(authorize(DomainPolicy::create))]
pub struct NewDomain {
    #[transform(lowercase)]
    #[validate(required, max_length(253))]
    name: String,
    #[transform(lowercase)]
    catch_all: Option<String>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<NewDomain>,
) -> laravel::Result<Redirect> {
    let Ok(name) = form.name.parse::<ms::Domain>() else {
        invalid!(name => "That is not a valid domain name. Use something like example.co.zw, without http:// or a path.");
    };
    if Domain::query().filter(Domain::name.eq(name.as_str())).exists().await? {
        invalid!(name => format!("{name} is already on this server."));
    }
    let catch_all = form.catch_all.as_deref().filter(|value| !value.is_empty());
    let catch_all = match catch_all.map(str::parse::<Address>) {
        None => None,
        Some(Ok(address)) => Some(address),
        Some(Err(_)) => invalid!(catch_all => "Enter a full email address, such as info@example.co.zw."),
    };

    // RSA generation takes about a second; keep it off the request threads.
    let pair = task::spawn_blocking(dkim::generate).await??;
    let selector = Selector::default();

    let domain = db::transaction(async |_tx| {
        let domain = create!(Domain {
            name: name.as_str(),
            catch_all: catch_all.as_ref().map(ToString::to_string),
            quota_gb: DEFAULT_QUOTA_GB,
            created_by: Some(user.id),
        })
        .await?;
        create!(DkimKey {
            domain_id: domain.id,
            selector: selector.as_str(),
            bits: i32::from(dkim::KEY_BITS),
            status: DkimKeyStatus::Active,
            public_key: pair.public_key.as_str(),
            private_key: pair.private_key.expose(),
            activated_at: Some(Timestamp::now()),
        })
        .await?;

        let install = MailOp::PutDkimKey {
            domain: name.clone(),
            selector: selector.clone(),
            activate: true,
            private_key: None,
        };
        MailServerJob::start(install, &user).await?;
        if let Some(target) = catch_all.clone() {
            let alias = MailOp::PutAlias {
                source: AliasSource::CatchAll(name.clone()),
                targets: vec![target],
            };
            MailServerJob::start(alias, &user).await?;
        }
        Ok(domain)
    })
    .await?;

    inertia::flash(
        "toast",
        format!("{} added. Its signing key is being installed.", domain.name),
    )?;

    Ok(redirect!(records::show, &domain))
}

pub async fn show(user: Authenticated<User>, domain: Domain) -> laravel::Result<Page> {
    user.authorize(DomainPolicy::view, &domain).await?;
    let domain = Domain::query().with(Domain::owners).find_or_fail(domain.id).await?;

    Ok(inertia::render(
        "Domains/Show",
        props! { domain => DomainRow::from(&domain) },
    ))
}

/// The records this domain should publish, with its active DKIM key if it has one.
async fn dns_records(domain: &Domain, server: &MailServer) -> laravel::Result<Vec<DnsRecord>> {
    let name: ms::Domain = domain.name.parse()?;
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

    Ok(dns::records(&name, &servers, dkim.as_ref()))
}
