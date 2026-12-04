use laravel::config::Section;
use laravel::http::Download;
use laravel::prelude::*;

use crate::config::mailserver::MailServer;
use crate::dns;
use crate::mailserver as ms;
use crate::models::{Domain, DomainPolicy, User};

pub async fn show(user: Authenticated<User>, domain: Domain, server: Section<MailServer>) -> laravel::Result<Download> {
    user.authorize(DomainPolicy::view, &domain).await?;
    let records = crate::dns::expected_records(&domain, &server).await?;
    let name: ms::Domain = domain.name.parse()?;

    Ok(Download::new(format!("{name}.zone"), dns::zone_file(&name, &records)))
}
