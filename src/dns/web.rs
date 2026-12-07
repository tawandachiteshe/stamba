//! Asking a domain's web addresses what apps would get, where DNS alone can't tell: a proxied
//! name (Cloudflare's orange cloud) shows only the proxy's addresses, and a calendar server can
//! be found through a `/.well-known/` redirect instead of SRV records. Behind the [`Web`]
//! contract so tests can swap in a fake and never touch the network.

use std::time::Duration;

use async_trait::async_trait;
use laravel::container::singleton;
use laravel::http::client::{Client, reqwest};

/// As for DNS questions: long enough for a slow host, short enough that "Check now" feels quick.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
/// Mail-setup replies are a few kilobytes; nothing bigger is one.
const MAX_BODY_BYTES: usize = 64 * 1024;

/// What one address answered, before any redirect is followed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub location: Option<String>,
    pub body: String,
}

#[async_trait]
pub trait Web: Send + Sync {
    /// GETs `url`, or POSTs `post` as XML to it. `None` when nothing answered.
    async fn fetch(&self, url: &str, post: Option<&str>) -> Option<Reply>;
}

/// Asks the real addresses, never following redirects: where one points is the answer.
#[derive(Debug)]
pub struct LiveWeb {
    http: Client,
}

#[singleton(as = dyn Web)]
async fn live_web() -> laravel::Result<LiveWeb> {
    Ok(LiveWeb {
        http: Client::new().configure_transport(|transport| {
            transport
                .redirect(reqwest::redirect::Policy::none())
                .timeout(REQUEST_TIMEOUT)
        }),
    })
}

#[async_trait]
impl Web for LiveWeb {
    async fn fetch(&self, url: &str, post: Option<&str>) -> Option<Reply> {
        let request = match post {
            Some(body) => self.http.post(url).body(body.to_owned(), "text/xml; charset=utf-8"),
            None => self.http.get(url),
        };
        let response = request
            .await
            .inspect_err(|error| tracing::debug!(%error, url, "web check got no answer"))
            .ok()?;
        let mut body = response.text().into_owned();
        body.truncate(body.floor_char_boundary(MAX_BODY_BYTES));
        Some(Reply {
            status: response.status().as_u16(),
            location: response.header("location").map(str::to_owned),
            body,
        })
    }
}
