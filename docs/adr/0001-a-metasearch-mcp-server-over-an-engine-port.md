# 0001. A metasearch MCP server over an engine port

Status: **Accepted** (2026-11-29)

## Context

The SearXNG that serves an orchestrator's web search returns nothing from a datacentre address: DuckDuckGo and Startpage
answer with a CAPTCHA, Wikipedia says "too many requests", Wikidata "access denied". The owner's words (2026-11-29): "a small
cratestack server, with the mcp-feature enabled, no model, a reranking model on-demand, procedures for the search, that's
it. Then we could have all our backend APIs there (Brave, Yahoo, Google,...) and rerank them for a specific question." And:
"as long as possible I prefer not using API-KEYs"; "owning the index is out of scope. But good topic for e.g in 2-3 years";
"if well designed around ports and adapters, we can even reuse it for other projects… we can even cascade it, e.g server a
uses server b… we can create a mesh and later the index would be shared in-cluster".

The constraint that decides the first version: key-less scraping of result pages is blocked from datacentre addresses
whatever the client; impersonation and cooldowns help, proxies cost money. "No API keys" can hold for a while only with
engines that tolerate automated use, low rates, a cache, and a keyed API **behind the same port** as the dependable floor.

## Decision

**A CrateStack server with the MCP feature, procedures only, no database.** `cratestack-api` 0.20.6 (`db = None`; no sqlx in
its graph) with its `mcp` feature. One procedure, `webSearch`, is the REST route `POST /v1/$procs/webSearch` and the MCP tool
`web_search`; `fetch` follows. Both go through the same generated policy check and the same body.

**The core is library crates; the server is one composition.** `foundya-domain` (types), `foundya-ports` (traits),
`foundya-testkit` (conformance suites, fakes, a loopback HTTP stub), `foundya-merge`, `foundya-http`, one crate per engine
adapter, `foundya-core` (the `Searcher`), `foundya-config`, `foundya-server` (the schema and router) and `bin/foundya`
(composition only). Nothing project-specific is in the core, so another project can depend on the crates it wants.

**Two ports.** `Engine` (`id`, `kind`, `search(&SearchRequest) -> Result<Vec<RawHit>, EngineError>`) and `Reranker` (one finite
score per document). A new required method breaks every implementer and is said in the pull request.

**The mesh is in the port.** Another foundya instance, called over MCP, is one more `Engine` (kind `upstream`; PR 2). A
cascade can run A to B to A, and no composition can prevent that from inside, so the guard travels **with the request**:
`SearchRequest` carries `Hops { remaining, visited }` and a `Deadline`. `Searcher` refuses a request that already visited
it (`SearchError::Loop`) and adds itself to the visited set before the engines see it; an upstream adapter spends one hop,
refuses when none is left, re-emits the state as the tool's `hops` argument, and hands on what is left of the deadline minus a
margin. Results are deduplicated across hops by normalised URL, then fused. The total deadline is the request's, decremented
per hop: three slow peers each inside their own timeout cannot blow the caller's.

**Never silently empty.** A search answers whatever engines answered, plus one report per engine: answered with n hits, or
failed with a class (`throttled`, `unavailable`, `misconfigured`, `internal`) and a fixed reason. A site that blocks us is
`Throttled`, never an empty `Ok`, and `engine_conformance!` holds every adapter to it. This is the lesson of the SearXNG
this replaces: "no results" must say why.

**Merge: Reciprocal Rank Fusion over normalised URLs.** A page's score is the sum over engines of `weight / (k + rank)`,
`k` = 60 (Cormack, Clarke, Büttcher, SIGIR 2009). Two engines' addresses of one page share a key: `http` and `https` are one
page, the host has no `www.` and no default port, the fragment, a trailing `/`, `utm_*` and click-tracking parameters are
dropped and the rest sorted. Ties go to the page more engines agree on, then to the one seen first: the result is deterministic.

**Rerank is off by default and on demand.** `rerank: true` on a call, with a reranker configured (a cross-encoder at an
OpenAI-compatible or TEI endpoint; PR 2), reorders the best candidates. A failing reranker leaves the merge's order and the
answer says so. No model is called otherwise.

