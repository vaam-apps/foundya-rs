# foundya-testkit

Conformance suites for foundya's ports, scripted fakes, and a loopback HTTP stub. Test support: it uses `expect`.

* `engine_conformance!(name, ok: <expr>, throttled: <expr>)`: holds an `Engine` to its contract. `ok` builds, with `.await`
  allowed, an engine arranged to answer `QUERY` with one to five hits; `throttled` one arranged so the site answers 429. The
  cases: at most `limit` hits, each with an `http(s)` URL; a stable `id`; an expired deadline is answered promptly and as
  `Unavailable`; a refusal is `Throttled`, never an empty `Ok`.
* `reranker_conformance!(name, ok: <expr>)`: one finite score per document, in order; no documents is no scores.
* `pdf_reader_conformance!(<expr>)`: the pages in order, a cut between pages that says where it goes on, no such page, and bytes that are no PDF. `pdf(&[&str])` writes a PDF with one text per page.
* `StubEngine` (scripted hits or an error, an optional delay, counts and records its calls) and `StubReranker`
  (word overlap, or failing).
* `StubServer::start(handler)`: a server on `127.0.0.1` on a free port; `handler(&Recorded) -> StubResponse` decides each
  answer (`json`, `html`, `status`, `after(delay)`, `with_header`), and `requests()` returns what it was asked. An adapter is
  tested against bytes it parses, never against the network.

`StubEngine` and `StubServer` record what they were asked in a `tokio::sync::watch` used as a cell, not in a lock of `std`'s (ADR 0003).

Tests: `cargo test -p foundya-testkit`.
