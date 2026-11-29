# foundya-rs for agents

For people: [README.md](README.md). Rules and commands: [AGENTS.md](AGENTS.md).

## Module map

| Crate | Depends on | Holds |
|---|---|---|
| `foundya-domain` | `serde`, `thiserror` | `request.rs`: `Query` (1 to 400 chars, no control chars), `SearchRequest` (limit clamped 1 to 50), `Hops` (`new`, `from_parts`, `has_visited`, `entered`, `next_hop`; at most 16 visited, no repeats), `Deadline` (`after(now, budget)`, `left(now)`). `hits.rs`: `RawHit`, `Hit`. `ids.rs`: `EngineId`, `InstanceId` (`[a-z0-9_-]`, 1 to 40). `secret.rs`: `Secret` (redacted `Debug`/`Display`, `expose`). `error.rs`: `ErrorClass`, `Classify`, `EngineError`, `RerankError`, `InvalidInput` |
| `foundya-ports` | domain, `async-trait` | `Engine` (`id`, `kind`, `search`), `EngineKind`, `Reranker` (`rerank(query, &[RerankDocument])`); each also for `Arc<T>` |
| `foundya-testkit` | domain, ports, axum, tokio | `engine_conformance!`, `reranker_conformance!`, `cases.rs`, `StubEngine`, `StubReranker`, `StubServer` |
| `foundya-merge` | domain, `url` | `normalize_url`, `fuse(&[Ranked], k)`, `DEFAULT_K` |
| `foundya-http` | domain, `reqwest`, tokio, `url` | `client`, `Fetch::get`, `error_for_status`, `strip_html`, `USER_AGENT`, `MAX_BODY_BYTES` |
| `foundya-engine-brave` | http, ports | `BraveConfig` (refuses an empty key), `BraveEngine` |
| `foundya-engine-wikipedia` | http, ports | `WikipediaConfig`, `WikipediaEngine` |
| `foundya-core` | domain, ports, merge, tokio | `Searcher`, `Settings`, `EngineSlot`, `SearchOptions`, `Outcome`, `EngineReport`, `EngineStatus`, `RerankStatus`, `SearchError` |
| `foundya-config` | domain, `serde-saphyr` | `Config::parse(yaml, &env)`, `AuthConfig`, `EngineConfig`, `Limits`, `ConfigError` |
| `foundya-server` | core, config, `cratestack` | `schema/foundya.cstack`, `generated`, `procedures.rs`, `auth.rs`, `app.rs` (`router`, `ServerOptions`) |
| `bin/foundya` | everything | `serve`, `check` |

Arrows point inward: adapters and the core depend on the ports; the ports bind the domain; the domain depends on nothing of the
workspace.

## Invariants to check in every change

* `foundya-domain` and `foundya-merge` do no I/O and start no runtime: `grep -rn "tokio\|std::fs\|std::net\|reqwest" crates/foundya-domain crates/foundya-merge/src` is empty.
* No adapter type in a signature of `foundya-ports`. Each port has a conformance suite in the testkit, and each adapter calls it.
* A refusal by a site is `Throttled`, never an empty `Ok` (`refusal_is_throttled`).
* An engine honours `request.deadline`: `Fetch::get` gives up when none is left (`expired_deadline`).
* The loop guard: `Searcher::search` refuses a request whose visited set holds its instance, and hands engines the set with
  itself added (`a_request_that_visited_us_is_a_loop_and_engines_see_us_visited`).
* An error never holds a value: no query, key, URL or header text in any `EngineError`, `ConfigError` or `InvalidInput`
  message; a `Secret` never prints.
* The configuration refuses a literal secret, a missing `auth`, an unknown key, an `engine_timeout` over the `deadline`.
* Auth is checked before a procedure runs, on `/mcp` and on `/v1`; only `/healthz` and `/readyz` are open.
* A new dependency is added once, in the root `[workspace.dependencies]`; members say `{ workspace = true }`. Internal crates
  are declared there too, never by `path = "../.."`.
* Every public error implements `Classify` or is a `thiserror` enum in a binary-facing crate; `unwrap` and `expect` stay out of
  non-test code.
* A new crate has a `README.md`, `readme = "README.md"`, and `[lints] workspace = true`.
* Third-party facts carry *verified* (date and source) or *unverified*.

## CrateStack facts used (*verified 2026-11-29*, `cratestack-api` 0.20.6)

See ADR 0001's *Agent notes*. The two that bite: an attribute line must sit directly under the signature of its procedure
(no blank line); and `Cratestack` under `db = None` is `Copy`, so clippy refuses `.clone()` on it (until a `topic` is added).

## Checks

```sh
cargo fmt --all --check && cargo clippy --workspace --all-targets --locked -- -D warnings && cargo test --workspace --locked
cargo deny check
sh deploy/foundya/tests/check.sh
docker build -f docker/foundya/Dockerfile --target smoke .
```
