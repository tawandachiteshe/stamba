use laravel::config::Section;
use laravel::prelude::*;
use serde::Serialize;

use crate::config::mailserver::MailServer;
use crate::dns::lookup::{Dns, PublicResolver, Question, Server};
use crate::dns::providers;
use crate::mailserver as ms;
use crate::models::{Domain, DomainPolicy, User};

#[laravel::query]
pub struct Lookup {
    #[default]
    name: String,
}

/// What the add-domain form shows under the name while it is typed.
#[derive(Debug, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Findings {
    Invalid,
    OnServer,
    /// DNS has never heard of the domain (NXDOMAIN).
    Unregistered,
    #[serde(rename_all = "camelCase")]
    Registered {
        dns_host: Option<String>,
        nameserver: Option<String>,
        mx: Vec<String>,
        mail_provider: Option<String>,
        mx_is_here: bool,
    },
}

pub async fn show(
    user: Authenticated<User>,
    Query(lookup): Query<Lookup>,
    dns: Inject<dyn Dns>,
    server: Section<MailServer>,
) -> laravel::Result<Json<Findings>> {
    user.authorize(DomainPolicy::create, ()).await?;
    let Ok(name) = lookup.name.trim().to_lowercase().parse::<ms::Domain>() else {
        return Ok(Json(Findings::Invalid));
    };
    if Domain::query().filter(Domain::name.eq(name.as_str())).exists().await? {
        return Ok(Json(Findings::OnServer));
    }
    let nameservers = dns.nameservers(&name).await?;
    if !nameservers.exists {
        return Ok(Json(Findings::Unregistered));
    }

    let mx = dns
        .query(&Server::Public(PublicResolver::Cloudflare), name.as_str(), Question::Mx)
        .await?;
    let hosts: Vec<String> = mx
        .iter()
        .filter_map(|value| value.split_whitespace().last())
        .map(str::to_owned)
        .collect();
    let mail_provider = providers::mail_provider(&hosts).map(str::to_owned);
    let mx: Vec<String> = hosts.iter().map(|host| host.trim_end_matches('.').to_owned()).collect();
    let mx_is_here = !mx.is_empty() && mx.iter().all(|host| host.eq_ignore_ascii_case(&server.hostname));

    Ok(Json(Findings::Registered {
        dns_host: providers::dns_host(&nameservers.hosts).map(str::to_owned),
        nameserver: nameservers
            .hosts
            .first()
            .map(|host| host.trim_end_matches('.').to_owned()),
        mx,
        mail_provider,
        mx_is_here,
    }))
}
