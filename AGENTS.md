# Agent guide: foundya-rs

`CLAUDE.md` is a symlink to this file. Edit `AGENTS.md` only. People start at [README.md](README.md); the module map and the
checks are in [README.agents.md](README.agents.md).

## What this is

A small metasearch service in Rust: a [CrateStack](https://cratestack.dev) server (procedures only, no database) with the
MCP feature, exposing `web_search` (and, from PR 2, `fetch`). It fans a query out to engines (a brave API adapter, key-less
sites and APIs, another foundya instance as an upstream), merges by Reciprocal Rank Fusion, and reranks on demand with a
model it does not host. No model runs unless a caller asks for it. It replaces SearXNG for the orchestrator's web search.
The design is [ADR 0001](docs/adr/0001-a-metasearch-mcp-server-over-an-engine-port.md).

## Layout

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
| `crates/foundya-server` | The CrateStack schema (`schema/foundya.cstack`), bearer-token auth, the router: `/mcp`, `/v1/$procs/webSearch`, `/healthz`, `/readyz` |
| `bin/foundya` | The binary: `serve`, `check`. A composition and nothing else |
| `docker/foundya/`, `deploy/foundya/` | The image (static musl on distroless/static) and the Helm chart |
| `docs/adr/` | Decisions |

## Rules

1. **Hexagonal.** A port is a trait in `foundya-ports` with a conformance suite in `foundya-testkit`. An adapter is its own
   crate. No implementation type in a port's signature. Binaries only compose.
2. **Internal crates are declared once**, in the root `[workspace.dependencies]` (`foundya-core = { path = "crates/foundya-core" }`),
   and members say `{ workspace = true }`, never `path = "../.."`. Cargo ignores a member's `default-features = false` when the
   root entry keeps the defaults: put it on the root entry and have members name their features. Every external version lives
   in the root too.
3. **Errors carry a class** (`foundya_domain::Classify`): callers decide from the class, never from the variant, and an error
   never holds the value it refused (a query, a key, a URL). `thiserror` in libraries, `anyhow` in binaries.
4. **Never an empty answer that hides a refusal.** A site that blocks us is `EngineError::Throttled`, never an empty `Ok`:
   the cooldown depends on the difference, and `engine_conformance!` holds every adapter to it.
5. **Only `tokio::sync`** (ADR 0003, the owner's rule, no exceptions). No `std::sync` lock, once-cell or channel (`Mutex`, `RwLock`,
   `Condvar`, `Barrier`, `Once`, `OnceLock`, `LazyLock`, `mpsc`, `PoisonError`), no `parking_lot`, `once_cell::sync` or `lazy_static`, no
   `blocking_*` of tokio's own, in code, tests or test kits; `clippy.toml` refuses each. `Arc` and atomics stay. Async code awaits a
   `tokio::sync::Mutex`; a getter or `Drop` with no `await` uses a `tokio::sync::watch` as a cell (`foundya-testkit`'s `Log`); a static
   is a `tokio::sync::OnceCell`. The pure crates (`foundya-domain`, `foundya-merge`) take no tokio: they hold no lock at all.
6. **The mesh's guard travels with the request** (`Hops`, `Deadline` in `SearchRequest`), through the engine port, so it cannot
   be skipped by a composition. An upstream adapter spends one hop and hands on what is left of the deadline.
7. **Secrets** are `foundya_domain::Secret` (never printed) and arrive as `${ENV}` references in the one YAML file; a literal
   is refused. Nothing is read from the environment but `HOST`, `PORT` and the variables the file names.
8. **Tests never reach the network.** Adapters are tested against `StubServer`. A measurement against a real site is a
   manual spike, never a CI test.
9. **Mark third-party facts** *verified* (date and source) or *unverified*.
10. **This repository is public.** Nothing about a market, a price, a customer or a deployment goes in it. No secrets.
11. **Every crate has a `README.md`** (and `readme = "README.md"`); update it with any change to the crate's public API.
12. **Decisions are ADRs** in `docs/adr/NNNN-kebab-title.md`, next number, with a row in `docs/adr/README.md`. Change a past
    decision with a dated *Amended* note, never silently.
13. **`unsafe` is forbidden; `unwrap` and `expect` warn** (CI turns warnings into errors). Test helpers say
    `#![allow(clippy::unwrap_used)]` with a reason.

## Commands

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo doc --workspace --no-deps --locked
cargo deny check
sh deploy/foundya/tests/check.sh        # helm and kubeconform on PATH
```

Disk is tight on some machines: set one `CARGO_TARGET_DIR` outside the checkout, `CARGO_INCREMENTAL=0`, and `cargo clean` when done.

## Commits and releases

Conventional Commits: `<type>[(scope)][!]: <description>`; they are the release notes. release-please opens the release pull
request and cuts the tag (its GitHub App secrets are organisation-wide on vaam-apps); `release.yml` then publishes the image and the
chart to ghcr. Never edit a version line carrying `x-release-please-version`, never tag by hand, never push `latest`.

## Skills

Skills live in `.agents/skills/` (symlinked into `.claude/skills/`, `.goose/skills/`, `.kiro/skills/`), installed with the
skills CLI and pinned in `skills-lock.json`: update them with `npx skills update`, never by hand. Start with
`using-agent-skills` if unsure.

| When you are… | Use |
|---|---|
| Writing the schema, procedures, the MCP tool, the server | `cratestack` first; it routes to `cratestack-schema`, `cratestack-server`, `cratestack-mcp`, `cratestack-policy-auth` |
| Designing a port or an adapter | `api-and-interface-design`, `m04-zero-cost`, `m05-type-driven`, `m09-domain` |
| Errors | `m06-error-handling`, `m13-domain-error` |
| Async, timeouts, the fan-out | `m07-concurrency`, `m12-lifecycle` |
| HTTP clients, SSRF in `fetch`, auth | `domain-web`, `security-and-hardening` |
| Images, compose, the chart | `docker-build-strategies`, `domain-cloud-native`, `shipping-and-launch` |
| CI | `ci-cd-and-automation` |
| A decision | `documentation-and-adrs`, `doubt-driven-development` |
| Implementing; something broke | `incremental-implementation`, `test-driven-development`; `debugging-and-error-recovery` |
| Before a pull request | `code-review-and-quality`, `code-simplification`, `git-workflow-and-versioning` |
| Rust, anything | `rust-router` (dispatches to `m01`…`m15`), `rust-skills`, `coding-guidelines` |

Off-domain here: `domain-cli`, `domain-embedded`, `domain-fintech`, `domain-iot`, `domain-ml`, the `docker-sandboxes-*` and
`docker-agent-*` skills, the `core-*` helpers, `meta-cognition-parallel`, `rust-skill-creator`, `rust-daily`, `m14-mental-model`.
