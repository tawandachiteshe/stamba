#![allow(dead_code, reason = "each test file uses part of the support code")]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::IpAddr;
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use app::dns::lookup::{Dns, LookupError, Nameservers, Question, Server};
use app::dns::web::{Reply, Web};
use app::mailserver::Domain as DomainName;
use async_trait::async_trait;
use laravel::testing::prelude::*;

/// A zone held in memory. With `public_behind`, the public resolvers have not caught up yet.
#[derive(Default)]
pub struct FakeDns {
    records: Mutex<HashMap<(String, Question), Vec<String>>>,
    pages: Mutex<HashMap<String, Reply>>,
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

/// Also stands in for the web, so a check that asks it never leaves the test: every address
/// answers nothing unless the test serves a reply there.
#[async_trait]
impl Web for FakeDns {
    async fn fetch(&self, url: &str, _post: Option<&str>) -> Option<Reply> {
        self.pages
            .lock()
            .unwrap()
            .get(url.split('?').next().unwrap_or(url))
            .cloned()
    }
}

impl FakeDns {
    /// What `url` (without its query) answers.
    pub fn serve(&self, url: &str, reply: Reply) {
        self.pages.lock().unwrap().insert(url.to_owned(), reply);
    }
}

pub fn swap_dns(app: &Application, dns: FakeDns) -> Arc<FakeDns> {
    let dns = Arc::new(dns);
    app.swap_as(Arc::clone(&dns) as Arc<dyn Dns>);
    app.swap_as(Arc::clone(&dns) as Arc<dyn Web>);
    dns
}

/// A mail server on a free local port that takes one SMTP conversation at a time, accepts
/// everything, and appends what it was sent to `log`.
pub fn fake_smtp(log: std::path::PathBuf) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut seen = String::new();
            stream.write_all(b"220 fake ESMTP\r\n").unwrap();
            let mut line = String::new();
            let mut in_data = false;
            while reader.read_line(&mut line).unwrap_or(0) > 0 {
                seen.push_str(&line);
                let command = line.trim_end().to_ascii_uppercase();
                let reply: &[u8] = if in_data {
                    if command == "." {
                        in_data = false;
                        b"250 2.0.0 Ok: queued as 5B1C3D4E5F\r\n"
                    } else {
                        b""
                    }
                } else if command.starts_with("EHLO") {
                    b"250-fake\r\n250-AUTH PLAIN LOGIN\r\n250 8BITMIME\r\n"
                } else if command.starts_with("AUTH") {
                    b"235 2.7.0 Authentication successful\r\n"
                } else if command == "DATA" {
                    in_data = true;
                    b"354 End data with <CR><LF>.<CR><LF>\r\n"
                } else if command == "QUIT" {
                    // Log before saying goodbye: the sender returns on this reply, and a test
                    // reads the log straight after.
                    append(&log, &std::mem::take(&mut seen));
                    let _ = stream.write_all(b"221 2.0.0 Bye\r\n");
                    break;
                } else {
                    b"250 2.0.0 Ok\r\n"
                };
                if !reply.is_empty() {
                    stream.write_all(reply).unwrap();
                }
                line.clear();
            }
            append(&log, &seen);
        }
    });
    port
}

fn append(log: &std::path::Path, text: &str) {
    if text.is_empty() {
        return;
    }
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(log).unwrap();
    file.write_all(text.as_bytes()).unwrap();
}
