use laravel::inertia::{self, Props, props};
use laravel::prelude::*;

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    #[expect(
        clippy::unused_async_trait_impl,
        reason = "the inertia::Middleware trait requires an async share"
    )]
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        Ok(props! {
            name => laravel::config().app.name.clone(),
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}
