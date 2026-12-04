use std::fmt;

use serde::{Deserialize, Serialize};
use sha_crypt::{PasswordHashRef, PasswordHasher, PasswordVerifier, ShaCrypt};

/// Dovecot's scheme tag; DMS writes `{SHA512-CRYPT}$6$...` into `postfix-accounts.cf`.
const SCHEME: &str = "{SHA512-CRYPT}";
/// crypt(3), which Dovecot calls, reads at most 16 salt characters; 12 bytes encode to exactly 16.
/// A longer salt hashes differently in Dovecot and the password never matches.
const SALT_BYTES: usize = 12;

#[derive(Debug, thiserror::Error)]
pub enum CryptError {
    #[error("could not hash the password: {0}")]
    Hash(sha_crypt::password_hash::Error),
    #[error("could not get random bytes for the salt: {0}")]
    Random(getrandom::Error),
}

/// A plaintext mailbox password. Never printed, never serialised.
#[derive(Clone)]
pub struct Password(String);

impl Password {
    #[must_use]
    pub fn new(plaintext: impl Into<String>) -> Self {
        Self(plaintext.into())
    }

    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password(<redacted>)")
    }
}

/// A hash as stored in `postfix-accounts.cf`, scheme tag included. Hashes in other schemes found
/// in the file are kept as they are. Hashed before queueing, so no plaintext reaches the queue.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PasswordHash(String);

impl fmt::Debug for PasswordHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PasswordHash(<redacted>)")
    }
}

#[derive(Debug, thiserror::Error)]
#[error("not a stored password hash")]
pub struct NotAHash;

impl TryFrom<String> for PasswordHash {
    type Error = NotAHash;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::from_stored(&value).ok_or(NotAHash)
    }
}

impl From<PasswordHash> for String {
    fn from(value: PasswordHash) -> Self {
        value.0
    }
}

impl PasswordHash {
    /// Accepts any `{SCHEME}...` value read from the file.
    #[must_use]
    pub fn from_stored(value: &str) -> Option<Self> {
        (value.starts_with('{') && value.contains('}') && !value.contains(['|', '\n'])).then(|| Self(value.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Words in a suggested mailbox password: 5 from the EFF long list (7776 words) is about 64 bits,
/// and the words are easy to read out over the phone.
const PASSPHRASE_WORDS: usize = 5;

/// A random passphrase such as `granite-otter-violin-mbira-sunrise`.
pub fn passphrase() -> Result<Password, CryptError> {
    let words = diceware_wordlists::Wordlist::EffLong.get_list();
    // Rejection sampling over 16-bit draws keeps every word equally likely.
    let span = usize::from(u16::MAX) + 1;
    let limit = span - span % words.len();
    let mut picked = Vec::with_capacity(PASSPHRASE_WORDS);
    while picked.len() < PASSPHRASE_WORDS {
        let mut bytes = [0_u8; 2];
        getrandom::fill(&mut bytes).map_err(CryptError::Random)?;
        let n = usize::from(u16::from_le_bytes(bytes));
        if n < limit {
            picked.push(words[n % words.len()]);
        }
    }
    Ok(Password::new(picked.join("-")))
}

pub fn hash(password: &Password) -> Result<PasswordHash, CryptError> {
    let mut salt = [0_u8; SALT_BYTES];
    getrandom::fill(&mut salt).map_err(CryptError::Random)?;
    let hash = ShaCrypt::SHA512
        .hash_password_with_salt(password.expose().as_bytes(), &salt)
        .map_err(CryptError::Hash)?;

    Ok(PasswordHash(format!("{SCHEME}{hash}")))
}

/// Only SHA512-CRYPT hashes can be checked here; any other scheme returns false.
#[must_use]
pub fn verify(password: &Password, hash: &PasswordHash) -> bool {
    hash.0
        .strip_prefix(SCHEME)
        .and_then(|mcf| PasswordHashRef::new(mcf).ok())
        .is_some_and(|mcf| {
            ShaCrypt::SHA512
                .verify_password(password.expose().as_bytes(), mcf)
                .is_ok()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made in the lab with `doveadm pw -s SHA512-CRYPT -p 'correct horse battery'`.
    const DOVEADM_HASH: &str = "{SHA512-CRYPT}$6$25UxtG5is./drGOY$kFdzPcmlnDhfFrBUmheap9QgvNalFS.yq7ZHTsOoW74Y5.SJRq4wumQWWSghA9UOQkP5PMGKcS6E7S6DRnxZo0";

    #[test]
    fn verifies_a_hash_made_by_dovecot() {
        let hash = PasswordHash::from_stored(DOVEADM_HASH).unwrap();

        assert!(verify(&Password::new("correct horse battery"), &hash));
        assert!(!verify(&Password::new("wrong"), &hash));
    }

    #[test]
    fn hashes_in_the_format_dovecot_reads() {
        let hash = hash(&Password::new("s3cret-enough")).unwrap();

        assert!(hash.as_str().starts_with("{SHA512-CRYPT}$6$"));
        assert!(verify(&Password::new("s3cret-enough"), &hash));
    }

    /// Regression: a 22-character salt verified here but never in Dovecot.
    #[test]
    fn salts_fit_what_crypt_reads() {
        let hash = hash(&Password::new("s3cret-enough")).unwrap();
        let salt = hash.as_str().split('$').rev().nth(1).unwrap();

        assert_eq!(salt.len(), 16);
    }

    #[test]
    fn passphrases_are_five_listed_words() {
        let words = diceware_wordlists::Wordlist::EffLong.get_list();
        let first = passphrase().unwrap();
        let parts: Vec<&str> = first.expose().split('-').collect();

        assert_eq!(parts.len(), 5);
        assert!(parts.iter().all(|part| words.contains(part)));
        assert_ne!(first.expose(), passphrase().unwrap().expose());
    }

    #[test]
    fn passwords_never_print() {
        assert_eq!(format!("{:?}", Password::new("hunter2")), "Password(<redacted>)");
    }
}
