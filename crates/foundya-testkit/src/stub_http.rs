//! A server on `127.0.0.1` that answers what a test says and records what it was asked.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderName, HeaderValue, Request, StatusCode, header};
use axum::response::Response;

/// One request the stub received.
#[derive(Clone, Debug)]
pub struct Recorded {
    /// The method.
    pub method: String,
    /// The path.
    pub path: String,
    /// The raw query string.
    pub query: String,
    /// The headers, names lower-cased.
    pub headers: Vec<(String, String)>,
    /// The body as text (lossy).
    pub body: String,
}

impl Recorded {
    /// The value of header `name` (lower case), if sent.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

/// What the stub answers.
#[derive(Clone, Debug)]
pub struct StubResponse {
    /// The status code.
    pub status: u16,
    /// The `Content-Type`.
    pub content_type: &'static str,
    /// The body.
    pub body: String,
    /// Extra headers.
    pub headers: Vec<(&'static str, String)>,
    /// How long to wait before answering.
    pub delay: std::time::Duration,
}

impl StubResponse {
    /// `200` with a JSON body.
    #[must_use]
    pub fn json(body: &str) -> Self {
        Self {
            status: 200,
            content_type: "application/json",
            body: body.to_owned(),
            headers: Vec::new(),
            delay: std::time::Duration::ZERO,
        }
    }

    /// `200` with an HTML body.
    #[must_use]
    pub fn html(body: &str) -> Self {
        Self {
            status: 200,
            content_type: "text/html; charset=utf-8",
            body: body.to_owned(),
            headers: Vec::new(),
            delay: std::time::Duration::ZERO,
        }
    }

    /// An empty answer with `status`.
    #[must_use]
    pub fn status(status: u16) -> Self {
        Self {
            status,
            content_type: "text/plain",
            body: String::new(),
            headers: Vec::new(),
            delay: std::time::Duration::ZERO,
        }
    }

    /// The same, after `delay`.
    #[must_use]
    pub const fn after(mut self, delay: std::time::Duration) -> Self {
        self.delay = delay;
        self
    }

    /// The same, with one more header.
    #[must_use]
    pub fn with_header(mut self, name: &'static str, value: &str) -> Self {
        self.headers.push((name, value.to_owned()));
        self
    }
}

type Handler = dyn Fn(&Recorded) -> StubResponse + Send + Sync;

/// A loopback HTTP server. It stops when dropped.
pub struct StubServer {
    addr: SocketAddr,
    seen: Arc<Mutex<Vec<Recorded>>>,
    task: tokio::task::JoinHandle<()>,
}

impl StubServer {
    /// Starts a server on a free port; `handler` decides each answer.
    ///
    /// # Panics
    ///
    /// When the loopback cannot be bound: a test's environment is broken.
    #[allow(clippy::expect_used)]
    pub async fn start(
        handler: impl Fn(&Recorded) -> StubResponse + Send + Sync + 'static,
    ) -> Self {
        let handler: Arc<Handler> = Arc::new(handler);
        let seen: Arc<Mutex<Vec<Recorded>>> = Arc::default();
        let log = Arc::clone(&seen);
        let app = Router::new().fallback(move |request: Request<Body>| {
            let handler = Arc::clone(&handler);
            let log = Arc::clone(&log);
            async move {
                let (parts, body) = request.into_parts();
                let bytes = to_bytes(body, 1 << 20).await.unwrap_or_default();
                let recorded = Recorded {
                    method: parts.method.to_string(),
                    path: parts.uri.path().to_owned(),
                    query: parts.uri.query().unwrap_or_default().to_owned(),
                    headers: parts
                        .headers
                        .iter()
                        .map(|(n, v)| {
                            (
                                n.as_str().to_owned(),
                                String::from_utf8_lossy(v.as_bytes()).into_owned(),
                            )
                        })
                        .collect(),
                    body: String::from_utf8_lossy(&bytes).into_owned(),
                };
                if let Ok(mut log) = log.lock() {
                    log.push(recorded.clone());
                }
                let answer = handler(&recorded);
                if !answer.delay.is_zero() {
                    tokio::time::sleep(answer.delay).await;
                }
                let mut response = Response::new(Body::from(answer.body));
                *response.status_mut() = StatusCode::from_u16(answer.status)
                    .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
                response.headers_mut().insert(
                    header::CONTENT_TYPE,
                    HeaderValue::from_static(answer.content_type),
                );
                for (name, value) in answer.headers {
                    if let (Ok(n), Ok(v)) = (
                        HeaderName::from_bytes(name.as_bytes()),
                        HeaderValue::from_str(&value),
                    ) {
                        response.headers_mut().insert(n, v);
                    }
                }
                response
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind the loopback");
        let addr = listener.local_addr().expect("a local address");
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Self { addr, seen, task }
    }

    /// `http://127.0.0.1:<port>`, with no trailing slash.
    #[must_use]
    pub fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// The requests received, oldest first.
    #[must_use]
    pub fn requests(&self) -> Vec<Recorded> {
        self.seen.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

impl Drop for StubServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[cfg(test)]
mod tests {
    use crate::{StubEngine, engine_cases, request};
    use foundya_domain::RawHit;

    #[tokio::test]
    async fn the_stub_engine_follows_its_script() {
        let engine =
            StubEngine::answering("stub", vec![RawHit::new("https://a.example/", "A", "a")]);
        engine_cases::answers_within_limit(&engine).await;
        assert_eq!(engine.calls(), 1);
        assert_eq!(engine.requests()[0].limit, 3);
        let _ = request(1);
    }
}
