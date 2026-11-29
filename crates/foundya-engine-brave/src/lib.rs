//! The Brave Search API as an [`Engine`].
//!
//! `GET <base>?q=…&count=…` with the key in the `X-Subscription-Token` header; the results are `web.results[]` with
//! `title`, `url` and `description` (*verified 2026-11-29*, Brave's web search documentation: endpoint
//! `https://api.search.brave.com/res/v1/web/search`, `count` at most 20, `search_lang`, results in `web.results`).
//! The key is a [`Secret`]: it is sent in the header and appears nowhere else, not in an error and not in `Debug`.
//!
//! This is the dependable engine of a deployment: a paid API is not blocked from a datacentre address the way a scraped
//! results page is (ADR 0001).

use std::time::Duration;

use async_trait::async_trait;
use foundya_domain::{EngineError, EngineId, InvalidInput, RawHit, SearchRequest, Secret};
use foundya_http::{Fetch, strip_html};
use foundya_ports::{Engine, EngineKind};
use serde::Deserialize;
use url::Url;

/// Brave's endpoint.
pub const DEFAULT_ENDPOINT: &str = "https://api.search.brave.com/res/v1/web/search";
/// The most results Brave returns per call.
pub const MAX_COUNT: usize = 20;

/// How to build a [`BraveEngine`].
#[derive(Clone, Debug)]
pub struct BraveConfig {
    /// The engine's name; `brave` by default.
    pub id: EngineId,
    /// The subscription token.
    pub api_key: Secret,
    /// The endpoint; [`DEFAULT_ENDPOINT`] unless a test or a proxy says otherwise.
    pub endpoint: Url,
    /// The engine's own timeout; the request's deadline still applies.
    pub timeout: Duration,
}

impl BraveConfig {
    /// The configuration for `api_key`, with the defaults.
    ///
    /// # Errors
    ///
    /// [`InvalidInput`] when the key is empty.
    pub fn new(api_key: Secret) -> Result<Self, InvalidInput> {
        if api_key.expose().trim().is_empty() {
            return Err(InvalidInput::new("api_key", "must not be empty"));
        }
        Ok(Self {
            id: EngineId::new("brave")?,
            api_key,
            endpoint: Url::parse(DEFAULT_ENDPOINT)
                .map_err(|_| InvalidInput::new("endpoint", "is not a URL"))?,
            timeout: Duration::from_secs(4),
        })
    }
}

/// The adapter.
#[derive(Clone, Debug)]
pub struct BraveEngine {
    config: BraveConfig,
    client: reqwest::Client,
}

impl BraveEngine {
    /// An engine over `client` (see [`foundya_http::client`]).
    #[must_use]
    pub const fn new(config: BraveConfig, client: reqwest::Client) -> Self {
        Self { config, client }
    }
}

#[derive(Deserialize)]
struct Answer {
    web: Option<Web>,
}

#[derive(Deserialize)]
struct Web {
    #[serde(default)]
    results: Vec<Item>,
}

#[derive(Deserialize)]
struct Item {
    url: Option<String>,
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
}

/// Parses a Brave answer into hits, best first. An answer with no `web` section is an empty one: Brave had nothing.
fn parse(body: &str, limit: usize) -> Result<Vec<RawHit>, EngineError> {
    let answer: Answer = serde_json::from_str(body)
        .map_err(|_| EngineError::Unreadable("not the JSON Brave documents"))?;
    Ok(answer
        .web
        .map(|w| w.results)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|r| {
            let url = r.url?;
            Some(RawHit::new(
                url,
                strip_html(&r.title),
                strip_html(&r.description),
            ))
        })
        .take(limit)
        .collect())
}

#[async_trait]
impl Engine for BraveEngine {
    fn id(&self) -> &EngineId {
        &self.config.id
    }

    fn kind(&self) -> EngineKind {
        EngineKind::Api
    }

