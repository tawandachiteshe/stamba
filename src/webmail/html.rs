//! Making an email's HTML safe to show. Three layers, each enough to stop scripts on its own:
//! this clean-up, the [`policy`] header, and the sandboxed frame the page shows it in.

use std::borrow::Cow;
use std::collections::HashMap;
use std::hash::BuildHasher;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ammonia::{Builder, UrlRelative};

/// Picture types browsers show and that can't carry script.
pub const PICTURES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

#[derive(Debug)]
pub struct Cleaned {
    pub html: String,
    /// It has pictures on other servers, which tell the sender when and where it was opened.
    pub remote_pictures: bool,
}

/// `inline` maps a Content-ID to the `data:` address of that picture. Remote pictures are left
/// out unless `show_remote`.
#[must_use]
pub fn clean<S: BuildHasher + Send + Sync + 'static>(
    html: &str,
    inline: HashMap<String, String, S>,
    show_remote: bool,
) -> Cleaned {
    let remote = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&remote);
    let html = Builder::default()
        .add_tags(["font"])
        .add_generic_attributes(["style", "align", "valign", "bgcolor", "width", "height", "dir"])
        .add_tag_attributes("table", ["border", "cellpadding", "cellspacing"])
        .add_tag_attributes("font", ["color", "face", "size"])
        .url_schemes(["http", "https", "mailto", "tel", "cid", "data"].into())
        .url_relative(UrlRelative::Deny)
        .set_tag_attribute_value("a", "target", "_blank")
        .attribute_filter(move |tag, attribute, value| {
            let address = value.trim();
            let scheme = address
                .split_once(':')
                .map_or_default(|(scheme, _)| scheme.to_ascii_lowercase());
            match (tag, attribute) {
                ("img", "src") => match scheme.as_str() {
                    "cid" => inline.get(&address[4..]).cloned().map(Cow::Owned),
                    "data" => PICTURES
                        .iter()
                        .any(|kind| address[5..].to_ascii_lowercase().starts_with(kind))
                        .then_some(Cow::Borrowed(value)),
                    "http" | "https" => {
                        seen.store(true, Ordering::Relaxed);
                        show_remote.then_some(Cow::Borrowed(value))
                    }
                    _ => None,
                },
                (_, "href" | "src" | "cite") => {
                    matches!(scheme.as_str(), "http" | "https" | "mailto" | "tel").then_some(Cow::Borrowed(value))
                }
                // Backgrounds: the policy header blocks them unless remote pictures are shown.
                (_, "style") => {
                    if value.to_ascii_lowercase().contains("url(") {
                        seen.store(true, Ordering::Relaxed);
                    }
                    Some(Cow::Borrowed(value))
                }
                _ => Some(Cow::Borrowed(value)),
            }
        })
        .clean(html)
        .to_string();
    Cleaned {
        html,
        remote_pictures: remote.load(Ordering::Relaxed),
    }
}

/// A page of its own around cleaned HTML. Always on white, which is what senders design for.
#[must_use]
pub fn page(cleaned: &str) -> String {
    // `email_off` stops Cloudflare replacing addresses with a script the frame would never run.
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><base target=\"_blank\"><style>\
         html{{background:#fff;color:#17181a;color-scheme:light}}\
         body{{margin:0;padding:16px;font:14px/1.5 system-ui,sans-serif;overflow-wrap:anywhere;overflow-x:auto;overflow-y:hidden}}\
         img{{max-width:100%}}</style></head><body><!--email_off-->{cleaned}<!--/email_off--></body></html>"
    )
}

/// The Content-Security-Policy for [`page`]: nothing loads and nothing runs, except the styles
/// and pictures above. `allow-same-origin` only lets the webmail page measure its height.
#[must_use]
pub fn policy(show_remote: bool) -> String {
    let pictures = if show_remote { "data: https: http:" } else { "data:" };
    format!(
        "default-src 'none'; style-src 'unsafe-inline'; img-src {pictures}; form-action 'none'; \
         frame-ancestors 'self'; sandbox allow-same-origin allow-popups allow-popups-to-escape-sandbox"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cleaned(html: &str, show_remote: bool) -> Cleaned {
        let inline = HashMap::from([("logo@x".to_owned(), "data:image/png;base64,AAAA".to_owned())]);
        clean(html, inline, show_remote)
    }

    #[test]
    fn nothing_that_runs_survives() {
        let nasty = r#"<script>alert(1)</script><p onclick="alert(1)">Hi</p><a href="javascript:alert(1)">x</a>
            <a href="data:text/html,<script>1</script>">y</a><img src="x" onerror="alert(1)"><svg onload="alert(1)"></svg>
            <iframe src="https://evil.test"></iframe><form action="https://evil.test"><input name="password"></form>
            <img src="data:image/svg+xml,<svg/>"><base href="https://evil.test"><meta http-equiv="refresh" content="0">"#;
        let html = cleaned(nasty, true).html;
        for gone in [
            "script", "alert", "onerror", "data:", "svg", "iframe", "form", "input", "base", "meta", "evil",
        ] {
            assert!(!html.contains(gone), "{gone} in {html}");
        }
        assert!(html.contains("Hi"));
    }

    #[test]
    fn remote_pictures_wait_to_be_asked_for() {
        let html = r#"<img src="https://track.test/p.gif"><img src="cid:logo@x">"#;

        let hidden = cleaned(html, false);
        assert!(hidden.remote_pictures);
        assert!(!hidden.html.contains("track.test"));
        assert!(hidden.html.contains("data:image/png;base64,AAAA"));

        assert!(cleaned(html, true).html.contains("https://track.test/p.gif"));
        assert!(!cleaned(r#"<img src="cid:logo@x">"#, false).remote_pictures);
    }

    #[test]
    fn links_open_outside_and_layout_is_kept() {
        let html = cleaned(
            r#"<table bgcolor="red"><tr><td style="color:red"><a href="https://a.test">a</a></td></tr></table>"#,
            false,
        )
        .html;
        assert!(html.contains(r#"target="_blank""#) && html.contains("noopener"));
        assert!(html.contains(r#"bgcolor="red""#) && html.contains("color:red"));
    }
}
