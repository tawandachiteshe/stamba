//! Signs `.mobileconfig` profiles so iOS and macOS show them as verified, with the server's
//! name, instead of "Unverified". The signature is CMS (PKCS #7) with the server's TLS
//! certificate, such as the Let's Encrypt one DMS already has. The files are read on every
//! use, so a renewed certificate is picked up without a restart.

use std::fmt;
use std::path::{Path, PathBuf};

use openssl::asn1::Asn1Time;
use openssl::nid::Nid;
use openssl::pkcs7::{Pkcs7, Pkcs7Flags};
use openssl::pkey::{PKey, Private};
use openssl::stack::Stack;
use openssl::x509::X509;

#[derive(Debug, thiserror::Error)]
pub enum SigningError {
    #[error("couldn't read {path}: {source}")]
    Read { path: PathBuf, source: std::io::Error },
    #[error("{0} holds no certificate")]
    NoCertificate(PathBuf),
    #[error("{path} isn't a PEM {what}: {source}")]
    Pem {
        path: PathBuf,
        what: &'static str,
        source: openssl::error::ErrorStack,
    },
    #[error("the key doesn't belong to the certificate")]
    KeyMismatch,
    #[error("the certificate for {0} has expired")]
    Expired(String),
    #[error("signing failed: {0}")]
    Openssl(#[from] openssl::error::ErrorStack),
}

/// A certificate (with its chain) and the matching private key, ready to sign.
pub struct Signer {
    chain: Vec<X509>,
    key: PKey<Private>,
}

impl fmt::Debug for Signer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Signer")
            .field("name", &self.name())
            .field("key", &"[redacted]")
            .finish()
    }
}

impl Signer {
    /// Reads `fullchain.pem` (the certificate first, then its intermediates) and `privkey.pem`.
    ///
    /// # Errors
    ///
    /// If a file can't be read or parsed, the key doesn't match, or the certificate expired.
    pub fn load(certificate: &Path, key: &Path) -> Result<Self, SigningError> {
        let read = |path: &Path| {
            std::fs::read(path).map_err(|source| SigningError::Read {
                path: path.to_owned(),
                source,
            })
        };
        let chain = X509::stack_from_pem(&read(certificate)?).map_err(|source| SigningError::Pem {
            path: certificate.to_owned(),
            what: "certificate",
            source,
        })?;
        let key = PKey::private_key_from_pem(&read(key)?).map_err(|source| SigningError::Pem {
            path: key.to_owned(),
            what: "private key",
            source,
        })?;
        Self::new(chain, key).map_err(|error| match error {
            SigningError::NoCertificate(_) => SigningError::NoCertificate(certificate.to_owned()),
            other => other,
        })
    }

    fn new(chain: Vec<X509>, key: PKey<Private>) -> Result<Self, SigningError> {
        let signer = Self { chain, key };
        let certificate = signer
            .chain
            .first()
            .ok_or_else(|| SigningError::NoCertificate(PathBuf::new()))?;
        if !certificate.public_key()?.public_eq(&signer.key) {
            return Err(SigningError::KeyMismatch);
        }
        if certificate.not_after() < Asn1Time::days_from_now(0)? {
            return Err(SigningError::Expired(signer.name()));
        }
        Ok(signer)
    }

    /// The name iOS shows as the signer: the certificate's common name.
    #[must_use]
    pub fn name(&self) -> String {
        self.chain
            .first()
            .and_then(|certificate| {
                certificate
                    .subject_name()
                    .entries_by_nid(Nid::COMMONNAME)
                    .next()
                    .and_then(|entry| entry.data().to_string().ok())
            })
            .unwrap_or_default()
    }

    /// The profile wrapped in a signature, as iOS expects it: DER, with the content inside.
    ///
    /// # Errors
    ///
    /// Only if OpenSSL fails.
    pub fn sign(&self, profile: &[u8]) -> Result<Vec<u8>, SigningError> {
        let (certificate, intermediates) = self.chain.split_first().ok_or(SigningError::KeyMismatch)?;
        let mut extra = Stack::new()?;
        for intermediate in intermediates {
            extra.push(intermediate.clone())?;
        }
        let signed = Pkcs7::sign(certificate, &self.key, &extra, profile, Pkcs7Flags::BINARY)?;
        Ok(signed.to_der()?)
    }
}

#[cfg(test)]
mod tests {
    use openssl::ec::{EcGroup, EcKey};
    use openssl::hash::MessageDigest;
    use openssl::x509::store::X509StoreBuilder;
    use openssl::x509::{X509Builder, X509NameBuilder};

