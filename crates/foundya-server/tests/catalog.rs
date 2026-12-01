//! The API catalogue (ADR 0003, RFC 9727), in process: the document, the headers, `HEAD`, `304`, `405`, and that the route
//! needs no credential while the real API stays closed.
#![allow(clippy::unwrap_used)] // test helpers: a failed unwrap is a failed test

use std::sync::Arc;

use cratestack::axum::Router;
use cratestack::axum::body::Body;
use foundya_config::{AuthConfig, Config};
use foundya_core::{EngineSlot, Searcher, Settings};
use foundya_domain::{InstanceId, RawHit, Secret};
use foundya_server::{ServerOptions, router};
use foundya_testkit::StubEngine;
use serde_json::{Value, json};
use tower::ServiceExt;

const TOKEN: &str = "a-long-enough-token-for-tests-0123";
const PATH: &str = "/.well-known/api-catalog";

/// The file of the reference's example, in this service's key style.
const EXAMPLE: &str = r#"
version: 1
instance: me
public_url: https://search.example.test/mcp
auth:
  tokens: ["${TOKEN}"]
engines: [{kind: wikipedia}]
catalog:
  apis:
    - anchor: /v1
      title: Search REST API
      service_doc:
        - { href: "https://docs.example.test/search", type: text/html }
      status:
        - { href: /readyz }
      service_meta:
        - { href: /.well-known/oauth-protected-resource, type: application/json, title: MCP metadata }
"#;

fn app() -> Router {
    let config =
        Config::parse(EXAMPLE, &|name| (name == "TOKEN").then(|| TOKEN.to_owned())).unwrap();
    let slots = vec![EngineSlot::new(Arc::new(StubEngine::answering(
        "a",
        vec![RawHit::new("https://rust-lang.org/", "Rust", "A language")],
    )))];
    let searcher = Arc::new(Searcher::new(
        slots,
        None,
        Settings::new(InstanceId::new("me").unwrap()),
    ));
    let options = ServerOptions {
        public_url: "https://search.example.test/mcp".parse().unwrap(),
        extra_hosts: vec![],
        auth: AuthConfig::Tokens(vec![Secret::new(TOKEN)]),
        catalog: config.catalog,
    };
    router(searcher, &options).unwrap()
}

async fn send(app: &Router, request: http::Request<Body>) -> http::Response<Body> {
    app.clone().oneshot(request).await.unwrap()
}

fn request(method: &str, headers: &[(&str, &str)]) -> http::Request<Body> {
    let mut r = http::Request::builder().method(method).uri(PATH);
    for (k, v) in headers {
        r = r.header(*k, *v);
    }
    r.body(Body::empty()).unwrap()
}

async fn text(response: http::Response<Body>) -> String {
    let bytes = http_body_util::BodyExt::collect(response.into_body())
        .await
        .unwrap()
        .to_bytes();
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[tokio::test]
async fn the_catalogue_is_a_linkset_with_the_profile_and_the_headers_of_the_reference() {
    let response = send(&app(), request("GET", &[])).await;
    assert_eq!(response.status(), 200);
    let h = response.headers().clone();
    assert_eq!(
        h["content-type"],
        "application/linkset+json; profile=\"https://www.rfc-editor.org/info/rfc9727\""
    );
    assert_eq!(
        h["link"],
        "<https://search.example.test/.well-known/api-catalog>; rel=\"api-catalog\""
    );
    assert_eq!(h["cache-control"], "public, max-age=300");
    assert_eq!(h["x-content-type-options"], "nosniff");
    assert!(h["etag"].to_str().unwrap().starts_with('"'));
    let body = text(response).await;
    assert_eq!(
        h["content-length"].to_str().unwrap(),
        body.len().to_string()
    );
    let document: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        document,
        json!({"linkset": [
            {"anchor": "https://search.example.test/.well-known/api-catalog",
             "item": [{"href": "https://search.example.test/v1", "title": "Search REST API"}]},
            {"anchor": "https://search.example.test/v1",
             "service-doc": [{"href": "https://docs.example.test/search", "type": "text/html"}],
             "status": [{"href": "https://search.example.test/readyz"}],
             "service-meta": [{"href": "https://search.example.test/.well-known/oauth-protected-resource",
                               "type": "application/json", "title": "MCP metadata"}]},
        ]})
    );
}

#[tokio::test]
async fn head_has_the_headers_of_get_and_no_body() {
    let app = app();
    let get = send(&app, request("GET", &[])).await;
    let head = send(&app, request("HEAD", &[])).await;
    assert_eq!(head.status(), 200);
    for name in [
        "content-type",
        "link",
        "cache-control",
        "etag",
        "content-length",
    ] {
        assert_eq!(head.headers()[name], get.headers()[name], "{name}");
    }
    assert!(text(head).await.is_empty());
}

#[tokio::test]
async fn a_matching_etag_is_a_304_with_no_body_and_a_stale_one_is_a_200() {
    let app = app();
    let first = send(&app, request("GET", &[])).await;
    let etag = first.headers()["etag"].to_str().unwrap().to_owned();
    for value in [
        etag.clone(),
        format!("W/{etag}"),
        format!("\"other\", {etag}"),
        "*".to_owned(),
    ] {
        let answer = send(&app, request("GET", &[("if-none-match", &value)])).await;
        assert_eq!(answer.status(), 304, "{value}");
        assert_eq!(answer.headers()["etag"], etag.as_str());
        assert!(
            answer.headers().contains_key("link") && answer.headers().contains_key("cache-control")
        );
        assert!(text(answer).await.is_empty());
    }
    let stale = send(&app, request("GET", &[("if-none-match", "\"stale\"")])).await;
    assert_eq!(stale.status(), 200);
}

#[tokio::test]
async fn any_other_method_is_a_405_that_names_get_and_head() {
    let app = app();
    for method in ["POST", "PUT", "PATCH", "DELETE", "OPTIONS"] {
        let answer = send(&app, request(method, &[])).await;
        assert_eq!(answer.status(), 405, "{method}");
        assert_eq!(answer.headers()["allow"], "GET, HEAD", "{method}");
    }
}

#[tokio::test]
async fn the_catalogue_needs_no_credential_while_the_api_stays_closed() {
    let app = app();
    assert_eq!(send(&app, request("GET", &[])).await.status(), 200);
    let search = http::Request::post("/v1/$procs/webSearch")
        .header("content-type", "application/json")
        .body(Body::from(json!({"args": {"query": "rust"}}).to_string()))
        .unwrap();
    assert_eq!(send(&app, search).await.status(), 401);
    // A wrong token changes nothing for the catalogue.
    let wrong = send(&app, request("GET", &[("authorization", "Bearer nope")])).await;
    assert_eq!(wrong.status(), 200);
}

#[tokio::test]
async fn the_defaults_list_the_rest_api_and_the_mcp_endpoint() {
    let yaml = EXAMPLE.split("catalog:").next().unwrap();
    let config = Config::parse(yaml, &|name| (name == "TOKEN").then(|| TOKEN.to_owned())).unwrap();
    let catalog = foundya_server::catalog::Catalog::new(&config.catalog).unwrap();
    let document: Value = serde_json::from_slice(catalog.body()).unwrap();
    let anchors: Vec<_> = document["linkset"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["anchor"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        anchors,
        [
            "https://search.example.test/.well-known/api-catalog",
            "https://search.example.test/v1",
            "https://search.example.test/mcp"
        ]
    );
    assert_eq!(
        document["linkset"][1]["status"],
        json!([{"href": "https://search.example.test/readyz"}])
    );
}
