//! Mail export (HANDOFF §3): a mailbox's mail, and optionally its calendars and contacts, in a
//! file to download. Built by a job from the Maildir, mounted read-only.

pub mod archive;
pub mod dav;
pub mod maildir;
pub mod notice;
