# foundya-rs

A small metasearch service for agents. It asks several search engines at once, merges their answers into one list,
and, only when asked, reranks the best of them with a model it does not host. It speaks MCP, so an agent can use it as a tool.

* **One tool, `web_search`**, also a REST route. The answer says which engines answered and which did not, and why: an empty
  result is never silent.
* **Engines are adapters**: the Brave Search API (a key), Wikipedia (no key). More are planned, among them another foundya
  instance, so instances can be chained into a mesh.
* **No model unless asked.** `rerank: true` reorders the top candidates with a cross-encoder you point it at.
* **One YAML file** configures it. Secrets are references to environment variables, never values.
* **Built on [CrateStack](https://cratestack.dev)**, in Rust, as small crates behind traits: use the parts you need.

```mermaid
sequenceDiagram
  participant A as Agent
  participant F as foundya
  participant E as Engines
  A->>F: web_search(query) over MCP
  F->>F: refuse a request that already visited this instance
  par every engine, one deadline
    F->>E: search
    E-->>F: hits, or why not
  end
  F->>F: merge by Reciprocal Rank Fusion
  opt rerank asked for and configured
    F->>F: reorder the best candidates
  end
  F-->>A: results and a report per engine
```

## Run it

```sh
export FOUNDYA_TOKEN=$(openssl rand -hex 24) BRAVE_API_KEY=...   # the second is optional: drop the brave engine
cargo run -p foundya -- serve --config config.example.yaml
curl -s localhost:8080/v1/'$procs'/webSearch -H "authorization: Bearer $FOUNDYA_TOKEN" \
  -H 'content-type: application/json' -d '{"args":{"query":"rust language","limit":5}}'
```

The MCP endpoint is `POST /mcp` (protocol `2026-07-28`, Streamable HTTP, the same bearer token). The image is
`ghcr.io/vaam-apps/foundya-rs` and the chart `oci://ghcr.io/vaam-apps/charts/foundya`.

## API catalogue

foundya serves a public API catalogue at `/.well-known/api-catalog`, as [RFC 9727](https://www.rfc-editor.org/rfc/rfc9727.html)
defines it. It is a Linkset (`application/linkset+json; profile="https://www.rfc-editor.org/info/rfc9727"`, arrays as in
[RFC 9264](https://www.rfc-editor.org/rfc/rfc9264.html)). It lists the REST API and the MCP endpoint with their health
endpoint and documentation. It needs no token. The `catalog:` block of the configuration file is optional, and its keys are camelCase. Without it the
service lists `/v1` and `/mcp` at the origin of `public_url`. See [the reference](docs/reference/api-catalog.md) and
[ADR 0004](docs/adr/0004-serve-a-public-api-catalogue.md).

## Status

The first working version. Built and tested against stubs (`cargo test`): the engine and reranker ports and their conformance
suites, the merge, the search with its loop guard and deadline, the Brave and Wikipedia adapters, the YAML configuration,
and the server over REST and MCP. The Wikipedia adapter was also run once against the real API.
**Not built yet** (roadmap, in order): more engines (Mojeek, Marginalia, DuckDuckGo HTML, Stack Exchange, Hacker News),
the upstream adapter for the mesh, per-engine cooldowns and a cache, `fetch`, the rerank adapter; then a CLI and a Homebrew
formula for power users, a published crate, metrics and dashboards. Owning an index is a topic for a few years from now:
it would be one more engine. **Nothing has been installed in a cluster.**

## Decisions

[`docs/adr/`](docs/adr/README.md). Start with [0001](docs/adr/0001-a-metasearch-mcp-server-over-an-engine-port.md).

## For contributors

[CONTRIBUTING.md](CONTRIBUTING.md), [SECURITY.md](SECURITY.md), and for agents [AGENTS.md](AGENTS.md) and
[README.agents.md](README.agents.md). Licensed under the Apache License 2.0.
