//! The ports of foundya-rs. Implementations are separate crates; binaries only compose them (ADR 0001).
//!
//! * [`Engine`]: something that answers a query with ranked results. A scraped site, an API, another foundya instance,
//!   one day a local index.
//! * [`Reranker`]: something that scores documents against a query. Off unless asked for.
//! * [`PdfReader`]: something that takes the text out of a PDF.
//!
//! All are object safe (`Arc<dyn Engine>`): the set of engines is configuration, not a type parameter.

use std::sync::Arc;

use async_trait::async_trait;
use foundya_domain::{
    EngineError, EngineId, PdfError, PdfText, Query, RawHit, RerankError, SearchRequest,
};

/// What kind of source an engine is. It decides nothing by itself; it is what reports and metrics say, and what the
/// mesh needs to know (an `Upstream` spends a hop).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EngineKind {
    /// A site whose result pages are read.
    Scrape,
    /// A documented API.
    Api,
    /// Another foundya instance, over MCP.
    Upstream,
    /// An index this instance owns. Nothing implements it yet.
    Index,
}

impl EngineKind {
    /// A stable word for reports and metrics.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Scrape => "scrape",
            Self::Api => "api",
            Self::Upstream => "upstream",
            Self::Index => "index",
        }
    }
}

/// A source of ranked results.
///
/// The contract, which `foundya-testkit`'s `engine_conformance!` holds every adapter to:
///
/// * `search` returns at most `request.limit` hits, best first, each with an `http` or `https` URL;
/// * it gives up before `request.deadline` and answers [`EngineError::Unavailable`] rather than run past it;
/// * a refusal by the site (a 429, a CAPTCHA, a block) is [`EngineError::Throttled`], never an empty `Ok`: an empty
///   answer means the site had nothing, and the cooldown depends on telling the two apart;
/// * it holds no state between calls that a caller could see, and a secret it holds is never in an error.
#[async_trait]
pub trait Engine: Send + Sync {
    /// The engine's name: one per configured instance.
    fn id(&self) -> &EngineId;

    /// What kind of source it is.
    fn kind(&self) -> EngineKind;

    /// Searches.
    ///
    /// # Errors
    ///
    /// An [`EngineError`], whose class says what to do next.
    async fn search(&self, request: &SearchRequest) -> Result<Vec<RawHit>, EngineError>;
}

/// A document to score: what the reranker reads of a merged hit.
#[derive(Clone, Copy, Debug)]
pub struct RerankDocument<'a> {
    /// The title.
    pub title: &'a str,
    /// The snippet.
    pub snippet: &'a str,
}

/// A model that scores how well each document answers a query.
///
/// The contract: exactly one finite score per document, in the order given, higher is better.
#[async_trait]
pub trait Reranker: Send + Sync {
    /// Scores `documents` against `query`.
    ///
    /// # Errors
    ///
    /// A [`RerankError`]. The caller keeps the merge's order when the reranker fails.
    async fn rerank(
        &self,
        query: &Query,
        documents: &[RerankDocument<'_>],
    ) -> Result<Vec<f64>, RerankError>;
}

/// Takes the text out of a PDF that a stranger wrote.
///
/// The contract, which `foundya-testkit`'s `pdf_reader_conformance!` holds every adapter to:
///
/// * at most `max_chars` characters, from page `from_page` on (1 is the first), and `next_page` says where the rest begins;
/// * a file that is no PDF is [`PdfError::Unreadable`], and a page after the last is [`PdfError::NoSuchPage`];
/// * no file ends the service or takes its memory: one that would is [`PdfError::TooHard`].
#[async_trait]
pub trait PdfReader: Send + Sync {
    /// Reads `pdf`.
    ///
    /// # Errors
    ///
    /// A [`PdfError`].
    async fn read(
        &self,
        pdf: Vec<u8>,
        from_page: u32,
        max_chars: usize,
    ) -> Result<PdfText, PdfError>;
}

#[async_trait]
impl<T: Engine + ?Sized> Engine for Arc<T> {
    fn id(&self) -> &EngineId {
        (**self).id()
    }
    fn kind(&self) -> EngineKind {
        (**self).kind()
    }
    async fn search(&self, request: &SearchRequest) -> Result<Vec<RawHit>, EngineError> {
        (**self).search(request).await
    }
}

#[async_trait]
impl<T: Reranker + ?Sized> Reranker for Arc<T> {
    async fn rerank(
        &self,
        query: &Query,
        documents: &[RerankDocument<'_>],
    ) -> Result<Vec<f64>, RerankError> {
        (**self).rerank(query, documents).await
    }
}
