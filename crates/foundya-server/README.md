# foundya-server

The CrateStack server of foundya-rs (CrateStack 0.21.1, `cratestack-api`: procedures only, no database; the `mcp` feature).

`router(searcher, &ServerOptions)` builds:

| Route | What | Auth |
|---|---|---|
| `POST /mcp` | the MCP tool `web_search` (Streamable HTTP, protocol `2026-07-28`); `GET /.well-known/oauth-protected-resource` | bearer |
| `POST /v1/$procs/webSearch` | the same procedure over REST; the body is `{"args": {"query": "…"}}` | bearer |
| `GET /healthz`, `GET /readyz` | liveness; readiness (503 with no engine) | none |
| `GET`, `HEAD /.well-known/api-catalog` | the public API catalogue (RFC 9727, [ADR 0004](../../docs/architecture/09-architecture-decisions.md)), built once from `ServerOptions::catalog` by `cratestack::catalog::Catalog` (CrateStack 0.21.1) | none |

The schema is `schema/foundya.cstack`; the procedure body is `src/procedures.rs` and translates to `foundya-core`.

* **Arguments**: `query` (1 to 400 characters), `limit` (1 to 50, default 10), `language`, `rerank`, `hops` (`remaining`,
  `visited`: set by another foundya instance calling this one), `budgetMs` (lowers this instance's deadline).
* **Answer**: `results[]` (`url`, `title`, `snippet`, `engines`, `score`), `engines[]` (one report per engine: `answered` with a
  `count`, or the error class with a fixed `reason`), `rerank` (`off`, `not_configured`, `applied`, `failed`), `instance`.
* **Auth**: `auth::TokenAuth` over the configuration's `AuthConfig`. No bearer, two `Authorization` headers or an unknown
  token is a 401 before anything runs; tokens are compared in constant time. `anonymous: true` accepts everyone and switches
  the MCP guard to `provider_decides`.
* **MCP guard**: the `Host` must be the `public_url`'s host and port (or an `allowed_hosts` entry); a foreign `Origin` is 403.

Tests: `cargo test -p foundya-server` (REST and MCP in process, over a scripted engine; `tests/catalog.rs` holds the catalogue's document, headers, `HEAD`, `304`, `405` and that it needs no token while `/v1` answers `401`).
