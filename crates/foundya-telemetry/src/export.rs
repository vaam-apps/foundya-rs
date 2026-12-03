//! [`install`]: the process's `tracing` subscriber, and the OpenTelemetry SDK behind it when an endpoint is set.
//!
//! Recording never blocks a request: spans and logs wait in the SDK's bounded batch queues (a full queue drops), and
//! the SDK exports from threads of its own over a blocking HTTP client. A failed export is dropped, never retried by a
//! request.

use std::collections::HashMap;
use std::time::Duration;

use foundya_config::TelemetryConfig;
use opentelemetry::propagation::Extractor;
use opentelemetry::trace::TracerProvider;
use opentelemetry::{Context, KeyValue};
use opentelemetry_otlp::{
    LogExporter, MetricExporter, Protocol, SpanExporter, WithExportConfig, WithHttpConfig,
};
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::logs::{BatchLogProcessor, SdkLoggerProvider};
use opentelemetry_sdk::metrics::{PeriodicReader, SdkMeterProvider, Temporality};
use opentelemetry_sdk::propagation::TraceContextPropagator;
use opentelemetry_sdk::trace::{BatchSpanProcessor, Sampler, SdkTracerProvider};
use tracing::Metadata;
use tracing_subscriber::filter::{EnvFilter, filter_fn};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::{Layer, Registry};

use crate::SCOPE;
use crate::logs::LogLayer;

/// How long one export may take.
const EXPORT_TIMEOUT: Duration = Duration::from_secs(10);

/// Why telemetry did not start. It names no value.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// The `log` directive is not a `tracing` filter.
    #[error("log: not a tracing filter")]
    Filter,
    /// The HTTP client of the exporter could not be built.
    #[error("the OTLP client cannot be built")]
    Client,
    /// An OTLP exporter could not be built.
    #[error("an OTLP exporter cannot be built")]
    Exporter,
    /// A `tracing` subscriber is already installed in this process.
    #[error("a tracing subscriber is already installed")]
    Subscriber,
}

/// The providers that export; all `None` when the configuration names no endpoint.
#[derive(Default)]
struct Providers {
    tracer: Option<SdkTracerProvider>,
    meter: Option<SdkMeterProvider>,
    logger: Option<SdkLoggerProvider>,
}

impl Providers {
    fn shutdown(&self, deadline: Duration) {
        if let Some(p) = &self.tracer {
            let _ = p.shutdown_with_timeout(deadline);
        }
        if let Some(p) = &self.logger {
            let _ = p.shutdown_with_timeout(deadline);
        }
        if let Some(p) = &self.meter {
            let _ = p.shutdown_with_timeout(deadline);
        }
    }
}

/// The running exporter. Call [`Guard::shutdown`] on the way out, so the last spans, logs and metrics are sent.
pub struct Guard {
    providers: Providers,
}

impl std::fmt::Debug for Guard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Guard")
            .field("exporting", &self.exporting())
            .finish()
    }
}

impl Guard {
    /// Whether anything is exported.
    #[must_use]
    pub const fn exporting(&self) -> bool {
        self.providers.tracer.is_some()
    }

    /// Flushes what is queued, waiting at most `deadline`. The flush runs on a thread of its own, so a collector that
    /// never answers costs the deadline and nothing more.
    pub async fn shutdown(self, deadline: Duration) {
        if !self.exporting() {
            return;
        }
        let (done, wait) = tokio::sync::oneshot::channel();
        let providers = self.providers;
        let spawned = std::thread::Builder::new()
            .name("foundya-telemetry-shutdown".to_owned())
            .spawn(move || {
                providers.shutdown(deadline);
                let _ = done.send(());
            });
        if spawned.is_ok() {
            let _ = tokio::time::timeout(deadline, wait).await;
        }
    }
}

fn resource(config: &TelemetryConfig, instance: &str) -> Resource {
    let mut attributes = vec![
        KeyValue::new("service.name", config.service_name.clone()),
        KeyValue::new("service.version", env!("CARGO_PKG_VERSION")),
        KeyValue::new("service.instance.id", instance.to_owned()),
    ];
    if let Some(environment) = &config.environment {
        attributes.push(KeyValue::new(
            "deployment.environment.name",
            environment.clone(),
        ));
    }
    // No detector: the resource is what the configuration says, never read from the environment by the SDK.
    Resource::builder_empty()
        .with_attributes(attributes)
        .build()
}

