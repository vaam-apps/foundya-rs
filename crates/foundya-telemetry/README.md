# foundya-telemetry

OpenTelemetry for foundya-rs: traces, metrics and logs over OTLP/HTTP (protobuf), off unless the configuration names an
endpoint. OpenTelemetry crates 0.33.1, `tracing-opentelemetry` 0.34.0 (*verified 2026-12-03*, crates.io).

* `install(log, &TelemetryConfig, instance)` installs the process's `tracing` subscriber. It always writes the text log
  to stderr, filtered by `log`. With `telemetry.endpoint` set, it adds the span and log exporters (`/v1/traces`,
  `/v1/logs`) and the meter provider (`/v1/metrics`, every `metric_interval`). It exports only the spans and events of
  foundya's own crates, and sets the W3C trace-context propagator. `Guard::shutdown(deadline)` flushes on the way out.
* `parent(&HeaderMap)` reads `traceparent` and `tracestate`; the request span uses it as its parent. Sampling is
  parent-based, with `sample_ratio` for a request that arrives without a trace.
* `CallerHeaders::read(&HeaderMap)` copies the configured caller headers into a `Caller`. It keeps a value when the header
  appears once and holds 1 to 128 printable ASCII characters. `attach(&span, caller)` sets the attributes on the span and
  on every log written under it.
* `Instruments`: `http.server.request.duration` (method, route, status, and the caller headers marked `metric`) and
  `foundya.engine.duration` (engine, outcome). Seconds, the HTTP semantic conventions' buckets.
* `LogLayer`: foundya's `INFO`-and-above events as logs, with the trace context and the request's caller attributes.

**A caller header is telemetry, never a credential.** foundya decides nothing from it. Anyone who reaches the listener can
write one, so its value is as true as the network in front of foundya makes it.

What leaves the process:

- the resource: `service.name`, `service.version`, `service.instance.id`, `deployment.environment.name`;
- span names and the fields of foundya's spans and events, never the query;
- the caller attributes, and the two histograms.

foundya does not send the trace context to the search engines: they are third parties.

Tests: `cargo test -p foundya-telemetry`; the whole path is `crates/foundya-server/tests/telemetry.rs`.
