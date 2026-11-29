//! Wikipedia's search API as an [`Engine`]: key-less, and tolerant of automated use when it is polite.
//!
//! `GET <language>.wikipedia.org/w/api.php?action=query&list=search&srsearch=…&srlimit=…&format=json&formatversion=2`;
//! the results are `query.search[]` with `title`, `pageid` and a `snippet` marked up with
//! `<span class="searchmatch">` (*verified 2026-11-29*, mediawiki.org `API:Search`: `srsearch`, `srlimit` 1 to 500,
//! `srprop=snippet`). Wikimedia asks API clients for an identifying `User-Agent`; `foundya_http::USER_AGENT` names the
//! project and its repository (policy: `meta.wikimedia.org/wiki/User-Agent_policy`, *unverified* in this session).
//! An API-level `ratelimited` error answers HTTP 200, so it is read from the body and is `Throttled` like a 429.
//!
//! Encyclopedic only: a good engine for a name or a concept, silent for most questions. Merged with others it adds
//! authority, not coverage.

use std::time::Duration;

use async_trait::async_trait;
use foundya_domain::{EngineError, EngineId, InvalidInput, RawHit, SearchRequest};
use foundya_http::{Fetch, strip_html};
use foundya_ports::{Engine, EngineKind};
use serde::Deserialize;
use url::Url;

/// The most results asked per call: Wikipedia allows 500 to a bot and 50 to anyone.
pub const MAX_LIMIT: usize = 50;

/// How to build a [`WikipediaEngine`].
#[derive(Clone, Debug)]
pub struct WikipediaConfig {
    /// The engine's name; `wikipedia` by default.
    pub id: EngineId,
    /// The default language edition, a code such as `en`.
    pub language: String,
    /// The `api.php` URL, which fixes the edition: `None` builds `https://<language>.wikipedia.org/w/api.php`.
    pub api_url: Option<Url>,
    /// The engine's own timeout; the request's deadline still applies.
    pub timeout: Duration,
}

impl WikipediaConfig {
    /// The configuration for edition `language`, with the defaults.
    ///
    /// # Errors
    ///
    /// [`InvalidInput`] when `language` is not 2 or 3 ASCII letters.
    pub fn new(language: &str) -> Result<Self, InvalidInput> {
        valid_language(language)?;
        Ok(Self {
            id: EngineId::new("wikipedia")?,
            language: language.to_ascii_lowercase(),
            api_url: None,
            timeout: Duration::from_secs(4),
        })
    }
}

fn valid_language(language: &str) -> Result<(), InvalidInput> {
    if (2..=3).contains(&language.len()) && language.bytes().all(|b| b.is_ascii_alphabetic()) {
        Ok(())
    } else {
        Err(InvalidInput::new("language", "must be 2 or 3 letters"))
    }
}

/// The adapter.
#[derive(Clone, Debug)]
pub struct WikipediaEngine {
    config: WikipediaConfig,
    client: reqwest::Client,
}

impl WikipediaEngine {
    /// An engine over `client` (see [`foundya_http::client`]).
    #[must_use]
    pub const fn new(config: WikipediaConfig, client: reqwest::Client) -> Self {
        Self { config, client }
    }

    fn api_url(&self, language: &str) -> Result<Url, EngineError> {
        match &self.config.api_url {
            Some(url) => Ok(url.clone()),
            None => Url::parse(&format!("https://{language}.wikipedia.org/w/api.php"))
                .map_err(|_| EngineError::Misconfigured("the language makes no host")),
        }
    }
}

#[derive(Deserialize)]
struct Answer {
    query: Option<Query>,
    error: Option<ApiError>,
}

#[derive(Deserialize)]
struct Query {
    #[serde(default)]
    search: Vec<Item>,
}

#[derive(Deserialize)]
struct Item {
    title: String,
    #[serde(default)]
    snippet: String,
}

#[derive(Deserialize)]
struct ApiError {
    code: Option<String>,
}

/// The address of the article `title` on the site `api` belongs to: `/wiki/<Title_with_underscores>`.
fn article_url(api: &Url, title: &str) -> Option<String> {
    let mut url = api.clone();
    url.set_query(None);
    url.set_fragment(None);
    url.path_segments_mut()
        .ok()?
        .clear()
        .push("wiki")
        .push(&title.replace(' ', "_"));
    Some(url.into())
}

fn parse(body: &str, api: &Url, limit: usize) -> Result<Vec<RawHit>, EngineError> {
    let answer: Answer = serde_json::from_str(body)
        .map_err(|_| EngineError::Unreadable("not the JSON MediaWiki documents"))?;
    if let Some(error) = answer.error {
        return Err(match error.code.as_deref() {
            Some("ratelimited") => EngineError::Throttled("rate limited by the API"),
            _ => EngineError::Unreadable("the API answered an error"),
        });
    }
    Ok(answer
        .query
        .map(|q| q.search)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|item| {
            Some(RawHit::new(
                article_url(api, &item.title)?,
                item.title.clone(),
                strip_html(&item.snippet),
            ))
        })
        .take(limit)
        .collect())
}

