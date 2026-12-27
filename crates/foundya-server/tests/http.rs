//! The whole HTTP surface, in process: REST and MCP over a scripted engine, open to every caller.
#![allow(clippy::unwrap_used)] // test helpers: a failed unwrap is a failed test

use std::sync::Arc;

use cratestack::axum::Router;
use cratestack::axum::body::Body;
use foundya_core::{EngineSlot, Searcher, Settings};
use foundya_domain::{EngineError, InstanceId, RawHit};
use foundya_server::{ServerOptions, router};
use foundya_testkit::StubEngine;
use serde_json::{Value, json};
use tower::ServiceExt;

const HOST: &str = "foundya.test:8080";

fn app(engines: Vec<StubEngine>) -> Router {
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
        caller: foundya_config::TelemetryConfig::default().caller,
        catalog: catalog_config(),
        fetch: foundya_fetch::Policy::default(),
        pdf: None,
    };
    router(searcher, &options).unwrap()
}

/// The catalogue the defaults give for `HOST`.
fn catalog_config() -> cratestack::catalog::CatalogSection {
    let yaml = format!(
        "version: 1\ninstance: me\npublic_url: http://{HOST}/mcp\nengines: [{{kind: wikipedia}}]\n"
    );
    foundya_config::Config::parse(&yaml, &|_| None)
        .unwrap()
        .catalog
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

fn rest(body: &Value) -> http::Request<Body> {
    http::Request::post("/v1/$procs/webSearch")
        .header("content-type", "application/json")
        .header("host", HOST)
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn mcp(method: &str, name: Option<&str>, params: &Value) -> http::Request<Body> {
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
    let ready = app(two_engines());
    let get = |p: &str| http::Request::get(p).body(Body::empty()).unwrap();
    assert_eq!(send(&ready, get("/healthz")).await.0, 200);
    assert_eq!(send(&ready, get("/readyz")).await.0, 200);
    let empty = app(vec![]);
    assert_eq!(send(&empty, get("/readyz")).await.0, 503);
    assert_eq!(send(&empty, get("/healthz")).await.0, 200);
}

#[tokio::test]
async fn rest_needs_no_credential_and_ignores_one() {
    let app = app(two_engines());
    let body = json!({"args": {"query": "rust"}});
    let (status, answer) = send(&app, rest(&body)).await;
    assert_eq!(status, 200, "{answer}");
    let mut with_bearer = rest(&body);
    with_bearer
        .headers_mut()
        .insert("authorization", "Bearer anything".parse().unwrap());
    assert_eq!(send(&app, with_bearer).await.0, 200);
}

#[tokio::test]
async fn caller_headers_change_nothing_in_the_answer() {
    let app = app(two_engines());
    let body = json!({"args": {"query": "rust"}});
    let (_, plain) = send(&app, rest(&body)).await;
    let mut stamped = rest(&body);
    for (name, value) in [
        ("x-edge-sub", "person-1"),
        ("x-account-id", "person-1"),
        ("x-edge-kind", "phone"),
        ("x-request-id", "r-1"),
    ] {
        stamped.headers_mut().insert(name, value.parse().unwrap());
    }
    let (status, answer) = send(&app, stamped).await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["results"], plain["results"]);
}

#[tokio::test]
async fn no_oauth_metadata_is_served() {
    let app = app(two_engines());
    let get = http::Request::get("/.well-known/oauth-protected-resource")
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&app, get).await.0, 404);
}

#[tokio::test]
async fn rest_answers_merged_results_and_says_which_engine_failed() {
    let app = app(two_engines());
    let (status, answer) = send(&app, rest(&json!({"args": {"query": "rust", "limit": 5}}))).await;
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

fn fetch(address: &str) -> http::Request<Body> {
    http::Request::post("/v1/$procs/fetchTool")
        .header("content-type", "application/json")
        .header("host", HOST)
        .body(Body::from(json!({"url": address}).to_string()))
        .unwrap()
}

/// The page reader is on the MCP surface only, and what it refuses it refuses in words that hold no address.
#[tokio::test]
async fn webfetch_is_not_a_rest_route_and_mcp_refuses_a_private_address_or_a_cluster_name() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let app = app(two_engines());
    // No route: the REST surface beside the search does not read pages.
    let (status, _) = send(&app, fetch("https://example.com/")).await;
    assert_eq!(status, 404);
    for address in [
        "http://169.254.169.254/latest/meta-data/",
        "http://127.0.0.1:1/",
        "http://[::1]/",
        "http://10.96.0.1/",
        "http://kubernetes/",
        "http://foundya.search.svc.cluster.local:8080/readyz",
        "file:///etc/passwd",
    ] {
        let params = meta(json!({"name": "web_fetch", "arguments": {"url": address}}));
        let (status, reply) = send(&app, mcp("tools/call", Some("web_fetch"), &params)).await;
        assert_eq!(status, 200, "{address}: {reply}");
        assert_eq!(
            reply["result"]["isError"],
            json!(true),
            "{address}: {reply}"
        );
        let text = reply.to_string();
        assert!(
            !text.contains("169.254") && !text.contains("10.96") && !text.contains("kubernetes"),
            "{text}"
        );
    }
}

