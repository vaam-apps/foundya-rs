use std::sync::Arc;
use std::time::{Duration, Instant};

use foundya_domain::{
    Classify, Deadline, EngineError, EngineId, ErrorClass, Hit, Hops, InstanceId, InvalidInput,
    Query, RawHit, SearchRequest,
};
use foundya_merge::{Ranked, fuse};
use foundya_ports::{Engine, EngineKind, RerankDocument, Reranker};
use tokio::task::JoinSet;
use tracing::Instrument;

/// How a [`Searcher`] behaves. None of it is per request.
#[derive(Clone, Debug)]
pub struct Settings {
    /// This instance's name: what it adds to a request's visited set.
    pub instance: InstanceId,
    /// The longest one engine may take.
    pub engine_timeout: Duration,
    /// The longest a whole search may take, and the most a caller's budget may ask for.
    pub deadline: Duration,
    /// The constant of Reciprocal Rank Fusion.
    pub rrf_k: f64,
    /// The most results an answer holds.
    pub max_results: usize,
    /// The most merged candidates a reranker reads.
    pub rerank_candidates: usize,
    /// The hops a request that arrives with none stated may make: 0 keeps this instance from calling upstreams.
    pub max_hops: u8,
}

impl Settings {
    /// The defaults for instance `instance`: 4 s per engine, 8 s per search, 20 results, one hop.
    #[must_use]
    pub const fn new(instance: InstanceId) -> Self {
        Self {
            instance,
            engine_timeout: Duration::from_secs(4),
            deadline: Duration::from_secs(8),
            rrf_k: foundya_merge::DEFAULT_K,
            max_results: 20,
            rerank_candidates: 30,
            max_hops: 1,
        }
    }
}

/// An engine and how much its ranks count in the merge.
#[derive(Clone)]
pub struct EngineSlot {
    /// The engine.
    pub engine: Arc<dyn Engine>,
    /// Its weight in the fusion; 1.0 is the norm.
    pub weight: f64,
}

impl EngineSlot {
    /// A slot of weight 1.
    #[must_use]
    pub fn new(engine: Arc<dyn Engine>) -> Self {
        Self {
            engine,
            weight: 1.0,
        }
    }
}

/// What one caller asks of a search.
#[derive(Clone, Debug)]
pub struct SearchOptions {
    /// The query.
    pub query: Query,
    /// How many results; clamped to the settings' `max_results`.
    pub limit: usize,
    /// A language tag, or `None`.
    pub language: Option<String>,
    /// Rerank the best candidates, when a reranker is configured.
    pub rerank: bool,
    /// The loop guard as it arrived: `None` for a caller that is not an instance.
    pub hops: Option<Hops>,
    /// The caller's budget, which can only lower the settings' deadline.
    pub budget: Option<Duration>,
}

impl SearchOptions {
    /// A plain search for `query`, `limit` results.
    #[must_use]
    pub const fn new(query: Query, limit: usize) -> Self {
        Self {
            query,
            limit,
            language: None,
            rerank: false,
            hops: None,
            budget: None,
        }
    }
}

/// What happened to one engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineStatus {
    /// It answered, with this many hits (possibly none: the site had nothing).
    Answered(usize),
    /// It did not answer: the class says what to do about it, the reason is a fixed phrase.
    Failed(ErrorClass, &'static str),
}

/// One engine's part in a search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineReport {
    /// The engine.
    pub engine: EngineId,
    /// What kind of source.
    pub kind: EngineKind,
    /// What happened.
    pub status: EngineStatus,
    /// How long it took, in milliseconds, or until it was given up on.
    pub millis: u64,
}

/// What the reranking did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RerankStatus {
    /// Not asked for.
    Off,
    /// Asked for, and no reranker is configured: the merge's order stands.
    NotConfigured,
    /// The candidates were reordered by the model's scores.
    Applied,
    /// The reranker failed: the merge's order stands.
    Failed(ErrorClass),
}

