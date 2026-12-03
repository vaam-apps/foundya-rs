# Introduction and goals

## Purpose

A small metasearch service for agents. It asks several search engines at once, merges their answers into one list,
and, only when asked, reranks the best of them with a model it does not host. It speaks MCP, so an agent can use it as a tool.

* **One tool, `web_search`**, also a REST route. The answer says which engines answered and which did not, and why: an empty
  result is never silent.
* **Engines are adapters**: the Brave Search API (a key), Wikipedia (no key). More are planned, among them another foundya
  instance, so instances can be chained into a mesh.
* **No model unless asked.** `rerank: true` reorders the top candidates with a cross-encoder you point it at.
* **One YAML file** configures it. Secrets are references to environment variables, never values.
* **Built on [CrateStack](https://cratestack.dev)**, in Rust, as small crates behind traits: use the parts you need.

## How it is built

A small metasearch service in Rust: a [CrateStack](https://cratestack.dev) server (procedures only, no database) with the
MCP feature, exposing `web_search` (and, from PR 2, `fetch`). It fans a query out to engines (a brave API adapter, key-less
sites and APIs, another foundya instance as an upstream), merges by Reciprocal Rank Fusion, and reranks on demand with a
model it does not host. No model runs unless a caller asks for it. It replaces SearXNG for the orchestrator's web search.
The design is ADR 0001 ([section 9](09-architecture-decisions.md)).

## Quality goals

| Goal | What it means here | Held by |
|---|---|---|
| No silent empty answer | Each engine's report says whether it answered; a site that blocks foundya is `Throttled`, never an empty `Ok` | Rule 4 of [AGENTS.md](../../AGENTS.md); `engine_conformance!` |
| Bounded time | One deadline covers the fan-out, and an engine gives up when none is left | Rule 6; the test `expired_deadline` |
| No loops in a mesh | A request that already visited this instance is refused | Rule 6; `Searcher::search` |
| No leaked secret | A `Secret` never prints; an error never holds a query, key, URL or header text | Rules 3 and 7 |
| No model unless asked | Rerank runs only when a caller sends `rerank: true` and a reranker is configured | `RerankStatus` in `foundya-core` |
