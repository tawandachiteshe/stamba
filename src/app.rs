use laravel::foundation::ApplicationBuilder;
use laravel::http::middleware::TrustHosts;
use laravel::{Application, inertia, model};
use laravel_two_factor::TwoFactorServiceProvider;

use crate::config::mailserver::Webmail;
use crate::http::middleware::HandleInertiaRequests;
use crate::models::User;
use crate::routes;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_providers(|providers| {
            providers.add(TwoFactorServiceProvider);
        })
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, config| {
            let webmail = config.section::<Webmail>().host.clone().filter(|host| !host.is_empty());
            routing
                .web(move |route| {
                    if let Some(host) = &webmail {
                        routes::web::webmail_routes(route, host);
                    }
                    routes::web::routes(route);
                })
                .api(routes::api::routes)
                .api_prefix("/api/v1")
                .channels(routes::channels::routes)
                .health("/up");
        })
        .with_errors(|errors, config| {
            crate::http::error_page::register(errors, config.app.debug);
        })
        .with_middleware(|middleware, _| {
            // Dokploy's Traefik reaches the web container over a private Docker network; the web
            // container publishes no port, so only it can send X-Forwarded-For. Without this every
            // visitor would share Traefik's address, and the sign-in lockout with it.
            middleware.trust_proxies(["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16"]);
            // Mail apps reach Stamba as `autoconfig.<client domain>` (mail_autoconfig), so the global
            // check lets any host in; the dashboard itself still answers only at APP_URL's host,
            // which keeps reset links from being built on a forged Host.
            middleware.trust_hosts(["*"]);
            middleware.web(|web| {
                web.prepend(TrustHosts::new());
                web.append(inertia::middleware(HandleInertiaRequests));
            });
        })
}

#[must_use]
pub fn create() -> Application {
    configure().create()
}
