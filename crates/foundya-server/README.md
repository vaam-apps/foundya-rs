# foundya-server

The CrateStack server of foundya-rs (CrateStack 0.21.1, `cratestack-api`: procedures only, no database; the `mcp` feature).

`router(searcher, &ServerOptions)` builds:

| Route | What |
|---|---|
| `POST /mcp` | the MCP tools `web_search` and `web_fetch` (Streamable HTTP, protocol `2026-07-28`). Their arguments are plain values: `query`, `limit?`, `language?`, and `url`, `page?` (where to begin in a PDF). `web_search` answers with an error, not an empty list, when it found nothing and an engine did not answer |
| `POST /v1/$procs/webSearch` | the search over REST; the body is `{"args": {"query": "…"}}` |
| `POST /v1/$procs/fetchTool`, `searchTool` | **not mounted** (404): the tools are MCP only. Its answer is `url`, `mediaType` (a plain token) and `text`, which holds the address, the title and the page between a `BEGIN` and an `END` line with a token chosen for the call |
| `GET /healthz`, `GET /readyz` | liveness; readiness (503 with no engine) |
| `GET`, `HEAD /.well-known/api-catalog` | the public API catalogue (RFC 9727, [ADR 0004](../../docs/architecture/09-architecture-decisions.md)), built once from `ServerOptions::catalog` by `cratestack::catalog::Catalog` (CrateStack 0.21.1) |

The schema is `schema/foundya.cstack`; the procedure body is `src/procedures.rs` and translates to `foundya-core`.

* **Arguments**: `query` (1 to 400 characters), `limit` (1 to 50, default 10), `language`, `rerank`, `hops` (`remaining`,
  `visited`: set by another foundya instance calling this one), `budgetMs` (lowers this instance's deadline).
* **Answer**: `results[]` (`url`, `title`, `snippet`, `engines`, `score`), `engines[]` (one report per engine: `answered` with a
  `count`, or the error class with a fixed `reason`), `rerank` (`off`, `not_configured`, `applied`, `failed`), `instance`.
* **No authentication** (ADR 0005): `auth::OpenAccess` runs every request as the fixed caller `caller` and reads no
  header. The MCP guard is `provider_decides`, and the router has no `/.well-known/oauth-protected-resource`. The network in front
  decides who reaches foundya.
* **Telemetry per request** (`src/telemetry.rs`, every route but the probes). A span named `{method} {route}` continues
  the request's W3C `traceparent` and holds the caller attributes of `ServerOptions::caller`. The request is also one
  `http.server.request.duration` sample and one `request served` log. `procedures.rs` records `foundya.engine.duration`
  per engine. Build the router after `foundya_telemetry::install`.
* **MCP guard**: the `Host` must be the `public_url`'s host and port (or an `allowed_hosts` entry); a foreign `Origin` is 403.

Tests: `cargo test -p foundya-server`. `tests/http.rs` runs REST and MCP in process, over a scripted engine.
`tests/catalog.rs` holds the catalogue's document, headers, `HEAD`, `304` and `405`. `tests/telemetry.rs` holds one
request's trace, caller attributes, logs and metric labels, over in-memory exporters.
