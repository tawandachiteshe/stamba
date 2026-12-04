use serde::{Deserialize, Serialize};

use super::{ConfigFile, Entry, Line};
use crate::mailserver::{Address, Domain};

/// A comment we own in `postfix-virtual.cf`. DMS watches this file but not the access files, so
/// changing this line is how an access-file edit gets Postfix to reload (S2).
const REVISION_PREFIX: &str = "# managed-by: stamba revision ";

/// `postfix-virtual.cf`: `source target[,target...]`.
pub type AliasesFile = ConfigFile<Alias>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AliasSource {
    Address(Address),
    /// `@domain`: every address at the domain without its own mailbox or alias.
    CatchAll(Domain),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alias {
    source: AliasSource,
    key: String,
    targets: Vec<Address>,
}

impl Alias {
    /// `None` when there are no targets: Postfix would reject the line.
    #[must_use]
    pub fn new(source: AliasSource, targets: Vec<Address>) -> Option<Self> {
        if targets.is_empty() {
            return None;
        }
        let key = Self::key_for(&source);

        Some(Self { source, key, targets })
    }

    /// The key this source has in the file: the address, or `@domain` for a catch-all.
    #[must_use]
    pub fn key_for(source: &AliasSource) -> String {
        match source {
            AliasSource::Address(address) => address.to_string(),
            AliasSource::CatchAll(domain) => format!("@{domain}"),
        }
    }

    #[must_use]
    pub fn source(&self) -> &AliasSource {
        &self.source
    }

    #[must_use]
    pub fn targets(&self) -> &[Address] {
        &self.targets
    }
}

impl Entry for Alias {
    fn parse(line: &str) -> Option<Self> {
        let (source, targets) = line.trim().split_once(char::is_whitespace)?;
        let source = match source.strip_prefix('@') {
            Some(domain) => AliasSource::CatchAll(domain.parse().ok()?),
            None => AliasSource::Address(source.parse().ok()?),
        };
        let targets = targets
            .split([',', ' ', '\t'])
            .filter(|target| !target.is_empty())
            .map(str::parse)
            .collect::<Result<_, _>>()
            .ok()?;

        Self::new(source, targets)
    }

    fn key(&self) -> &str {
        &self.key
    }

    fn render(&self) -> String {
        let targets: Vec<_> = self.targets.iter().map(Address::as_str).collect();
        format!("{} {}", self.key, targets.join(","))
    }
}

impl AliasesFile {
    /// Changes our revision comment (adding it if missing) so DMS sees a change and reloads.
    pub fn bump_revision(&mut self) {
        let current = self.lines.iter_mut().find_map(|line| match line {
            Line::Other(raw) if raw.starts_with(REVISION_PREFIX) => Some(raw),
            _ => None,
        });

        if let Some(raw) = current {
            let next = raw[REVISION_PREFIX.len()..].trim().parse::<u64>().unwrap_or(0) + 1;
            *raw = format!("{REVISION_PREFIX}{next}");
        } else {
            self.lines.push(Line::Other(format!("{REVISION_PREFIX}1")));
            self.trailing_newline = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../../tests/fixtures/dms/postfix-virtual.cf");

    #[test]
    fn round_trips_unchanged_and_keeps_regexp_lines() {
        let file = AliasesFile::parse(FIXTURE);

        assert_eq!(file.to_string(), FIXTURE);
        let keys: Vec<_> = file.entries().map(Entry::key).collect();
        assert_eq!(keys, ["info@kopje-dental.co.zw", "@chiteshe.co.zw"]);
    }

    #[test]
    fn editing_an_alias_rewrites_only_its_line() {
        let mut file = AliasesFile::parse(FIXTURE);
        let source = AliasSource::Address("info@kopje-dental.co.zw".parse().unwrap());
        file.upsert(Alias::new(source, vec!["alice@kopje-dental.co.zw".parse().unwrap()]).unwrap());

        assert_eq!(file.to_string(), FIXTURE.replace(",bob@kopje-dental.co.zw", ""),);
    }

    #[test]
    fn an_alias_needs_a_target() {
        let source = AliasSource::CatchAll("chiteshe.co.zw".parse().unwrap());
        assert!(Alias::new(source, Vec::new()).is_none());
    }

    #[test]
    fn the_revision_comment_is_added_once_then_counted_up() {
        let mut file = AliasesFile::parse(FIXTURE);

        file.bump_revision();
        assert_eq!(file.to_string(), format!("{FIXTURE}# managed-by: stamba revision 1\n"));

        file.bump_revision();
        assert_eq!(file.to_string(), format!("{FIXTURE}# managed-by: stamba revision 2\n"));
    }

    #[test]
    fn bumping_an_empty_file_creates_it() {
        let mut file = AliasesFile::parse("");
        file.bump_revision();
        assert_eq!(file.to_string(), "# managed-by: stamba revision 1\n");
    }
}
