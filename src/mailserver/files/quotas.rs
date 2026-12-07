use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use super::{ConfigFile, Entry};
use crate::mailserver::Address;

/// `dovecot-quotas.cf`: `address:size`, e.g. `alice@example.com:5G`.
pub type QuotasFile = ConfigFile<Quota>;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a quota size such as 500M or 5G")]
pub struct QuotaSizeError(String);

/// A size in the form DMS expects: a whole number without leading zero and one of `B k M G T`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct QuotaSize {
    amount: u32,
    unit: char,
}

impl QuotaSize {
    pub fn gigabytes(amount: u32) -> Result<Self, QuotaSizeError> {
        format!("{amount}G").parse()
    }
}

impl QuotaSize {
    /// Whole gigabytes (1024³ bytes, as Dovecot counts), rounded up so a mailbox never shrinks;
    /// at least 1.
    #[must_use]
    pub fn whole_gigabytes(&self) -> u32 {
        let shift = match self.unit {
            'B' => 0,
            'k' => 10,
            'M' => 20,
            'G' => 30,
            _ => 40,
        };
        let bytes = u64::from(self.amount) << shift;
        u32::try_from(bytes.div_ceil(1 << 30)).unwrap_or(u32::MAX).max(1)
    }
}

impl FromStr for QuotaSize {
    type Err = QuotaSizeError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let invalid = || QuotaSizeError(value.to_owned());
        let unit = value
            .chars()
            .last()
            .filter(|unit| "BkMGT".contains(*unit))
            .ok_or_else(invalid)?;
        let digits = &value[..value.len() - 1];
        if digits.starts_with('0') {
            return Err(invalid());
        }
        let amount = digits.parse::<u32>().map_err(|_| invalid())?;

        Ok(Self { amount, unit })
    }
}

impl fmt::Display for QuotaSize {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.amount, self.unit)
    }
}

impl TryFrom<String> for QuotaSize {
    type Error = QuotaSizeError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl From<QuotaSize> for String {
    fn from(value: QuotaSize) -> Self {
        value.to_string()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quota {
    address: Address,
    size: QuotaSize,
}

impl Quota {
    #[must_use]
    pub fn new(address: Address, size: QuotaSize) -> Self {
        Self { address, size }
    }

    #[must_use]
    pub fn address(&self) -> &Address {
        &self.address
    }

    #[must_use]
    pub fn size(&self) -> QuotaSize {
        self.size
    }
}

impl Entry for Quota {
    fn parse(line: &str) -> Option<Self> {
        let (address, size) = line.split_once(':')?;

        Some(Self {
            address: address.parse().ok()?,
            size: size.trim().parse().ok()?,
        })
    }

    fn key(&self) -> &str {
        self.address.as_str()
    }

    fn render(&self) -> String {
        format!("{}:{}", self.address, self.size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../../tests/fixtures/dms/dovecot-quotas.cf");

    #[test]
    fn round_trips_unchanged() {
        assert_eq!(QuotasFile::parse(FIXTURE).to_string(), FIXTURE);
    }

    #[test]
    fn setting_a_quota_rewrites_only_its_line() {
        let mut file = QuotasFile::parse(FIXTURE);
        file.upsert(Quota::new(
            "bob@kopje-dental.co.zw".parse().unwrap(),
            QuotaSize::gigabytes(2).unwrap(),
        ));

        assert_eq!(file.to_string(), FIXTURE.replace(":500M", ":2G"));
    }

    #[test]
    fn sizes_dms_would_misread_are_refused() {
        for bad in ["0G", "05G", "5g", "5", "G", "-1G", "1.5G"] {
            assert!(bad.parse::<QuotaSize>().is_err(), "{bad} should be refused");
        }
        assert_eq!("500M".parse::<QuotaSize>().unwrap().to_string(), "500M");
    }
}
