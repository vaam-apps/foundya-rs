//! Who is calling: a bearer token from the configuration becomes CrateStack's `auth()`.
//!
//! Fail closed. With tokens configured, a request without exactly one `Authorization: Bearer <token>` header, or with a
//! token no configured one equals, is a `401` before any procedure runs. The comparison takes the same time whichever
//! byte differs, and every configured token is compared whatever the first one said. With `anonymous: true` (the
//! configuration must say it out loud) every request is the caller `caller`.
//!
//! The tokens are opaque shared secrets for service-to-service calls, not OAuth access tokens: there is no audience to
//! check, and no authorization server (ADR 0001).

use std::sync::Arc;

use cratestack::{
    AuthProvider, AuthRefusal, CratestackContext, CratestackError, Credential, RequestContext,
    Value,
};
use foundya_config::AuthConfig;
use foundya_domain::Secret;
use subtle::ConstantTimeEq;

/// The name every authenticated request runs as: `auth().sub`.
pub const CALLER: &str = "caller";

/// The `AuthProvider` over the configuration's [`AuthConfig`].
#[derive(Clone)]
pub struct TokenAuth {
    tokens: Option<Arc<Vec<Secret>>>,
}

impl std::fmt::Debug for TokenAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenAuth")
            .field("anonymous", &self.tokens.is_none())
            .finish_non_exhaustive()
    }
}

impl TokenAuth {
    /// The provider for `config`.
    #[must_use]
    pub fn new(config: &AuthConfig) -> Self {
        match config {
            AuthConfig::Tokens(tokens) => Self {
                tokens: Some(Arc::new(tokens.clone())),
            },
            AuthConfig::Anonymous => Self { tokens: None },
        }
    }

    /// Whether every request is accepted.
    #[must_use]
    pub fn is_anonymous(&self) -> bool {
        self.tokens.is_none()
    }

    fn accepts(&self, presented: &str) -> bool {
        let Some(tokens) = &self.tokens else {
            return true;
        };
        let mut ok = subtle::Choice::from(0);
        for token in tokens.iter() {
            ok |= token.expose().as_bytes().ct_eq(presented.as_bytes());
        }
        ok.into()
    }
}

/// The token of an `Authorization: Bearer <token>` header, or `None` (also for two such headers).
#[must_use]
pub fn bearer(headers: &cratestack::axum::http::HeaderMap) -> Option<&str> {
    let mut values = headers
        .get_all(cratestack::axum::http::header::AUTHORIZATION)
        .iter();
    let (Some(value), None) = (values.next(), values.next()) else {
        return None;
    };
    let token = value.to_str().ok()?.strip_prefix("Bearer ")?.trim();
    (!token.is_empty()).then_some(token)
}

fn refused(message: &str) -> CratestackError {
    AuthRefusal::unauthenticated(message)
        .with_challenge("Bearer")
        .into_error()
}

fn caller() -> CratestackContext {
    CratestackContext::authenticated([("sub".to_owned(), Value::String(CALLER.to_owned()))])
}

impl AuthProvider for TokenAuth {
    type Error = CratestackError;

    async fn authenticate(
        &self,
        request: &RequestContext<'_>,
    ) -> Result<CratestackContext, CratestackError> {
        if self.is_anonymous() {
            return Ok(caller());
        }
        let Some(token) = bearer(request.headers) else {
            return Err(refused("a bearer token is required"));
        };
        if self.accepts(token) {
            Ok(caller())
        } else {
            Err(refused("the bearer token is not accepted"))
        }
    }

    fn credential<'r>(&self, request: &RequestContext<'r>) -> Credential<'r> {
        if self.is_anonymous() {
            Credential::Unknown
        } else {
            Credential::bearer(request.headers)
        }
    }
}

#[cfg(test)]
mod tests {
    use cratestack::axum::http::{HeaderMap, HeaderValue, header};

    use super::*;

    fn auth(tokens: &[&str]) -> TokenAuth {
        TokenAuth::new(&AuthConfig::Tokens(
            tokens.iter().map(|t| Secret::new(*t)).collect(),
        ))
    }

    #[test]
    fn a_bearer_token_is_one_header_with_one_scheme() {
        let mut h = HeaderMap::new();
        assert_eq!(bearer(&h), None);
        h.append(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer abc"),
        );
        assert_eq!(bearer(&h), Some("abc"));
        h.append(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer def"),
        );
        assert_eq!(bearer(&h), None, "two headers are ambiguous");
        let mut basic = HeaderMap::new();
        basic.insert(header::AUTHORIZATION, HeaderValue::from_static("Basic abc"));
        assert_eq!(bearer(&basic), None);
        let mut empty = HeaderMap::new();
        empty.insert(header::AUTHORIZATION, HeaderValue::from_static("Bearer  "));
        assert_eq!(bearer(&empty), None);
    }

    #[test]
    fn any_configured_token_is_accepted_and_nothing_else() {
        let a = auth(&["first-token", "second-token"]);
        assert!(a.accepts("first-token") && a.accepts("second-token"));
        assert!(!a.accepts("first-toke") && !a.accepts("first-tokenx") && !a.accepts(""));
        assert!(!a.is_anonymous());
        assert!(TokenAuth::new(&AuthConfig::Anonymous).accepts("anything"));
    }

    #[test]
    fn the_debug_output_holds_no_token() {
        assert!(!format!("{:?}", auth(&["very-secret-token"])).contains("very-secret"));
    }
}
