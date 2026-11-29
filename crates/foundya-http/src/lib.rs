//! What every HTTP-backed engine adapter shares.
//!
//! * [`client`]: one `reqwest` client, with an honest `User-Agent`, no redirect past three hops and no cookie jar.
//! * [`Fetch`]: one GET, bounded by the request's deadline and by a body cap, returning text or an
//!   [`EngineError`] whose class says what happened.
//! * [`error_for_status`]: the map from a status code to a class. A 429, a 403 and a 503 from a site we scrape are
//!   [`EngineError::Throttled`]: the cooldown reads that class, so an empty `Ok` must never stand for a refusal.
//!
//! TLS is rustls; the process installs its crypto provider once (`foundya` installs ring). No secret is ever put in an
//! error: the errors here are built from fixed words.

use std::time::{Duration, Instant};

use foundya_domain::{Deadline, EngineError};

mod text;

pub use text::strip_html;
use url::Url;

/// The default `User-Agent` of foundya: names the project and where to read about it, so a site's operator can tell
/// who is asking and ask us to stop. Wikimedia's policy requires this of API clients.
pub const USER_AGENT: &str = concat!(
    "foundya/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/vaam-apps/foundya-rs)"
);

/// The most bytes of a body an adapter reads: a result page is far smaller.
pub const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

/// Builds the shared client.
///
/// # Errors
///
/// [`EngineError::Misconfigured`] when `user_agent` is not a valid header value or the TLS provider is missing.
pub fn client(user_agent: &str) -> Result<reqwest::Client, EngineError> {
    reqwest::Client::builder()
        .user_agent(user_agent)
        .redirect(reqwest::redirect::Policy::limited(3))
        .connect_timeout(Duration::from_secs(5))
        .build()
        .map_err(|_| EngineError::Misconfigured("the HTTP client cannot be built"))
}

/// The class a response status stands for, or `None` for a success.
#[must_use]
pub fn error_for_status(status: u16) -> Option<EngineError> {
    match status {
        200..=299 => None,
        401 => Some(EngineError::Misconfigured(
            "the site refused the credential",
        )),
        429 => Some(EngineError::Throttled("rate limited (429)")),
        403 | 451 => Some(EngineError::Throttled("blocked (403)")),
        500..=599 => Some(EngineError::Unavailable("the site answered a server error")),
        _ => Some(EngineError::Unreadable(
            "the site answered an unexpected status",
        )),
    }
}

/// One GET, within the request's deadline.
pub struct Fetch<'a> {
    client: &'a reqwest::Client,
    deadline: Deadline,
    timeout: Duration,
}

impl<'a> Fetch<'a> {
    /// A fetch on `client`, due by `deadline` and, whatever the deadline, within `timeout` (the engine's own).
    #[must_use]
    pub const fn new(client: &'a reqwest::Client, deadline: Deadline, timeout: Duration) -> Self {
        Self {
            client,
            deadline,
            timeout,
        }
    }

    /// GETs `url` with `headers` and returns the body as text.
    ///
    /// # Errors
    ///
    /// [`EngineError::Unavailable`] when no time is left, the connection fails or times out;
    /// [`error_for_status`]'s answer for a failing status; [`EngineError::Unreadable`] when the body is over
    /// [`MAX_BODY_BYTES`].
    pub async fn get(&self, url: &Url, headers: &[(&str, &str)]) -> Result<String, EngineError> {
        let left = self.deadline.left(Instant::now());
        let budget = left.min(self.timeout);
        if budget.is_zero() {
            return Err(EngineError::Unavailable("no time left"));
        }
        let mut request = self.client.get(url.clone()).timeout(budget);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let work = async {
            let response = request.send().await.map_err(|e| {
                if e.is_timeout() {
                    EngineError::Unavailable("the request timed out")
                } else {
                    EngineError::Unavailable("the site cannot be reached")
                }
            })?;
            if let Some(error) = error_for_status(response.status().as_u16()) {
                return Err(error);
            }
            let mut response = response;
            let mut body: Vec<u8> = Vec::new();
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|_| EngineError::Unavailable("the body was cut off"))?
            {
                if body.len() + chunk.len() > MAX_BODY_BYTES {
                    return Err(EngineError::Unreadable("the body is too large"));
                }
                body.extend_from_slice(&chunk);
            }
            String::from_utf8(body).map_err(|_| EngineError::Unreadable("the body is not UTF-8"))
        };
        tokio::time::timeout(budget, work)
            .await
            .unwrap_or(Err(EngineError::Unavailable("the request timed out")))
    }
}

