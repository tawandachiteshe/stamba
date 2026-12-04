#![allow(dead_code, reason = "each test file uses part of the support code")]

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use app::dns::lookup::{Dns, LookupError, Nameservers, Question, Server};
use app::mailserver::Domain as DomainName;
use async_trait::async_trait;
use laravel::testing::prelude::*;

/// A zone held in memory. With `public_behind`, the public resolvers have not caught up yet.
#[derive(Default)]
pub struct FakeDns {
    records: Mutex<HashMap<(String, Question), Vec<String>>>,
    public_behind: bool,
}

impl FakeDns {
    /// The domain's own nameservers answer; 1.1.1.1 and 8.8.8.8 have not caught up yet.
    pub fn lagging() -> Self {
        Self {
            public_behind: true,
            ..Self::default()
        }
    }

    pub fn publish(&self, name: &str, question: Question, values: &[&str]) {
        let values = values.iter().map(|value| (*value).to_owned()).collect();
        self.records.lock().unwrap().insert((name.to_owned(), question), values);
    }
}

#[async_trait]
impl Dns for FakeDns {
    async fn nameservers(&self, _domain: &DomainName) -> Result<Nameservers, LookupError> {
        Ok(Nameservers {
            exists: true,
            hosts: vec!["elsa.ns.cloudflare.com.".to_owned()],
            addresses: vec![IpAddr::from([172, 64, 32, 1])],
        })
    }

    async fn query(&self, server: &Server, name: &str, question: Question) -> Result<Vec<String>, LookupError> {
        if self.public_behind && matches!(server, Server::Public(_)) {
            return Ok(Vec::new());
        }
        Ok(self
            .records
            .lock()
            .unwrap()
            .get(&(name.to_owned(), question))
            .cloned()
            .unwrap_or_default())
    }
}

pub fn swap_dns(app: &Application, dns: FakeDns) -> Arc<FakeDns> {
    let dns = Arc::new(dns);
    app.swap_as(Arc::clone(&dns) as Arc<dyn Dns>);
    dns
}
