use laravel::config::Section;
use laravel::prelude::*;
use laravel::url;
use qrcode::QrCode;
use qrcode::render::svg;

use crate::config::mailserver::MailServer;
use crate::http::handlers::calendar_profiles;
use crate::models::{Mailbox, MailboxPolicy, User};

/// A phone camera can open this from a laptop screen; the link inside works for 30 minutes.
const LINK_MINUTES: i64 = 30;
/// Big enough for a phone camera at arm's length.
const SIZE_PX: u32 = 192;

/// The phone link as a QR code: an SVG made for each request, so it is fresh when shown.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    mailbox: Mailbox,
    server: Section<MailServer>,
) -> laravel::Result<Response> {
    user.authorize(MailboxPolicy::update, &mailbox).await?;
    if server.dav_hostname.as_deref().is_none_or(str::is_empty) {
        return Err(laravel::abort(404));
    }
    let link = url::temporary_signed_route(calendar_profiles::show, LINK_MINUTES.minutes(), &mailbox)?;
    let code = QrCode::new(link.as_bytes()).map_err(|error| laravel::Error::msg(error.to_string()))?;
    let image = code
        .render::<svg::Color<'_>>()
        .min_dimensions(SIZE_PX, SIZE_PX)
        .dark_color(svg::Color("#000000"))
        .light_color(svg::Color("#ffffff"))
        .build();
    Ok(image.with_headers([("content-type", "image/svg+xml"), ("cache-control", "no-store")]))
}
