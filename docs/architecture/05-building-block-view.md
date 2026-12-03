# Building block view

The workspace is a hexagon: ports are traits, adapters are crates, and the binary only composes.

## Level 1: the crates

```mermaid
flowchart LR
  bin["bin/foundya<br/>serve, check"] --> server["foundya-server<br/>CrateStack router"]
  bin --> telemetry["foundya-telemetry<br/>OpenTelemetry"]
  server --> telemetry
  bin --> config["foundya-config<br/>the YAML file"]
  server --> core["foundya-core<br/>Searcher"]
  core --> merge["foundya-merge<br/>RRF"]
  core --> ports["foundya-ports<br/>Engine, Reranker"]
  brave["foundya-engine-brave"] --> ports
  wiki["foundya-engine-wikipedia"] --> ports
  brave --> http["foundya-http"]
  wiki --> http
  ports --> domain["foundya-domain<br/>pure types"]
```

| Path | What |
|---|---|
| `crates/foundya-domain` | Pure types: `Query`, `SearchRequest`, `Hops` (the mesh's loop guard), `Deadline`, `RawHit`, `Hit`, ids, `Secret`, errors with a class |
| `crates/foundya-ports` | The traits `Engine` and `Reranker`. Object safe through `async-trait` |
| `crates/foundya-testkit` | `engine_conformance!`, `reranker_conformance!`, scripted fakes, and `StubServer`, a loopback HTTP stub |
| `crates/foundya-merge` | URL normalisation and Reciprocal Rank Fusion. Pure |
| `crates/foundya-http` | What HTTP engines share: the client, a bounded GET under the request's deadline, status to class, `strip_html` |
| `crates/foundya-engine-*` | One adapter per crate: `brave` (API, key), `wikipedia` (API, key-less) |
| `crates/foundya-core` | `Searcher`: loop guard, fan-out under one deadline, merge, optional rerank, one report per engine |
| `crates/foundya-config` | The one YAML file; secrets are `${ENV}` references |
| `crates/foundya-telemetry` | The `tracing` subscriber and, when an endpoint is set, the OTLP exporters; the caller headers; the W3C trace context; the histograms |
| `crates/foundya-server` | The CrateStack schema (`schema/foundya.cstack`), the router (`/mcp`, `/v1/$procs/webSearch`, `/healthz`, `/readyz`) with no authentication, and the request middleware: a span, the caller attributes, a metric and an access log per request |
| `bin/foundya` | The binary: `serve`, `check`. A composition and nothing else |
| `docker/foundya/`, `deploy/foundya/` | The image (static musl on distroless/static) and the Helm chart |

The full module map, with each crate's dependencies and types, is in [README.agents.md](../../README.agents.md).

## Level 2: inside foundya-core

`Searcher` runs one search: the loop guard, the fan-out under one deadline, the merge, the optional rerank and one
report per engine. The steps: [how a search works](../search.md).
