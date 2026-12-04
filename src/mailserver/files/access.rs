use super::{ConfigFile, Entry};
use crate::mailserver::Address;

/// Longest refusal text we write; Postfix replies must fit on one SMTP line.
const MAX_MESSAGE_LENGTH: usize = 200;

/// `postfix-send-access.cf` or `postfix-receive-access.cf`: `address ACTION [text]`.
/// Lines keyed by a domain or anything else are kept but not managed.
pub type AccessFile = ConfigFile<AccessRule>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessRule {
    address: Address,
    action: String,
}

impl AccessRule {
    /// Refuse mail with `message`, which the other side sees. Control characters are dropped
    /// so the message cannot break the line.
    #[must_use]
    pub fn reject(address: Address, message: &str) -> Self {
        let message: String = message
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_MESSAGE_LENGTH)
            .collect();

        Self {
            address,
            action: format!("REJECT {}", message.trim()).trim_end().to_owned(),
        }
    }

    #[must_use]
    pub fn action(&self) -> &str {
        &self.action
    }
}

impl Entry for AccessRule {
    fn parse(line: &str) -> Option<Self> {
        let (address, action) = line.trim().split_once(char::is_whitespace)?;

        Some(Self {
            address: address.parse().ok()?,
            action: action.trim().to_owned(),
        })
    }

    fn key(&self) -> &str {
        self.address.as_str()
    }

    fn render(&self) -> String {
        format!("{} {}", self.address, self.action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../../tests/fixtures/dms/postfix-send-access.cf");

    #[test]
    fn round_trips_unchanged_even_without_a_final_newline() {
        assert!(!FIXTURE.ends_with('\n'));
        assert_eq!(AccessFile::parse(FIXTURE).to_string(), FIXTURE);
    }

    #[test]
    fn domain_rules_are_kept_but_not_managed() {
        let file = AccessFile::parse(FIXTURE);
        let keys: Vec<_> = file.entries().map(Entry::key).collect();

        assert_eq!(keys, ["bob@kopje-dental.co.zw", "carol@chiteshe.co.zw"]);
    }

    #[test]
    fn appending_to_a_file_without_a_final_newline_starts_a_new_line() {
        let mut file = AccessFile::parse(FIXTURE);
        file.upsert(AccessRule::reject("dan@chiteshe.co.zw".parse().unwrap(), "Paused"));

        assert_eq!(
            file.to_string(),
            format!("{FIXTURE}\ndan@chiteshe.co.zw REJECT Paused\n")
        );
    }

    #[test]
    fn unblocking_removes_only_that_rule() {
        let mut file = AccessFile::parse(FIXTURE);
        file.remove("bob@kopje-dental.co.zw");

        assert_eq!(file.to_string(), FIXTURE.lines().skip(1).collect::<Vec<_>>().join("\n"));
    }

    #[test]
    fn a_message_cannot_break_the_line() {
        let rule = AccessRule::reject("a@b.co".parse().unwrap(), "Paused\nb@c.co OK");

        assert_eq!(rule.render(), "a@b.co REJECT Pausedb@c.co OK");
    }
}
