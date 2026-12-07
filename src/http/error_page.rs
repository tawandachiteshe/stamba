//! A server failure during a page visit renders the `Error` page with the reason, a plain-language
//! cause, the fix and the request ID (`States.dc.html`), instead of a bare "500 Server Error".
//! Debug mode keeps the framework's debug page, and JSON requests keep their JSON body.

use std::io;

use laravel::db::{QueryError, sqlx};
use laravel::errors::Errors;
use laravel::http::{Request, Response};
use laravel::inertia::props;
use serde::Serialize;

/// The page component the Inertia middleware also uses for 4xx errors.
const COMPONENT: &str = "Error";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Database,
    FileRefused,
    FileMissing,
    Unknown,
}

/// What the page shows about a failure.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    pub status: u16,
    pub kind: Kind,
    /// The heading; also `message`, which the page reads for 4xx errors.
    pub message: &'static str,
    pub cause: &'static str,
    pub fix: &'static str,
    /// The exact error, when it can't carry user data: an operating-system or connection error.
    /// Query errors can quote a bound value, so they never get one.
    pub detail: Option<String>,
    pub request_id: Option<String>,
}

impl Failure {
    #[must_use]
    pub fn of(error: &laravel::Error, request_id: Option<&str>) -> Self {
        let (kind, detail) = classify(error);
        let (message, cause, fix) = match kind {
            Kind::Database => (
                "Can't reach the dashboard's database",
                "The dashboard couldn't read or write its own database (Postgres).",
                "Try again in a moment. If it keeps failing, check that the Postgres service is running and that the dashboard's DB_ settings point at it.",
            ),
            Kind::FileRefused => (
                "Can't open a file shared with the mail server",
                "The dashboard isn't allowed to open a file or folder it shares with docker-mailserver or Radicale.",
                "Check that the folder belongs to the user the dashboard runs as. Settings › Server shows which folder is refused.",
            ),
            Kind::FileMissing => (
                "A shared file or folder is missing",
                "A file or folder the dashboard expects isn't there, usually because a volume isn't mounted.",
                "Check that every volume is mounted where its setting says. Settings › Server shows which one is missing.",
            ),
            Kind::Unknown => (
                "This page couldn't be loaded",
                "The dashboard failed while answering, for a reason it has no explanation for.",
                "Try again. If it keeps failing, the request ID below finds the full error in the dashboard's log.",
            ),
        };
        Self {
            status: error.status().as_u16(),
            kind,
            message,
            cause,
            fix,
            detail,
            request_id: request_id.map(str::to_owned),
        }
    }
}

fn classify(error: &laravel::Error) -> (Kind, Option<String>) {
    for cause in error.chain() {
        if let Some(io) = cause.downcast_ref::<io::Error>() {
            match io.kind() {
                io::ErrorKind::PermissionDenied => return (Kind::FileRefused, Some(io.to_string())),
                io::ErrorKind::NotFound => return (Kind::FileMissing, Some(io.to_string())),
                _ => {}
            }
        }
        if let Some(failed) = cause.downcast_ref::<sqlx::Error>() {
            let detail = match failed {
                sqlx::Error::PoolTimedOut | sqlx::Error::PoolClosed | sqlx::Error::Io(_) => Some(failed.to_string()),
                _ => None,
            };
            return (Kind::Database, detail);
        }
        if cause.is::<QueryError>() {
            return (Kind::Database, None);
        }
    }
    (Kind::Unknown, None)
}

/// Renders failures on page visits with [`Failure`]. Not in debug mode, whose page shows more.
pub fn register(errors: &mut Errors, debug: bool) {
    if debug {
        return;
    }
    errors.respond(|response, error, request| render(error, request).unwrap_or(response));
}

fn render(error: &laravel::Error, request: &Request) -> Option<Response> {
    let status = error.status();
    if !status.is_server_error() || request.expects_json() {
        return None;
    }
    let page = request
        .inertia()?
        .render(COMPONENT, props! { error => Failure::of(error, request.id()) });
    Some(Response::new(page).with_status(status))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_cause_from_the_error_chain() {
        let refused = laravel::Error::from(io::Error::from(io::ErrorKind::PermissionDenied));
        let failure = Failure::of(&refused.context("reading postfix-accounts.cf"), Some("01JEQ9"));
        assert_eq!(failure.kind, Kind::FileRefused);
        assert_eq!(failure.detail.as_deref(), Some("permission denied"));
        assert_eq!(failure.request_id.as_deref(), Some("01JEQ9"));

        let database = laravel::Error::from(sqlx::Error::PoolTimedOut);
        assert_eq!(Failure::of(&database, None).kind, Kind::Database);

        let other = Failure::of(&laravel::Error::msg("boom"), None);
        assert_eq!((other.kind, other.detail), (Kind::Unknown, None));
    }
}
