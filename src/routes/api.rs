use laravel::prelude::*;

use crate::http::handlers::api::emails;

/// Mounted at `/api/v1` (see `app.rs`).
pub fn routes(route: &mut Router) {
    route.post("/emails", emails::store);

    route.fallback(async || laravel::abort(404));
}