    async fn search(&self, request: &SearchRequest) -> Result<Vec<RawHit>, EngineError> {
        let count = request.limit.min(MAX_COUNT);
        let mut url = self.config.endpoint.clone();
        {
            let mut q = url.query_pairs_mut();
            q.append_pair("q", request.query.as_str())
                .append_pair("count", &count.to_string());
            if let Some(lang) = request
                .language
                .as_deref()
                .filter(|l| l.len() <= 8 && l.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-'))
            {
                q.append_pair("search_lang", lang);
            }
        }
        let body = Fetch::new(&self.client, request.deadline, self.config.timeout)
            .get(
                &url,
                &[
                    ("accept", "application/json"),
                    ("x-subscription-token", self.config.api_key.expose()),
                ],
            )
            .await?;
        parse(&body, request.limit)
    }
}

#[cfg(test)]
mod tests {
    use foundya_domain::{Classify, ErrorClass};
    use foundya_testkit::{StubResponse, StubServer};

    use super::*;

    const OK: &str = r#"{"web":{"results":[
        {"title":"The <strong>Rust</strong> Programming Language","url":"https://www.rust-lang.org/","description":"A language &amp; a toolchain."},
        {"title":"Rust docs","url":"https://doc.rust-lang.org/","description":"Docs."},
        {"title":"no url"}]}}"#;

    async fn build(
        handler: impl Fn(&foundya_testkit::Recorded) -> StubResponse + Send + Sync + 'static,
    ) -> BraveEngine {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let server = StubServer::start(handler).await;
        let mut config = BraveConfig::new(Secret::new("test-key")).unwrap();
        config.endpoint = Url::parse(&format!("{}/res/v1/web/search", server.base_url())).unwrap();
        // The server must outlive the engine in a test: leak it, the process ends with the test binary.
        let engine = BraveEngine::new(
            config,
            foundya_http::client(foundya_http::USER_AGENT).unwrap(),
        );
        std::mem::forget(server);
        engine
    }

    foundya_testkit::engine_conformance!(
        conformance,
        ok: build(|_| StubResponse::json(OK)).await,
        throttled: build(|_| StubResponse::status(429)).await,
    );

    #[tokio::test]
    async fn it_sends_the_key_in_the_header_and_the_query_in_the_url() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let server = StubServer::start(|_| StubResponse::json(OK)).await;
        let mut config = BraveConfig::new(Secret::new("k-123")).unwrap();
        config.endpoint = Url::parse(&format!("{}/res/v1/web/search", server.base_url())).unwrap();
        let engine = BraveEngine::new(
            config,
            foundya_http::client(foundya_http::USER_AGENT).unwrap(),
        );
        let mut request = foundya_testkit::request(50);
        request.language = Some("fr".to_owned());
        let hits = engine.search(&request).await.unwrap();
        assert_eq!(hits.len(), 2, "a result with no URL is dropped");
        assert_eq!(hits[0].title, "The Rust Programming Language");
        assert_eq!(hits[0].snippet, "A language & a toolchain.");
        let seen = &server.requests()[0];
        assert_eq!(seen.header("x-subscription-token"), Some("k-123"));
        assert!(seen.query.contains("q=rust+language"), "{}", seen.query);
        assert!(seen.query.contains("count=20"), "{}", seen.query);
        assert!(seen.query.contains("search_lang=fr"), "{}", seen.query);
        assert!(!seen.query.contains("k-123"), "the key is never in the URL");
    }

    #[tokio::test]
    async fn a_refused_key_is_misconfigured_and_never_echoed() {
        let engine = build(|_| StubResponse::status(401)).await;
        let e = engine
            .search(&foundya_testkit::request(3))
            .await
            .unwrap_err();
        assert_eq!(e.class(), ErrorClass::Misconfigured);
        assert!(!format!("{e} {e:?} {engine:?}").contains("test-key"));
    }

    #[tokio::test]
    async fn an_answer_with_no_results_is_empty_not_an_error() {
        let engine = build(|_| StubResponse::json(r#"{"query":{}}"#)).await;
        assert!(
            engine
                .search(&foundya_testkit::request(3))
                .await
                .unwrap()
                .is_empty()
        );
        let engine = build(|_| StubResponse::json("<html>")).await;
        assert_eq!(
            engine
                .search(&foundya_testkit::request(3))
                .await
                .unwrap_err()
                .class(),
            ErrorClass::Internal
        );
    }

    #[test]
    fn an_empty_key_is_refused() {
        assert!(BraveConfig::new(Secret::new("  ")).is_err());
    }
}
