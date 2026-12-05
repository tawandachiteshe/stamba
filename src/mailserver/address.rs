use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Longest domain name DNS allows.
const MAX_DOMAIN_LENGTH: usize = 253;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AddressError {
    #[error("`{0}` is not an email address")]
    NotAnAddress(String),
    #[error("`{0}` is not a domain name")]
    NotADomain(String),
}

/// A lower-cased domain name such as `kopje-dental.co.zw`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Domain(String);

impl Domain {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for Domain {
    type Err = AddressError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let domain = value.trim().to_ascii_lowercase();
        let label_ok = |label: &str| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        };

        if domain.len() > MAX_DOMAIN_LENGTH || !domain.contains('.') || !domain.split('.').all(label_ok) {
            return Err(AddressError::NotADomain(value.to_owned()));
        }

        Ok(Self(domain))
    }
}

impl fmt::Display for Domain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A lower-cased mailbox address. Refuses the characters DMS files use as separators
/// (`|`, `:`, `,`, whitespace), so a value can never break a line it is written into.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Address(String);

impl Address {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Letters, digits and `.`, `_`, `+`, `-` around one `@`: safe in any config file we write,
    /// so no address can change its syntax.
    #[must_use]
    pub fn is_plain(&self) -> bool {
        self.0
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'+' | b'-' | b'@'))
    }

    #[must_use]
    pub fn local_part(&self) -> &str {
        self.0.split_once('@').map_or("", |(local, _)| local)
    }

    #[must_use]
    pub fn domain(&self) -> &str {
        self.0.split_once('@').map_or("", |(_, domain)| domain)
    }
}

impl FromStr for Address {
    type Err = AddressError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let invalid = || AddressError::NotAnAddress(value.to_owned());
        let address = value.trim().to_ascii_lowercase();
        let (local, domain) = address.split_once('@').ok_or_else(invalid)?;
        let local_ok = !local.is_empty()
            && local.len() <= 64
            && local
                .bytes()
                .all(|b| b.is_ascii_graphic() && !matches!(b, b'@' | b'|' | b':' | b',' | b'"' | b'\\'));

        if !local_ok || domain.parse::<Domain>().is_err() {
            return Err(invalid());
        }

        Ok(Self(address))
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

macro_rules! string_conversions {
    ($type:ty) => {
        impl TryFrom<String> for $type {
            type Error = AddressError;

            fn try_from(value: String) -> Result<Self, Self::Error> {
                value.parse()
            }
        }

        impl From<$type> for String {
            fn from(value: $type) -> Self {
                value.0
            }
        }
    };
}

string_conversions!(Domain);
string_conversions!(Address);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_lower_cased() {
        let address: Address = " Bob@Kopje-Dental.CO.zw ".parse().unwrap();
        assert_eq!(address.as_str(), "bob@kopje-dental.co.zw");
        assert_eq!(address.local_part(), "bob");
        assert_eq!(address.domain(), "kopje-dental.co.zw");
    }

    #[test]
    fn separators_used_by_dms_files_are_refused() {
        for bad in [
            "a|b@x.co",
            "a:b@x.co",
            "a,b@x.co",
            "a b@x.co",
            "nobody",
            "@x.co",
            "a@localhost",
            "a@-x.co",
        ] {
            assert!(bad.parse::<Address>().is_err(), "{bad} should be refused");
        }
    }
}
