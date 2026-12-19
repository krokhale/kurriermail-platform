//! Hosted PostgreSQL foundation. Imported SQLite protocols remain a migration baseline.
pub mod auth;
mod blob_route;
pub mod body_cache;
mod changes;
pub mod client_auth;
mod compose;
pub mod content;
mod copy;
mod creation_ids;
pub mod dav;
mod dav_content;
pub mod error;
pub mod events;
mod get;
pub mod http;
mod imports;
pub mod jmap;
pub mod mail;
mod mailbox_query;
pub mod models;
pub mod mutations;
mod query;
mod references;
pub mod runtime;
pub mod store;
mod submission;
mod threads;

mod provider;

mod provider_events;

#[cfg(test)]
mod provider_tests;

mod provider_threads;

mod email_mutation;
mod email_parse;
mod header_cache;
pub mod header_cache_operator;
mod header_get;
mod header_projection;
mod mime_parts;
mod reply_context;
