//! The types of foundya-rs. No I/O, no async runtime, no clock of its own: a [`Deadline`] holds an
//! [`Instant`](std::time::Instant) the caller read.
//!
//! * [`Query`] and [`SearchRequest`]: what is asked, with its [`Hops`] (the mesh's loop guard) and its [`Deadline`].
//! * [`RawHit`] and [`Hit`]: what one engine returned, and what the merge made of several.
//! * [`PdfText`]: what a PDF reader made of a file, and [`PdfError`], why it did not.
//! * [`Secret`]: a key or a token that never prints.
//! * [`EngineId`], [`InstanceId`]: names that cannot hold anything but `[a-z0-9_-]`.
//! * [`EngineError`] and friends, each with an [`ErrorClass`] through [`Classify`]: callers decide from the class, never from the variant.

mod error;
mod hits;
mod ids;
mod pdf;
mod request;
mod secret;

pub use error::{Classify, EngineError, ErrorClass, InvalidInput, RerankError};
pub use hits::{Hit, RawHit};
pub use ids::{EngineId, InstanceId};
pub use pdf::{PdfError, PdfText};
pub use request::{Deadline, Hops, MAX_QUERY_CHARS, MAX_VISITED, Query, SearchRequest};
pub use secret::Secret;
