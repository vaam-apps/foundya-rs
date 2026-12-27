//! The telemetry of one request, in process, over in-memory exporters: the span continues the caller's W3C trace, the
//! caller headers become span and log attributes, the engines are child spans, and only the headers marked `metric`
//! label the request histogram. One test: it installs the process's subscriber and meter provider.
#![allow(clippy::unwrap_used)] // test helpers: a failed unwrap is a failed test

use std::sync::Arc;

use cratestack::axum::body::Body;
use foundya_config::CallerHeader;
use foundya_core::{EngineSlot, Searcher, Settings};
use foundya_domain::{InstanceId, RawHit};
use foundya_server::{ServerOptions, router};
use foundya_telemetry::LogLayer;
use foundya_testkit::StubEngine;
use opentelemetry::logs::{AnyValue, LoggerProvider};
use opentelemetry::trace::{TraceId, TracerProvider};
use opentelemetry::{Key, Value};
use opentelemetry_sdk::logs::{InMemoryLogExporter, SdkLoggerProvider, SimpleLogProcessor};
use opentelemetry_sdk::metrics::data::{AggregatedMetrics, MetricData};
use opentelemetry_sdk::metrics::{InMemoryMetricExporter, PeriodicReader, SdkMeterProvider};
use opentelemetry_sdk::propagation::TraceContextPropagator;
use opentelemetry_sdk::trace::{InMemorySpanExporter, SdkTracerProvider};
use serde_json::json;
use tower::ServiceExt;
use tracing_subscriber::Layer;
use tracing_subscriber::filter::filter_fn;
use tracing_subscriber::layer::SubscriberExt;

const HOST: &str = "foundya.test:8080";
const TRACE: &str = "4bf92f3577b34da6a3ce929d0e0e4736";

fn caller(header: &str, attribute: &str, metric: bool) -> CallerHeader {
    CallerHeader {
        header: header.into(),
        attribute: attribute.into(),
        metric,
    }
}

