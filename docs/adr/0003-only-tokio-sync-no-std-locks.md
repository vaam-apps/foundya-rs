# 0003. Only `tokio::sync`: no lock, once-cell or channel of `std` anywhere

Status: **Accepted** (2026-11-29)

## Context

The owner, 2026-11-29: *"Ensure no backend uses std's sync:* too. Only tokio"* and, asked whether code with no `await` was in
scope, *"Everything, no exceptions"*. The same rule was applied the same day to the orchestration layer of the same family
([its ADR 0115](https://github.com/vymalo/another-agentic-system/pull/765)).

The agent guide (rule 5) said the opposite: *"`tokio::sync` locks only where a guard is held across an `.await`; std locks
otherwise."* Two sites followed it, both in `foundya-testkit` and both a `Mutex<Vec<_>>` that records requests: `StubEngine`
(read by a plain getter, written from an async method) and `StubServer` (written by a handler, read by a plain getter).
No other `std::sync` lock, `OnceLock`, `LazyLock`, channel, `parking_lot`, `once_cell` or `lazy_static` exists in the workspace
(*verified 2026-11-29 at `36b180f`*: `git grep -nE 'Mutex|RwLock|OnceLock|LazyLock|mpsc|parking_lot|once_cell|lazy_static'`).

## Decision

1. **No `std::sync` synchronisation primitive** in crates, binaries or tests: `Mutex`, `RwLock`, `Condvar`, `Barrier`, `Once`,
   `OnceLock`, `LazyLock`, `mpsc`, `PoisonError`; not `parking_lot`, `once_cell::sync` or `lazy_static` either. `Arc`, `Weak`
   and atomics stay: they are not locks. No `blocking_*` method of tokio's own: a thread never blocks on a tokio primitive.
2. **The replacement depends on who touches the state.**

   | State | Replacement |
   |---|---|
   | Touched by code with no `await` (a getter, a `Drop`) | a `tokio::sync::watch` channel with no receiver used as a cell: `send_modify` to change, `borrow` to read. `foundya-testkit` has one, `Log<T>`, private to the crate |
   | Held by async code, or `T` is only `Send` | `tokio::sync::Mutex`, awaited |
   | A counter, a flag | an atomic |
   | A `static` computed once | `tokio::sync::OnceCell` |
   | A signal to another thread | `tokio::sync::mpsc`, `oneshot`, `watch`, `Notify` |

3. **The pure crates take no tokio.** `foundya-domain` and `foundya-merge` do no I/O and hold no state; they have no lock
   and needed no replacement. A future static there is a `thread_local!` or a value passed in, never a tokio dependency.
4. **The build refuses a return.** `clippy.toml` lists each type, method and macro under `disallowed-types`,
   `disallowed-methods` and `disallowed-macros`, each with a reason that points here; `cargo clippy ... -D warnings` in CI
   turns a use into an error. *Proven once, 2026-11-29*: a scratch test with a `std::sync::Mutex`, an `OnceLock`,
   `mpsc::channel()` and `blocking_lock()` raised the `disallowed` errors, and was removed.

## Consequences

- No public API changes: `StubEngine::requests` and `StubServer::requests` still return a copy, oldest first.
- A recording no longer poisons: the old code ignored a poisoned lock by returning an empty list; a panic in one handler now
  leaves the log readable.
- A cell is not a mutex: it needs `T: Send + Sync`, and its closure must not touch the same cell again.
- Not covered: locks that third-party crates use inside themselves, and the vendored skills under `.agents/`.

## Alternatives rejected

- Keeping `std` locks in test kits because nothing awaits there: the owner said no exceptions.
- A spin loop on `try_lock`, or `blocking_lock` in synchronous code: a hand-made lock, or a blocked runtime thread.
