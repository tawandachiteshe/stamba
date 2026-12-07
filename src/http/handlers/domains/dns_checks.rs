use laravel::config::Section;
use laravel::prelude::*;

use crate::config::mailserver::MailServer;
use crate::dkim_rotation;
use crate::dns::check;
use crate::dns::lookup::Dns;
use crate::dns::web::Web;
use crate::mailserver as ms;
use crate::models::{Domain, DomainPolicy, User, save_report};

/// Checks the domain's DNS now and saves what it found; a new DKIM key DNS now serves starts
/// signing.
pub async fn store(
    user: Authenticated<User>,
    mut domain: Domain,
    dns: Inject<dyn Dns>,
    web: Inject<dyn Web>,
    server: Section<MailServer>,
) -> laravel::Result<Redirect> {
    user.authorize(DomainPolicy::view, &domain).await?;
    let records = crate::dns::expected_records(&domain, &server).await?;
    let name: ms::Domain = domain.name.parse()?;
    let report = check::check(&*dns, &*web, &name, records).await;
    save_report(&mut domain, &report).await?;
    dkim_rotation::advance(&*dns, Some(domain.id)).await?;

    Ok(Redirect::back())
}
