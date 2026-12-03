# Roadmap

What foundya-rs does today and what comes next. How it works: [the architecture](docs/architecture/README.md).

## Where it stands

The first working version. These parts are built and tested against stubs (`cargo test`):

- the engine and reranker ports and their conformance suites;
- the merge;
- the search with its loop guard and deadline;
- the Brave and Wikipedia adapters;
- the YAML configuration;
- the server over REST and MCP, with no authentication of its own (ADR 0005: the network in front decides who reaches it);
- OpenTelemetry traces, metrics and logs, with caller headers as attributes ([Observability](docs/observability.md)).

The Wikipedia adapter was also run once against the real API.

## Not built yet

In this order:

1. More engines: Mojeek, Marginalia, DuckDuckGo HTML, Stack Exchange, Hacker News.
2. The upstream adapter for the mesh.
3. Per-engine cooldowns and a cache.
4. `fetch`.
5. The rerank adapter.
6. Then a CLI and a Homebrew formula for power users, a published crate, and dashboards.

## Later

Owning an index is a topic for a few years from now: it would be one more engine.
