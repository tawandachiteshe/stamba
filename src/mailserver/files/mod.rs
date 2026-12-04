//! One type per DMS file. Each keeps every line it does not own (comments, blank lines, entries
//! it cannot parse) exactly as it found them, and rewrites only the line an edit touches.

mod access;
mod accounts;
mod aliases;
mod quotas;

use std::fmt;
use std::io;
use std::path::Path;

pub use access::{AccessFile, AccessRule};
pub use accounts::{Account, AccountsFile};
pub use aliases::{Alias, AliasSource, AliasesFile};
pub use quotas::{Quota, QuotaSize, QuotaSizeError, QuotasFile};

use super::atomic;

/// A line in a DMS file this module knows how to read and write.
pub trait Entry: Sized {
    /// `None` keeps the line untouched as an unknown line.
    fn parse(line: &str) -> Option<Self>;
    /// Lower-case; two lines with the same key describe the same thing.
    fn key(&self) -> &str;
    fn render(&self) -> String;
}

#[derive(Debug, Clone)]
enum Line<E> {
    Entry { entry: E, raw: String },
    Other(String),
}

#[derive(Debug, Clone)]
pub struct ConfigFile<E> {
    lines: Vec<Line<E>>,
    trailing_newline: bool,
}

impl<E: Entry> ConfigFile<E> {
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let trailing_newline = text.is_empty() || text.ends_with('\n');
        let body = text.strip_suffix('\n').unwrap_or(text);
        let lines = if text.is_empty() {
            Vec::new()
        } else {
            body.split('\n')
                .map(|raw| match E::parse(raw.trim_end_matches('\r')) {
                    Some(entry) => Line::Entry {
                        entry,
                        raw: raw.to_owned(),
                    },
                    None => Line::Other(raw.to_owned()),
                })
                .collect()
        };

        Self {
            lines,
            trailing_newline,
        }
    }

    /// A missing file reads as empty; DMS treats it the same way.
    pub fn load(path: &Path) -> io::Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => Ok(Self::parse(&text)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::parse("")),
            Err(error) => Err(error),
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        atomic::write(path, &self.to_string())
    }

    pub fn entries(&self) -> impl Iterator<Item = &E> {
        self.lines.iter().filter_map(|line| match line {
            Line::Entry { entry, .. } => Some(entry),
            Line::Other(_) => None,
        })
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<&E> {
        self.entries().find(|entry| entry.key() == key)
    }

    /// Replaces the first line with the entry's key (dropping later duplicates, which DMS ignores
    /// anyway) or appends a new line.
    pub fn upsert(&mut self, entry: E) {
        let key = entry.key().to_owned();
        let raw = entry.render();
        let mut seen = false;

        self.lines.retain(|line| {
            let duplicate = matches!(line, Line::Entry { entry, .. } if entry.key() == key) && seen;
            seen |= matches!(line, Line::Entry { entry, .. } if entry.key() == key);
            !duplicate
        });

        if let Some(index) = self.position(&key) {
            self.lines[index] = Line::Entry { entry, raw };
        } else {
            self.lines.push(Line::Entry { entry, raw });
            self.trailing_newline = true;
        }
    }

    /// Edits the entry in place. Returns whether it was found. The edit must keep the key.
    pub fn update(&mut self, key: &str, edit: impl FnOnce(&mut E)) -> bool {
        let Some(index) = self.position(key) else {
            return false;
        };
        if let Line::Entry { entry, raw } = &mut self.lines[index] {
            edit(entry);
            *raw = entry.render();
        }
        true
    }

    /// Removes every line with this key. Returns whether anything was removed.
    pub fn remove(&mut self, key: &str) -> bool {
        let before = self.lines.len();
        self.lines
            .retain(|line| !matches!(line, Line::Entry { entry, .. } if entry.key() == key));
        self.lines.len() != before
    }

    fn position(&self, key: &str) -> Option<usize> {
        self.lines
            .iter()
            .position(|line| matches!(line, Line::Entry { entry, .. } if entry.key() == key))
    }
}

impl<E> fmt::Display for ConfigFile<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, line) in self.lines.iter().enumerate() {
            if index > 0 {
                f.write_str("\n")?;
            }
            f.write_str(match line {
                Line::Entry { raw, .. } | Line::Other(raw) => raw,
            })?;
        }
        if self.trailing_newline && !self.lines.is_empty() {
            f.write_str("\n")?;
        }
        Ok(())
    }
}
