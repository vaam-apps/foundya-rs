//! OpenTelemetry for foundya-rs.
//!
//! * [`install`] sets up the process's `tracing` subscriber: the text log on stderr always, and, when the configuration
//!   names an OTLP endpoint, spans, metrics and logs exported over OTLP/HTTP (protobuf). Nothing is exported otherwise.
//! * [`CallerHeaders`] reads the request headers the configuration names (by default the identity stamp of an edge:
//!   `x-edge-sub`, `x-account-id`, `x-edge-kind`, and `x-request-id`) into a [`Caller`]. [`attach`] puts it on a request
//!   span and on every log written inside that span; [`Instruments`] adds only the headers marked `metric`.
//! * [`parent`] reads the W3C trace context (`traceparent`, `tracestate`) of a request, so its span continues the
//!   caller's trace.
//!
//! **A caller header is telemetry, never a credential.** foundya has no authentication of its own (the owner's decision
//! of 2026-12-03) and decides nothing from these values: anyone who reaches the listener can write them. They are as
//! true as the network in front of foundya makes them.

mod caller;
mod export;
mod logs;
mod metrics;

pub use caller::{Caller, CallerHeaders, MAX_VALUE_LEN, attach};
pub use export::{Guard, StartError, install, parent};
pub use logs::LogLayer;
pub use metrics::Instruments;

/// The name of the instrumentation scope, and the prefix of every target this crate exports.
pub const SCOPE: &str = "foundya";
