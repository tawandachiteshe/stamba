//! Mail app setup without typing a server: Thunderbird and most Android and Linux apps fetch
//! `autoconfig.<domain>/mail/config-v1.1.xml`, Outlook posts to
//! `autodiscover.<domain>/autodiscover/autodiscover.xml`. Each domain's `autoconfig` and
//! `autodiscover` names point here (its DNS records page lists them). Both answers give IMAP and
//! SMTP on the mail server with the full email address as the username.

use laravel::config::Section;
use laravel::prelude::*;

use crate::config::mailserver::MailServer;
use crate::models::Domain;

/// IMAP over TLS; DMS publishes it on every install.
const IMAP_PORT: u16 = 993;
/// Mail apps submit on 587 with STARTTLS. `MAILSERVER_SUBMISSION_PORT` is where the dashboard
/// itself reaches DMS, which may differ (the lab), so it isn't used here.
const SUBMISSION_PORT: u16 = 587;

#[laravel::query]
pub struct Lookup {
    /// Thunderbird sends the address being set up.
    emailaddress: Option<String>,
}

/// Thunderbird's format (<https://wiki.mozilla.org/Thunderbird:Autoconfiguration:ConfigFileFormat>).
pub async fn show(
    Query(lookup): Query<Lookup>,
    server: Section<MailServer>,
    request: Request,
) -> laravel::Result<Response> {
    let domain = managed_domain(&request.host(), lookup.emailaddress.as_deref()).await?;
    let host = &server.hostname;
    let name = &domain.name;
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<clientConfig version="1.1">
  <emailProvider id="{name}">
    <domain>{name}</domain>
    <displayName>{name}</displayName>
    <displayShortName>{name}</displayShortName>
    <incomingServer type="imap">
      <hostname>{host}</hostname>
      <port>{IMAP_PORT}</port>
      <socketType>SSL</socketType>
      <username>%EMAILADDRESS%</username>
      <authentication>password-cleartext</authentication>
    </incomingServer>
    <outgoingServer type="smtp">
      <hostname>{host}</hostname>
      <port>{SUBMISSION_PORT}</port>
      <socketType>STARTTLS</socketType>
      <username>%EMAILADDRESS%</username>
      <authentication>password-cleartext</authentication>
    </outgoingServer>
  </emailProvider>
</clientConfig>
"#
    );
    Ok(xml.with_header("content-type", "application/xml; charset=utf-8"))
}

/// Outlook's "POX" autodiscover. Without a `LoginName`, Outlook signs in with the email address,
/// so the request body (which only repeats that address) isn't needed.
pub async fn store(server: Section<MailServer>, request: Request) -> laravel::Result<Response> {
    managed_domain(&request.host(), None).await?;
    let host = &server.hostname;
    let xml = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<Autodiscover xmlns="http://schemas.microsoft.com/exchange/autodiscover/responseschema/2006">
  <Response xmlns="http://schemas.microsoft.com/exchange/autodiscover/outlook/responseschema/2006a">
    <Account>
      <AccountType>email</AccountType>
      <Action>settings</Action>
      <Protocol>
        <Type>IMAP</Type>
        <Server>{host}</Server>
        <Port>{IMAP_PORT}</Port>
        <SPA>off</SPA>
        <SSL>on</SSL>
        <AuthRequired>on</AuthRequired>
      </Protocol>
      <Protocol>
        <Type>SMTP</Type>
        <Server>{host}</Server>
        <Port>{SUBMISSION_PORT}</Port>
        <SPA>off</SPA>
        <Encryption>TLS</Encryption>
        <AuthRequired>on</AuthRequired>
        <UsePOPAuth>on</UsePOPAuth>
      </Protocol>
    </Account>
  </Response>
</Autodiscover>
"#
    );
    Ok(xml.with_header("content-type", "application/xml; charset=utf-8"))
}

/// The domain being set up, from the `autoconfig.`/`autodiscover.` host or else the address.
/// Only domains this dashboard manages get an answer; anything else is a 404.
async fn managed_domain(host: &str, email: Option<&str>) -> laravel::Result<Domain> {
    let candidates = [
        domain_of_host(host),
        email
            .and_then(|email| email.rsplit_once('@'))
            .map(|(_, domain)| domain.to_ascii_lowercase()),
    ];
    for name in candidates.into_iter().flatten() {
        if let Some(domain) = Domain::query().filter(Domain::name.eq(&name)).first().await? {
            return Ok(domain);
        }
    }
    Err(laravel::abort(404))
}

fn domain_of_host(host: &str) -> Option<String> {
    let host = host.split(':').next().unwrap_or(host).to_ascii_lowercase();
    ["autoconfig.", "autodiscover."]
        .iter()
        .find_map(|prefix| host.strip_prefix(prefix).map(str::to_owned))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_domain_comes_from_the_lookup_host() {
        assert_eq!(
            domain_of_host("autoconfig.kopje-dental.co.zw").as_deref(),
            Some("kopje-dental.co.zw")
        );
        assert_eq!(
            domain_of_host("Autodiscover.Example.org:443").as_deref(),
            Some("example.org")
        );
        assert_eq!(domain_of_host("stamba.example.org"), None);
    }
}
