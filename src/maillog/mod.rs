//! Reading DMS's `mail.log` (mounted read-only): a cursor that survives restarts and log
//! rotation, and parsers for the lines the dashboard cares about.

pub mod dovecot;
pub mod postfix;
pub mod rspamd;
pub mod store;
pub mod tail;
