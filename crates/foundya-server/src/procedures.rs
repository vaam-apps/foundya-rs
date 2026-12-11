//! The procedure body of `schema/foundya.cstack`.
//!
//! The generated router (and the MCP table) has checked `@allow` (every request runs as the fixed caller: `crate::auth`)
//! and validated the arguments before this runs. All that is left is to translate to the core and back, and to record
//! each engine's part in the engine histogram.

use std::sync::Arc;
use std::time::Duration;

use cratestack::{CratestackContext, CratestackError};
use foundya_core::{EngineStatus, Outcome, RerankStatus, SearchError, SearchOptions, Searcher};
use foundya_domain::{Classify, ErrorClass, Hops, InstanceId, Query};
use foundya_fetch::{FetchError, Fetcher};
use foundya_telemetry::Instruments;

use crate::generated::cratestack_schema::{
    self, Cratestack, EngineReport, FetchResult, SearchHit, SearchResult, procedures,
};

/// The procedure registry.
#[derive(Clone)]
pub struct Procedures {
    pub(crate) searcher: Arc<Searcher>,
    pub(crate) instruments: Arc<Instruments>,
    pub(crate) fetcher: Arc<Fetcher>,
}

fn bad(message: &str) -> CratestackError {
    CratestackError::BadRequest(message.to_owned())
}

fn options(args: cratestack_schema::SearchArgs) -> Result<SearchOptions, CratestackError> {
    let query = Query::new(&args.query)
        .map_err(|_| bad("query: must be 1 to 400 characters without control characters"))?;
    let limit = args.limit.map_or(10, |l| usize::try_from(l).unwrap_or(10));
    let mut options = SearchOptions::new(query, limit);
    options.language = args.language;
    options.rerank = args.rerank.unwrap_or(false);
    options.budget = args
        .budgetMs
        .and_then(|ms| u64::try_from(ms).ok())
        .map(Duration::from_millis);
    if let Some(hops) = args.hops {
        let remaining =
            u8::try_from(hops.remaining).map_err(|_| bad("hops.remaining: out of range"))?;
        let visited = hops
            .visited
            .into_iter()
            .map(InstanceId::new)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| bad("hops.visited: not instance names"))?;
        options.hops =
            Some(Hops::from_parts(remaining, visited).map_err(|_| bad("hops: unusable"))?);
    }
    Ok(options)
}

fn result(instance: &str, outcome: Outcome) -> SearchResult {
    SearchResult {
        results: outcome
            .hits
            .into_iter()
            .map(|h| SearchHit {
                url: h.url,
                title: h.title,
                snippet: h.snippet,
                engines: h.engines.iter().map(ToString::to_string).collect(),
                score: h.score,
            })
            .collect(),
        engines: outcome
            .engines
            .into_iter()
            .map(|r| {
                let (status, count, reason) = match r.status {
                    EngineStatus::Answered(n) => (
                        "answered".to_owned(),
                        Some(i64::try_from(n).unwrap_or(i64::MAX)),
                        None,
                    ),
                    EngineStatus::Failed(class, reason) => {
                        (class.as_str().to_owned(), None, Some(reason.to_owned()))
                    }
                };
                EngineReport {
                    engine: r.engine.to_string(),
                    kind: r.kind.as_str().to_owned(),
                    status,
                    count,
                    reason,
                    millis: i64::try_from(r.millis).unwrap_or(i64::MAX),
                }
            })
            .collect(),
        rerank: match outcome.rerank {
            RerankStatus::Off => "off",
            RerankStatus::NotConfigured => "not_configured",
            RerankStatus::Applied => "applied",
            RerankStatus::Failed(_) => "failed",
        }
        .to_owned(),
        instance: instance.to_owned(),
    }
}

impl procedures::ProcedureRegistry for Procedures {
    async fn web_search(
        &self,
        _db: &Cratestack,
        _ctx: &CratestackContext,
        args: procedures::web_search::Args,
        _authorized: procedures::web_search::Authorized,
    ) -> Result<procedures::web_search::Output, CratestackError> {
        let options = options(args.args)?;
        match self.searcher.search(options).await {
            Ok(outcome) => {
                for report in &outcome.engines {
                    let status = match &report.status {
                        EngineStatus::Answered(_) => "answered",
                        EngineStatus::Failed(class, _) => class.as_str(),
                    };
                    #[allow(clippy::cast_precision_loss)]
                    // milliseconds of one search: far below 2^52
                    let seconds = report.millis as f64 / 1000.0;
                    self.instruments
                        .engine(report.engine.as_str(), status, seconds);
                }
                Ok(result(self.searcher.settings().instance.as_str(), outcome))
            }
            Err(SearchError::Loop) => Err(bad("hops: the request already visited this instance")),
            Err(SearchError::Invalid(_)) => Err(bad("hops: unusable")),
        }
    }

    async fn web_fetch(
        &self,
        _db: &Cratestack,
        _ctx: &CratestackContext,
        args: procedures::web_fetch::Args,
        _authorized: procedures::web_fetch::Authorized,
    ) -> Result<procedures::web_fetch::Output, CratestackError> {
        let key = _ctx
            .auth_field("key")
            .and_then(|key| match key {
                cratestack::Value::String(key) => Some(key.as_str()),
                _ => None,
            })
            .unwrap_or_default();
        match self.fetcher.fetch(&args.args.url, key).await {
            Ok(page) => Ok(FetchResult {
                text: page.framed(),
                url: page.url.to_string(),
                mediaType: page.media_type,
            }),
            // The words are fixed and hold no address: they are the caller's to read.
            Err(FetchError::Busy) => Err(CratestackError::TooManyRequests(
                FetchError::Busy.to_string(),
            )),
            Err(error) => Err(match error.class() {
                ErrorClass::Invalid => CratestackError::BadRequest(error.to_string()),
                _ => CratestackError::Unavailable(error.to_string()),
            }),
        }
    }
}
