use laravel::config::Section;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::config::mailserver::MailServer;
use crate::models::{Domain, DomainPolicy, User};

/// Shown to admins only: owners see no server details (HANDOFF §6).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReverseDns {
    public_ip: Option<String>,
    hostname: String,
    provider: Option<String>,
}

pub async fn show(user: Authenticated<User>, domain: Domain, server: Section<MailServer>) -> laravel::Result<Page> {
    user.authorize(DomainPolicy::view, &domain).await?;
    let records = crate::dns::expected_records(&domain, &server).await?;
    let reverse_dns = user.is_admin().then(|| ReverseDns {
        public_ip: server.public_ip.clone(),
        hostname: server.hostname.clone(),
        provider: server.provider.clone(),
    });

    Ok(inertia::render(
        "Domains/Records",
        props! { domain => domain.name, records, reverseDns => reverse_dns },
    ))
}