fn build(config: &TelemetryConfig, instance: &str) -> Result<Providers, StartError> {
    let Some(endpoint) = &config.endpoint else {
        return Ok(Providers::default());
    };
    let base = endpoint.as_str().trim_end_matches('/').to_owned();
    // reqwest is built with no crypto provider of its own: rustls uses the process default, ring.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let http = reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(EXPORT_TIMEOUT)
        .build()
        .map_err(|_| StartError::Client)?;
    let headers: HashMap<String, String> = config
        .headers
        .iter()
        .map(|(name, value)| (name.clone(), value.expose().to_owned()))
        .collect();
    let resource = resource(config, instance);

    let spans = SpanExporter::builder()
        .with_http()
        .with_http_client(http.clone())
        .with_endpoint(format!("{base}/v1/traces"))
        .with_protocol(Protocol::HttpBinary)
        .with_timeout(EXPORT_TIMEOUT)
        .with_headers(headers.clone())
        .build()
        .map_err(|_| StartError::Exporter)?;
    let tracer = SdkTracerProvider::builder()
        .with_span_processor(BatchSpanProcessor::builder(spans).build())
        .with_sampler(Sampler::ParentBased(Box::new(Sampler::TraceIdRatioBased(
            config.sample_ratio,
        ))))
        .with_resource(resource.clone())
        .build();

    let logs = LogExporter::builder()
        .with_http()
        .with_http_client(http.clone())
        .with_endpoint(format!("{base}/v1/logs"))
        .with_protocol(Protocol::HttpBinary)
        .with_timeout(EXPORT_TIMEOUT)
        .with_headers(headers.clone())
        .build()
        .map_err(|_| StartError::Exporter)?;
    let logger = SdkLoggerProvider::builder()
        .with_log_processor(BatchLogProcessor::builder(logs).build())
        .with_resource(resource.clone())
        .build();

    let metrics = MetricExporter::builder()
        .with_http()
        .with_http_client(http)
        // Explicit: the exporter would otherwise read OTEL_EXPORTER_OTLP_METRICS_TEMPORALITY_PREFERENCE.
        .with_temporality(Temporality::Cumulative)
        .with_endpoint(format!("{base}/v1/metrics"))
        .with_protocol(Protocol::HttpBinary)
        .with_timeout(EXPORT_TIMEOUT)
        .with_headers(headers)
        .build()
        .map_err(|_| StartError::Exporter)?;
    let meter = SdkMeterProvider::builder()
        .with_reader(
            PeriodicReader::builder(metrics)
                .with_interval(config.metric_interval)
                .build(),
        )
        .with_resource(resource)
        .build();

    Ok(Providers {
        tracer: Some(tracer),
        meter: Some(meter),
        logger: Some(logger),
    })
}

/// Only foundya's own spans and events are exported: never those of the HTTP client that exports them.
fn ours(meta: &Metadata<'_>) -> bool {
    meta.target().starts_with(SCOPE)
}

/// Installs the process's subscriber: `log` (a `tracing` filter directive) over the text log on stderr and, when
/// `config` names an endpoint, the span and log exporters. Also sets the global meter provider (read by
/// [`crate::Instruments`]) and the W3C trace-context propagator (read by [`parent`]). Call it once, before the
/// router is built.
///
/// # Errors
///
/// [`StartError`] for a bad filter, an exporter that cannot be built, or a subscriber already installed.
pub fn install(log: &str, config: &TelemetryConfig, instance: &str) -> Result<Guard, StartError> {
    let filter = EnvFilter::try_new(log).map_err(|_| StartError::Filter)?;
    if tracing::dispatcher::has_been_set() {
        return Err(StartError::Subscriber);
    }
    // The blocking HTTP client may not be built inside an async runtime: build on a thread of its own.
    let for_build = config.clone();
    let instance = instance.to_owned();
    let providers = std::thread::Builder::new()
        .name("foundya-telemetry-start".to_owned())
        .spawn(move || build(&for_build, &instance))
        .map_err(|_| StartError::Client)?
        .join()
        .map_err(|_| StartError::Client)??;

    opentelemetry::global::set_text_map_propagator(TraceContextPropagator::new());
    if let Some(meter) = &providers.meter {
        opentelemetry::global::set_meter_provider(meter.clone());
    }
    let spans = providers.tracer.as_ref().map(|p| {
        tracing_opentelemetry::layer()
            .with_tracer(p.tracer(SCOPE))
            .with_location(false)
            .with_threads(false)
            .with_target(false)
            .with_tracked_inactivity(false)
            .with_filter(filter_fn(ours))
    });
    let logs = providers
        .logger
        .as_ref()
        .map(|p| LogLayer::new(opentelemetry::logs::LoggerProvider::logger(p, SCOPE)));
    let subscriber = Registry::default()
        .with(filter)
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .with(spans)
        .with(logs);
    if tracing::subscriber::set_global_default(subscriber).is_err() {
        providers.shutdown(Duration::from_millis(100));
        return Err(StartError::Subscriber);
    }
    Ok(Guard { providers })
}

struct Headers<'a>(&'a http::HeaderMap);

impl Extractor for Headers<'_> {
    fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).and_then(|v| v.to_str().ok())
    }
    fn keys(&self) -> Vec<&str> {
        self.0.keys().map(http::HeaderName::as_str).collect()
    }
}

/// The trace context a request carries (`traceparent`, `tracestate`), or an empty one. Use it as the parent of the
/// request's span.
#[must_use]
pub fn parent(headers: &http::HeaderMap) -> Context {
    opentelemetry::global::get_text_map_propagator(|p| p.extract(&Headers(headers)))
}
