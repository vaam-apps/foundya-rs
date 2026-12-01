//! The CrateStack server of foundya-rs.
//!
//! [`router`] builds the whole HTTP surface:
//!
//! | Route | What | Auth |
//! |---|---|---|
//! | `POST /mcp` | the MCP tool `web_search` (Streamable HTTP, protocol `2026-07-28`) | bearer token |
//! | `POST /v1/$procs/webSearch` | the same procedure over REST | bearer token |
//! | `GET /healthz`, `GET /readyz` | liveness, and readiness (at least one engine configured) | none |
//! | `GET`, `HEAD /.well-known/api-catalog` | the public API catalogue ([`catalog`], RFC 9727) | none |
//!
//! Every call but the health routes and the catalogue is authenticated before anything runs ([`auth`]): fail closed.

pub mod auth;
pub mod catalog;
mod procedures;

/// The code CrateStack generates from `schema/foundya.cstack`.
// Generated code, not ours: its lints are CrateStack's to fix.
#[allow(
    clippy::all,
    clippy::pedantic,
    missing_docs,
    non_camel_case_types,
    non_snake_case
)]
pub mod generated {
    cratestack::include_server_schema!("schema/foundya.cstack", db = None);
}

mod app;

pub use app::{ServerError, ServerOptions, router};
