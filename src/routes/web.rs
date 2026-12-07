use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::middleware::{PreventRequestForgery, TrustHosts, ValidateSignature};
use laravel::prelude::*;

use crate::http::handlers::{
    aliases, calendar_profiles, calendars, dns_rechecks, domain_lookup, domains, exports, invitations, job_runs, logs,
    mail_autoconfig, mailboxes, overview, password_resets, password_suggestions, search, senders, session, settings,
    two_factor, two_factor_challenge, two_factor_recovery_codes, webmail,
};
use crate::http::middleware::{require_two_factor, touch_last_active};

pub fn routes(route: &mut Router) {
    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", session::create);
        route.post("/login", session::store);
        route.get("/two-factor", two_factor_challenge::create);
        route.post("/two-factor", two_factor_challenge::store);
        route.get("/invitations/{token}", invitations::show);
        route.post("/invitations/{token}", invitations::store);
        route.get("/forgot-password", password_resets::create);
        route.post("/forgot-password", password_resets::store);
        route.get("/reset-password/{token}", password_resets::show);
        route.post("/reset-password", password_resets::update);
    });

    route.middleware(Authenticate).group(|route| {
        route.post("/logout", session::destroy);
        route.get("/settings/two-factor", two_factor::show);
        route.post("/settings/two-factor", two_factor::store);
        route.delete("/settings/two-factor", two_factor::destroy);
        route.post("/settings/two-factor/recovery-codes", two_factor_recovery_codes::store);

        route
            .middleware((require_two_factor, touch_last_active))
            .group(|route| {
                route.get("/", overview::show);
                route.get("/domains", domains::index);
                route.get("/domains/new", domains::create);
                route.post("/domains", domains::store);
                route.get("/domains/{domain}", domains::show);
                route.delete("/domains/{domain}", domains::destroy);
                route.post("/domains/{domain}/dkim-keys", domains::dkim_keys::store);
                route.delete("/domains/{domain}/dkim-keys/{dkim_key}", domains::dkim_keys::destroy);
                route.get("/domains/{domain}/records", domains::records::show);
                route.get("/domains/{domain}/records/zone", domains::zone_file::show);
                route.get("/domains/{domain}/verify", domains::verify::show);
                route.get("/domains/{domain}/first-mailbox", domains::first_mailbox::create);
                route.post("/domains/{domain}/first-mailbox", domains::first_mailbox::store);
                route.post("/domains/{domain}/dns-checks", domains::dns_checks::store);
                route.get("/domain-lookup", domain_lookup::show);
                route.post("/dns-rechecks", dns_rechecks::store);
                route.get("/aliases", aliases::index);
                route.post("/aliases", aliases::store);
                route.put("/aliases/{alias}", aliases::update);
                route.delete("/aliases/{alias}", aliases::destroy);
                route.get("/mailboxes", mailboxes::index);
                route.post("/mailboxes", mailboxes::store);
                route.delete("/mailboxes/{mailbox}", mailboxes::destroy);
                route.put("/mailboxes/{mailbox}/password", mailboxes::password::update);
                route.put("/mailboxes/{mailbox}/quota", mailboxes::quota::update);
                route.post("/mailboxes/{mailbox}/suspension", mailboxes::suspension::store);
                route.delete("/mailboxes/{mailbox}/suspension", mailboxes::suspension::destroy);
                route.get("/mailboxes/{mailbox}/exports/create", mailboxes::exports::create);
                route.post("/mailboxes/{mailbox}/exports", mailboxes::exports::store);
                route.get("/exports/{mail_export}/download", exports::download::show);
                route.post("/password-suggestions", password_suggestions::store);
                route.get("/calendars", calendars::index);
                route.post("/calendars/shared", calendars::shared_calendars::store);
                route.delete(
                    "/calendars/shared/{shared_calendar}",
                    calendars::shared_calendars::destroy,
                );
                route.post("/calendars/shared/{shared_calendar}/shares", calendars::shares::store);
                route.put(
                    "/calendars/shared/{shared_calendar}/shares/{calendar_share}",
                    calendars::shares::update,
                );
                route.delete(
                    "/calendars/shared/{shared_calendar}/shares/{calendar_share}",
                    calendars::shares::destroy,
                );
                route.get(
                    "/mailboxes/{mailbox}/calendar-profile",
                    mailboxes::calendar_profile::show,
                );
                route.get(
                    "/mailboxes/{mailbox}/calendar-profile/qr",
                    mailboxes::calendar_profile_qr::show,
                );
                route.get("/sending", senders::index);
                route.post("/sending", senders::store);
                route.get("/sending/{sender}", senders::show);
                route.put("/sending/{sender}", senders::update);
                route.delete("/sending/{sender}", senders::destroy);
                route.post("/sending/{sender}/keys", senders::keys::store);
                route.post("/sending/{sender}/test-emails", senders::test_emails::store);
                route.get("/logs", logs::index);
                route.get("/logs/export", logs::export::show);
                route.get("/job-runs/{job_run}", job_runs::show);
                route.get("/search", search::index);
                settings_routes(route);
            });
    });

    mail_app_routes(route);

    // Opened on a phone that has no dashboard session; the signature limits it to 30 minutes.
    route
        .get("/calendar-profiles/{mailbox}", calendar_profiles::show)
        .middleware(ValidateSignature);

    route
        .fallback(async || laravel::abort(404))
        .without_middleware::<PreventRequestForgery>();
}

