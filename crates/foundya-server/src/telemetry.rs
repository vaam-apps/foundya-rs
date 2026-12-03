//! The request middleware: one span per request (a child of the caller's W3C trace context), the caller attributes
//! the configuration names, the request histogram, and one access log line. The health routes are left out: a probe
//! every few seconds is not worth a trace.

use std::sync::Arc;
use std::time::Instant;

use cratestack::axum::extract::{Request, State};
use cratestack::axum::http::Method;
use cratestack::axum::middleware::Next;
use cratestack::axum::response::Response;
use foundya_telemetry::{CallerHeaders, Instruments};
use tracing::Instrument;
use tracing::field::Empty;
use tracing_opentelemetry::OpenTelemetrySpanExt;

/// What the middleware needs.
#[derive(Clone, Debug)]
pub(crate) struct Observe {
    pub(crate) caller: CallerHeaders,
    pub(crate) instruments: Arc<Instruments>,
}

/// The route of a path, from a closed set: a metric label never holds a path a client made up.
fn route(path: &str) -> &'static str {
    match path {
        "/v1/$procs/webSearch" => "/v1/$procs/webSearch",
        "/mcp" | "/mcp/" => "/mcp",
        "/.well-known/api-catalog" => "/.well-known/api-catalog",
        _ => "other",
    }
}

/// The method, from a closed set, as the HTTP semantic conventions name an unknown one.
fn method(method: &Method) -> &'static str {
    match *method {
        Method::GET => "GET",
        Method::HEAD => "HEAD",
        Method::POST => "POST",
        Method::PUT => "PUT",
        Method::DELETE => "DELETE",
        Method::PATCH => "PATCH",
        Method::OPTIONS => "OPTIONS",
        _ => "_OTHER",
    }
}

pub(crate) async fn observe(
    State(observe): State<Observe>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path();
    if path == "/healthz" || path == "/readyz" {
        return next.run(request).await;
    }
    let route = route(path);
    let method = method(request.method());
    let span = tracing::info_span!(
        target: "foundya::request",
        "request",
        otel.name = format!("{method} {route}"),
        otel.kind = "server",
        otel.status_code = Empty,
        http.request.method = method,
        http.route = route,
        http.response.status_code = Empty,
    );
    let _ = span.set_parent(foundya_telemetry::parent(request.headers()));
    let caller = observe.caller.read(request.headers());
    foundya_telemetry::attach(&span, caller.clone());

    let started = Instant::now();
    let response = next.run(request).instrument(span.clone()).await;
    let elapsed = started.elapsed();
    let seconds = elapsed.as_secs_f64();
    let duration_ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
    let status = response.status().as_u16();
    span.record("http.response.status_code", i64::from(status));
    if status >= 500 {
        span.record("otel.status_code", "error");
    }
    observe
        .instruments
        .request(method, route, status, seconds, &caller);
    span.in_scope(|| {
        tracing::info!(
            target: "foundya::access",
            method,
            route,
            status,
            duration_ms,
            "request served"
        );
    });
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_and_methods_are_closed_sets() {
        assert_eq!(route("/v1/$procs/webSearch"), "/v1/$procs/webSearch");
        assert_eq!(route("/mcp"), "/mcp");
        assert_eq!(route("/v1/$procs/anything-a-client-invents"), "other");
        assert_eq!(method(&Method::POST), "POST");
        assert_eq!(method(&Method::from_bytes(b"BREW").unwrap()), "_OTHER");
    }
}
