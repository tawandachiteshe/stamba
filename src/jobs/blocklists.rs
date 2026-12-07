use std::fmt::Write as _;
use std::net::Ipv4Addr;
use std::time::Duration;

use laravel::config::Section;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::queue::{Queueable, job};
use mail_send::mail_builder::MessageBuilder;

use crate::config::mailserver::{DashboardMailbox, MailServer};
use crate::dns::blocklists::{self, Blocklist, Standing};
use crate::dns::lookup::Dns;
use crate::models::{BlocklistCheck, Role, User};
use crate::submission::{self, Envelope};

/// For each step of handing the email to the mail server.
const SUBMIT_TIMEOUT: Duration = Duration::from_secs(15);

/// Asks the blacklists about this server and emails the admins when it is put on one or comes
/// off. Scheduled every six hours.
#[derive(Debug, Default, Queueable)]
pub struct CheckBlocklists;

#[job(name = "blocklists.check", timeout = 5.minutes())]
impl CheckBlocklists {
    async fn handle(
        self,
        dns: Inject<dyn Dns>,
        server: Section<MailServer>,
        dashboard: Section<DashboardMailbox>,
    ) -> laravel::Result<()> {
        let Some(address) = server.public_ip.as_deref().and_then(|ip| ip.parse::<Ipv4Addr>().ok()) else {
            return Ok(());
        };
        let mut news = Vec::new();
        for list in &blocklists::ALL {
            let standing = blocklists::standing(&*dns, list, address).await;
            if let Some(check) = save(list, address, standing).await?
                && check.listed_since.is_some() != check.alerted
            {
                news.push((list, check));
            }
        }
        if news.is_empty() {
            return Ok(());
        }
        // Without a mailbox to send from, the news waits for a run that has one.
        let Some((login, password)) = dashboard.credentials() else {
            return Ok(());
        };
        let (subject, text) = email(&news, &server.hostname, address);
        if tell_admins(&server, login, password, &subject, &text).await? {
            for (_, mut check) in news {
                let alerted = check.listed_since.is_some();
                update!(check { alerted }).await?;
            }
        }
        Ok(())
    }
}

/// Keeps the last real answer; one that says nothing changes nothing.
async fn save(list: &Blocklist, address: Ipv4Addr, standing: Standing) -> laravel::Result<Option<BlocklistCheck>> {
    let saved = BlocklistCheck::query()
        .filter(BlocklistCheck::zone.eq(list.zone))
        .first()
        .await?;
    if standing == Standing::Unknown {
        return Ok(saved);
    }
    let now = laravel::now().timestamp();
    let already = saved.as_ref().and_then(|check| check.listed_since);
    let listed_since = (standing == Standing::Listed).then(|| already.unwrap_or(now));
    let address = address.to_string();
    Ok(Some(match saved {
        Some(mut check) => {
            update!(check {
                address,
                listed_since,
                answered_at: now
            })
            .await?;
            check
        }
        None => {
            create!(BlocklistCheck {
                zone: list.zone,
                address,
                listed_since,
                answered_at: now,
            })
            .await?
        }
    }))
}

fn email(news: &[(&Blocklist, BlocklistCheck)], hostname: &str, address: Ipv4Addr) -> (String, String) {
    let (listed, cleared): (Vec<_>, Vec<_>) = news.iter().partition(|(_, check)| check.listed_since.is_some());
    let names = |lists: &[&(&Blocklist, BlocklistCheck)]| {
        lists
            .iter()
            .map(|(list, _)| list.name)
            .collect::<Vec<_>>()
            .join(" and ")
    };
    let subject = if listed.is_empty() {
        format!("{hostname} is off the {} blacklist", names(&cleared))
    } else {
        format!("{hostname} is on the {} blacklist", names(&listed))
    };
    let mut text = String::new();
    if !listed.is_empty() {
        let _ = write!(
            text,
            "{address} is now on {}. Other mail servers may refuse your mail or put it in spam.\r\n\r\n\
             1. Find the cause first: look in Logs for a mailbox sending far more than usual, and\r\n\
             \x20  reset its password.\r\n\
             2. Then ask to be removed:\r\n",
            names(&listed)
        );
        for (list, _) in &listed {
            let _ = write!(text, "   {}: {}\r\n", list.name, list.removal);
        }
    }
    if !cleared.is_empty() {
        if !listed.is_empty() {
            text.push_str("\r\n");
        }
        let _ = write!(text, "{address} is no longer on {}.\r\n", names(&cleared));
    }
    (subject, text)
}

/// Whether at least one admin was sent it.
async fn tell_admins(
    server: &MailServer,
    login: &str,
    password: &str,
    subject: &str,
    text: &str,
) -> laravel::Result<bool> {
    let admins = User::query().filter(User::role.eq(Role::Admin)).get().await?;
    let domain = login.rsplit_once('@').map_or("localhost", |(_, domain)| domain);
    let mut told = false;
    for admin in admins.iter().filter(|admin| !admin.is_invited()) {
        let body = MessageBuilder::new()
            .message_id(format!("alert-{}@{domain}", laravel::str::random(24)))
            .from(("Mail dashboard", login))
            .to((admin.name.as_str(), admin.email.as_str()))
            .subject(subject)
            .text_body(text)
            .write_to_vec()?;
        let envelope = Envelope {
            from: login,
            to: vec![admin.email.as_str()],
        };
        match submission::submit_raw(&server.submission(SUBMIT_TIMEOUT), login, password, &envelope, &body).await {
            Ok(_) => told = true,
            Err(error) => tracing::warn!(%error, admin_id = admin.id, "blacklist alert not sent"),
        }
    }
    Ok(told)
}