/// The answer to a search.
#[derive(Clone, Debug)]
pub struct Outcome {
    /// The merged results, best first.
    pub hits: Vec<Hit>,
    /// One report per engine, in configuration order.
    pub engines: Vec<EngineReport>,
    /// What the reranking did.
    pub rerank: RerankStatus,
}

/// Why a search was refused. Never "the engines were down": that is an [`Outcome`] with reports.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SearchError {
    /// The request already visited this instance: two instances list each other.
    #[error("the request already visited this instance")]
    Loop,
    /// The request's hop state is unusable.
    #[error(transparent)]
    Invalid(#[from] InvalidInput),
}

impl Classify for SearchError {
    fn class(&self) -> ErrorClass {
        ErrorClass::Invalid
    }
}

/// The service.
pub struct Searcher {
    slots: Vec<EngineSlot>,
    reranker: Option<Arc<dyn Reranker>>,
    settings: Settings,
}

impl Searcher {
    /// A searcher over `slots`.
    #[must_use]
    pub fn new(
        slots: Vec<EngineSlot>,
        reranker: Option<Arc<dyn Reranker>>,
        settings: Settings,
    ) -> Self {
        Self {
            slots,
            reranker,
            settings,
        }
    }

    /// The settings.
    #[must_use]
    pub const fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The configured engines' names, in order.
    pub fn engine_ids(&self) -> impl Iterator<Item = &EngineId> {
        self.slots.iter().map(|s| s.engine.id())
    }

    /// Whether a reranker is configured.
    #[must_use]
    pub fn can_rerank(&self) -> bool {
        self.reranker.is_some()
    }

    /// Searches.
    ///
    /// # Errors
    ///
    /// [`SearchError::Loop`] when the request already visited this instance; [`SearchError::Invalid`] for a hop state
    /// that cannot be extended.
    pub async fn search(&self, options: SearchOptions) -> Result<Outcome, SearchError> {
        let incoming = options
            .hops
            .clone()
            .unwrap_or_else(|| Hops::new(self.settings.max_hops));
        if incoming.has_visited(&self.settings.instance) {
            return Err(SearchError::Loop);
        }
        let hops = incoming.entered(&self.settings.instance)?;
        let started = Instant::now();
        let budget = options
            .budget
            .map_or(self.settings.deadline, |b| b.min(self.settings.deadline));
        let deadline = Deadline::after(started, budget);
        let limit = options.limit.clamp(1, self.settings.max_results);
        let mut request = SearchRequest::new(options.query.clone(), limit, hops, deadline);
        request.language = options.language.clone();

        let (answers, engines) = self.fan_out(&request, started, deadline).await;

        let ids: Vec<EngineId> = self.slots.iter().map(|s| s.engine.id().clone()).collect();
        let lists: Vec<Ranked<'_>> = answers
            .iter()
            .enumerate()
            .map(|(i, hits)| Ranked {
                engine: &ids[i],
                weight: self.slots[i].weight,
                hits,
            })
            .collect();
        let mut hits = fuse(&lists, self.settings.rrf_k);

        let rerank = if !options.rerank {
            RerankStatus::Off
        } else if let Some(reranker) = &self.reranker {
            self.rerank(reranker.as_ref(), &options.query, &mut hits, deadline)
                .await
        } else {
            RerankStatus::NotConfigured
        };
        hits.truncate(limit);
        Ok(Outcome {
            hits,
            engines,
            rerank,
        })
    }

