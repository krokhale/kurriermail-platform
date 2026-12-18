//! Hosted PostgreSQL foundation. Imported SQLite protocols remain a migration baseline.
pub mod auth;
pub mod client_auth;
mod compose;
pub mod content;
pub mod dav;
mod dav_content;
pub mod error;
pub mod events;
pub mod http;
pub mod jmap;
pub mod mail;
pub mod models;
pub mod mutations;
mod references;
pub mod runtime;
pub mod store;
mod submission;
mod threads;
