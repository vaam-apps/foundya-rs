//! The search service of foundya-rs: [`Searcher`].
//!
//! One search is:
//!
//! 1. the loop guard: a request that already visited this instance is refused ([`SearchError::Loop`]);
//! 2. a fan-out to every engine at once, each under its own timeout **and** the request's one deadline;
//! 3. a merge by Reciprocal Rank Fusion ([`foundya_merge`]) of whatever answered;
//! 4. optionally, a rerank of the best candidates by a `Reranker`, when the caller asked and one is configured.
//!
//! A search never fails because engines did: it answers what it got and an [`EngineReport`] per engine saying why the
//! others gave nothing, so "no results" is never a silent answer (the lesson of the SearXNG this replaces, ADR 0001).
//! No model is called unless `rerank` is asked for.

mod searcher;

pub use searcher::{
    EngineReport, EngineSlot, EngineStatus, Outcome, RerankStatus, SearchError, SearchOptions,
    Searcher, Settings,
};