    async fn fan_out(
        &self,
        request: &SearchRequest,
        started: Instant,
        deadline: Deadline,
    ) -> (Vec<Vec<RawHit>>, Vec<EngineReport>) {
        let mut set: JoinSet<(usize, Result<Vec<RawHit>, EngineError>, u64)> = JoinSet::new();
        for (i, slot) in self.slots.iter().enumerate() {
            let engine = Arc::clone(&slot.engine);
            let request = request.clone();
            let own = self.settings.engine_timeout;
            // One span per engine, a child of the request's: the trace shows the fan-out. It holds the engine's name
            // and outcome, never the query.
            let span = tracing::info_span!(
                "engine",
                otel.name = format!("engine {}", engine.id()),
                foundya.engine = %engine.id(),
                foundya.engine.status = tracing::field::Empty,
            );
            set.spawn(
                async move {
                    let t0 = Instant::now();
                    let budget = own.min(request.deadline.left(t0));
                    let result = tokio::time::timeout(budget, engine.search(&request))
                        .await
                        .unwrap_or(Err(EngineError::Unavailable("timed out")));
                    let status = result
                        .as_ref()
                        .map_or_else(|e| e.class().as_str(), |_| "answered");
                    tracing::Span::current().record("foundya.engine.status", status);
                    (i, result, millis(t0.elapsed()))
                }
                .instrument(span),
            );
        }
        let mut answers: Vec<Vec<RawHit>> = vec![Vec::new(); self.slots.len()];
        let mut reports: Vec<Option<EngineReport>> = vec![None; self.slots.len()];
        let overall = deadline.left(started);
        let collect = async {
            while let Some(joined) = set.join_next().await {
                let Ok((i, result, took)) = joined else {
                    continue;
                };
                let slot = &self.slots[i];
                let status = match result {
                    Ok(hits) => {
                        let n = hits.len();
                        answers[i] = hits;
                        EngineStatus::Answered(n)
                    }
                    Err(e) => {
                        tracing::debug!(engine = %slot.engine.id(), class = e.class().as_str(), "engine failed");
                        EngineStatus::Failed(e.class(), reason(&e))
                    }
                };
                reports[i] = Some(EngineReport {
                    engine: slot.engine.id().clone(),
                    kind: slot.engine.kind(),
                    status,
                    millis: took,
                });
            }
        };
        // Every task already holds the deadline; this is the backstop for one that ignores it.
        if tokio::time::timeout(overall + Duration::from_millis(50), collect)
            .await
            .is_err()
        {
            set.abort_all();
        }
        let engines = reports
            .into_iter()
            .enumerate()
            .map(|(i, r)| {
                r.unwrap_or_else(|| EngineReport {
                    engine: self.slots[i].engine.id().clone(),
                    kind: self.slots[i].engine.kind(),
                    status: EngineStatus::Failed(
                        ErrorClass::Unavailable,
                        "gave up at the deadline",
                    ),
                    millis: millis(overall),
                })
            })
            .collect();
        (answers, engines)
    }

    async fn rerank(
        &self,
        reranker: &dyn Reranker,
        query: &Query,
        hits: &mut [Hit],
        deadline: Deadline,
    ) -> RerankStatus {
        let n = hits.len().min(self.settings.rerank_candidates);
        if n < 2 {
            return RerankStatus::Applied;
        }
        let documents: Vec<RerankDocument<'_>> = hits[..n]
            .iter()
            .map(|h| RerankDocument {
                title: &h.title,
                snippet: &h.snippet,
            })
            .collect();
        let left = deadline
            .left(Instant::now())
            .max(Duration::from_millis(500));
        let scored = tokio::time::timeout(left, reranker.rerank(query, &documents)).await;
        let scores = match scored {
            Ok(Ok(scores)) if scores.len() == n && scores.iter().all(|s| s.is_finite()) => scores,
            Ok(Ok(_)) => return RerankStatus::Failed(ErrorClass::Internal),
            Ok(Err(e)) => return RerankStatus::Failed(e.class()),
            Err(_) => return RerankStatus::Failed(ErrorClass::Unavailable),
        };
        drop(documents);
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]).then(a.cmp(&b)));
        let reordered: Vec<Hit> = order
            .into_iter()
            .map(|i| {
                let mut hit = hits[i].clone();
                hit.score = scores[i];
                hit
            })
            .collect();
        hits[..n].clone_from_slice(&reordered);
        RerankStatus::Applied
    }
}

fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

