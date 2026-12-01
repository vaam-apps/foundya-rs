//! The whole HTTP surface, in process: REST and MCP, with and without a token, over a scripted engine.
#![allow(clippy::unwrap_used)] // test helpers: a failed unwrap is a failed test

use std::sync::Arc;

use cratestack::axum::Router;
use cratestack::axum::body::Body;
use foundya_config::AuthConfig;
use foundya_core::{EngineSlot, Searcher, Settings};
use foundya_domain::{EngineError, InstanceId, RawHit, Secret};
use foundya_server::{ServerOptions, router};
use foundya_testkit::StubEngine;
use serde_json::{Value, json};
use tower::ServiceExt;

const TOKEN: &str = "a-long-enough-token-for-tests-0123";
const HOST: &str = "foundya.test:8080";

fn app(auth: AuthConfig, engines: Vec<StubEngine>) -> Router {
    let slots = engines
        .into_iter()
        .map(|e| EngineSlot::new(Arc::new(e)))
        .collect();
    let searcher = Arc::new(Searcher::new(
        slots,
        None,
        Settings::new(InstanceId::new("me").unwrap()),
    ));
    let options = ServerOptions {
        public_url: format!("http://{HOST}/mcp").parse().unwrap(),
        extra_hosts: vec![],
        auth,
        catalog: catalog_config(),
    };
    router(searcher, &options).unwrap()
}

/// The catalogue the defaults give for `HOST`.
fn catalog_config() -> foundya_config::catalog::CatalogConfig {
    let yaml = format!(
        "version: 1\ninstance: me\npublic_url: http://{HOST}/mcp\nauth: {{anonymous: true}}\nengines: [{{kind: wikipedia}}]\n"
    );
    foundya_config::Config::parse(&yaml, &|_| None)
        .unwrap()
        .catalog
}

fn tokens() -> AuthConfig {
    AuthConfig::Tokens(vec![Secret::new(TOKEN)])
}

fn two_engines() -> Vec<StubEngine> {
    vec![
        StubEngine::answering(
            "a",
            vec![
                RawHit::new("https://rust-lang.org/", "Rust", "A language"),
                RawHit::new("https://x.example/", "X", ""),
            ],
        ),
        StubEngine::failing("b", EngineError::Throttled("captcha")),
    ]
}

async fn send(app: &Router, request: http::Request<Body>) -> (u16, Value) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let bytes = http_body_util::BodyExt::collect(response.into_body())
        .await
        .unwrap()
        .to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn rest(token: Option<&str>, body: &Value) -> http::Request<Body> {
    let mut r = http::Request::post("/v1/$procs/webSearch")
        .header("content-type", "application/json")
        .header("host", HOST);
    if let Some(t) = token {
        r = r.header("authorization", format!("Bearer {t}"));
    }
    r.body(Body::from(body.to_string())).unwrap()
}

fn mcp(
    token: Option<&str>,
    method: &str,
    name: Option<&str>,
    params: &Value,
) -> http::Request<Body> {
    let body = json!({"jsonrpc":"2.0","id":1,"method":method,"params": params});
    let mut r = http::Request::post("/mcp")
        .header("host", HOST)
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", "2026-07-28")
        .header("mcp-method", method);
    if let Some(n) = name {
        r = r.header("mcp-name", n);
    }
    if let Some(t) = token {
        r = r.header("authorization", format!("Bearer {t}"));
    }
    r.body(Body::from(body.to_string())).unwrap()
}

fn meta(mut params: Value) -> Value {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": {"name": "test", "version": "0"}
    });
    params
}

#[tokio::test]
async fn health_routes_are_open_and_readiness_needs_an_engine() {
    let ready = app(tokens(), two_engines());
    let get = |p: &str| http::Request::get(p).body(Body::empty()).unwrap();
    assert_eq!(send(&ready, get("/healthz")).await.0, 200);
    assert_eq!(send(&ready, get("/readyz")).await.0, 200);
    let empty = app(tokens(), vec![]);
    assert_eq!(send(&empty, get("/readyz")).await.0, 503);
    assert_eq!(send(&empty, get("/healthz")).await.0, 200);
}

