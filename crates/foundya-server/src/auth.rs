//! foundya authenticates no one (the owner's decision of 2026-12-03). Every request that reaches the listener runs as
//! the fixed caller `caller`; the network in front of foundya decides who reaches it (README.md, "Security").
//!
//! CrateStack still asks an `AuthProvider` for every call, and its MCP guard refuses a context that names no caller.
//! [`OpenAccess`] answers with the fixed caller and reads no header: in particular, no caller header of the
//! configuration's `telemetry.caller` is ever looked at here. Those are telemetry, never a credential.

use cratestack::{
    AuthProvider, CratestackContext, CratestackError, Credential, RequestContext, Value,
};

/// The name every request runs as: `auth().sub`.
pub const CALLER: &str = "caller";

/// The `AuthProvider` that accepts every request as [`CALLER`].
#[derive(Clone, Copy, Debug, Default)]
pub struct OpenAccess;

impl AuthProvider for OpenAccess {
    type Error = CratestackError;

    async fn authenticate(
        &self,
        _request: &RequestContext<'_>,
    ) -> Result<CratestackContext, CratestackError> {
        Ok(CratestackContext::authenticated([(
            "sub".to_owned(),
            Value::String(CALLER.to_owned()),
        )]))
    }

    fn credential<'r>(&self, _request: &RequestContext<'r>) -> Credential<'r> {
        Credential::Unknown
    }
}
