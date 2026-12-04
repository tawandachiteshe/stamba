use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::middleware::PreventRequestForgery;
use laravel::prelude::*;

use crate::http::handlers::{
    dns_rechecks, domain_lookup, domains, overview, session, two_factor, two_factor_challenge,
};
use crate::http::middleware::require_two_factor;

pub fn routes(route: &mut Router) {
    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", session::create);
        route.post("/login", session::store);
        route.get("/two-factor", two_factor_challenge::create);
        route.post("/two-factor", two_factor_challenge::store);
    });

    route.middleware(Authenticate).group(|route| {
        route.post("/logout", session::destroy);
        route.get("/settings/two-factor", two_factor::show);
        route.post("/settings/two-factor", two_factor::store);

        route.middleware(require_two_factor).group(|route| {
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
            route.post("/domains/{domain}/dns-checks", domains::dns_checks::store);
            route.get("/domain-lookup", domain_lookup::show);
            route.post("/dns-rechecks", dns_rechecks::store);
        });
    });

    route
        .fallback(async || laravel::abort(404))
        .without_middleware::<PreventRequestForgery>();
}
