use laravel::Application;
use laravel::foundation::ApplicationBuilder;

/// Create a fresh application for tests, reading `.env.testing` or `.env` with the overrides below.
#[must_use]
pub fn create() -> Application {
    configure().create()
}

pub fn configure() -> ApplicationBuilder {
    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("APP_DEBUG", "true"),
            ("BCRYPT_ROUNDS", "4"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("FEATURE_STORE", "memory"),
            ("INERTIA_SSR", "false"),
            ("MAIL_MAILER", "log"),
            ("MAILSERVER_CONFIG_DIR", ""),
            ("MAIL_LOG_DIR", ""),
            ("MAILSERVER_DAV_HOSTNAME", ""),
            ("RADICALE_URL", ""),
            ("RADICALE_DIR", ""),
            ("DASHBOARD_MAIL_LOGIN", ""),
            ("DASHBOARD_MAIL_PASSWORD", ""),
            ("MOBILECONFIG_SIGNING_CERT", ""),
            ("MOBILECONFIG_SIGNING_KEY", ""),
            ("MAIL_DATA_DIR", ""),
            ("WEBMAIL_HOST", "webmail.test"),
            // A test that builds an export names its own folder; this one is never written.
            ("EXPORTS_DIR", "target/test-exports"),
            // Nothing listens here, so a test that submits mail sees "couldn't reach" at once.
            ("MAILSERVER_SUBMISSION_HOST", "127.0.0.1"),
            ("MAILSERVER_SUBMISSION_PORT", "9"),
            ("MAILSERVER_SUBMISSION_ALLOW_INVALID_CERTS", "false"),
            ("OTEL_SDK_DISABLED", "true"),
            ("QUEUE_CONNECTION", "sync"),
            ("SEARCH_ENGINE", "database"),
            ("SESSION_DRIVER", "memory"),
            ("SMS_SENDER", "log"),
            ("WORKFLOW_STORE", "memory"),
        ])
        .refresh_database()
}