/// Mail apps asking how to connect, at `autoconfig.<domain>` and `autodiscover.<domain>`: any
/// host Stamba manages a domain for, so these skip the dashboard's own-host check.
fn mail_app_routes(route: &mut Router) {
    route
        .without_middleware::<TrustHosts>()
        .without_middleware::<PreventRequestForgery>()
        .group(|route| {
            route.get("/mail/config-v1.1.xml", mail_autoconfig::show);
            route.get("/.well-known/autoconfig/mail/config-v1.1.xml", mail_autoconfig::show);
            route.post("/autodiscover/autodiscover.xml", mail_autoconfig::store);
            route.post("/Autodiscover/Autodiscover.xml", mail_autoconfig::store);
        });
}

/// Webmail has its own address, so a dashboard session and a mailbox session never share a
/// cookie. The domain match replaces the dashboard's own-host check.
pub fn webmail_routes(route: &mut Router, host: &str) {
    route.domain(host).without_middleware::<TrustHosts>().group(|route| {
        route.get("/login", webmail::session::create);
        route.post("/login", webmail::session::store);
        route.middleware(webmail::require_mailbox).group(|route| {
            route.post("/logout", webmail::session::destroy);
            route.get("/", webmail::messages::index);
            route.get("/compose", webmail::letters::create);
            route.post("/letters", webmail::letters::store);
            route.post("/drafts", webmail::letters::drafts::store);
            route.get("/messages/{uid}", webmail::messages::show);
            route.get("/messages/{uid}/body", webmail::bodies::show);
            route.get("/messages/{uid}/attachments/{index}", webmail::attachments::show);
        });
    });
}

/// Settings › People and roles, Exports and Server; each handler admits admins only.
fn settings_routes(route: &mut Router) {
    route.get("/settings", settings::index);
    route.get("/settings/people", settings::people::index);
    route.post("/settings/people", settings::people::store);
    route.delete("/settings/people/{user}", settings::people::destroy);
    route.put("/settings/people/{user}/role", settings::roles::update);
    route.put("/settings/people/{user}/domains", settings::domain_assignments::update);
    route.post("/settings/people/{user}/invitation", settings::invitations::store);
    route.post(
        "/settings/people/{user}/invitation-link",
        settings::invitation_links::store,
    );
    route.post(
        "/settings/people/{user}/password-reset-link",
        settings::password_reset_links::store,
    );
    route.post(
        "/settings/people/{user}/two-factor-reset",
        settings::two_factor_resets::store,
    );
    route.get("/settings/exports", settings::exports::index);
    route.get("/settings/server", settings::server::show);
}