#[async_trait]
impl Engine for WikipediaEngine {
    fn id(&self) -> &EngineId {
        &self.config.id
    }

    fn kind(&self) -> EngineKind {
        EngineKind::Api
    }

    async fn search(&self, request: &SearchRequest) -> Result<Vec<RawHit>, EngineError> {
        let language = request
            .language
            .as_deref()
            .map(|l| l.split('-').next().unwrap_or(l).to_ascii_lowercase())
            .filter(|l| valid_language(l).is_ok())
            .unwrap_or_else(|| self.config.language.clone());
        let api = self.api_url(&language)?;
        let mut url = api.clone();
        url.query_pairs_mut()
            .append_pair("action", "query")
            .append_pair("list", "search")
            .append_pair("srsearch", request.query.as_str())
            .append_pair("srlimit", &request.limit.min(MAX_LIMIT).to_string())
            .append_pair("srprop", "snippet")
            .append_pair("format", "json")
            .append_pair("formatversion", "2")
            .append_pair("utf8", "1");
        let body = Fetch::new(&self.client, request.deadline, self.config.timeout)
            .get(&url, &[("accept", "application/json")])
            .await?;
        parse(&body, &api, request.limit)
    }
}

#[cfg(test)]
mod tests {
    use foundya_domain::{Classify, ErrorClass};
    use foundya_testkit::{Recorded, StubResponse, StubServer};

    use super::*;

    const OK: &str = r#"{"batchcomplete":true,"query":{"searchinfo":{"totalhits":2},"search":[
        {"ns":0,"title":"Rust (programming language)","pageid":1,"snippet":"<span class=\"searchmatch\">Rust</span> is a general-purpose language"},
        {"ns":0,"title":"Rust","pageid":2,"snippet":"Rust is an iron oxide"}]}}"#;

    async fn build(
        handler: impl Fn(&Recorded) -> StubResponse + Send + Sync + 'static,
    ) -> WikipediaEngine {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let server = StubServer::start(handler).await;
        let mut config = WikipediaConfig::new("en").unwrap();
        config.api_url = Some(Url::parse(&format!("{}/w/api.php", server.base_url())).unwrap());
        std::mem::forget(server);
        WikipediaEngine::new(
            config,
            foundya_http::client(foundya_http::USER_AGENT).unwrap(),
        )
    }

    foundya_testkit::engine_conformance!(
        conformance,
        ok: build(|_| StubResponse::json(OK)).await,
        throttled: build(|_| StubResponse::status(429)).await,
    );

    #[tokio::test]
    async fn it_asks_politely_and_builds_article_urls() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let server = StubServer::start(|_| StubResponse::json(OK)).await;
        let mut config = WikipediaConfig::new("en").unwrap();
        config.api_url = Some(Url::parse(&format!("{}/w/api.php", server.base_url())).unwrap());
        let engine = WikipediaEngine::new(
            config,
            foundya_http::client(foundya_http::USER_AGENT).unwrap(),
        );
        let hits = engine.search(&foundya_testkit::request(10)).await.unwrap();
        assert_eq!(
            hits[0].url,
            format!("{}/wiki/Rust_(programming_language)", server.base_url())
        );
        assert_eq!(hits[0].title, "Rust (programming language)");
        assert_eq!(hits[0].snippet, "Rust is a general-purpose language");
        let seen = &server.requests()[0];
        assert!(
            seen.header("user-agent")
                .unwrap()
                .contains("github.com/vaam-apps/foundya-rs")
        );
        for part in [
            "action=query",
            "list=search",
            "srsearch=rust+language",
            "srlimit=10",
            "formatversion=2",
        ] {
            assert!(seen.query.contains(part), "{part} in {}", seen.query);
        }
    }

    #[tokio::test]
    async fn an_api_level_ratelimit_is_throttled_even_on_a_200() {
        let engine =
            build(|_| StubResponse::json(r#"{"error":{"code":"ratelimited","info":"slow down"}}"#))
                .await;
        assert_eq!(
            engine
                .search(&foundya_testkit::request(3))
                .await
                .unwrap_err()
                .class(),
            ErrorClass::Throttled
        );
    }

    #[tokio::test]
    async fn an_empty_search_is_empty_and_junk_is_internal() {
        let engine = build(|_| StubResponse::json(r#"{"query":{"search":[]}}"#)).await;
        assert!(
            engine
                .search(&foundya_testkit::request(3))
                .await
                .unwrap()
                .is_empty()
        );
        let engine = build(|_| StubResponse::html("<html>")).await;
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
    fn the_language_is_checked() {
        assert!(WikipediaConfig::new("fr").is_ok());
        assert!(WikipediaConfig::new("english").is_err());
        assert!(WikipediaConfig::new("e1").is_err());
    }
}