    use super::*;

    /// A P-256 key and a self-signed certificate for `name`, like a Let's Encrypt ECDSA one.
    fn self_signed(name: &str, days: u32) -> (X509, PKey<Private>) {
        let group = EcGroup::from_curve_name(Nid::X9_62_PRIME256V1).unwrap();
        let key = PKey::from_ec_key(EcKey::generate(&group).unwrap()).unwrap();
        let mut subject = X509NameBuilder::new().unwrap();
        subject.append_entry_by_nid(Nid::COMMONNAME, name).unwrap();
        let subject = subject.build();
        let mut builder = X509Builder::new().unwrap();
        builder.set_version(2).unwrap();
        builder.set_subject_name(&subject).unwrap();
        builder.set_issuer_name(&subject).unwrap();
        builder.set_pubkey(&key).unwrap();
        builder.set_not_before(&Asn1Time::days_from_now(0).unwrap()).unwrap();
        builder.set_not_after(&Asn1Time::days_from_now(days).unwrap()).unwrap();
        builder.sign(&key, MessageDigest::sha256()).unwrap();
        (builder.build(), key)
    }

    #[test]
    fn signs_the_profile_so_the_signature_verifies() {
        let (certificate, key) = self_signed("mail.chiteshe.co.zw", 90);
        let signer = Signer::new(vec![certificate.clone()], key).unwrap();
        assert_eq!(signer.name(), "mail.chiteshe.co.zw");

        let profile = b"<?xml version=\"1.0\"?><plist/>";
        let envelope = Pkcs7::from_der(&signer.sign(profile).unwrap()).unwrap();

        let mut store = X509StoreBuilder::new().unwrap();
        store.add_cert(certificate).unwrap();
        let mut content = Vec::new();
        envelope
            .verify(
                &Stack::new().unwrap(),
                &store.build(),
                None,
                Some(&mut content),
                Pkcs7Flags::BINARY,
            )
            .unwrap();
        assert_eq!(content, profile, "the profile is inside, unchanged");
    }

    #[test]
    fn refuses_a_key_from_another_certificate_or_an_expired_one() {
        let (certificate, _) = self_signed("mail.chiteshe.co.zw", 90);
        let (_, other_key) = self_signed("mail.chiteshe.co.zw", 90);
        assert!(matches!(
            Signer::new(vec![certificate], other_key),
            Err(SigningError::KeyMismatch)
        ));

        let (current, key) = self_signed("mail.chiteshe.co.zw", 90);
        let mut old = X509Builder::new().unwrap();
        old.set_version(2).unwrap();
        old.set_subject_name(current.subject_name()).unwrap();
        old.set_issuer_name(current.subject_name()).unwrap();
        old.set_pubkey(&key).unwrap();
        old.set_not_before(&Asn1Time::from_unix(1_700_000_000).unwrap())
            .unwrap();
        old.set_not_after(&Asn1Time::from_unix(1_710_000_000).unwrap()).unwrap();
        old.sign(&key, MessageDigest::sha256()).unwrap();
        assert!(matches!(
            Signer::new(vec![old.build()], key),
            Err(SigningError::Expired(name)) if name == "mail.chiteshe.co.zw"
        ));
    }

    #[test]
    fn reads_pem_files_and_names_what_is_wrong() {
        let dir = tempfile::tempdir().unwrap();
        let (certificate, key) = self_signed("dav.chiteshe.co.zw", 90);
        let (cert_path, key_path) = (dir.path().join("fullchain.pem"), dir.path().join("privkey.pem"));
        std::fs::write(&cert_path, certificate.to_pem().unwrap()).unwrap();
        std::fs::write(&key_path, key.private_key_to_pem_pkcs8().unwrap()).unwrap();
        assert_eq!(
            Signer::load(&cert_path, &key_path).unwrap().name(),
            "dav.chiteshe.co.zw"
        );

        let missing = dir.path().join("nope.pem");
        assert!(matches!(
            Signer::load(&missing, &key_path),
            Err(SigningError::Read { path, .. }) if path == missing
        ));
        assert!(matches!(
            Signer::load(&key_path, &key_path),
            Err(SigningError::NoCertificate(path)) if path == key_path
        ));
        assert!(matches!(
            Signer::load(&cert_path, &cert_path),
            Err(SigningError::Pem {
                what: "private key",
                ..
            })
        ));
    }
}
