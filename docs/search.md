# How a search works

`Searcher` in `foundya-core` runs every search, for the MCP tool and the REST route alike. It refuses a loop, asks
every engine under one deadline, merges the answers and, only when asked, reranks them. It sits in the middle of the
hexagon: see the [building block view](architecture/05-building-block-view.md).

## The flow

```mermaid
sequenceDiagram
  participant A as Agent
  participant F as foundya
  participant E as Engines
  A->>F: web_search(query) over MCP
  F->>F: refuse a request that already visited this instance
  par every engine, one deadline
    F->>E: search
    E-->>F: hits, or why not
  end
  F->>F: merge by Reciprocal Rank Fusion
  opt rerank asked for and configured
    F->>F: reorder the best candidates
  end
  F-->>A: results and a report per engine
```

1. **The loop guard.** `Searcher::search` refuses a request whose visited set (`Hops`) holds this instance, and hands
   the engines the set with itself added. A request may visit at most 16 instances.
2. **The fan-out.** Every engine gets the request at once, with one shared `Deadline`. An engine gives up when none is
   left (`Fetch::get` in `foundya-http`).
3. **The merge.** `foundya-merge` normalises the URLs and fuses the lists by Reciprocal Rank Fusion:
   [its README](../crates/foundya-merge/README.md) has the formula.
4. **The rerank.** Only when the caller sends `rerank: true`. Without a configured reranker, or when it fails, the
   merge's order stands.
5. **The answer.** The results, best first, and one report per engine. The MCP tool fails instead when there is no result
   and an engine did not answer: a model reads an empty list as "the web has nothing on this".

## When an agent searches

The description of `web_search` (`foundya.cstack`) tells the model when to call it, because a small model answers from
memory otherwise. It names the questions that need a search and the ones that don't. Before you change the wording, try
it on the smallest model you serve. Use questions of both kinds: a test keeps the two halves, not their effect.

## What an engine's report says

| Status | Meaning |
|---|---|
| `Answered(n)` | The engine answered with `n` hits, possibly none: the site had nothing |
| `Failed(class, reason)` | It did not answer. The class says what to do about it; the reason is a fixed phrase |

An engine fails with one of these `EngineError` variants:

- `Unavailable`: no answer in time, or the engine is unreachable.
- `Throttled`: the site refused foundya.
- `Misconfigured`: a key is missing or refused.
- `Unreadable`: the adapter cannot read the answer.
- `Refused`: the engine cannot serve the request as asked.

The rerank status is `Off` (not asked for), `NotConfigured`, `Applied` or `Failed`.

## Limits and gotchas

- A query is 1 to 400 characters, with no control characters. The `limit` is clamped to 1 to 50.
- A refusal by a site is `Throttled`, never an empty `Ok`: `engine_conformance!` holds every adapter to it.
- The upstream adapter for the mesh, the reranker adapter and `fetch` are not built yet.

## Related

- arc42: [context](architecture/03-context-and-scope.md), [glossary](architecture/12-glossary.md) · ADR 0001 in
  [section 9](architecture/09-architecture-decisions.md).
- The rules agents check: [README.agents.md](../README.agents.md).
