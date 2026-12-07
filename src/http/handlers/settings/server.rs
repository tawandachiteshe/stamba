use std::path::PathBuf;

use laravel::config::Section;
use laravel::http::client;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::task;
use laravel::time::{SignedDuration, Timestamp};
use serde::Serialize;

use super::admin_only;
use crate::config::mailserver::{DashboardMailbox, MailExports, MailServer};
use crate::dns::blocklists;
use crate::models::{BlocklistCheck, JobRun, JobRunStatus};
use crate::server_checks::{self, Probe};

/// Radicale answers its front page at once; longer means it isn't there.
const RADICALE_TIMEOUT_SECONDS: i64 = 3;
/// A mail-server change waiting longer than this means no worker is taking it.
const STUCK_MINUTES: i64 = 5;
/// Blacklists are asked every six hours; an answer older than this no longer counts.
const BLOCKLIST_ANSWER_HOURS: i64 = 24;

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum Tone {
    Ok,
    Warn,
    Bad,
}

/// One row of the Server tab.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Check {
    label: &'static str,
    value: String,
    tone: Option<Tone>,
    status: Option<&'static str>,
    /// What to do about a problem.
    fix: Option<String>,
}

impl Check {
    fn fact(label: &'static str, value: impl Into<String>) -> Self {
        Self {
            label,
            value: value.into(),
            tone: None,
            status: None,
            fix: None,
        }
    }

    fn folder(
        label: &'static str,
        setting: &str,
        path: Option<&str>,
        probe: Probe,
        fine: &'static str,
        how: &str,
    ) -> Self {
        let value = path.map_or_else(|| format!("{setting} is not set"), |path| format!("{path} ({how})"));
        let (tone, status, fix) = match probe {
            Probe::Fine => (Tone::Ok, fine, None),
            Probe::NotSet => (
                Tone::Bad,
                "Not set",
                Some(format!("Set {setting} and restart the dashboard.")),
            ),
            Probe::Missing => (
                Tone::Bad,
                "Missing",
                Some("Check the volume is mounted at this path.".to_owned()),
            ),
            Probe::Refused(error) => (
                Tone::Bad,
                if fine == "Writable" {
                    "Not writable"
                } else {
                    "Not readable"
                },
                Some(format!("The dashboard's user can't use it: {error}.")),
            ),
        };
        Self {
            label,
            value,
            tone: Some(tone),
            status: Some(status),
            fix,
        }
    }
}

fn set(value: Option<&String>) -> Option<&str> {
    value.map(String::as_str).filter(|value| !value.is_empty())
}

pub async fn show(
    Authenticated(user): Authenticated<crate::models::User>,
    server: Section<MailServer>,
    exports: Section<MailExports>,
    dashboard: Section<DashboardMailbox>,
) -> laravel::Result<Page> {
    admin_only(&user)?;
    let paths = |value: Option<&str>| value.map(PathBuf::from);
    let (config, mail, logs, radicale_dir, exports_dir) = (
        paths(set(server.config_dir.as_ref())),
        paths(set(exports.mail_dir.as_ref())),
        paths(set(server.log_dir.as_ref())),
        paths(set(server.radicale_dir.as_ref())),
        Some(PathBuf::from(&exports.exports_dir)),
    );
    let probes = task::spawn_blocking(move || {
        if let Some(dir) = &exports_dir {
            let _ = std::fs::create_dir_all(dir);
        }
        [
            server_checks::writable(config.as_deref()),
            server_checks::readable(mail.as_deref()),
            server_checks::readable_file(logs.as_deref(), "mail.log"),
            server_checks::writable(radicale_dir.as_deref()),
            server_checks::writable(exports_dir.as_deref()),
        ]
    })
    .await?;
    let [config, mail, logs, radicale_dir, exports_dir] = probes;

    let checks = vec![
        Check::fact("Mail server hostname", server.hostname.clone()),
        Check::fact(
            "Public IP",
            set(server.public_ip.as_ref())
                .unwrap_or("Not set (MAILSERVER_PUBLIC_IP)")
                .to_owned(),
        ),
        blacklists(set(server.public_ip.as_ref())).await?,
        Check::folder(
            "docker-mailserver config",
            "MAILSERVER_CONFIG_DIR",
            set(server.config_dir.as_ref()),
            config,
            "Writable",
            "read-write",
        ),
        Check::folder(
            "Mail data",
            "MAIL_DATA_DIR",
            set(exports.mail_dir.as_ref()),
            mail,
            "Readable",
            "read-only, for exports",
        ),
        Check::folder(
            "Mail logs",
            "MAIL_LOG_DIR",
            set(server.log_dir.as_ref()),
            logs,
            "Readable",
            "read-only",
        ),
        radicale(set(server.radicale_url.as_ref())).await,
        radicale_folder(&server, radicale_dir),
        Check::folder(
            "Export files",
            "EXPORTS_DIR",
            Some(exports.exports_dir.as_str()),
            exports_dir,
            "Writable",
            "shared by web and workers",
        ),
        dashboard_mailbox(&dashboard),
        worker().await?,
        Check::fact(
            "Dashboard version",
            format!("Stamba {}, laravel-rust 0.2.0", env!("CARGO_PKG_VERSION")),
        ),
    ];

    Ok(inertia::render("Settings/Server", props! { checks => checks }))
}

