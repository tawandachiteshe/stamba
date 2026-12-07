//! Comparing what DNS answers with the records a domain should publish.

use futures_util::future::join_all;

use super::lookup::{Dns, LookupError, Nameservers, PublicResolver, Question, Server};
use super::web::Web;
use super::{DnsRecord, Purpose, RecordType};
use crate::mailserver::Domain;
use crate::models::DnsCheckStatus;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub status: DnsCheckStatus,
    /// What DNS answered, for showing next to what was expected.
    pub found: Option<String>,
    pub hint: Option<String>,
}

impl Verdict {
    fn found(found: String) -> Self {
        Self {
            status: DnsCheckStatus::Found,
            found: Some(found),
            hint: None,
        }
    }

    fn pending() -> Self {
        Self {
            status: DnsCheckStatus::Pending,
            found: None,
            hint: None,
        }
    }

    fn mismatch(found: String, hint: String) -> Self {
        Self {
            status: DnsCheckStatus::Mismatch,
            found: Some(found),
            hint: Some(hint),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answers {
    pub values: Vec<String>,
    /// Addresses at a name expected to be a CNAME: a sign of a proxy or a plain A record.
    pub addresses: Vec<String>,
}

#[derive(Debug)]
pub struct Report {
    pub nameservers: Nameservers,
    pub results: Vec<(DnsRecord, Verdict)>,
}

/// Asks the domain's own nameservers first: they see a record the moment it is saved. A record
/// they have counts as found; the public resolvers are then asked only to warn about stale caches.
/// Calendar and mail-setup records DNS can't confirm are then tried as apps would, on the web.
pub async fn check(dns: &dyn Dns, web: &dyn Web, domain: &Domain, records: Vec<DnsRecord>) -> Report {
    let nameservers = dns.nameservers(domain).await.unwrap_or_else(|error| {
        tracing::warn!(%error, %domain, "nameserver lookup failed");
        Nameservers {
            exists: true,
            ..Nameservers::default()
        }
    });
    let primary = if nameservers.addresses.is_empty() {
        Server::Public(PublicResolver::Cloudflare)
    } else {
        Server::Authoritative(nameservers.addresses.clone())
    };
    let results = join_all(records.into_iter().map(|record| async {
        let verdict = check_record(dns, &primary, &record).await;
        let verdict = if verdict.status == DnsCheckStatus::Found {
            verdict
        } else {
            ask_the_web(web, &record, verdict).await
        };
        (record, verdict)
    }))
    .await;

    Report { nameservers, results }
}

/// True when the domain's own nameservers and both public resolvers all serve the record as
/// expected. A new DKIM key signs only after this, so no receiver looks it up and misses.
pub async fn visible_everywhere(dns: &dyn Dns, domain: &Domain, record: &DnsRecord) -> bool {
    let mut servers: Vec<Server> = PublicResolver::ALL.into_iter().map(Server::Public).collect();
    match dns.nameservers(domain).await {
        Ok(nameservers) if !nameservers.addresses.is_empty() => {
            servers.push(Server::Authoritative(nameservers.addresses));
        }
        Ok(_) => {}
        Err(error) => {
            tracing::warn!(%error, %domain, "nameserver lookup failed");
            return false;
        }
    }
    for server in &servers {
        let seen = ask(dns, server, record)
            .await
            .is_ok_and(|answers| judge(record, &answers).status == DnsCheckStatus::Found);
        if !seen {
            return false;
        }
    }
    true
}

async fn check_record(dns: &dyn Dns, primary: &Server, record: &DnsRecord) -> Verdict {
    let fallback = Server::Public(PublicResolver::Cloudflare);
    let answers = match ask(dns, primary, record).await {
        Ok(answers) => answers,
        Err(_) if *primary != fallback => match ask(dns, &fallback, record).await {
            Ok(answers) => answers,
            Err(error) => return unanswered(&error),
        },
        Err(error) => return unanswered(&error),
    };
    let mut verdict = judge(record, &answers);

    if verdict.status == DnsCheckStatus::Found && matches!(primary, Server::Authoritative(_)) {
        let mut behind = Vec::new();
        for public in PublicResolver::ALL {
            let seen = ask(dns, &Server::Public(public), record)
                .await
                .is_ok_and(|answers| judge(record, &answers).status == DnsCheckStatus::Found);
            if !seen {
                behind.push(public.address().to_string());
            }
        }
        if !behind.is_empty() {
            verdict.hint = Some(format!(
                "Your DNS host has it, but {} still {} the old answer. That clears on its own within the record's TTL, at most an hour.",
                behind.join(" and "),
                if behind.len() == 1 { "shows" } else { "show" }
            ));
        }
    }
    verdict
}

/// Where DNS doesn't show it, whether apps still get what this record is for: the calendar
/// server through `/.well-known/` (what Cloudflare users have instead of SRV records), or mail
/// settings from an `autoconfig`/`autodiscover` name behind a proxy.
async fn ask_the_web(web: &dyn Web, record: &DnsRecord, verdict: Verdict) -> Verdict {
    match record.purpose {
        Purpose::Caldav | Purpose::Carddav => {
            let domain = record.fqdn.split_once("._tcp.").map_or("", |(_, domain)| domain);
            let path = if record.purpose == Purpose::Carddav {
                "carddav"
            } else {
                "caldav"
            };
            let url = format!("https://{domain}/.well-known/{path}");
            let dav = last_word(&record.value);
            let dav = dav.trim_end_matches('.');
            match web.fetch(&url, None).await {
                Some(reply) if (300..400).contains(&reply.status) => match reply.location {
                    Some(location) if host_of(&location) == dav => Verdict::found(format!("{url} → {location}")),
                    _ => verdict,
                },
                _ => verdict,
            }
        }
        Purpose::Autoconfig | Purpose::Autodiscover => {
            let domain = record.fqdn.split_once('.').map_or("", |(_, domain)| domain);
            let probe = format!("postmaster@{domain}");
            let (reply, marker) = if record.purpose == Purpose::Autoconfig {
                let url = format!("https://{}/mail/config-v1.1.xml?emailaddress={probe}", record.fqdn);
                (web.fetch(&url, None).await, "<clientConfig")
            } else {
                let url = format!("https://{}/autodiscover/autodiscover.xml", record.fqdn);
                let body = format!(
                    r#"<?xml version="1.0" encoding="utf-8"?><Autodiscover xmlns="http://schemas.microsoft.com/exchange/autodiscover/outlook/requestschema/2006"><Request><EMailAddress>{probe}</EMailAddress><AcceptableResponseSchema>http://schemas.microsoft.com/exchange/autodiscover/outlook/responseschema/2006a</AcceptableResponseSchema></Request></Autodiscover>"#
                );
                (web.fetch(&url, Some(&body)).await, "<Autodiscover")
            };
            let answers = reply.is_some_and(|reply| (200..300).contains(&reply.status) && reply.body.contains(marker));
            match (answers, verdict.found.clone()) {
                (true, Some(found)) => Verdict::found(format!("{found}, answering with this server's settings")),
                (true, None) => Verdict::found("Answering with this server's settings".to_owned()),
                (false, _) => verdict,
            }
        }
        _ => verdict,
    }
}

/// `dav.example.com` from `https://dav.example.com:443/path`, lower-cased.
fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    host.split(':').next().unwrap_or_default().to_ascii_lowercase()
}

fn unanswered(error: &LookupError) -> Verdict {
    tracing::warn!(%error, "dns check got no answer");
    Verdict {
        hint: Some("The DNS servers didn't answer in time. It will be checked again.".to_owned()),
        ..Verdict::pending()
    }
}

async fn ask(dns: &dyn Dns, server: &Server, record: &DnsRecord) -> Result<Answers, LookupError> {
    let question = match record.kind {
        RecordType::Mx => Question::Mx,
        RecordType::Txt => Question::Txt,
        RecordType::Cname => Question::Cname,
        RecordType::Srv => Question::Srv,
    };
    let values = dns.query(server, &record.fqdn, question).await?;
    let addresses = if record.kind == RecordType::Cname && values.is_empty() {
        dns.query(server, &record.fqdn, Question::A).await?
    } else {
        Vec::new()
    };

    Ok(Answers { values, addresses })
}

#[must_use]
pub fn judge(record: &DnsRecord, answers: &Answers) -> Verdict {
    match record.purpose {
        Purpose::Mx => mx(record, &answers.values),
        Purpose::Spf => spf(&answers.values),
        Purpose::Dkim => dkim(record, &answers.values),
        Purpose::Dmarc => dmarc(record, &answers.values),
        Purpose::Autoconfig | Purpose::Autodiscover => cname(record, answers),
        Purpose::Caldav | Purpose::Carddav => srv(record, &answers.values),
    }
}

fn last_word(value: &str) -> String {
    value.split_whitespace().last().unwrap_or_default().to_ascii_lowercase()
}

fn mx(record: &DnsRecord, values: &[String]) -> Verdict {
    if values.is_empty() {
        return Verdict::pending();
    }
    let ours = last_word(&record.value);
    let others: Vec<String> = values
        .iter()
        .map(|value| last_word(value))
        .filter(|host| *host != ours)
        .collect();
    let found = values.join(", ");
    if others.is_empty() {
        return Verdict::found(found);
    }
    let elsewhere = match super::providers::mail_provider(&others) {
        Some(provider) => format!("{} ({provider})", others.join(", ")),
        None => others.join(", "),
    };
    if values.len() > others.len() {
        Verdict::mismatch(
            found,
            format!(
                "Mail also goes to {elsewhere}. Remove those MX records, or some mail lands there instead of here."
            ),
        )
    } else {
        Verdict::mismatch(
            found,
            format!("Mail for this domain still goes to {elsewhere}. Replace that MX record with this one."),
        )
    }
}

fn spf(values: &[String]) -> Verdict {
    let records: Vec<&String> = values
        .iter()
        .filter(|value| value.to_ascii_lowercase().starts_with("v=spf1"))
        .collect();
    match records.as_slice() {
        [] => Verdict::pending(),
        [one] => {
            let lists_us = one
                .split_whitespace()
                .any(|term| matches!(term.to_ascii_lowercase().as_str(), "mx" | "+mx"));
            if lists_us {
                Verdict::found((*one).clone())
            } else {
                Verdict::mismatch(
                    (*one).clone(),
                    "This SPF record doesn't list this server, so receivers may reject its mail. Add mx before the -all at the end.".to_owned(),
                )
            }
        }
        many => Verdict::mismatch(
            many.iter().map(|value| value.as_str()).collect::<Vec<_>>().join(" | "),
            format!(
                "There are {} SPF records. Receivers ignore all of them when there is more than one: merge them into one.",
                many.len()
            ),
        ),
    }
}

/// The `p=` tag of a DKIM record, without the spaces some DNS hosts put between chunks.
fn dkim_key(value: &str) -> Option<String> {
    value
        .split(';')
        .find_map(|tag| tag.trim().strip_prefix("p="))
        .map(|key| key.chars().filter(|c| !c.is_whitespace() && *c != '"').collect())
}

fn dkim(record: &DnsRecord, values: &[String]) -> Verdict {
    let expected = dkim_key(&record.value).unwrap_or_default();
    let Some((value, key)) = values.iter().find_map(|value| dkim_key(value).map(|key| (value, key))) else {
        return Verdict::pending();
    };
    if key == expected {
        Verdict::found(value.clone())
    } else if key.is_empty() {
        Verdict::mismatch(
            value.clone(),
            "The key in this record is empty, which means \"revoked\". Replace it with the value above.".to_owned(),
        )
    } else if expected.starts_with(&key) {
        Verdict::mismatch(
            value.clone(),
            format!(
                "Only part of the key was saved ({} of {} characters). Paste the whole value again; some DNS hosts cut long values.",
                key.len(),
                expected.len()
            ),
        )
    } else {
        Verdict::mismatch(
            value.clone(),
            "This is a different key, perhaps from an earlier mail server. Replace it with the value above.".to_owned(),
        )
    }
}

fn dmarc(record: &DnsRecord, values: &[String]) -> Verdict {
    let records: Vec<&String> = values
        .iter()
        .filter(|value| value.to_ascii_lowercase().starts_with("v=dmarc1"))
        .collect();
    let domain = record.fqdn.trim_start_matches("_dmarc.");
    match records.as_slice() {
        [] => Verdict::pending(),
        [one] if one.contains(&format!("{domain}.{domain}")) => Verdict::mismatch(
            (*one).clone(),
            format!("The report address ends in {domain} twice. Remove the second {domain}."),
        ),
        [one] if !one.split(';').any(|tag| tag.trim().starts_with("p=")) => Verdict::mismatch(
            (*one).clone(),
            "This DMARC record has no policy (p=), so receivers ignore it. Use the value above.".to_owned(),
        ),
        [one] => Verdict::found((*one).clone()),
        many => Verdict::mismatch(
            many.iter().map(|value| value.as_str()).collect::<Vec<_>>().join(" | "),
            "There is more than one DMARC record, so receivers ignore them all. Keep only one.".to_owned(),
        ),
    }
}

fn cname(record: &DnsRecord, answers: &Answers) -> Verdict {
    let expected = record.value.to_ascii_lowercase();
    if let Some(target) = answers.values.first() {
        return if *target == expected {
            Verdict::found(target.clone())
        } else {
            Verdict::mismatch(
                target.clone(),
                format!("This name points to {target}. Change the target to {expected}."),
            )
        };
    }
    if answers.addresses.is_empty() {
        return Verdict::pending();
    }
    Verdict::mismatch(
        format!("{} (an address, not a name)", answers.addresses.join(", ")),
        format!(
            "This name points straight at an address instead of {expected}, and mail apps get no settings there. Point it at {expected}. If it is proxied (Cloudflare's orange cloud), the proxy must reach this dashboard: add the name to its web service (in Dokploy, Domains)."
        ),
    )
}

fn srv(record: &DnsRecord, values: &[String]) -> Verdict {
    if values.is_empty() {
        return Verdict::pending();
    }
    let port_and_target = |value: &str| {
        let words: Vec<String> = value.split_whitespace().map(str::to_ascii_lowercase).collect();
        words.get(2..4).map(<[String]>::to_vec)
    };
    let expected = port_and_target(&record.value);
    let found = values.join(", ");
    if values.iter().any(|value| port_and_target(value) == expected) {
        return Verdict::found(found);
    }
    if values
        .iter()
        .any(|value| last_word(value).starts_with(CLOUDFLARE_SRV_TARGET))
    {
        let dav = last_word(&record.value);
        let dav = dav.trim_end_matches('.');
        let domain = record.fqdn.split_once("._tcp.").map_or("", |(_, domain)| domain);
        let path = if record.purpose == Purpose::Carddav {
            "carddav"
        } else {
            "caldav"
        };
        return Verdict::mismatch(
            found,
            format!(
                "Cloudflare replaced the target because {dav} is proxied (orange cloud), and apps can't follow it. Delete this record and redirect https://{domain}/.well-known/{path} to https://{dav}/ instead (Cloudflare: Rules › Redirect Rules): apps look there too."
            ),
        );
    }
    Verdict::mismatch(
        found,
        "Apps would look in the wrong place. Use the value above.".to_owned(),
    )
}

/// What Cloudflare puts in an SRV record's target when the target is proxied. It doesn't resolve.
const CLOUDFLARE_SRV_TARGET: &str = "_dc-srv.";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dns::{DkimRecord, Servers, records};
    use crate::mailserver::dkim::Selector;

    const KEY: &str = "MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAx1";

    fn record(purpose: Purpose) -> DnsRecord {
        let domain: Domain = "kopje-dental.co.zw".parse().unwrap();
        let selector = Selector::default();
        let dkim = DkimRecord {
            selector: &selector,
            public_key: KEY,
        };
        let servers = Servers {
            mail: "mail.chiteshe.co.zw",
            dav: Some("dav.chiteshe.co.zw"),
        };
        records(&domain, &servers, Some(&dkim))
            .into_iter()
            .find(|r| r.purpose == purpose)
            .unwrap()
    }

    fn values(values: &[&str]) -> Answers {
        Answers {
            values: values.iter().map(|v| (*v).to_owned()).collect(),
            addresses: Vec::new(),
        }
    }

    fn status(purpose: Purpose, answers: &Answers) -> DnsCheckStatus {
        judge(&record(purpose), answers).status
    }

    #[test]
    fn nothing_published_is_pending() {
        for purpose in [
            Purpose::Mx,
            Purpose::Spf,
            Purpose::Dkim,
            Purpose::Dmarc,
            Purpose::Autoconfig,
            Purpose::Caldav,
        ] {
            assert_eq!(
                status(purpose, &Answers::default()),
                DnsCheckStatus::Pending,
                "{purpose:?}"
            );
        }
    }

    #[test]
    fn mx_must_point_only_here() {
        assert_eq!(
            status(Purpose::Mx, &values(&["20 mail.chiteshe.co.zw."])),
            DnsCheckStatus::Found
        );

        let google = judge(&record(Purpose::Mx), &values(&["1 aspmx.l.google.com."]));
        assert_eq!(google.status, DnsCheckStatus::Mismatch);
        assert!(
            google
                .hint
                .unwrap()
                .contains("still goes to aspmx.l.google.com. (Google Workspace)")
        );

        let both = judge(
            &record(Purpose::Mx),
            &values(&["10 mail.chiteshe.co.zw.", "1 aspmx.l.google.com."]),
        );
        assert!(both.hint.unwrap().starts_with("Mail also goes to"));
    }

    #[test]
    fn spf_must_be_single_and_list_mx() {
        let site_verification = "google-site-verification=abc";
        assert_eq!(
            status(Purpose::Spf, &values(&[site_verification, "v=spf1 mx -all"])),
            DnsCheckStatus::Found
        );
        assert_eq!(
            status(Purpose::Spf, &values(&["v=spf1 mx include:_spf.google.com ~all"])),
            DnsCheckStatus::Found
        );
        assert_eq!(
            status(Purpose::Spf, &values(&["v=spf1 include:_spf.google.com ~all"])),
            DnsCheckStatus::Mismatch
        );
        assert_eq!(
            status(Purpose::Spf, &values(&["v=spf1 mx -all", "v=spf1 a -all"])),
            DnsCheckStatus::Mismatch
        );
    }

    #[test]
    fn dkim_compares_the_key() {
        let ours = format!("v=DKIM1; h=sha256; k=rsa; p={KEY}");
        assert_eq!(status(Purpose::Dkim, &values(&[&ours])), DnsCheckStatus::Found);

        let cut = judge(&record(Purpose::Dkim), &values(&["v=DKIM1; k=rsa; p=MIIBIjANBgkq"]));
        assert!(cut.hint.unwrap().starts_with("Only part of the key was saved (12 of"));

        assert_eq!(
            status(Purpose::Dkim, &values(&["v=DKIM1; p=OTHERKEY"])),
            DnsCheckStatus::Mismatch
        );
    }

    #[test]
    fn dmarc_catches_the_doubled_domain() {
        assert_eq!(
            status(Purpose::Dmarc, &values(&["v=DMARC1; p=quarantine"])),
            DnsCheckStatus::Found
        );

        let doubled = judge(
            &record(Purpose::Dmarc),
            &values(&["v=DMARC1; p=none; rua=mailto:postmaster@kopje-dental.co.zw.kopje-dental.co.zw"]),
        );
        assert_eq!(doubled.status, DnsCheckStatus::Mismatch);
        assert!(doubled.hint.unwrap().contains("ends in kopje-dental.co.zw twice"));
    }

    #[test]
    fn a_proxied_cname_is_explained() {
        assert_eq!(
            status(Purpose::Autoconfig, &values(&["mail.chiteshe.co.zw."])),
            DnsCheckStatus::Found
        );

        let proxied = Answers {
            values: Vec::new(),
            addresses: vec!["104.21.48.11".into()],
        };
        let verdict = judge(&record(Purpose::Autoconfig), &proxied);
        assert_eq!(verdict.found.as_deref(), Some("104.21.48.11 (an address, not a name)"));
        assert!(verdict.hint.unwrap().contains("orange cloud"));
    }

    #[test]
    fn a_target_cloudflare_rewrote_says_why_and_what_works_instead() {
        let verdict = judge(
            &record(Purpose::Carddav),
            &values(&["0 1 443 _dc-srv.880c3b48f8b7._carddavs._tcp.kopje-dental.co.zw."]),
        );
        assert_eq!(verdict.status, DnsCheckStatus::Mismatch);
        let hint = verdict.hint.unwrap();
        assert!(hint.contains("proxied"), "{hint}");
        assert!(
            hint.contains("https://kopje-dental.co.zw/.well-known/carddav"),
            "{hint}"
        );
    }

    #[test]
    fn srv_needs_port_and_target() {
        assert_eq!(
            status(Purpose::Caldav, &values(&["10 5 443 dav.chiteshe.co.zw."])),
            DnsCheckStatus::Found
        );
        assert_eq!(
            status(Purpose::Caldav, &values(&["0 1 8443 dav.chiteshe.co.zw."])),
            DnsCheckStatus::Mismatch
        );
    }
}
