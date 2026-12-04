use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::middleware::PreventRequestForgery;
use laravel::prelude::*;

use crate::http::handlers::{overview, session, two_factor, two_factor_challenge};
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
        });
    });

    route
        .fallback(async || laravel::abort(404))
        .without_middleware::<PreventRequestForgery>();
}
