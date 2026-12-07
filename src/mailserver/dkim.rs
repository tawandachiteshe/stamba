//! DKIM keys as DMS's Rspamd expects them (S1): one private key file per domain and selector,
//! plus `dkim_selectors.map` naming the selector each domain signs with.

use std::fmt;
use std::str::FromStr;

use base64ct::{Base64, Encoding};
use getrandom::SysRng;
use rsa::PrivateKey;
use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::pkcs8::{DecodePrivateKey, EncodePrivateKey, EncodePublicKey, LineEnding};
use rsa::traits::PublicKeyParts;
use serde::{Deserialize, Serialize};

use super::Domain;
use super::files::{ConfigFile, Entry};

/// 2048 bits: the size every major receiver accepts and that fits a single DNS TXT record split.
pub const KEY_BITS: u16 = 2048;
/// DMS's default selector; domains added by Stamba start with it.
pub const DEFAULT_SELECTOR: &str = "mail";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a DKIM selector: use lower-case letters, digits and hyphens")]
pub struct SelectorError(String);

/// The `selector` in `selector._domainkey.example.com`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Selector(String);

impl Selector {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for Selector {
    fn default() -> Self {
        Self(DEFAULT_SELECTOR.to_owned())
    }
}

impl FromStr for Selector {
    type Err = SelectorError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let ok = !value.is_empty()
            && value.len() <= 63
            && !value.starts_with('-')
            && value
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');

        ok.then(|| Self(value.to_owned()))
            .ok_or_else(|| SelectorError(value.to_owned()))
    }
}

impl TryFrom<String> for Selector {
    type Error = SelectorError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl From<Selector> for String {
    fn from(value: Selector) -> Self {
        value.0
    }
}

impl fmt::Display for Selector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A PEM private key. Never printed and never serialised, so it cannot reach the queue or logs.
#[derive(Clone, PartialEq, Eq)]
pub struct PrivateKeyPem(String);

impl PrivateKeyPem {
    #[must_use]
    pub fn new(pem: String) -> Self {
        Self(pem)
    }

    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for PrivateKeyPem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PrivateKeyPem(<redacted>)")
    }
}

#[derive(Debug, thiserror::Error)]
pub enum KeyError {
    #[error("could not generate the DKIM key: {0}")]
    Generate(rsa::Error),
    #[error("could not encode the DKIM key: {0}")]
    Encode(String),
    #[error("not an RSA private key: {0}")]
    Read(String),
}

#[derive(Debug, Clone)]
pub struct KeyPair {
    pub private_key: PrivateKeyPem,
    /// Base64 DER of the public key, the `p=` of the DNS record.
    pub public_key: String,
}

/// Slow (around a second): call it on a blocking thread.
pub fn generate() -> Result<KeyPair, KeyError> {
    let key = PrivateKey::new(&mut SysRng, usize::from(KEY_BITS)).map_err(KeyError::Generate)?;
    let private = key
        .to_pkcs8_pem(LineEnding::LF)
        .map_err(|error| KeyError::Encode(error.to_string()))?;
    let public = key
        .to_public_key()
        .to_public_key_der()
        .map_err(|error| KeyError::Encode(error.to_string()))?;

    Ok(KeyPair {
        private_key: PrivateKeyPem(private.to_string()),
        public_key: Base64::encode_string(public.as_bytes()),
    })
}

/// A key that already exists, such as one `OpenDKIM` made (`PKCS#1`, `BEGIN RSA PRIVATE KEY`) or one
/// Stamba wrote (`PKCS#8`). Returned as `PKCS#8`, like generated keys, with its size in bits.
pub fn from_pem(pem: &str) -> Result<(KeyPair, u32), KeyError> {
    let key = PrivateKey::from_pkcs8_pem(pem)
        .or_else(|_| PrivateKey::from_pkcs1_pem(pem))
        .map_err(|error| KeyError::Read(error.to_string()))?;
    let bits = u32::try_from(key.size() * 8).map_err(|error| KeyError::Read(error.to_string()))?;
    let private = key
        .to_pkcs8_pem(LineEnding::LF)
        .map_err(|error| KeyError::Encode(error.to_string()))?;
    let public = key
        .to_public_key()
        .to_public_key_der()
        .map_err(|error| KeyError::Encode(error.to_string()))?;

    Ok((
        KeyPair {
            private_key: PrivateKeyPem(private.to_string()),
            public_key: Base64::encode_string(public.as_bytes()),
        },
        bits,
    ))
}

/// The TXT value published at `selector._domainkey.domain`.
#[must_use]
pub fn dns_value(public_key: &str) -> String {
    format!("v=DKIM1; h=sha256; k=rsa; p={public_key}")
}

/// A line of `dkim_selectors.map`: `domain selector`.
pub type SelectorMap = ConfigFile<SelectorLine>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectorLine {
    domain: Domain,
    selector: Selector,
}

impl SelectorLine {
    #[must_use]
    pub fn new(domain: Domain, selector: Selector) -> Self {
        Self { domain, selector }
    }
}

impl Entry for SelectorLine {
    fn parse(line: &str) -> Option<Self> {
        let mut fields = line.split_whitespace();
        let line = Self {
            domain: fields.next()?.parse().ok()?,
            selector: fields.next()?.parse().ok()?,
        };
        fields.next().is_none().then_some(line)
    }

    fn key(&self) -> &str {
        self.domain.as_str()
    }

    fn render(&self) -> String {
        format!("{} {}", self.domain, self.selector)
    }
}

#[cfg(test)]
mod tests {
    use rsa::pkcs8::{DecodePrivateKey, DecodePublicKey};

    use super::*;

    #[test]
    fn a_generated_key_pair_belongs_together() {
        let pair = generate().unwrap();

        let private = PrivateKey::from_pkcs8_pem(pair.private_key.expose()).unwrap();
        let public = rsa::PublicKey::from_public_key_der(&Base64::decode_vec(&pair.public_key).unwrap()).unwrap();
        assert_eq!(private.to_public_key(), public);
        assert!(pair.private_key.expose().starts_with("-----BEGIN PRIVATE KEY-----"));
        assert_eq!(format!("{:?}", pair.private_key), "PrivateKeyPem(<redacted>)");
    }

    #[test]
    fn selectors_are_dns_labels() {
        assert_eq!("s202612".parse::<Selector>().unwrap().as_str(), "s202612");
        for bad in ["", "Mail", "a.b", "-x", "a b", "a_b"] {
            assert!(bad.parse::<Selector>().is_err(), "{bad} should be refused");
        }
    }

    #[test]
    fn the_selector_map_keeps_other_domains() {
        let mut map = SelectorMap::parse("lab.test mail\nshop.test s202612\n");
        map.upsert(SelectorLine::new(
            "lab.test".parse().unwrap(),
            "s202701".parse().unwrap(),
        ));

        assert_eq!(map.to_string(), "lab.test s202701\nshop.test s202612\n");
    }
}
