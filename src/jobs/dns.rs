use laravel::config::Section;
use laravel::prelude::*;
use laravel::queue::{Queueable, job};

use crate::config::mailserver::MailServer;
use crate::dkim_rotation;
use crate::dns::{self, check, lookup::Dns, web::Web};
use crate::models::{Domain, save_report};

/// Checks every domain's DNS, then moves DKIM key changes along. Scheduled every 15 minutes and
/// started by "Recheck all".
#[derive(Debug, Default, Queueable)]
pub struct RecheckDns;

#[job(name = "dns.recheck", timeout = 10.minutes())]
impl RecheckDns {
    async fn handle(
        self,
        dns: Inject<dyn Dns>,
        web: Inject<dyn Web>,
        server: Section<MailServer>,
    ) -> laravel::Result<()> {
        for mut domain in Domain::query().order_by(Domain::name.asc()).get().await? {
            let records = dns::expected_records(&domain, &server).await?;
            let report = check::check(&*dns, &*web, &domain.name.parse()?, records).await;
            save_report(&mut domain, &report).await?;
        }
        dkim_rotation::advance(&*dns, None).await
    }
}
