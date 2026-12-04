//! What senders (apps) may do over SMTP (S5): the From addresses each login may use, in
//! `stamba-sender-logins.cf` (a Postfix `texthash` map added to `smtpd_sender_login_maps`), and
//! each login's hourly and daily limits, as Rspamd `ratelimit` rules in
//! `rspamd/override.d/ratelimit.conf`.
//!
//! DMS watches `rspamd/` but not the login map, and Postfix only re-reads the map on reload.
//! The Rspamd file therefore repeats the map as comments: whenever the map changes, so does a
//! watched file, and DMS reloads Postfix along with Rspamd.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io;

use serde::{Deserialize, Serialize};

use super::{Address, ConfigDir, atomic};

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
            if !is_plain(address) {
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

/// Letters, digits and `.`, `_`, `+`, `-` around one `@`.
fn is_plain(address: &Address) -> bool {
    address
        .as_str()
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'+' | b'-' | b'@'))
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

/// One hourly and one daily rule per login. Rule names are the login in hex, so they are valid
/// identifiers, never collide, and keep their counters across rewrites.
#[must_use]
pub fn ratelimit_conf(rules: &[SenderRule], map: &str) -> String {
    let mut conf = String::from("# Written by Stamba: sending limits for each sender (app).\n");
    for line in map.lines().filter(|line| !line.starts_with('#')) {
        let _ = writeln!(conf, "# from {line}");
    }
    conf.push_str("rates {\n");
    let mut sorted: Vec<&SenderRule> = rules.iter().collect();
    sorted.sort_by(|a, b| a.login.cmp(&b.login));
    for rule in sorted {
        let name = hex::encode(rule.login.as_str());
        let login = rule.login.as_str();
        for (window, per, limit) in [("hour", "1h", rule.per_hour), ("day", "1d", rule.per_day)] {
            let _ = write!(
                conf,
                "  stamba_{name}_{window} {{\n    selector = \"user.lower.in('{login}')\";\n    bucket = {{ burst = {limit}; rate = \"{limit} / {per}\"; }}\n  }}\n",
            );
        }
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
