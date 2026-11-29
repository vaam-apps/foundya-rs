//! The cases the macros run.

use std::time::{Duration, Instant};

use foundya_domain::{Classify, Deadline, ErrorClass, Hops, Query, SearchRequest};

/// The query every engine under test is arranged to answer.
pub const QUERY: &str = "rust language";

/// A request for [`QUERY`], due in 10 seconds.
#[must_use]
pub fn request(limit: usize) -> SearchRequest {
    request_due(limit, Duration::from_secs(10))
}

fn request_due(limit: usize, budget: Duration) -> SearchRequest {
    let query = Query::new(QUERY).unwrap_or_else(|_| unreachable_query());
    SearchRequest::new(
        query,
        limit,
        Hops::new(1),
        Deadline::after(Instant::now(), budget),
    )
}

#[allow(clippy::panic)]
fn unreachable_query() -> Query {
    panic!("QUERY is a valid query")
}

/// The cases of an [`Engine`](foundya_ports::Engine).
pub mod engine_cases {
    use foundya_ports::Engine;

    use super::*;

    /// At most `limit` hits, best first, each with an `http` or `https` URL, and at least one.
    pub async fn answers_within_limit(engine: &dyn Engine) {
        let hits = engine
            .search(&request(3))
            .await
            .expect("the engine answers");
        assert!(
            !hits.is_empty(),
            "the engine was arranged to answer, and returned nothing"
        );
        assert!(hits.len() <= 3, "{} hits for a limit of 3", hits.len());
        for hit in &hits {
            assert!(
                hit.url.starts_with("http://") || hit.url.starts_with("https://"),
                "a hit's URL is http or https"
            );
        }
    }

    /// `id` does not change between calls.
    pub fn stable_id(engine: &dyn Engine) {
        assert_eq!(engine.id(), engine.id());
        assert!(!engine.id().as_str().is_empty());
    }

    /// With no time left, the engine answers an error promptly instead of running.
    pub async fn expired_deadline(engine: &dyn Engine) {
        let started = Instant::now();
        let result = engine.search(&request_due(3, Duration::ZERO)).await;
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "an expired deadline was run past"
        );
        if let Err(e) = result {
            assert_eq!(
                e.class(),
                ErrorClass::Unavailable,
                "an expired deadline is unavailable"
            );
        }
        // An engine that answered from a cache before looking at the clock is fine too.
    }

    /// A refusal is `Throttled`, never an empty `Ok`.
    pub async fn refusal_is_throttled(engine: &dyn Engine) {
        let error = engine
            .search(&request(3))
            .await
            .expect_err("the site refused; an empty Ok hides it");
        assert_eq!(error.class(), ErrorClass::Throttled);
    }
}

/// The cases of a [`Reranker`](foundya_ports::Reranker).
pub mod reranker_cases {
    use foundya_ports::{RerankDocument, Reranker};

    use super::*;

    /// One finite score per document.
    pub async fn one_score_per_document(reranker: &dyn Reranker) {
        let query = Query::new(QUERY).expect("a query");
        let docs = [
            RerankDocument {
                title: "The Rust Programming Language",
                snippet: "A language empowering everyone.",
            },
            RerankDocument {
                title: "Rust (game)",
                snippet: "A survival video game.",
            },
            RerankDocument {
                title: "Rust (fungus)",
                snippet: "A plant disease.",
            },
        ];
        let scores = reranker
            .rerank(&query, &docs)
            .await
            .expect("the reranker answers");
        assert_eq!(scores.len(), docs.len());
        assert!(scores.iter().all(|s| s.is_finite()));
    }

    /// Nothing to score is nothing back, not an error.
    pub async fn empty_is_empty(reranker: &dyn Reranker) {
        let query = Query::new(QUERY).expect("a query");
        let scores = reranker
            .rerank(&query, &[])
            .await
            .expect("an empty list is fine");
        assert!(scores.is_empty());
    }
}
