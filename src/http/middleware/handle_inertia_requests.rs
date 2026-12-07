use laravel::inertia::{self, Props, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::config::mailserver::MailServer;
use crate::models::{Domain, Role, User};

pub struct HandleInertiaRequests;

/// What every page may know about the signed-in user. Never the password hash or two-factor secret.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SignedInUser {
    name: String,
    email: String,
    role: Role,
    two_factor_enabled: bool,
}

impl From<&User> for SignedInUser {
    fn from(user: &User) -> Self {
        Self {
            name: user.name.clone(),
            email: user.email.clone(),
            role: user.role,
            two_factor_enabled: user.has_two_factor(),
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ServerSummary {
    hostname: String,
    public_ip: Option<String>,
    provider: Option<String>,
}

impl From<&MailServer> for ServerSummary {
    fn from(server: &MailServer) -> Self {
        Self {
            hostname: server.hostname.clone(),
            public_ip: server.public_ip.clone(),
            provider: server.provider.clone(),
        }
    }
}

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let user: Option<User> = request.user().await?;
        let config = laravel::config();

        let server = user
            .as_ref()
            .filter(|user| user.is_admin())
            .map(|_| ServerSummary::from(config.section::<MailServer>()));
        let owned_domains = match &user {
            Some(user) if !user.is_admin() => owned_domain_names(user).await?,
            _ => Vec::new(),
        };

        let pending_jobs = match &user {
            Some(user) => crate::http::handlers::job_runs::pending(user).await?,
            None => Vec::new(),
        };

        Ok(props! {
            name => config.app.name.clone(),
            user => user.as_ref().map(SignedInUser::from),
            server => server,
            ownedDomains => owned_domains,
            pendingJobs => pending_jobs,
            requestId => request.id().map(str::to_owned),
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }

    fn configure(&self, config: inertia::Config) -> inertia::Config {
        config.encrypt_history(true)
    }
}

async fn owned_domain_names(user: &User) -> laravel::Result<Vec<String>> {
    let domains = user.domains().query().order_by(Domain::name.asc()).get().await?;

    Ok(domains.into_iter().map(|domain| domain.name).collect())
}
