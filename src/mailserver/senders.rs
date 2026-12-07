//! What senders (apps) may do over SMTP (S5): the From addresses each login may use, in
//! `stamba-sender-logins.cf` (a Postfix `texthash` map added to `smtpd_sender_login_maps`), and
//! each login's hourly and daily limits, as Rspamd `ratelimit` rules in
//! `rspamd/override.d/ratelimit.conf`. Every other login, meaning people's mailboxes, shares one
//! pair of default limits there, so a stolen password can't send a flood of spam.
//!
//! DMS watches `rspamd/` but not the login map, and Postfix only re-reads the map on reload.
//! The Rspamd file therefore repeats the map as comments: whenever the map changes, so does a
//! watched file, and DMS reloads Postfix along with Rspamd.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io;

use serde::{Deserialize, Serialize};

use super::{Address, ConfigDir, atomic};

/// Recipients one mailbox may send to in an hour and in a day. Far above what a person sends, far
/// below a spam run; an app that needs more should be a sender with its own limits.
pub const MAILBOX_PER_HOUR: u32 = 100;
pub const MAILBOX_PER_DAY: u32 = 500;

/// One sender as the mail server needs to know it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SenderRule {
    pub login: Address,
    pub from: Vec<Address>,
    pub per_hour: u32,
    pub per_day: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum SenderRuleError {
    /// Only plain characters reach a config file, so no value can change its syntax.
    #[error("{0} has characters the mail server config can't hold")]
    Unsafe(Address),
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Writes both files from the full list of active senders. Returns whether anything changed.
pub fn write(dir: &ConfigDir, rules: &[SenderRule]) -> Result<bool, SenderRuleError> {
    for rule in rules {
        for address in std::iter::once(&rule.login).chain(&rule.from) {
            if !address.is_plain() {
                return Err(SenderRuleError::Unsafe(address.clone()));
            }
        }
    }
    let map = logins_map(rules);
    let limits = ratelimit_conf(rules, &map);
    if std::fs::read_to_string(dir.ratelimit()).ok().as_deref() == Some(limits.as_str())
        && std::fs::read_to_string(dir.sender_logins()).ok().as_deref() == Some(map.as_str())
    {
        return Ok(false);
    }
    // The map first: by the time DMS sees the watched file change, the map is already there.
    atomic::write(&dir.sender_logins(), &map)?;
    atomic::write(&dir.ratelimit(), &limits)?;
    Ok(true)
}

/// Whether the mailbox limits on disk are the ones this version of Stamba sets. They are written
/// along with the senders, so a server that never had a sender, or an upgrade, lacks them.
pub fn mailbox_limits_set(dir: &ConfigDir) -> io::Result<bool> {
    match std::fs::read_to_string(dir.ratelimit()) {
        Ok(conf) => Ok([bucket(MAILBOX_PER_HOUR, "1h"), bucket(MAILBOX_PER_DAY, "1d")]
            .iter()
            .zip(["hour", "day"])
            .all(|(bucket, window)| {
                conf.split_once(&format!("  {MAILBOX_RULE}_{window} {{\n"))
                    .and_then(|(_, rule)| rule.split_once("  }\n"))
                    .is_some_and(|(rule, _)| rule.contains(bucket))
            })),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// The default rule's name; a sender's is its login in hex, so they can't collide.
const MAILBOX_RULE: &str = "stamba_mailbox";

fn bucket(limit: u32, per: &str) -> String {
    format!("bucket = {{ burst = {limit}; rate = \"{limit} / {per}\"; }}")
}

/// `hello@x.com  contact-form@x.com,shop@x.com`: each From address and the logins that may use it.
#[must_use]
pub fn logins_map(rules: &[SenderRule]) -> String {
    let mut owners: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for rule in rules {
        for from in &rule.from {
            owners.entry(from.as_str()).or_default().push(rule.login.as_str());
        }
    }
    let mut map = String::from("# Written by Stamba: the From addresses each sender may use.\n");
    for (from, mut logins) in owners {
        logins.sort_unstable();
        logins.dedup();
        let _ = writeln!(map, "{from} {}", logins.join(","));
    }
    map
}

/// One hourly and one daily rule per login, and a pair that counts each remaining login on its own.
/// Rule names are the login in hex, so they are valid
/// identifiers, never collide, and keep their counters across rewrites.
#[must_use]
pub fn ratelimit_conf(rules: &[SenderRule], map: &str) -> String {
    let mut conf = String::from("# Written by Stamba: sending limits for each sender (app) and mailbox.\n");
    for line in map.lines().filter(|line| !line.starts_with('#')) {
        let _ = writeln!(conf, "# from {line}");
    }
    conf.push_str("rates {\n");
    let mut sorted: Vec<&SenderRule> = rules.iter().collect();
    sorted.sort_by(|a, b| a.login.cmp(&b.login));
    for rule in &sorted {
        let name = hex::encode(rule.login.as_str());
        let login = rule.login.as_str();
        for (window, per, limit) in [("hour", "1h", rule.per_hour), ("day", "1d", rule.per_day)] {
            let _ = write!(
                conf,
                "  stamba_{name}_{window} {{\n    selector = \"user.lower.in('{login}')\";\n    {}\n  }}\n",
                bucket(limit, per),
            );
        }
    }
    let senders: Vec<String> = sorted.iter().map(|rule| format!("'{}'", rule.login.as_str())).collect();
    let mailboxes = if senders.is_empty() {
        "user.lower".to_owned()
    } else {
        format!("user.lower.not_in({})", senders.join(", "))
    };
    for (window, per, limit) in [("hour", "1h", MAILBOX_PER_HOUR), ("day", "1d", MAILBOX_PER_DAY)] {
        let _ = write!(
            conf,
            "  {MAILBOX_RULE}_{window} {{\n    selector = \"{mailboxes}\";\n    {}\n  }}\n",
            bucket(limit, per),
        );
    }
    conf.push_str("}\n");
    conf
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(login: &str, from: &[&str], per_hour: u32, per_day: u32) -> SenderRule {
        SenderRule {
            login: login.parse().unwrap(),
            from: from.iter().map(|f| f.parse().unwrap()).collect(),
            per_hour,
            per_day,
        }
    }

    #[test]
    fn maps_each_from_address_to_its_logins() {
        let rules = [
            rule(
                "contact-form@bake.com",
                &["hello@bake.com", "orders@bake.com"],
                200,
                2000,
            ),
            rule("shop@bake.com", &["orders@bake.com"], 60, 600),
        ];

        assert_eq!(
            logins_map(&rules),
            "# Written by Stamba: the From addresses each sender may use.\n\
             hello@bake.com contact-form@bake.com\n\
             orders@bake.com contact-form@bake.com,shop@bake.com\n"
        );
    }

    #[test]
    fn writes_an_hourly_and_a_daily_rule_per_login() {
        let rules = [rule("contact-form@bake.com", &["hello@bake.com"], 200, 2000)];
        let conf = ratelimit_conf(&rules, &logins_map(&rules));
        let name = hex::encode("contact-form@bake.com");

        assert!(conf.contains("# from hello@bake.com contact-form@bake.com\n"));
        assert!(conf.contains(&format!(
            "  stamba_{name}_hour {{\n    selector = \"user.lower.in('contact-form@bake.com')\";\n    bucket = {{ burst = 200; rate = \"200 / 1h\"; }}\n  }}\n"
        )));
        assert!(conf.contains("rate = \"2000 / 1d\""));
    }

    #[test]
    fn every_login_that_is_not_a_sender_gets_the_mailbox_limits() {
        let none = ratelimit_conf(&[], "");
        assert!(none.contains("  stamba_mailbox_hour {\n    selector = \"user.lower\";\n"));

        let rules = [
            rule("shop@bake.com", &[], 900, 9000),
            rule("contact-form@bake.com", &[], 200, 2000),
        ];
        let conf = ratelimit_conf(&rules, "");
        assert!(conf.contains(
            "  stamba_mailbox_day {\n    selector = \"user.lower.not_in('contact-form@bake.com', 'shop@bake.com')\";\n"
        ));
    }

    #[test]
    fn knows_when_the_mailbox_limits_are_missing() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("rspamd/override.d")).unwrap();
        let config = ConfigDir::new(dir.path());
        assert!(!mailbox_limits_set(&config).unwrap(), "no file yet");

        // A sender with the same numbers isn't the mailbox rule.
        let conf = ratelimit_conf(&[rule("shop@bake.com", &[], MAILBOX_PER_HOUR, MAILBOX_PER_DAY)], "");
        let (senders_only, _) = conf.split_once("  stamba_mailbox_hour").unwrap();
        std::fs::write(config.ratelimit(), senders_only).unwrap();
        assert!(!mailbox_limits_set(&config).unwrap(), "written by an older Stamba");

        write(&config, &[]).unwrap();
        assert!(mailbox_limits_set(&config).unwrap());
    }

    #[test]
    fn a_change_to_the_map_alone_changes_the_watched_file() {
        let before = [rule("contact-form@bake.com", &["hello@bake.com"], 200, 2000)];
        let after = [rule(
            "contact-form@bake.com",
            &["hello@bake.com", "news@bake.com"],
            200,
            2000,
        )];

        assert_ne!(
            ratelimit_conf(&before, &logins_map(&before)),
            ratelimit_conf(&after, &logins_map(&after))
        );
    }

    #[test]
    fn writes_both_files_once_and_refuses_unsafe_addresses() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("rspamd/override.d")).unwrap();
        let config = ConfigDir::new(dir.path());
        let rules = [rule("contact-form@bake.com", &["hello@bake.com"], 200, 2000)];

        assert!(write(&config, &rules).unwrap());
        assert!(!write(&config, &rules).unwrap(), "same rules, nothing to reload");
        assert!(
            std::fs::read_to_string(config.sender_logins())
                .unwrap()
                .contains("hello@bake.com contact-form@bake.com")
        );

        let unsafe_rule = [rule("contact-form@bake.com", &["it's@bake.com"], 200, 2000)];
        assert!(matches!(write(&config, &unsafe_rule), Err(SenderRuleError::Unsafe(_))));
    }
}
