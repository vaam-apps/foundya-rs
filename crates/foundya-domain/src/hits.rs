use serde::{Deserialize, Serialize};

use crate::ids::EngineId;

/// One result as one engine returned it, before the merge. `url` is as the engine gave it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawHit {
    /// The page's address.
    pub url: String,
    /// The page's title; may be empty.
    pub title: String,
    /// A passage or description; may be empty.
    pub snippet: String,
}

impl RawHit {
    /// A hit.
    #[must_use]
    pub fn new(
        url: impl Into<String>,
        title: impl Into<String>,
        snippet: impl Into<String>,
    ) -> Self {
        Self {
            url: url.into(),
            title: title.into(),
            snippet: snippet.into(),
        }
    }
}

/// One merged result: the engines that returned it, and its fused score.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hit {
    /// The address as the best-ranked engine gave it. Two engines' answers are compared by its normalised key.
    pub url: String,
    /// The best title any engine gave.
    pub title: String,
    /// The longest snippet any engine gave.
    pub snippet: String,
    /// Every engine that returned this page, in the order they were first seen.
    pub engines: Vec<EngineId>,
    /// The Reciprocal Rank Fusion score, or the reranker's when one ran. Higher is better; only comparable within one
    /// answer.
    pub score: f64,
}
