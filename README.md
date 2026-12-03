# foundya-rs

A small metasearch service for agents. It asks several search engines at once, merges their answers into one list,
and, only when asked, reranks the best of them with a model it does not host. It speaks MCP, so an agent can use it as a tool.

## Install

The image is `ghcr.io/vaam-apps/foundya-rs` and the chart `oci://ghcr.io/vaam-apps/charts/foundya`. To build from source,
use the Rust toolchain pinned in `rust-toolchain.toml`.

## Use it

```sh
export BRAVE_API_KEY=...   # optional: drop the brave engine from the file instead
cargo run -p foundya -- serve --config config.example.yaml
curl -s localhost:8080/v1/'$procs'/webSearch \
  -H 'content-type: application/json' -d '{"args":{"query":"rust language","limit":5}}'
```

The MCP endpoint is `POST /mcp` (protocol `2026-07-28`, Streamable HTTP).

## Security

**foundya has no authentication of its own.** Anyone who can reach its port can search, and spend your engine quotas
(the owner's decision of 2026-12-03; releases up to 0.2.0 took bearer tokens). Put it where only trusted callers reach it:

- inside a private network, with a NetworkPolicy that admits only your callers (the chart's `networkPolicy`);
- behind mTLS, a service mesh, or your own gateway that authenticates people before it forwards a request.

Never expose the port to the internet as it is.

**Caller headers are for telemetry only.** Your gateway can say who is calling in request headers. The defaults are
`x-edge-sub`, `x-account-id`, `x-edge-kind` and `x-request-id`; `telemetry.caller` names others. foundya copies them onto
its OpenTelemetry spans and logs. It never uses them to allow or refuse anything. Any caller that reaches the port can write
them, so trust them only as far as you trust that path. Have your gateway remove a client's own copy before it adds its own.

## Observability

Set `telemetry.endpoint` to an OpenTelemetry collector (OTLP/HTTP). foundya then exports three things:

- a trace per request, which continues the caller's W3C `traceparent`, with a child span per engine;
- the request and engine latency histograms;
- its logs.

The caller headers become attributes of the spans and logs. They label a metric only when the file marks them `metric: true`.
Details: [foundya-telemetry](crates/foundya-telemetry/README.md).

## How it works

- [Architecture](docs/architecture/README.md): goals, context, building blocks, decisions, glossary.
- [How a search works](docs/search.md): the loop guard, the fan-out, the merge, the rerank and the report per engine.
- [API catalogue](docs/api-catalog.md): the public list of the APIs at `/.well-known/api-catalog`.
- [How releases work](docs/releases.md): release-please, the image and the chart.
- The configuration file: [foundya-config](crates/foundya-config/README.md).
- Telemetry: [foundya-telemetry](crates/foundya-telemetry/README.md).

## Contributing · Security · License

[CONTRIBUTING.md](CONTRIBUTING.md), [SECURITY.md](SECURITY.md), and for agents [AGENTS.md](AGENTS.md) and
[README.agents.md](README.agents.md). Licensed under the Apache License 2.0.
