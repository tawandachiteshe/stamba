//! An Apple configuration profile (`.mobileconfig`) that adds a mailbox's calendars and contacts
//! to an iPhone, iPad or Mac. It carries the server and username, never the password: iOS asks
//! for it while installing.

use laravel::str;

/// iOS and macOS only offer to install a profile served with this type.
pub const CONTENT_TYPE: &str = "application/x-apple-aspen-config";
const HTTPS_PORT: u16 = 443;

/// The profile for `address` on the public calendar host `dav_host` (`dav.chiteshe.co.zw`).
#[must_use]
pub fn apple(dav_host: &str, address: &str) -> String {
    let host = xml(dav_host);
    let user = xml(address);
    // Same identifier for the same mailbox, so installing it again replaces the old one.
    let id = format!("{}.{}", reverse(dav_host), xml(&address.replace('@', ".at.")));
    let principal = format!("/{user}/");
    let account = |kind: &str, product: &str, description: &str| {
        format!(
            "\t\t<dict>
\t\t\t<key>{kind}AccountDescription</key><string>{description}</string>
\t\t\t<key>{kind}HostName</key><string>{host}</string>
\t\t\t<key>{kind}Port</key><integer>{HTTPS_PORT}</integer>
\t\t\t<key>{kind}PrincipalURL</key><string>{principal}</string>
\t\t\t<key>{kind}UseSSL</key><true/>
\t\t\t<key>{kind}Username</key><string>{user}</string>
\t\t\t<key>PayloadDisplayName</key><string>{description}</string>
\t\t\t<key>PayloadIdentifier</key><string>{id}.{product}</string>
\t\t\t<key>PayloadType</key><string>com.apple.{product}.account</string>
\t\t\t<key>PayloadUUID</key><string>{uuid}</string>
\t\t\t<key>PayloadVersion</key><integer>1</integer>
\t\t</dict>
",
            uuid = str::uuid().to_string().to_uppercase(),
        )
    };
    let calendars = account("CalDAV", "caldav", &format!("Calendars ({user})"));
    let contacts = account("CardDAV", "carddav", &format!("Contacts ({user})"));

    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>PayloadContent</key>
	<array>
{calendars}{contacts}	</array>
	<key>PayloadDescription</key><string>Adds the calendars and contacts of {user}. You will be asked for the mailbox password.</string>
	<key>PayloadDisplayName</key><string>Calendars and contacts for {user}</string>
	<key>PayloadIdentifier</key><string>{id}</string>
	<key>PayloadRemovalDisallowed</key><false/>
	<key>PayloadType</key><string>Configuration</string>
	<key>PayloadUUID</key><string>{uuid}</string>
	<key>PayloadVersion</key><integer>1</integer>
</dict>
</plist>
"#,
        uuid = str::uuid().to_string().to_uppercase(),
    )
}

/// `dav.chiteshe.co.zw` → `zw.co.chiteshe.dav`, Apple's reverse-DNS identifier style.
fn reverse(host: &str) -> String {
    xml(&host.split('.').rev().collect::<Vec<_>>().join("."))
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::apple;

    #[test]
    fn holds_both_accounts_and_no_password() {
        let profile = apple("dav.chiteshe.co.zw", "farai@nyamhunga-consulting.com");

        assert!(profile.contains("<string>com.apple.caldav.account</string>"));
        assert!(profile.contains("<string>com.apple.carddav.account</string>"));
        assert!(profile.contains("<key>CalDAVPrincipalURL</key><string>/farai@nyamhunga-consulting.com/</string>"));
        assert!(profile.contains("<key>CardDAVHostName</key><string>dav.chiteshe.co.zw</string>"));
        assert!(profile.contains("<string>zw.co.chiteshe.dav.farai.at.nyamhunga-consulting.com</string>"));
        assert!(!profile.to_lowercase().contains("password</key>"));
    }

    #[test]
    fn escapes_what_it_puts_in_the_xml() {
        let profile = apple("dav.example.com", "a<b>&c@example.com");

        assert!(profile.contains("a&lt;b&gt;&amp;c@example.com"));
        assert!(!profile.contains("a<b>"));
    }
}
