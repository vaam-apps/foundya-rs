# foundya-rs for agents

For people: [README.md](README.md). Rules and commands: [AGENTS.md](AGENTS.md).

## Rules in full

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
12. **Decisions are ADRs**, kept by the maintainers in their private context repository, numbered on from the last one;
    [section 9](docs/architecture/09-architecture-decisions.md) lists them. Change a past decision with a dated *Amended*
    note, never silently.
13. **`unsafe` is forbidden; `unwrap` and `expect` warn** (CI turns warnings into errors). Test helpers say
    `#![allow(clippy::unwrap_used)]` with a reason.

## Module map

| Crate | Depends on | Holds |
|---|---|---|
| `foundya-domain` | `serde`, `thiserror` | `request.rs`: `Query` (1 to 400 chars, no control chars), `SearchRequest` (limit clamped 1 to 50), `Hops` (`new`, `from_parts`, `has_visited`, `entered`, `next_hop`; at most 16 visited, no repeats), `Deadline` (`after(now, budget)`, `left(now)`). `hits.rs`: `RawHit`, `Hit`. `ids.rs`: `EngineId`, `InstanceId` (`[a-z0-9_-]`, 1 to 40). `secret.rs`: `Secret` (redacted `Debug`/`Display`, `expose`). `error.rs`: `ErrorClass`, `Classify`, `EngineError`, `RerankError`, `InvalidInput`. `pdf.rs`: `PdfText`, `PdfError` |
| `foundya-ports` | domain, `async-trait` | `Engine` (`id`, `kind`, `search`), `EngineKind`, `Reranker` (`rerank(query, &[RerankDocument])`); each also for `Arc<T>`; `PdfReader` (`read(pdf, from_page, max_chars)`) |
| `foundya-testkit` | domain, ports, axum, tokio | `engine_conformance!`, `reranker_conformance!`, `pdf_reader_conformance!`, `cases.rs`, `pdf` (writes a PDF for a test), `StubEngine`, `StubReranker`, `StubServer` |
| `foundya-merge` | domain, `url` | `normalize_url`, `fuse(&[Ranked], k)`, `DEFAULT_K` |
| `foundya-http` | domain, `reqwest`, tokio, `url` | `client`, `Fetch::get`, `error_for_status`, `strip_html`, `USER_AGENT`, `MAX_BODY_BYTES` |
| `foundya-pdf` | domain, ports, `lopdf`, `rustix`, tokio | `ChildReader` (the `PdfReader` adapter), `run_child`: a PDF's text, read in a child process with fixed limits |
| `foundya-fetch` | domain, ports, `reqwest`, tokio, `url` | `Fetcher::fetch`, `Fetcher::with_pdf`, `Policy` (`refuse_ranges`, `refuse_names`), `Cidr`, `refusal`, `FetchError`, `Page`: one page as text, every name and address checked, redirects checked again |
| `foundya-engine-brave` | http, ports | `BraveConfig` (refuses an empty key), `BraveEngine` |
| `foundya-engine-wikipedia` | http, ports | `WikipediaConfig`, `WikipediaEngine` |
| `foundya-core` | domain, ports, merge, tokio | `Searcher`, `Settings`, `EngineSlot`, `SearchOptions`, `Outcome`, `EngineReport`, `EngineStatus`, `RerankStatus`, `SearchError` |
| `foundya-config` | domain, `serde-saphyr` | `Config::parse(yaml, &env)`, `EngineConfig`, `Limits`, `TelemetryConfig`, `CallerHeader`, `ConfigError` |
| `foundya-telemetry` | config, `opentelemetry*`, `tracing-opentelemetry` | `install` (subscriber, OTLP exporters, propagator), `Guard`, `CallerHeaders`, `Caller`, `attach`, `parent`, `Instruments`, `LogLayer` |
| `foundya-server` | core, config, telemetry, `cratestack` | `schema/foundya.cstack`, `generated`, `procedures.rs`, `auth.rs` (`OpenAccess`), `telemetry.rs` (the request middleware), `app.rs` (`router`, `ServerOptions`) |
| `bin/foundya` | everything | `serve`, `check`, and the hidden `read-pdf` |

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
* The configuration refuses a literal secret, an unknown key and an `engine_timeout` over the `deadline`. An old `auth`
  block is an unknown key. So is a caller header that names a credential or the trace context.
* No route authenticates (`OpenAccess`). Telemetry copies a caller header and nothing decides on one: only
  `foundya-telemetry` and the middleware read them.
* A metric label comes from a closed set: method, route, status, engine, error class. A caller header labels a metric
  only when the file marks it `metric`. A path, a query or a person never does by default.
* A new dependency is added once, in the root `[workspace.dependencies]`; members say `{ workspace = true }`. Internal crates
  are declared there too, never by `path = "../.."`.
* Every public error implements `Classify` or is a `thiserror` enum in a binary-facing crate; `unwrap` and `expect` stay out of
  non-test code.
* A new crate has a `README.md`, `readme = "README.md"`, and `[lints] workspace = true`.
* Third-party facts carry *verified* (date and source) or *unverified*.

## CrateStack facts used (*verified 2026-12-02*, `cratestack-api` 0.21.1)

See ADR 0001's *Agent notes*. The two that bite: an attribute line must sit directly under the signature of its procedure
(no blank line); and `Cratestack` under `db = None` is `Copy`, so clippy refuses `.clone()` on it (until a `topic` is added).

## Checks

```sh
cargo fmt --all --check && cargo clippy --workspace --all-targets --locked -- -D warnings && cargo test --workspace --locked
cargo deny check
sh deploy/foundya/tests/check.sh
docker build -f docker/foundya/Dockerfile --target smoke .
```
