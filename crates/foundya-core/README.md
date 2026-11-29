# foundya-core

`Searcher`: one search is a loop check, a fan-out to every engine under one deadline, a Reciprocal Rank Fusion merge, and
an optional rerank.

* **Never silently empty.** Engines that fail do not fail the search; each gets an `EngineReport` (`Answered(n)` or
  `Failed(class, reason)`), so "no results" always says why.
* **One deadline.** The settings' `deadline` caps the search; a caller's `budget` (what an upstream hop hands on, less its
  margin) can only lower it. Each engine runs under `min(engine_timeout, what is left)`.
* **Loop guard.** A request that already visited this instance is `SearchError::Loop`; engines receive the request with
  this instance added to the visited set, and the hops unchanged (an upstream adapter spends one).
* **No model by default.** `rerank` runs only when asked and a `Reranker` is configured; a failing or malformed
  reranker leaves the merge's order and says so in `RerankStatus`.

Tests: `cargo test -p foundya-core` (with `foundya-testkit`'s `StubEngine`; time is paused where it matters).