fn attribute<'a>(attributes: &'a [opentelemetry::KeyValue], key: &str) -> Option<&'a Value> {
    attributes
        .iter()
        .find(|kv| kv.key.as_str() == key)
        .map(|kv| &kv.value)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_request_is_one_trace_with_the_caller_on_spans_and_logs_and_only_marked_labels_on_metrics()
 {
    let spans = InMemorySpanExporter::default();
    let tracer = SdkTracerProvider::builder()
        .with_simple_exporter(spans.clone())
        .build();
    let logs = InMemoryLogExporter::default();
    let logger = SdkLoggerProvider::builder()
        .with_log_processor(SimpleLogProcessor::new(logs.clone()))
        .build();
    let metrics = InMemoryMetricExporter::default();
    let meter = SdkMeterProvider::builder()
        .with_reader(PeriodicReader::builder(metrics.clone()).build())
        .build();
    opentelemetry::global::set_meter_provider(meter.clone());
    opentelemetry::global::set_text_map_propagator(TraceContextPropagator::new());
    let subscriber = tracing_subscriber::registry()
        // As `foundya_telemetry::install` does: only spans of foundya's crates (CrateStack's generated code included).
        .with(
            tracing_opentelemetry::layer()
                .with_tracer(tracer.tracer("foundya"))
                .with_filter(filter_fn(|m| m.target().starts_with("foundya"))),
        )
        .with(LogLayer::new(logger.logger("foundya")));
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let searcher = Arc::new(Searcher::new(
        vec![EngineSlot::new(Arc::new(StubEngine::answering(
            "a",
            vec![RawHit::new("https://rust-lang.org/", "Rust", "A language")],
        )))],
        None,
        Settings::new(InstanceId::new("me").unwrap()),
    ));
    let catalog = foundya_config::Config::parse(
        &format!("version: 1\ninstance: me\npublic_url: http://{HOST}/mcp\nengines: [{{kind: wikipedia}}]\n"),
        &|_| None,
    )
    .unwrap()
    .catalog;
    let app = router(
        searcher,
        &ServerOptions {
            public_url: format!("http://{HOST}/mcp").parse().unwrap(),
            extra_hosts: vec![],
            caller: vec![
                caller("x-edge-sub", "enduser.id", false),
                caller("x-edge-kind", "caller.kind", true),
            ],
            catalog,
            fetch: foundya_fetch::Policy::default(),
            pdf: None,
        },
    )
    .unwrap();

    let request = http::Request::post("/v1/$procs/webSearch")
        .header("host", HOST)
        .header("content-type", "application/json")
        .header("traceparent", format!("00-{TRACE}-00f067aa0ba902b7-01"))
        .header("x-edge-sub", "person-1")
        .header("x-edge-kind", "phone")
        .body(Body::from(json!({"args": {"query": "rust"}}).to_string()))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), 200);
    let probe = http::Request::get("/healthz").body(Body::empty()).unwrap();
    assert_eq!(app.oneshot(probe).await.unwrap().status(), 200);

    // Spans: the request continues the caller's trace and carries the caller; the engine is its child.
    let finished = spans.get_finished_spans().unwrap();
    let trace = TraceId::from_hex(TRACE).unwrap();
    let request = finished
        .iter()
        .find(|s| s.name == "POST /v1/$procs/webSearch")
        .unwrap_or_else(|| panic!("no request span in {finished:?}"));
    assert_eq!(request.span_context.trace_id(), trace);
    assert_eq!(
        attribute(&request.attributes, "enduser.id"),
        Some(&Value::from("person-1"))
    );
    assert_eq!(
        attribute(&request.attributes, "http.response.status_code"),
        Some(&Value::I64(200))
    );
    let engine = finished.iter().find(|s| s.name == "engine a").unwrap();
    assert_eq!(engine.span_context.trace_id(), trace);
    // CrateStack's procedure spans (generated into foundya-server) sit between the two.
    let mut parent = engine.parent_span_id;
    while parent != request.span_context.span_id() {
        parent = finished
            .iter()
            .find(|s| s.span_context.span_id() == parent)
            .unwrap_or_else(|| {
                panic!("the engine span is not under the request span: {finished:?}")
            })
            .parent_span_id;
    }
    assert_eq!(
        attribute(&engine.attributes, "foundya.engine.status"),
        Some(&Value::from("answered"))
    );
    assert!(
        finished.iter().all(|s| !s.name.contains("healthz")),
        "a probe makes no span"
    );

    // Logs: the access line carries the caller and the trace.
    let emitted = logs.get_emitted_logs().unwrap();
    let access = emitted
        .iter()
        .find(|l| l.record.body() == Some(&AnyValue::from("request served")))
        .unwrap_or_else(|| panic!("no access log in {emitted:?}"));
    let has = |key: &str, value: &str| {
        access
            .record
            .attributes_iter()
            .any(|(k, v)| k == &Key::new(key.to_owned()) && v == &AnyValue::from(value.to_owned()))
    };
    assert!(has("enduser.id", "person-1") && has("caller.kind", "phone"));
    assert_eq!(access.record.trace_context().unwrap().trace_id, trace);

    // Metrics: the request histogram has the marked label and never the person.
    meter.force_flush().unwrap();
    let exported = metrics.get_finished_metrics().unwrap();
    let mut labels = Vec::new();
    let mut engines = 0;
    for rm in &exported {
        for sm in rm.scope_metrics() {
            for m in sm.metrics() {
                if let AggregatedMetrics::F64(MetricData::Histogram(h)) = m.data() {
                    for point in h.data_points() {
                        if m.name() == "http.server.request.duration" {
                            labels.extend(point.attributes().map(|kv| kv.key.as_str().to_owned()));
                        } else if m.name() == "foundya.engine.duration" {
                            engines += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(labels.contains(&"caller.kind".to_owned()), "{labels:?}");
    assert!(labels.contains(&"http.route".to_owned()), "{labels:?}");
    assert!(!labels.contains(&"enduser.id".to_owned()), "{labels:?}");
    assert!(engines > 0, "no engine histogram");
}
