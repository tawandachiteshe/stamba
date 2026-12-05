use std::path::{Path, PathBuf};

use super::Domain;

/// The DMS config folder (`/tmp/docker-mailserver` inside the DMS container), mounted read-write.
#[derive(Debug, Clone)]
pub struct ConfigDir(PathBuf);

impl ConfigDir {
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self(root.into())
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.0
    }

    #[must_use]
    pub fn accounts(&self) -> PathBuf {
        self.0.join("postfix-accounts.cf")
    }

    #[must_use]
    pub fn aliases(&self) -> PathBuf {
        self.0.join("postfix-virtual.cf")
    }

    #[must_use]
    pub fn quotas(&self) -> PathBuf {
        self.0.join("dovecot-quotas.cf")
    }

    /// Must exist when DMS starts, or Postfix never consults it (S2).
    #[must_use]
    pub fn send_access(&self) -> PathBuf {
        self.0.join("postfix-send-access.cf")
    }

    /// Must exist when DMS starts, or Postfix never consults it (S2).
    #[must_use]
    pub fn receive_access(&self) -> PathBuf {
        self.0.join("postfix-receive-access.cf")
    }

    /// Matches the path template in DMS's `dkim_signing.conf` (S1).
    #[must_use]
    pub fn dkim_key(&self, domain: &Domain, selector: &str) -> PathBuf {
        self.0.join("rspamd/dkim").join(format!("{domain}-{selector}.private"))
    }

    /// Which From addresses each sender may use; listed in `postfix-main.cf` (S5).
    #[must_use]
    pub fn sender_logins(&self) -> PathBuf {
        self.0.join("stamba-sender-logins.cf")
    }

    /// Senders' sending limits. DMS watches `rspamd/`, so writing this reloads Postfix too (S5).
    #[must_use]
    pub fn ratelimit(&self) -> PathBuf {
        self.0.join("rspamd/override.d/ratelimit.conf")
    }

    /// Where `sieve-pipe/stamba-invite` drops meeting invites for the dashboard. DMS doesn't
    /// watch it, so writing or emptying it reloads nothing.
    #[must_use]
    pub fn invites(&self) -> PathBuf {
        self.0.join("stamba-invites")
    }

    #[must_use]
    pub fn dkim_selectors(&self) -> PathBuf {
        self.0.join("rspamd/dkim_selectors.map")
    }
}