fn reason(e: &EngineError) -> &'static str {
    match e {
        EngineError::Unavailable(r)
        | EngineError::Throttled(r)
        | EngineError::Misconfigured(r)
        | EngineError::Unreadable(r)
        | EngineError::Refused(r) => r,
    }
}

#[cfg(test)]
mod tests {
    use foundya_domain::{RawHit, RerankError};
    use foundya_testkit::{StubEngine, StubReranker};

    use super::*;

    fn id(s: &str) -> InstanceId {
        InstanceId::new(s).unwrap()
    }

    fn slot(engine: StubEngine) -> EngineSlot {
        EngineSlot::new(Arc::new(engine))
    }

    fn hits(urls: &[&str]) -> Vec<RawHit> {
        urls.iter()
            .map(|u| RawHit::new(*u, format!("title {u}"), "snippet"))
            .collect()
    }

    fn options(limit: usize) -> SearchOptions {
        SearchOptions::new(Query::new("rust language").unwrap(), limit)
    }

    fn searcher(slots: Vec<EngineSlot>, reranker: Option<Arc<dyn Reranker>>) -> Searcher {
        Searcher::new(slots, reranker, Settings::new(id("me")))
    }

    #[tokio::test]
    async fn answers_are_merged_and_each_engine_reported() {
        let s = searcher(
            vec![
                slot(StubEngine::answering(
                    "a",
                    hits(&["https://x.example/", "https://both.example/"]),
                )),
                slot(StubEngine::answering(
                    "b",
                    hits(&["https://www.both.example/", "https://y.example/"]),
                )),
            ],
            None,
        );
        let out = s.search(options(10)).await.unwrap();
        assert_eq!(out.hits[0].url, "https://www.both.example/");
        assert_eq!(out.hits[0].engines.len(), 2);
        assert_eq!(out.hits.len(), 3);
        assert_eq!(out.engines.len(), 2);
        assert!(
            out.engines
                .iter()
                .all(|r| matches!(r.status, EngineStatus::Answered(2)))
        );
        assert_eq!(out.rerank, RerankStatus::Off);
    }