/// What the blacklists last said about the public address.
async fn blacklists(address: Option<&str>) -> laravel::Result<Check> {
    let fresh = laravel::now().timestamp() - BLOCKLIST_ANSWER_HOURS.hours();
    let answers = BlocklistCheck::query()
        .filter(BlocklistCheck::address.eq(address.unwrap_or_default()))
        .filter(BlocklistCheck::answered_at.gt(fresh))
        .get()
        .await?;
    let (mut listed, mut clean, mut silent) = (Vec::new(), Vec::new(), Vec::new());
    for list in &blocklists::ALL {
        match answers.iter().find(|answer| answer.zone == list.zone) {
            Some(answer) if answer.listed_since.is_some() => listed.push(list),
            Some(_) => clean.push(list.name),
            None => silent.push(list.name),
        }
    }
    let (value, tone, status, fix) = if !listed.is_empty() {
        let names: Vec<&str> = listed.iter().map(|list| list.name).collect();
        let links: Vec<&str> = listed.iter().map(|list| list.removal).collect();
        (
            format!("on {}", names.join(", ")),
            Tone::Bad,
            "Listed",
            Some(format!(
                "Other servers may refuse your mail. Find the mailbox sending spam in Logs and reset its password, then ask to be removed: {}",
                links.join(" ")
            )),
        )
    } else if clean.is_empty() {
        (
            "no answers yet".to_owned(),
            Tone::Warn,
            "Not checked",
            Some("Checked every six hours; needs MAILSERVER_PUBLIC_IP.".to_owned()),
        )
    } else {
        (
            format!("not on {}", clean.join(", ")),
            Tone::Ok,
            "Clean",
            (!silent.is_empty()).then(|| format!("No answer in the last day from {}.", silent.join(", "))),
        )
    };
    Ok(Check {
        label: "Blacklists",
        value,
        tone: Some(tone),
        status: Some(status),
        fix,
    })
}

async fn radicale(url: Option<&str>) -> Check {
    let Some(url) = url else {
        return Check {
            label: "Radicale",
            value: "RADICALE_URL is not set".to_owned(),
            tone: Some(Tone::Warn),
            status: Some("Not set"),
            fix: Some("New mailboxes get no calendar until it is set.".to_owned()),
        };
    };
    let answered = client::get(url)
        .timeout(SignedDuration::from_secs(RADICALE_TIMEOUT_SECONDS))
        .await;
    let (tone, status, fix) = match answered {
        Ok(_) => (Tone::Ok, "Reachable", None),
        Err(error) => (Tone::Bad, "Unreachable", Some(format!("No answer from it: {error}."))),
    };
    Check {
        label: "Radicale",
        value: url.to_owned(),
        tone: Some(tone),
        status: Some(status),
        fix,
    }
}

/// Not using Radicale at all is a choice, not a fault: only a missing folder for a Radicale
/// that is set up is.
fn radicale_folder(server: &MailServer, probe: Probe) -> Check {
    if probe == Probe::NotSet && set(server.radicale_url.as_ref()).is_none() {
        return Check {
            label: "Radicale's folder",
            value: "RADICALE_DIR is not set".to_owned(),
            tone: Some(Tone::Warn),
            status: Some("Not set"),
            fix: Some("Needed with Radicale, for sharing calendars.".to_owned()),
        };
    }
    Check::folder(
        "Radicale's folder",
        "RADICALE_DIR",
        set(server.radicale_dir.as_ref()),
        probe,
        "Writable",
        "rights file and calendars",
    )
}

fn dashboard_mailbox(dashboard: &DashboardMailbox) -> Check {
    match dashboard.credentials() {
        Some((login, _)) => Check {
            label: "Dashboard mailbox",
            value: format!("{login} (sends invitations, export notices and invite answers)"),
            tone: Some(Tone::Ok),
            status: Some("Set"),
            fix: None,
        },
        None => Check {
            label: "Dashboard mailbox",
            value: "DASHBOARD_MAIL_LOGIN is not set".to_owned(),
            tone: Some(Tone::Warn),
            status: Some("Not set"),
            fix: Some(
                "Without it, invitations aren't emailed, exports are refused, and answers to meeting invites aren't sent."
                    .to_owned(),
            ),
        },
    }
}

/// Mail-server changes run one at a time on the `mailserver` queue; a change that waits too
/// long means that worker isn't running.
async fn worker() -> laravel::Result<Check> {
    let last = JobRun::query().order_by(JobRun::updated_at.desc()).first().await?;
    let stuck_before = laravel::now().timestamp() - STUCK_MINUTES.minutes();
    let stuck = JobRun::query()
        .filter(JobRun::status.eq(JobRunStatus::Queued))
        .filter(JobRun::created_at.lt(stuck_before))
        .count()
        .await?;
    let value = last.map_or_else(
        || "No mail-server change has run yet".to_owned(),
        |run| format!("one change at a time, last at {}", clock(run.updated_at)),
    );
    Ok(if stuck > 0 {
        Check {
            label: "Mail-server worker",
            value,
            tone: Some(Tone::Bad),
            status: Some("Not taking jobs"),
            fix: Some(format!(
                "{stuck} change(s) have waited over {STUCK_MINUTES} minutes. Start the worker for the mailserver queue (exactly one)."
            )),
        }
    } else {
        Check {
            label: "Mail-server worker",
            value,
            tone: Some(Tone::Ok),
            status: Some("Keeping up"),
            fix: None,
        }
    })
}

fn clock(at: Timestamp) -> String {
    at.strftime("%-d %b %H:%M UTC").to_string()
}
