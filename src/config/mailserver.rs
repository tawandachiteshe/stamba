use laravel::config::Section;
use laravel::time::ExactDuration;

/// The docker-mailserver this dashboard manages. Shown to admins only (HANDOFF §6: owners see no server details).
#[derive(Debug, Clone, Section)]
pub struct MailServer {
    /// The host name mail clients connect to, such as `mail.chiteshe.co.zw`.
    #[env("MAILSERVER_HOSTNAME", default = "mail.example.test")]
    pub hostname: String,
    /// The server's public IPv4 address, for the sidebar and DNS records.
    #[env("MAILSERVER_PUBLIC_IP")]
    pub public_ip: Option<String>,
    /// Where the server runs, such as `hetzner`; a label only.
    #[env("MAILSERVER_PROVIDER")]
    pub provider: Option<String>,
    /// The calendar server (Radicale) for CalDAV/CardDAV SRV records, such as `dav.chiteshe.co.zw`.
    #[env("MAILSERVER_DAV_HOSTNAME")]
    pub dav_hostname: Option<String>,
    /// Radicale as the dashboard reaches it, such as `http://radicale:5232`. New mailboxes get
    /// their calendar and address book through it (HANDOFF §4).
    #[env("RADICALE_URL")]
    pub radicale_url: Option<String>,
    /// Radicale's data folder, mounted read-write here: `rights` (who may open what) and
    /// `collections/` (its storage). Sharing writes both (Phase 7).
    #[env("RADICALE_DIR")]
    pub radicale_dir: Option<String>,
    /// DMS's config folder (`/tmp/docker-mailserver` inside DMS), mounted read-write here.
    #[env("MAILSERVER_CONFIG_DIR")]
    pub config_dir: Option<String>,
    /// DMS's `/var/log/mail`, mounted read-only here; `mail.log` shows when a change is live.
    #[env("MAIL_LOG_DIR")]
    pub log_dir: Option<String>,
    /// Where the worker hands over API mail, signed in as the sender (HANDOFF §5). Defaults to
    /// `hostname`; inside Docker it may be the mail server's service name.
    #[env("MAILSERVER_SUBMISSION_HOST")]
    pub submission_host: Option<String>,
    /// Submission port with STARTTLS.
    #[env("MAILSERVER_SUBMISSION_PORT", default = 587)]
    pub submission_port: u16,
    /// Require STARTTLS. Turn off only where the mail server has no certificate and the
    /// connection never leaves the machine, like the lab: the sender's password goes in clear.
    #[env("MAILSERVER_SUBMISSION_TLS", default = true)]
    pub submission_tls: bool,
    /// Accept a certificate that doesn't match `submission_host`, such as the lab's self-signed
    /// one or a service name inside Docker. The connection stays encrypted.
    #[env("MAILSERVER_SUBMISSION_ALLOW_INVALID_CERTS", default = false)]
    pub submission_allow_invalid_certs: bool,
    /// How long to wait for DMS to reload after a change (it normally takes 2-7 s).
    #[env("MAILSERVER_APPLY_TIMEOUT", seconds, default = 30)]
    pub apply_timeout: ExactDuration,
}

impl MailServer {
    /// Where to submit mail as a sender, waiting at most `timeout` for each reply.
    #[must_use]
    pub fn submission(&self, timeout: std::time::Duration) -> crate::submission::Server {
        crate::submission::Server {
            host: self
                .submission_host
                .clone()
                .filter(|host| !host.is_empty())
                .unwrap_or_else(|| self.hostname.clone()),
            port: self.submission_port,
            tls: self.submission_tls,
            allow_invalid_certs: self.submission_allow_invalid_certs,
            timeout,
        }
    }
}

/// The dashboard's own mailbox (PLAN D2), a send-only DMS account made by hand once, such as
/// `dashboard@chiteshe.co.zw`. The dashboard signs in as it to send mail of its own: answers to
/// meeting invites go out with the person's address in From and this one on the envelope, so
/// bounces come here.
#[derive(Clone, Section)]
pub struct DashboardMailbox {
    #[env("DASHBOARD_MAIL_LOGIN")]
    pub login: Option<String>,
    #[env("DASHBOARD_MAIL_PASSWORD")]
    pub password: Option<String>,
}

