//! The only code that touches docker-mailserver's files (HANDOFF §2). No framework types live here,
//! so every rule is unit-tested against fixtures in `tests/fixtures/dms/`. All I/O is blocking:
//! callers run it on a blocking thread.

mod address;
pub mod apply;
pub(crate) mod atomic;
pub mod crypt;
pub mod dkim;
pub mod files;
pub mod import;
pub mod ops;
mod paths;
pub mod senders;

pub use address::{Address, AddressError, Domain};
pub use paths::ConfigDir;
