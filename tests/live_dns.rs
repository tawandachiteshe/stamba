use app::dns::lookup::{Dns, LiveDns, PublicResolver, Question, Server};
use laravel::testing::prelude::*;

/// Real DNS over the network: run with `cargo test --test live_dns -- --ignored`.
#[laravel::test]
#[ignore = "asks real DNS servers over the internet"]
async fn asks_real_nameservers(_app: Application) -> laravel::Result<()> {
    let dns = LiveDns;
    let domain = "gmail.com".parse()?;

    let nameservers = dns.nameservers(&domain).await?;
    assert!(nameservers.exists);
    assert!(
        nameservers.hosts.iter().any(|host| host.ends_with(".google.com.")),
        "{nameservers:?}"
    );
    assert_ne!(nameservers.addresses.len(), 0);

    let own = Server::Authoritative(nameservers.addresses);
    let mx = dns.query(&own, "gmail.com", Question::Mx).await?;
    assert!(
        mx.iter().any(|value| value.ends_with("gmail-smtp-in.l.google.com.")),
        "{mx:?}"
    );
    let txt = dns
        .query(&Server::Public(PublicResolver::Google), "gmail.com", Question::Txt)
        .await?;
    assert!(txt.iter().any(|value| value.starts_with("v=spf1")), "{txt:?}");

    let missing = dns.nameservers(&"no-such-name-stamba-check.com".parse()?).await?;
    assert!(!missing.exists);

    Ok(())
}
