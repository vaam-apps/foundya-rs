# Glossary

| Term | Meaning |
|---|---|
| API catalogue | The public document at `/.well-known/api-catalog` that lists the REST API and the MCP endpoint (RFC 9727) |
| Conformance suite | `engine_conformance!` or `reranker_conformance!` in `foundya-testkit`: the tests every adapter of a port runs |
| Deadline | The time a search may take, carried in `SearchRequest`. Every engine shares it and gives up when none is left |
| Engine | An adapter of the `Engine` port: one search source, such as `brave` or `wikipedia` |
| Engine report | One line of the answer per engine: it answered with N hits, or it failed, with a class and a fixed reason |
| Hops | The mesh's loop guard: the instances a request has visited, at most 16, carried in `SearchRequest` |
| Instance | One running foundya, named by an `InstanceId` |
| Mesh | foundya instances chained through the planned upstream adapter, each one another's engine |
| Reciprocal Rank Fusion (RRF) | The merge: each page scores `weight / (k + rank)` per engine, `k` = 60 by default |
| Rerank | Reordering the best merged candidates with a model foundya does not host, only when asked |
| Secret | `foundya_domain::Secret`: a value that never prints, read from a `${ENV}` reference |
| `StubServer` | The loopback HTTP stub in `foundya-testkit` that adapters are tested against |
| Throttled | `EngineError::Throttled`: the site refused foundya (HTTP 429, a CAPTCHA page, a block) |
| `web_search` | The one tool: an MCP tool, and the REST route `/v1/$procs/webSearch` |