#[cfg(test)]
mod tests {
    use foundya_domain::Classify;
    use foundya_domain::ErrorClass;
    use foundya_testkit::{StubResponse, StubServer};

    use super::*;

    fn deadline(secs: u64) -> Deadline {
        Deadline::after(Instant::now(), Duration::from_secs(secs))
    }

    fn install_provider() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }

    #[test]
    fn statuses_map_to_classes() {
        assert!(error_for_status(200).is_none());
        let class = |s| error_for_status(s).map(|e| e.class());
        assert_eq!(class(429), Some(ErrorClass::Throttled));
        assert_eq!(class(403), Some(ErrorClass::Throttled));
        assert_eq!(class(503), Some(ErrorClass::Unavailable));
        assert_eq!(class(401), Some(ErrorClass::Misconfigured));
        assert_eq!(class(404), Some(ErrorClass::Internal));
    }

    #[tokio::test]
    async fn a_get_returns_the_body_and_sends_our_headers() {
        install_provider();
        let server = StubServer::start(|_| StubResponse::json("{\"ok\":true}")).await;
        let client = client(USER_AGENT).unwrap();
        let url = Url::parse(&format!("{}/x?q=1", server.base_url())).unwrap();
        let body = Fetch::new(&client, deadline(5), Duration::from_secs(5))
            .get(&url, &[("accept", "application/json")])
            .await
            .unwrap();
        assert_eq!(body, "{\"ok\":true}");
        let seen = &server.requests()[0];
        assert_eq!(seen.header("accept"), Some("application/json"));
        assert!(seen.header("user-agent").unwrap().starts_with("foundya/"));
    }

    #[tokio::test]
    async fn a_429_is_throttled_and_a_slow_site_is_unavailable() {
        install_provider();
        let server = StubServer::start(|r| {
            if r.path == "/slow" {
                StubResponse::json("{}").after(Duration::from_secs(3))
            } else {
                StubResponse::status(429)
            }
        })
        .await;
        let client = client(USER_AGENT).unwrap();
        let fetch = Fetch::new(&client, deadline(5), Duration::from_millis(200));
        let throttled = fetch
            .get(
                &Url::parse(&format!("{}/a", server.base_url())).unwrap(),
                &[],
            )
            .await
            .unwrap_err();
        assert_eq!(throttled.class(), ErrorClass::Throttled);
        let slow = fetch
            .get(
                &Url::parse(&format!("{}/slow", server.base_url())).unwrap(),
                &[],
            )
            .await
            .unwrap_err();
        assert_eq!(slow.class(), ErrorClass::Unavailable);
    }

    #[tokio::test]
    async fn no_time_left_means_no_request() {
        install_provider();
        let server = StubServer::start(|_| StubResponse::json("{}")).await;
        let client = client(USER_AGENT).unwrap();
        let past = Deadline::after(Instant::now(), Duration::ZERO);
        let url = Url::parse(&server.base_url()).unwrap();
        let e = Fetch::new(&client, past, Duration::from_secs(5))
            .get(&url, &[])
            .await
            .unwrap_err();
        assert_eq!(e.class(), ErrorClass::Unavailable);
        assert!(server.requests().is_empty());
    }

    #[tokio::test]
    async fn an_oversized_body_is_refused() {
        install_provider();
        let big = "x".repeat(MAX_BODY_BYTES + 1);
        let server = StubServer::start(move |_| StubResponse::html(&big)).await;
        let client = client(USER_AGENT).unwrap();
        let url = Url::parse(&server.base_url()).unwrap();
        let e = Fetch::new(&client, deadline(10), Duration::from_secs(10))
            .get(&url, &[])
            .await
            .unwrap_err();
        assert_eq!(e.class(), ErrorClass::Internal);
    }
}