impl DashboardMailbox {
    /// The login and password, if both are set.
    #[must_use]
    pub fn credentials(&self) -> Option<(&str, &str)> {
        let login = self.login.as_deref().filter(|login| !login.is_empty())?;
        let password = self.password.as_deref().filter(|password| !password.is_empty())?;
        Some((login, password))
    }
}

impl std::fmt::Debug for DashboardMailbox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DashboardMailbox")
            .field("login", &self.login)
            .field("password", &self.password.as_ref().map(|_| "[redacted]"))
            .finish()
    }
}

/// The certificate that signs `.mobileconfig` profiles, so iOS shows them as verified: in
/// production the Let's Encrypt files DMS uses, mounted read-only. Both unset: unsigned.
#[derive(Debug, Clone, Section)]
pub struct ProfileSigning {
    /// `fullchain.pem`: the certificate, then its intermediates.
    #[env("MOBILECONFIG_SIGNING_CERT")]
    pub certificate: Option<String>,
    /// `privkey.pem`.
    #[env("MOBILECONFIG_SIGNING_KEY")]
    pub key: Option<String>,
}

impl ProfileSigning {
    /// Both paths, if both are set.
    #[must_use]
    pub fn paths(&self) -> Option<(std::path::PathBuf, std::path::PathBuf)> {
        let set = |value: &Option<String>| value.as_deref().filter(|value| !value.is_empty()).map(Into::into);
        Some((set(&self.certificate)?, set(&self.key)?))
    }
}

/// Mail export (HANDOFF §3): where mailboxes are read from and where finished files wait.
#[derive(Debug, Clone, Section)]
pub struct MailExports {
    /// DMS's `/var/mail`, mounted read-only: each mailbox's Maildir is `<domain>/<local part>/`.
    #[env("MAIL_DATA_DIR")]
    pub mail_dir: Option<String>,
    /// Where finished exports wait to be downloaded. The web process and the workers must share
    /// it (one volume in Dokploy).
    #[env("EXPORTS_DIR", default = "storage/app/exports")]
    pub exports_dir: String,
}

impl MailExports {
    /// The mailbox folder for `address`, if mail data is mounted.
    #[must_use]
    pub fn maildir(&self, address: &crate::mailserver::Address) -> Option<std::path::PathBuf> {
        let root = self.mail_dir.as_deref().filter(|dir| !dir.is_empty())?;
        let local = address.local_part();
        // An address may hold `/` or be `..`; neither may lead out of the mail folder.
        if local.contains('/') || local.starts_with('.') {
            return None;
        }
        Some(std::path::Path::new(root).join(address.domain()).join(local))
    }
}

/// Webmail, for people reading their own mailbox in the browser.
#[derive(Debug, Clone, Section)]
pub struct Webmail {
    /// Its address, such as `webmail.umbiro.com`. Empty: no webmail.
    #[env("WEBMAIL_HOST")]
    pub host: Option<String>,
    /// Where IMAP over TLS answers; defaults to `MAILSERVER_HOSTNAME`.
    #[env("MAILSERVER_IMAP_HOST")]
    pub imap_host: Option<String>,
    #[env("MAILSERVER_IMAP_PORT", default = 993)]
    pub imap_port: u16,
    /// Accept a certificate that doesn't match, such as the lab's self-signed one.
    #[env("MAILSERVER_IMAP_ALLOW_INVALID_CERTS", default = false)]
    pub imap_allow_invalid_certs: bool,
    /// The biggest message the mail server takes, in bytes: Postfix's `message_size_limit`,
    /// which DMS sets from `POSTFIX_MESSAGE_SIZE_LIMIT`.
    #[env("MAILSERVER_MESSAGE_SIZE_LIMIT", default = 10_240_000)]
    pub message_size_limit: usize,
}

impl Webmail {
    /// How much of that files may take: email writes them a third longer, and the text needs room.
    #[must_use]
    pub fn max_file_bytes(&self) -> usize {
        self.message_size_limit / 100 * 70
    }
}
