# Agent guide: foundya-rs

`CLAUDE.md` is a symlink to this file. Edit `AGENTS.md` only. People start at [README.md](README.md); the rules in full,
the module map and the checks are in [README.agents.md](README.agents.md).

## What this is

A small metasearch service in Rust: a CrateStack server with the MCP feature, exposing `web_search` and `web_fetch` (one page as text, `foundya-fetch`). It fans a query out
to engines, merges by Reciprocal Rank Fusion, and reranks on demand with a model it does not host. The architecture is
in [docs/architecture/](docs/architecture/README.md).

## Rules

Each rule with its detail: [README.agents.md](README.agents.md#rules-in-full).

1. **Hexagonal.** A port is a trait in `foundya-ports` with a conformance suite in `foundya-testkit`; an adapter is its
   own crate; binaries only compose.
2. **Internal crates and external versions are declared once**, in the root `[workspace.dependencies]`.
3. **Errors carry a class** (`foundya_domain::Classify`) and never hold the value they refused.
4. **Never an empty answer that hides a refusal:** a site that blocks us is `EngineError::Throttled`.
5. **Only `tokio::sync`** (ADR 0003): `clippy.toml` refuses the `std` locks; the pure crates take no tokio.
6. **The mesh's guard travels with the request** (`Hops`, `Deadline` in `SearchRequest`).
7. **Secrets** are `foundya_domain::Secret`, from `${ENV}` references in the one YAML file; a literal is refused.
8. **Tests never reach the network.** Adapters are tested against `StubServer`.
9. **Mark third-party facts** *verified* (date and source) or *unverified*.
10. **This repository is public.** Nothing about a market, a price, a customer or a deployment goes in it. No secrets.
11. **Every crate has a `README.md`**; update it with any change to the crate's public API.
12. **Decisions are ADRs**, kept by the maintainers in their private context repository; section 9 of the
    architecture lists them. Change a past decision with a dated *Amended* note, never silently.
13. **`unsafe` is forbidden; `unwrap` and `expect` warn.**

## Commands

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo doc --workspace --no-deps --locked
cargo deny check
sh deploy/foundya/tests/check.sh        # helm and kubeconform on PATH
sh tools/check-docs.sh                  # agent-guide budget, page length, prose
```

Disk is tight on some machines: set one `CARGO_TARGET_DIR` outside the checkout, `CARGO_INCREMENTAL=0`, and `cargo clean` when done.

Commits are Conventional Commits; releases: [docs/releases.md](docs/releases.md). Skills: [docs/skills.md](docs/skills.md).