#[tokio::test]
async fn rest_refuses_a_bad_query_and_a_request_that_visited_us() {
    let app = app(two_engines());
    for bad in [
        json!({"args": {"query": ""}}),
        json!({"args": {"query": "x", "limit": 99}}),
        json!({"args": {"query": "x\ny"}}),
    ] {
        let (status, _) = send(&app, rest(&bad)).await;
        assert!((400..500).contains(&status), "{bad} -> {status}");
    }
    let looped = json!({"args": {"query": "x", "hops": {"remaining": 2, "visited": ["me"]}}});
    let (status, answer) = send(&app, rest(&looped)).await;
    assert_eq!(status, 400, "{answer}");
}

#[tokio::test]
async fn mcp_lists_the_two_tools_and_calls_one_of_them_without_a_credential() {
    let app = app(two_engines());
    let (status, listed) = send(&app, mcp("tools/list", None, &meta(json!({})))).await;
    assert_eq!(status, 200, "{listed}");
    let tools = listed["result"]["tools"].as_array().unwrap();
    let mut names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    names.sort_unstable();
    assert_eq!(names, ["web_fetch", "web_search"]);
    // What a model fills in is at the top level: no wrapper object, no reference to follow.
    for (name, required) in [("web_search", "query"), ("web_fetch", "url")] {
        let schema = &tools.iter().find(|t| t["name"] == name).unwrap()["inputSchema"];
        assert_eq!(schema["required"], json!([required]), "{schema}");
        assert_eq!(schema["properties"][required]["type"], "string", "{schema}");
        assert!(!schema.to_string().contains("$ref"), "{schema}");
    }
    // A small model searches by itself only when the tool says when to, and chats without a search only when it says when not to.
    let search = tools.iter().find(|t| t["name"] == "web_search").unwrap();
    let says = search["description"].as_str().unwrap();
    assert!(
        says.contains("before you write an answer and without being asked")
            && says.contains("Do not search for a greeting or small talk"),
        "{says}"
    );

    let params = meta(json!({"name": "web_search", "arguments": {"query": "rust", "limit": 1}}));
    let (status, reply) = send(&app, mcp("tools/call", Some("web_search"), &params)).await;
    assert_eq!(status, 200, "{reply}");
    assert_eq!(reply["result"]["isError"], json!(false), "{reply}");
    let structured = &reply["result"]["structuredContent"];
    assert_eq!(structured["results"].as_array().unwrap().len(), 1);
    assert_eq!(structured["results"][0]["url"], "https://rust-lang.org/");
}

/// An empty list would read as "the web has nothing on this", and a model says so. The tool fails instead, in words that name what
/// did not answer; an engine that answered with nothing, alone, is an honest empty list.
#[tokio::test]
async fn a_search_that_nothing_answered_is_an_error_to_read_and_an_empty_web_is_not() {
    let params = meta(json!({"name": "web_search", "arguments": {"query": "rust"}}));
    let call = || mcp("tools/call", Some("web_search"), &params);
    let down = || StubEngine::failing("b", EngineError::Throttled("captcha"));
    let nothing = || StubEngine::answering("a", vec![]);

    let (_, reply) = send(&app(vec![down()]), call()).await;
    assert_eq!(reply["result"]["isError"], json!(true), "{reply}");
    let text = reply.to_string();
    assert!(
        text.contains("did not work: no search engine answered (b: captcha)"),
        "{text}"
    );

    let (_, reply) = send(&app(vec![nothing(), down()]), call()).await;
    assert_eq!(reply["result"]["isError"], json!(true), "{reply}");
    assert!(
        reply
            .to_string()
            .contains("nothing was found, and not every"),
        "{reply}"
    );

    let (_, reply) = send(&app(vec![nothing()]), call()).await;
    assert_eq!(reply["result"]["isError"], json!(false), "{reply}");

    // REST keeps the report: its caller is a program.
    let (status, answer) = send(
        &app(vec![down()]),
        rest(&json!({"args": {"query": "rust"}})),
    )
    .await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["engines"][0]["status"], "throttled");
}

#[tokio::test]
async fn mcp_refuses_a_foreign_host_and_a_foreign_origin() {
    let app = app(two_engines());
    let params = meta(json!({"name": "web_search", "arguments": {"query": "rust"}}));
    let mut wrong_host = mcp("tools/call", Some("web_search"), &params);
    wrong_host
        .headers_mut()
        .insert("host", "evil.example".parse().unwrap());
    assert_ne!(send(&app, wrong_host).await.0, 200);
    let mut wrong_origin = mcp("tools/call", Some("web_search"), &params);
    wrong_origin
        .headers_mut()
        .insert("origin", "https://evil.example".parse().unwrap());
    assert_eq!(send(&app, wrong_origin).await.0, 403);
}
