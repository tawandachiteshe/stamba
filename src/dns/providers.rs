//! Friendly names for the companies behind nameserver and MX host names.

/// Suffix of a nameserver host → who hosts the DNS.
const DNS_HOSTS: &[(&str, &str)] = &[
    (".ns.cloudflare.com.", "Cloudflare"),
    (".domaincontrol.com.", "GoDaddy"),
    (".registrar-servers.com.", "Namecheap"),
    (".googledomains.com.", "Google"),
    (".ns.hetzner.com.", "Hetzner"),
    (".your-server.de.", "Hetzner"),
    (".digitalocean.com.", "DigitalOcean"),
    (".linode.com.", "Linode"),
    (".vultr.com.", "Vultr"),
    (".ovh.net.", "OVH"),
    (".dnsmadeeasy.com.", "DNS Made Easy"),
    (".zoneedit.com.", "ZoneEdit"),
    (".afrihost.com.", "Afrihost"),
    (".zol.co.zw.", "ZOL"),
];

/// Suffix of an MX host → who receives the mail today.
const MAIL_PROVIDERS: &[(&str, &str)] = &[
    (".google.com.", "Google Workspace"),
    (".googlemail.com.", "Google Workspace"),
    (".protection.outlook.com.", "Microsoft 365"),
    (".zoho.com.", "Zoho Mail"),
    (".zoho.eu.", "Zoho Mail"),
    (".messagingengine.com.", "Fastmail"),
    (".protonmail.ch.", "Proton Mail"),
    (".mx.cloudflare.net.", "Cloudflare Email Routing"),
    (".secureserver.net.", "GoDaddy"),
    (".privateemail.com.", "Namecheap"),
    (".mimecast.com.", "Mimecast"),
];

#[must_use]
pub fn dns_host(nameservers: &[String]) -> Option<&'static str> {
    named(nameservers, DNS_HOSTS).or_else(|| {
        // Route 53 names its servers ns-123.awsdns-45.org.
        nameservers
            .iter()
            .any(|host| host.contains(".awsdns-"))
            .then_some("Amazon Route 53")
    })
}

#[must_use]
pub fn mail_provider(mx_hosts: &[String]) -> Option<&'static str> {
    named(mx_hosts, MAIL_PROVIDERS)
}

fn named(hosts: &[String], table: &[(&str, &'static str)]) -> Option<&'static str> {
    hosts.iter().find_map(|host| {
        let host = host.to_ascii_lowercase();
        table
            .iter()
            .find(|(suffix, _)| host.ends_with(suffix))
            .map(|(_, name)| *name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_common_hosts() {
        assert_eq!(dns_host(&["elsa.ns.cloudflare.com.".into()]), Some("Cloudflare"));
        assert_eq!(dns_host(&["ns-1.awsdns-01.org.".into()]), Some("Amazon Route 53"));
        assert_eq!(dns_host(&["ns1.example.net.".into()]), None);
        assert_eq!(mail_provider(&["ASPMX.L.GOOGLE.COM.".into()]), Some("Google Workspace"));
    }
}
