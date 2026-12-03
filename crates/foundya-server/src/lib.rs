//! The CrateStack server of foundya-rs.
//!
//! [`router`] builds the whole HTTP surface:
//!
//! | Route | What |
//! |---|---|
//! | `POST /mcp` | the MCP tool `web_search` (Streamable HTTP, protocol `2026-07-28`) |
//! | `POST /v1/$procs/webSearch` | the same procedure over REST |
//! | `GET /healthz`, `GET /readyz` | liveness, and readiness (at least one engine configured) |
//! | `GET`, `HEAD /.well-known/api-catalog` | the public API catalogue (`cratestack::catalog`, RFC 9727) |
//!
//! No route authenticates ([`auth`]): the network in front of foundya decides who reaches it. Every route but the
//! health routes gets a span, the caller attributes and a request metric (`telemetry`).

pub mod auth;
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
mod telemetry;

pub use app::{ServerError, ServerOptions, router};
