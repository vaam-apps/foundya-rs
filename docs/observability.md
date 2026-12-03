# Observability

foundya exports OpenTelemetry traces, metrics and logs when its configuration names a collector. Without one, it
writes its logs to stderr and exports nothing.

## Turn it on

Set `telemetry.endpoint` to an OpenTelemetry collector (OTLP/HTTP). foundya then exports three things:

- a trace per request, which continues the caller's W3C `traceparent`, with a child span per engine;
- the request and engine latency histograms;
- its logs.

The caller headers become attributes of the spans and logs. They label a metric only when the file marks them `metric: true`.
The keys of the `telemetry` block: [foundya-config](../crates/foundya-config/README.md). The code and what leaves the
process: [foundya-telemetry](../crates/foundya-telemetry/README.md).

## Caller headers

The defaults are the identity stamp of an edge and the request id:

| Header | Attribute |
|---|---|
| `x-edge-sub` | `enduser.id` |
| `x-account-id` | `caller.account_id` |
| `x-edge-kind` | `caller.kind` |
| `x-request-id` | `http.request.header.x-request-id` |

foundya keeps a value only when the header appears once and holds 1 to 128 printable ASCII characters. They never decide
anything: [Security](security.md#caller-headers).

## What it exports

| Signal | Name | Attributes |
|---|---|---|
| Span | `{method} {route}`, one per request but the probes | method, route, status, the caller attributes |
| Span | `engine <name>`, one per engine of a search | `foundya.engine`, `foundya.engine.status` |
| Histogram | `http.server.request.duration` (seconds) | method, route, status, the caller headers marked `metric` |
| Histogram | `foundya.engine.duration` (seconds) | engine, outcome |
| Log | foundya's `INFO` and above, and `request served` per request | the trace context, the caller attributes |

foundya does not send the trace context on to the search engines: they are third parties.