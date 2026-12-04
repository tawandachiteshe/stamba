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
    /// DMS's config folder (`/tmp/docker-mailserver` inside DMS), mounted read-write here.
    #[env("MAILSERVER_CONFIG_DIR")]
    pub config_dir: Option<String>,
    /// DMS's `/var/log/mail`, mounted read-only here; `mail.log` shows when a change is live.
    #[env("MAIL_LOG_DIR")]
    pub log_dir: Option<String>,
    /// How long to wait for DMS to reload after a change (it normally takes 2-7 s).
    #[env("MAILSERVER_APPLY_TIMEOUT", seconds, default = 30)]
    pub apply_timeout: ExactDuration,
}
