//! foundya authenticates no one (the owner's decision of 2026-12-03). Every request that reaches the listener runs as
//! the fixed caller `caller`; the network in front of foundya decides who reaches it (docs/security.md).
//!
//! CrateStack still asks an `AuthProvider` for every call, and its MCP guard refuses a context that names no caller.
//! [`OpenAccess`] answers with the fixed caller and reads no header: in particular, no caller header of the
//! configuration's `telemetry.caller` is ever looked at here. Those are telemetry, never a credential.
//!
//! One exception, and it decides nothing about who may call: the value of `x-edge-sub` (cut at 64 characters) is carried as
//! the claim `key`, so that `web_fetch` can share its capacity between callers (`foundya-fetch`'s per-caller cap). A caller
//! that writes another value only changes which share it uses; the cap on all callers together is the guard.

use cratestack::{
    AuthProvider, CratestackContext, CratestackError, Credential, RequestContext, Value,
};

/// The header whose value shares `web_fetch`'s capacity between callers: never a credential.
const KEY_HEADER: &str = "x-edge-sub";

/// The name every request runs as: `auth().sub`.
pub const CALLER: &str = "caller";

/// The `AuthProvider` that accepts every request as [`CALLER`].
#[derive(Clone, Copy, Debug, Default)]
pub struct OpenAccess;

impl AuthProvider for OpenAccess {
    type Error = CratestackError;

    async fn authenticate(
        &self,
        request: &RequestContext<'_>,
    ) -> Result<CratestackContext, CratestackError> {
        let key = request
            .headers
            .get(KEY_HEADER)
            .and_then(|value| value.to_str().ok())
            .map(|value| value.chars().take(64).collect::<String>())
            .unwrap_or_default();
        Ok(CratestackContext::authenticated([
            ("sub".to_owned(), Value::String(CALLER.to_owned())),
            ("key".to_owned(), Value::String(key)),
        ]))
    }

    fn credential<'r>(&self, _request: &RequestContext<'r>) -> Credential<'r> {
        Credential::Unknown
    }
}