**One YAML file** (the owner's rule of 2026-11-29). Secrets are `${ENV}` references and a literal is refused. `HOST` and `PORT`
are honoured; nothing else is read from the environment. No `auth` section is an error: nothing is open by default.

**Authentication: bearer tokens from the configuration**, compared in constant time; `anonymous: true` must be written out
loud for a service nothing outside the cluster can reach. The tokens are opaque shared secrets, not OAuth access tokens: MCP's
audience check has nothing to check, and the protected-resource metadata names the endpoint's own origin as its issuer.

**A future local index is an `Engine`** of kind `index`. Nothing in the first version depends on it.

### Engines and the scrape-versus-API policy

| Engine | Kind | Key | Status | Notes |
|---|---|---|---|---|
| Brave Search API | api | yes | PR 1 | the dependable floor. Key from the environment, never in git. The owner's account is stated to include the Search API; *unverified* here (a Brave browser or Search subscription is a different product) |
| Wikipedia (MediaWiki search) | api | no | PR 1 | identifying `User-Agent`; an API-level `ratelimited` answers HTTP 200 and is read from the body |
| Mojeek, Marginalia, DuckDuckGo HTML | scrape | no | PR 2 | scraped with care: low rates, cooldowns, a cache |
| Stack Exchange, Hacker News (Algolia) | api | no | PR 2 | key-less within a quota |
| another foundya | upstream | bearer | PR 2 | the mesh |
| Startpage, Yahoo, Google | scrape | no | not planned | blocked from datacentres; revisit with measurements |

The policy: **an API beats a scraper; a scraper is acceptable only where the site tolerates automated use or has no API, and it
is behind the same port as a dependable API.** A scraped engine never ships without a cooldown (SearXNG-style escalating
suspension after a `Throttled` or `Unavailable`), a per-engine timeout and a share of the global deadline. We do not
impersonate a browser's TLS fingerprint in the first version: it is an arms race, and an honest `User-Agent` that names the
project is the better default for the sites that tolerate us. Whether it is needed is a measurement (per-engine success rate
from the cluster's egress), filed as follow-up work.

### Licences of what we read

* **MikeLuu99/metasearch-rust**: scrapes DuckDuckGo, Brave, Startpage and Yahoo, merges by RRF with `score = Σ 1/(60 + rank)`
  (README read 2026-11-29). The ticket records it as MIT; the repository page read for this ADR shows **no LICENSE file**
  (*unverified* either way). **No code is copied.** The merge here is written from the paper's formula; the project is credited
  in `NOTICE` as prior art.
* **NetLops/SoSearch**: **CC BY-NC 4.0** (README read 2026-11-29), non-commercial. Not used, not copied.
* **CrateStack**: MIT. **reqwest, axum, tokio, serde, rustls (ring)**: MIT or Apache-2.0; `cargo deny` holds the allow-list.

## Consequences

* A new engine is a crate that implements `Engine` and calls `engine_conformance!`; the binary gains a variant in the
  configuration and a line of composition.
* The loop guard and the deadline are part of `SearchRequest`: a new field of it breaks every adapter's construction sites,
  which is the point.
* `tools/list` is not filtered by caller (a CrateStack limit), so every authenticated caller sees every tool; each call is
  policy-checked.
* The server is stateless: a cache and cooldowns are per instance and lost on restart (PR 2). A shared cache is a later
  decision.
* TLS is rustls on ring, installed once by the binary: reqwest is built with `rustls-no-provider`, as CrateStack's client is.

## Agent notes

* CrateStack facts used (*verified 2026-11-29* against `cratestack-api` 0.20.6's source and tests in the cargo registry):
  `include_server_schema!("…", db = None)`; `@mcp(tool: "name", description: "…")` under a procedure, on its own line; a tool
  needs `@allow`; `cratestack::mcp::{StreamableHttpServer, ProtectedResource, CredentialPresence}`; the generated
  `cratestack_schema::mcp::tools(db, registry, resolvers)`; the REST router is `cratestack_schema::axum::router(db, registry,
  resolvers, codec, auth, body_limit)`; a procedure whose argument is `args: T` receives `args.args`; the MCP guard's default
  `Host` is the resource identifier's `host[:port]` (`with_allowed_hosts` adds more); MCP protocol revision `2026-07-28`.
* Brave: endpoint `https://api.search.brave.com/res/v1/web/search`, key in `X-Subscription-Token`, `count` at most 20, results in
  `web.results[]` with `title`, `url`, `description` (*verified 2026-11-29*, Brave's web search documentation).
* MediaWiki: `action=query&list=search&srsearch=&srlimit=&srprop=snippet`, results in `query.search[]`, snippet marked up with
  `<span class="searchmatch">` (*verified 2026-11-29*, mediawiki.org `API:Search`). The adapter was also run once against the real
  `en.wikipedia.org` from a development machine on 2026-11-29 and answered; that is not a CI test.
