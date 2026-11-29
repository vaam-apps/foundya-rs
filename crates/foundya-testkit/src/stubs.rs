//! Scripted fakes of the ports.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use foundya_domain::{EngineError, EngineId, Query, RawHit, RerankError, SearchRequest};
use foundya_ports::{Engine, EngineKind, RerankDocument, Reranker};

/// What a [`StubEngine`] does.
#[derive(Clone, Debug)]
pub enum Script {
    /// Answers these hits (cut to the request's limit).
    Hits(Vec<RawHit>),
    /// Fails with this error.
    Fails(EngineError),
}

/// An [`Engine`] that follows a script, after an optional delay, and counts its calls.
pub struct StubEngine {
    id: EngineId,
    kind: EngineKind,
    script: Script,
    delay: Duration,
    calls: AtomicUsize,
    seen: Mutex<Vec<SearchRequest>>,
}

impl StubEngine {
    /// An engine named `id` that answers `hits`.
    ///
    /// # Panics
    ///
    /// When `id` is not a valid [`EngineId`]: a test's mistake.
    #[must_use]
    #[allow(clippy::expect_used)]
    pub fn answering(id: &str, hits: Vec<RawHit>) -> Self {
        Self {
            id: EngineId::new(id).expect("a valid engine id"),
            kind: EngineKind::Api,
            script: Script::Hits(hits),
            delay: Duration::ZERO,
            calls: AtomicUsize::new(0),
            seen: Mutex::new(Vec::new()),
        }
    }

    /// An engine named `id` that fails with `error`.
    #[must_use]
    pub fn failing(id: &str, error: EngineError) -> Self {
        let mut engine = Self::answering(id, Vec::new());
        engine.script = Script::Fails(error);
        engine
    }

    /// The same engine, answering only after `delay`.
    #[must_use]
    pub const fn after(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    /// The same engine, of another kind.
    #[must_use]
    pub const fn of_kind(mut self, kind: EngineKind) -> Self {
        self.kind = kind;
        self
    }

    /// How many times `search` was called.
    #[must_use]
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    /// The requests it was asked, oldest first.
    #[must_use]
    pub fn requests(&self) -> Vec<SearchRequest> {
        self.seen.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

#[async_trait]
impl Engine for StubEngine {
    fn id(&self) -> &EngineId {
        &self.id
    }

    fn kind(&self) -> EngineKind {
        self.kind
    }

    async fn search(&self, request: &SearchRequest) -> Result<Vec<RawHit>, EngineError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut seen) = self.seen.lock() {
            seen.push(request.clone());
        }
        if !self.delay.is_zero() {
            tokio::time::sleep(self.delay).await;
        }
        match &self.script {
            Script::Hits(hits) => Ok(hits.iter().take(request.limit).cloned().collect()),
            Script::Fails(error) => Err(error.clone()),
        }
    }
}

/// A [`Reranker`] that scores a document by how many query words its title and snippet hold, or fails.
pub struct StubReranker {
    fails: Option<RerankError>,
}

impl StubReranker {
    /// A reranker that scores by word overlap.
    #[must_use]
    pub const fn by_overlap() -> Self {
        Self { fails: None }
    }

    /// A reranker that always fails with `error`.
    #[must_use]
    pub const fn failing(error: RerankError) -> Self {
        Self { fails: Some(error) }
    }
}

#[async_trait]
impl Reranker for StubReranker {
    async fn rerank(
        &self,
        query: &Query,
        documents: &[RerankDocument<'_>],
    ) -> Result<Vec<f64>, RerankError> {
        if let Some(error) = &self.fails {
            return Err(error.clone());
        }
        let words: Vec<String> = query
            .as_str()
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        Ok(documents
            .iter()
            .map(|d| {
                let text = format!("{} {}", d.title, d.snippet).to_lowercase();
                #[allow(clippy::cast_precision_loss)]
                let n = words.iter().filter(|w| text.contains(w.as_str())).count() as f64;
                n
            })
            .collect())
    }
}