    #[tokio::test]
    async fn failing_engines_are_reported_and_do_not_fail_the_search() {
        let s = searcher(
            vec![
                slot(StubEngine::failing(
                    "blocked",
                    EngineError::Throttled("blocked (403)"),
                )),
                slot(StubEngine::answering("ok", hits(&["https://x.example/"]))),
            ],
            None,
        );
        let out = s.search(options(10)).await.unwrap();
        assert_eq!(out.hits.len(), 1);
        assert_eq!(
            out.engines[0].status,
            EngineStatus::Failed(ErrorClass::Throttled, "blocked (403)")
        );
        let all_down = searcher(
            vec![slot(StubEngine::failing(
                "blocked",
                EngineError::Throttled("captcha"),
            ))],
            None,
        );
        let out = all_down.search(options(10)).await.unwrap();
        assert!(out.hits.is_empty());
        assert_eq!(out.engines.len(), 1, "an empty answer says why");
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_engine_is_given_up_on_and_the_rest_still_answer() {
        let s = searcher(
            vec![
                slot(
                    StubEngine::answering("slow", hits(&["https://slow.example/"]))
                        .after(Duration::from_secs(60)),
                ),
                slot(StubEngine::answering(
                    "fast",
                    hits(&["https://fast.example/"]),
                )),
            ],
            None,
        );
        let out = s.search(options(10)).await.unwrap();
        assert_eq!(out.hits.len(), 1);
        assert!(matches!(
            out.engines[0].status,
            EngineStatus::Failed(ErrorClass::Unavailable, _)
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn the_callers_budget_can_only_lower_the_deadline() {
        let slow = StubEngine::answering("slow", hits(&["https://slow.example/"]))
            .after(Duration::from_millis(3000));
        let mut settings = Settings::new(id("me"));
        settings.engine_timeout = Duration::from_secs(10);
        settings.deadline = Duration::from_secs(8);
        let s = Searcher::new(vec![slot(slow)], None, settings);
        let mut tight = options(5);
        tight.budget = Some(Duration::from_millis(500));
        assert!(s.search(tight).await.unwrap().hits.is_empty());
        let mut generous = options(5);
        generous.budget = Some(Duration::from_secs(60));
        assert_eq!(
            s.search(generous).await.unwrap().hits.len(),
            1,
            "the settings' 8 s cover a 3 s engine"
        );
    }

    #[tokio::test]
    async fn a_request_that_visited_us_is_a_loop_and_engines_see_us_visited() {
        let probe = Arc::new(StubEngine::answering(
            "probe",
            hits(&["https://p.example/"]),
        ));
        let s = searcher(vec![EngineSlot::new(probe.clone())], None);
        let mut looped = options(5);
        looped.hops = Some(Hops::new(2).entered(&id("me")).unwrap());
        assert_eq!(s.search(looped).await.unwrap_err(), SearchError::Loop);
        assert_eq!(probe.calls(), 0);

        let mut fresh = options(5);
        fresh.hops = Some(Hops::new(2).entered(&id("other")).unwrap());
        s.search(fresh).await.unwrap();
        let seen = &probe.requests()[0];
        assert_eq!(seen.hops.remaining(), 2);
        assert!(seen.hops.has_visited(&id("me")) && seen.hops.has_visited(&id("other")));
    }

    #[tokio::test]
    async fn a_plain_caller_gets_the_settings_hops() {
        let probe = Arc::new(StubEngine::answering(
            "probe",
            hits(&["https://p.example/"]),
        ));
        let mut settings = Settings::new(id("me"));
        settings.max_hops = 3;
        let s = Searcher::new(vec![EngineSlot::new(probe.clone())], None, settings);
        s.search(options(5)).await.unwrap();
        assert_eq!(probe.requests()[0].hops.remaining(), 3);
    }

    #[tokio::test]
    async fn the_limit_is_clamped_to_the_settings() {
        let many: Vec<String> = (0..40).map(|i| format!("https://p{i}.example/")).collect();
        let refs: Vec<&str> = many.iter().map(String::as_str).collect();
        let s = searcher(vec![slot(StubEngine::answering("a", hits(&refs)))], None);
        assert_eq!(s.search(options(1000)).await.unwrap().hits.len(), 20);
        assert_eq!(s.search(options(0)).await.unwrap().hits.len(), 1);
    }

    #[tokio::test]
    async fn rerank_reorders_only_when_asked_and_keeps_the_merge_when_it_fails() {
        let list = vec![
            RawHit::new("https://game.example/", "Rust the game", "survival"),
            RawHit::new(
                "https://lang.example/",
                "Rust language",
                "the rust language book",
            ),
        ];
        let engine = || slot(StubEngine::answering("a", list.clone()));

        let s = searcher(vec![engine()], Some(Arc::new(StubReranker::by_overlap())));
        let plain = s.search(options(5)).await.unwrap();
        assert_eq!(plain.hits[0].url, "https://game.example/");
        let mut asked = options(5);
        asked.rerank = true;
        let out = s.search(asked.clone()).await.unwrap();
        assert_eq!(out.rerank, RerankStatus::Applied);
        assert_eq!(out.hits[0].url, "https://lang.example/");
        assert!((out.hits[0].score - 2.0).abs() < f64::EPSILON);

        let broken = searcher(
            vec![engine()],
            Some(Arc::new(StubReranker::failing(RerankError::Unavailable(
                "down",
            )))),
        );
        let out = broken.search(asked.clone()).await.unwrap();
        assert_eq!(out.rerank, RerankStatus::Failed(ErrorClass::Unavailable));
        assert_eq!(out.hits[0].url, "https://game.example/");

        let none = searcher(vec![engine()], None);
        assert_eq!(
            none.search(asked).await.unwrap().rerank,
            RerankStatus::NotConfigured
        );
    }
}
