//! Errors carry a class. Callers decide from the class, never from the variant, and an error never holds the
//! value it refused (a query, a key, a URL with a credential in it).

/// What a caller may do about an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorClass {
    /// The request is wrong; asking again unchanged fails again.
    Invalid,
    /// The engine or the network is down or slow; ask again later.
    Unavailable,
    /// The engine refused us: a rate limit, a CAPTCHA, a block. Back off for longer each time (the cooldown).
    Throttled,
    /// The deployment is wrong (a missing key, a refused credential); asking again fails until it is fixed.
    Misconfigured,
    /// A bug or an answer the adapter could not read.
    Internal,
}

impl ErrorClass {
    /// A stable word for logs and metrics: never built from a value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Invalid => "invalid",
            Self::Unavailable => "unavailable",
            Self::Throttled => "throttled",
            Self::Misconfigured => "misconfigured",
            Self::Internal => "internal",
        }
    }
}

/// An error that knows its class.
pub trait Classify {
    /// The class of this error.
    fn class(&self) -> ErrorClass;
}

/// A value a constructor refused. It names the field, never the value.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{field}: {reason}")]
pub struct InvalidInput {
    /// The field.
    pub field: &'static str,
    /// Why, in words that hold no input.
    pub reason: &'static str,
}

impl InvalidInput {
    /// A refusal of `field`.
    #[must_use]
    pub const fn new(field: &'static str, reason: &'static str) -> Self {
        Self { field, reason }
    }
}

impl Classify for InvalidInput {
    fn class(&self) -> ErrorClass {
        ErrorClass::Invalid
    }
}

/// Why an [`Engine`](https://docs.rs/foundya-ports) did not answer.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EngineError {
    /// The engine did not answer in time, or could not be reached.
    #[error("the engine is unavailable: {0}")]
    Unavailable(&'static str),
    /// The engine refused us (HTTP 429, a CAPTCHA page, a block).
    #[error("the engine throttled the request: {0}")]
    Throttled(&'static str),
    /// A key or a credential is missing or refused.
    #[error("the engine is misconfigured: {0}")]
    Misconfigured(&'static str),
    /// The engine answered something this adapter cannot read.
    #[error("the engine's answer cannot be read: {0}")]
    Unreadable(&'static str),
    /// The request cannot be served by this engine as asked (for example no hops are left for an upstream).
    #[error("the request is refused by the engine: {0}")]
    Refused(&'static str),
}

impl Classify for EngineError {
    fn class(&self) -> ErrorClass {
        match self {
            Self::Unavailable(_) => ErrorClass::Unavailable,
            Self::Throttled(_) => ErrorClass::Throttled,
            Self::Misconfigured(_) => ErrorClass::Misconfigured,
            Self::Unreadable(_) => ErrorClass::Internal,
            Self::Refused(_) => ErrorClass::Invalid,
        }
    }
}

/// Why a reranker did not answer.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RerankError {
    /// The model's endpoint did not answer in time, or could not be reached.
    #[error("the reranker is unavailable: {0}")]
    Unavailable(&'static str),
    /// A key or a credential is missing or refused.
    #[error("the reranker is misconfigured: {0}")]
    Misconfigured(&'static str),
    /// The answer is not one score per document.
    #[error("the reranker's answer cannot be read: {0}")]
    Unreadable(&'static str),
}

impl Classify for RerankError {
    fn class(&self) -> ErrorClass {
        match self {
            Self::Unavailable(_) => ErrorClass::Unavailable,
            Self::Misconfigured(_) => ErrorClass::Misconfigured,
            Self::Unreadable(_) => ErrorClass::Internal,
        }
    }
}
