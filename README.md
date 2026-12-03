# foundya-rs

A small metasearch service for agents. It asks several search engines at once, merges their answers into one list,
and, only when asked, reranks the best of them with a model it does not host. It speaks MCP, so an agent can use it as a tool.

## Install

The image is `ghcr.io/vaam-apps/foundya-rs` and the chart `oci://ghcr.io/vaam-apps/charts/foundya`. To build from source,
use the Rust toolchain pinned in `rust-toolchain.toml`.

## Use it

```sh
export FOUNDYA_TOKEN=$(openssl rand -hex 24) BRAVE_API_KEY=...   # the second is optional: drop the brave engine
cargo run -p foundya -- serve --config config.example.yaml
curl -s localhost:8080/v1/'$procs'/webSearch -H "authorization: Bearer $FOUNDYA_TOKEN" \
  -H 'content-type: application/json' -d '{"args":{"query":"rust language","limit":5}}'
```

The MCP endpoint is `POST /mcp` (protocol `2026-07-28`, Streamable HTTP, the same bearer token).

## How it works

- [Architecture](docs/architecture/README.md): goals, context, building blocks, decisions, glossary.
- [How a search works](docs/search.md): the loop guard, the fan-out, the merge, the rerank and the report per engine.
- [API catalogue](docs/api-catalog.md): the public list of the APIs at `/.well-known/api-catalog`.
- [How releases work](docs/releases.md): release-please, the image and the chart.
- The configuration file: [foundya-config](crates/foundya-config/README.md).
- [Roadmap](ROADMAP.md): what is built and what comes next.

## Contributing · Security · License

[CONTRIBUTING.md](CONTRIBUTING.md), [SECURITY.md](SECURITY.md), and for agents [AGENTS.md](AGENTS.md) and
[README.agents.md](README.agents.md). Licensed under the Apache License 2.0.
