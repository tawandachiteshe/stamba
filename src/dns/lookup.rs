//! Asking DNS servers what a domain has published. Behind the [`Dns`] contract so tests can swap
//! in a fake and never touch the network.

use std::net::IpAddr;
use std::time::Duration;

use async_trait::async_trait;
use hickory_resolver::config::{NameServerConfig, ResolverConfig, ResolverOpts};
use hickory_resolver::net::NetError;
use hickory_resolver::net::runtime::TokioRuntimeProvider;
use hickory_resolver::proto::rr::{Name, RData, RecordType};
use hickory_resolver::{Resolver, TokioResolver};
use laravel::container::singleton;

use crate::mailserver::Domain;

/// Long enough for a slow nameserver abroad, short enough that "Check now" feels quick.
const QUERY_TIMEOUT: Duration = Duration::from_secs(3);
/// The first few nameservers are enough; zones list four or more and they all hold the same data.
const MAX_NAMESERVERS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Question {
    Mx,
    Txt,
    Cname,
    Srv,
    A,
}

impl From<Question> for RecordType {
    fn from(question: Question) -> Self {
        match question {
            Question::Mx => Self::MX,
            Question::Txt => Self::TXT,
            Question::Cname => Self::CNAME,
            Question::Srv => Self::SRV,
            Question::A => Self::A,
        }
    }
}

/// The public resolvers the verify step asks besides the domain's own nameservers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublicResolver {
    Cloudflare,
    Google,
}

impl PublicResolver {
    pub const ALL: [Self; 2] = [Self::Cloudflare, Self::Google];

    #[must_use]
    pub fn address(self) -> IpAddr {
        match self {
            Self::Cloudflare => IpAddr::from([1, 1, 1, 1]),
            Self::Google => IpAddr::from([8, 8, 8, 8]),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Server {
    /// The domain's own nameservers: they see a new record the moment it is saved.
    Authoritative(Vec<IpAddr>),
    Public(PublicResolver),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Nameservers {
    /// False when DNS says the domain does not exist (NXDOMAIN).
    pub exists: bool,
    /// Host names, lower case with the trailing dot, such as `elsa.ns.cloudflare.com.`.
    pub hosts: Vec<String>,
    pub addresses: Vec<IpAddr>,
}

#[derive(Debug, thiserror::Error)]
#[error("dns lookup failed: {0}")]
pub struct LookupError(#[from] NetError);

#[async_trait]
pub trait Dns: Send + Sync {
    async fn nameservers(&self, domain: &Domain) -> Result<Nameservers, LookupError>;

    /// Answers of the asked type as zone-file values (`10 mail.example.com.`, joined TXT text);
    /// empty when the name has none.
    async fn query(&self, server: &Server, name: &str, question: Question) -> Result<Vec<String>, LookupError>;
}

/// Asks real DNS servers. A resolver is built per question: no cache, so every check is fresh.
#[derive(Debug, Default)]
pub struct LiveDns;

#[singleton(as = dyn Dns)]
async fn live_dns() -> laravel::Result<LiveDns> {
    Ok(LiveDns)
}

impl LiveDns {
    fn resolver(addresses: &[IpAddr]) -> TokioResolver {
        let config =
            ResolverConfig::from_name_servers(addresses.iter().copied().map(NameServerConfig::udp_and_tcp).collect());
        let mut options = ResolverOpts::default();
        options.timeout = QUERY_TIMEOUT;
        options.attempts = 1;
        options.cache_size = 0;
        Resolver::builder_with_config(config, TokioRuntimeProvider::default())
            .with_options(options)
            .build()
            .expect("a resolver from fixed settings always builds")
    }

    fn public() -> TokioResolver {
        Self::resolver(&PublicResolver::ALL.map(PublicResolver::address))
    }
}

#[async_trait]
impl Dns for LiveDns {
    async fn nameservers(&self, domain: &Domain) -> Result<Nameservers, LookupError> {
        let resolver = Self::public();
        let lookup = match resolver.lookup(domain.as_str(), RecordType::NS).await {
            Ok(lookup) => lookup,
            Err(error) if error.is_nx_domain() => return Ok(Nameservers::default()),
            Err(error) if error.is_no_records_found() => {
                return Ok(Nameservers {
                    exists: true,
                    ..Nameservers::default()
                });
            }
            Err(error) => return Err(error.into()),
        };
        let hosts: Vec<String> = lookup
            .answers()
            .iter()
            .filter_map(|record| match &record.data {
                RData::NS(ns) => Some(fqdn(&ns.0)),
                _ => None,
            })
            .collect();
        let mut addresses = Vec::new();
        for host in hosts.iter().take(MAX_NAMESERVERS) {
            if let Ok(ips) = resolver.lookup_ip(host.as_str()).await {
                addresses.extend(ips.iter());
            }
        }

        Ok(Nameservers {
            exists: true,
            hosts,
            addresses,
        })
    }

    async fn query(&self, server: &Server, name: &str, question: Question) -> Result<Vec<String>, LookupError> {
        let resolver = match server {
            Server::Authoritative(addresses) => Self::resolver(addresses),
            Server::Public(public) => Self::resolver(&[public.address()]),
        };
        let kind = RecordType::from(question);
        // Fully qualified, so the resolver never appends a search domain.
        let name = if name.ends_with('.') {
            name.to_owned()
        } else {
            format!("{name}.")
        };
        match resolver.lookup(name, kind).await {
            Ok(lookup) => Ok(lookup
                .answers()
                .iter()
                .filter(|record| record.record_type() == kind)
                .filter_map(|record| render(&record.data))
                .collect()),
            Err(error) if error.is_nx_domain() || error.is_no_records_found() => Ok(Vec::new()),
            Err(error) => Err(error.into()),
        }
    }
}

fn render(data: &RData) -> Option<String> {
    match data {
        RData::MX(mx) => Some(format!("{} {}", mx.preference, fqdn(&mx.exchange))),
        RData::TXT(txt) => Some(txt.txt_data.iter().map(|part| String::from_utf8_lossy(part)).collect()),
        RData::CNAME(cname) => Some(fqdn(&cname.0)),
        RData::SRV(srv) => Some(format!(
            "{} {} {} {}",
            srv.priority,
            srv.weight,
            srv.port,
            fqdn(&srv.target)
        )),
        RData::A(a) => Some(a.0.to_string()),
        _ => None,
    }
}

fn fqdn(name: &Name) -> String {
    let mut text = name.to_lowercase().to_ascii();
    if !text.ends_with('.') {
        text.push('.');
    }
    text
}
