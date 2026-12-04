use laravel::config::Section;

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
}
