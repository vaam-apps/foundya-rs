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
    Cratestack, EngineReport, FetchResult, SearchArgs, SearchHit, SearchResult, procedures,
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

fn options(args: SearchArgs) -> Result<SearchOptions, CratestackError> {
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

/// Why a search that has nothing to show is not an answer: an engine did not take part, so "nothing found" would be a claim nobody
/// checked. `None` when there is a hit, or when every engine answered. The reasons are the engines' fixed phrases.
fn not_answered(outcome: &Outcome) -> Option<String> {
    if !outcome.hits.is_empty() {
        return None;
    }
    let failed: Vec<String> = outcome
        .engines
        .iter()
        .filter_map(|report| match &report.status {
            EngineStatus::Failed(_, reason) => Some(format!("{}: {reason}", report.engine)),
            EngineStatus::Answered(_) => None,
        })
        .collect();
    if failed.is_empty() {
        return None;
    }
    let what = if failed.len() == outcome.engines.len() {
        "no search engine answered"
    } else {
        "nothing was found, and not every search engine answered"
    };
    Some(format!(
        "The web search did not work: {what} ({}). Say so, and do not present an answer as searched.",
        failed.join("; ")
    ))
}

impl Procedures {
    /// One search, with each engine's part recorded.
    async fn search(&self, options: SearchOptions) -> Result<Outcome, CratestackError> {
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
                Ok(outcome)
            }
            Err(SearchError::Loop) => Err(bad("hops: the request already visited this instance")),
            Err(SearchError::Invalid(_)) => Err(bad("hops: unusable")),
        }
    }

    fn answer(&self, outcome: Outcome) -> SearchResult {
        result(self.searcher.settings().instance.as_str(), outcome)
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
        let outcome = self.search(options(args.args)?).await?;
        Ok(self.answer(outcome))
    }

    async fn search_tool(
        &self,
        _db: &Cratestack,
        _ctx: &CratestackContext,
        args: procedures::search_tool::Args,
        _authorized: procedures::search_tool::Authorized,
    ) -> Result<procedures::search_tool::Output, CratestackError> {
        let outcome = self
            .search(options(SearchArgs {
                query: args.query,
                limit: args.limit,
                language: args.language,
                rerank: None,
                hops: None,
                budgetMs: None,
            })?)
            .await?;
        if let Some(why) = not_answered(&outcome) {
            return Err(CratestackError::Unavailable(why));
        }
        Ok(self.answer(outcome))
    }

    async fn fetch_tool(
        &self,
        _db: &Cratestack,
        _ctx: &CratestackContext,
        args: procedures::fetch_tool::Args,
        _authorized: procedures::fetch_tool::Authorized,
    ) -> Result<procedures::fetch_tool::Output, CratestackError> {
        let key = _ctx
            .auth_field("key")
            .and_then(|key| match key {
                cratestack::Value::String(key) => Some(key.as_str()),
                _ => None,
            })
            .unwrap_or_default();
        let from_page = match args.page.map(u32::try_from) {
            None => 1,
            Some(Ok(page)) if page > 0 => page,
            Some(_) => return Err(bad("page: must be 1 or more")),
        };
        match self.fetcher.fetch(&args.url, key, from_page).await {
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