#[tokio::test]
async fn rest_needs_a_configured_token() {
    let app = app(tokens(), two_engines());
    let body = json!({"args": {"query": "rust"}});
    assert_eq!(send(&app, rest(None, &body)).await.0, 401);
    assert_eq!(
        send(&app, rest(Some("not-the-token-not-the-token-xx"), &body))
            .await
            .0,
        401
    );
    let (status, answer) = send(&app, rest(Some(TOKEN), &body)).await;
    assert_eq!(status, 200, "{answer}");
}

#[tokio::test]
async fn rest_answers_merged_results_and_says_which_engine_failed() {
    let app = app(tokens(), two_engines());
    let (status, answer) = send(
        &app,
        rest(Some(TOKEN), &json!({"args": {"query": "rust", "limit": 5}})),
    )
    .await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["results"][0]["url"], "https://rust-lang.org/");
    assert_eq!(answer["results"][0]["engines"], json!(["a"]));
    assert_eq!(answer["instance"], "me");
    assert_eq!(answer["rerank"], "off");
    let reports = answer["engines"].as_array().unwrap();
    assert_eq!(reports[0]["status"], "answered");
    assert_eq!(reports[0]["count"], 2);
    assert_eq!(reports[1]["status"], "throttled");
    assert_eq!(reports[1]["reason"], "captcha");
}

#[tokio::test]
async fn rest_refuses_a_bad_query_and_a_request_that_visited_us() {
    let app = app(tokens(), two_engines());
    for bad in [
        json!({"args": {"query": ""}}),
        json!({"args": {"query": "x", "limit": 99}}),
        json!({"args": {"query": "x\ny"}}),
    ] {
        let (status, _) = send(&app, rest(Some(TOKEN), &bad)).await;
        assert!((400..500).contains(&status), "{bad} -> {status}");
    }
    let looped = json!({"args": {"query": "x", "hops": {"remaining": 2, "visited": ["me"]}}});
    let (status, answer) = send(&app, rest(Some(TOKEN), &looped)).await;
    assert_eq!(status, 400, "{answer}");
}

#[tokio::test]
async fn anonymous_mode_accepts_a_caller_with_no_token() {
    let app = app(AuthConfig::Anonymous, two_engines());
    let (status, _) = send(&app, rest(None, &json!({"args": {"query": "rust"}}))).await;
    assert_eq!(status, 200);
    let call = mcp(
        None,
        "tools/call",
        Some("web_search"),
        &meta(json!({"name": "web_search", "arguments": {"args": {"query": "rust"}}})),
    );
    let (status, reply) = send(&app, call).await;
    assert_eq!(status, 200, "{reply}");
}

#[tokio::test]
async fn mcp_lists_the_one_tool_and_calls_it() {
    let app = app(tokens(), two_engines());
    let (status, _) = send(&app, mcp(None, "tools/list", None, &meta(json!({})))).await;
    assert_eq!(status, 401, "no token, no tool list");

    let (status, listed) = send(&app, mcp(Some(TOKEN), "tools/list", None, &meta(json!({})))).await;
    assert_eq!(status, 200, "{listed}");
    let tools = listed["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["name"], "web_search");

    let params =
        meta(json!({"name": "web_search", "arguments": {"args": {"query": "rust", "limit": 1}}}));
    let (status, reply) = send(
        &app,
        mcp(Some(TOKEN), "tools/call", Some("web_search"), &params),
    )
    .await;
    assert_eq!(status, 200, "{reply}");
    assert_eq!(reply["result"]["isError"], json!(false), "{reply}");
    let structured = &reply["result"]["structuredContent"];
    assert_eq!(structured["results"].as_array().unwrap().len(), 1);
    assert_eq!(structured["results"][0]["url"], "https://rust-lang.org/");
}

#[tokio::test]
async fn mcp_refuses_a_foreign_host_and_a_foreign_origin() {
    let app = app(tokens(), two_engines());
    let params = meta(json!({"name": "web_search", "arguments": {"args": {"query": "rust"}}}));
    let mut wrong_host = mcp(Some(TOKEN), "tools/call", Some("web_search"), &params);
    wrong_host
        .headers_mut()
        .insert("host", "evil.example".parse().unwrap());
    assert_ne!(send(&app, wrong_host).await.0, 200);
    let mut wrong_origin = mcp(Some(TOKEN), "tools/call", Some("web_search"), &params);
    wrong_origin
        .headers_mut()
        .insert("origin", "https://evil.example".parse().unwrap());
    assert_eq!(send(&app, wrong_origin).await.0, 403);
}
