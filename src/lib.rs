pub mod addresses;
mod app;
pub mod calendars;
pub mod config;
mod console;
pub mod dkim_rotation;
pub mod dns;
pub mod events;
pub mod exports;
pub mod http;
pub mod invitations;
pub mod jobs;
pub mod listeners;
pub mod maillog;
pub mod mailserver;
pub mod models;
pub mod password_resets;
pub mod routes;
#[path = "../database/seeders/mod.rs"]
pub mod seeders;
pub mod server_checks;
pub mod submission;
pub mod testing;
pub mod webmail;

pub use app::{configure, create};
