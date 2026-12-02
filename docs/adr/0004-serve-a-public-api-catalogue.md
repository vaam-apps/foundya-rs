# 0004. Serve a public API catalogue

Status: **Accepted** (2026-12-01), the owner's decision of that day.

> "all backends need a /.well-known/api-catalog endpoint. OpenBilling, FoundYa, another-* (SaaS and OSS), anything that can matter."

## Context

An agent or a client that knows only the origin of a service cannot find its APIs, its documentation or its health
endpoint. [RFC 9727](https://www.rfc-editor.org/rfc/rfc9727.html) defines one well-known place for that answer.

## Decision

* **The route** is `GET` and `HEAD /.well-known/api-catalog`. Any other method gets `405` with `Allow: GET, HEAD`. The route
  needs no token. It is merged beside `/mcp` and `/v1`, outside the bearer check. It lists links and never data.
* **The document** is a Linkset in JSON ([RFC 9264](https://www.rfc-editor.org/rfc/rfc9264.html) arrays) with the media type
  `application/linkset+json; profile="https://www.rfc-editor.org/info/rfc9727"`. The first context is the catalogue, with
  one `item` per API. Each API has a context with `status` and `service-doc` or `service-desc`, and `service-meta` when
  set. Every anchor and every link is absolute.
* **The answer** carries a SHA-256 `ETag` with `304` on `If-None-Match`, `Cache-Control: public, max-age=300`,
  `X-Content-Type-Options: nosniff` and the `Link` header with `rel="api-catalog"`.
* **The configuration is optional.** The `catalog:` block of the file (ADR 0001) sets `baseUrl`, the APIs, other catalogues and
  `maxAgeSecs`. Without it the service lists `/v1` and `/mcp` at the origin of `public_url`.
* **The load check refuses** a link with a path segment named `admin`, `internal`, `metrics`, `debug`, `pprof` or `actuator`.
  It also refuses credentials and a fragment in a link, and a query in an anchor. A refusal names the key and never the
  value. `foundya check` runs the same rules.

## Amended 2026-12-02: the implementation is `cratestack-catalog`

The decision stands. The code that checked the block, wrote the document and answered the request moved into
`cratestack-catalog` 0.21.1, which `foundya-config` and `foundya-server` now use (`crates/foundya-config/src/catalog.rs` and
`crates/foundya-server/src/catalog.rs` are gone). What changed for an operator:

* **The keys are camelCase** (the crate's file format): `base_url` is `baseUrl`, `service_desc`, `service_doc` and
  `service_meta` are `serviceDesc`, `serviceDoc` and `serviceMeta`, and `max_age_secs` is `maxAgeSecs`. The old names are
  refused as unknown keys, so a file that set any of them must be edited. The other keys of the file stay `snake_case`.
* **Defaults stay foundya's.** The crate wants a `baseUrl` and at least one API. foundya fills in what the file leaves out
  (the origin of `public_url`, and `/v1` and `/mcp`) before it asks the crate to check the block.
* **The path rule is a little stricter.** A `;parameter` suffix on a segment no longer hides an operator path
  (`/actuator;x/health` is refused).
* **The refusal sentences changed:** `name at least one API`, `needs a serviceDesc or a serviceDoc link`.
  Each still names the key and never the value.

The document, the headers, the `ETag` and the answers (`HEAD`, `304`, `405`) are the same.

## Options

| Option | Why not |
|---|---|
| Require the block | A deployment without it would stop at the upgrade, for a document it did not ask for |
| List only the REST API | The MCP endpoint is what an agent uses. It is its own API entry |
| Generate a `service-desc` | foundya has no OpenAPI document. It lists one only when a deployment names one |

## Consequences

* A client finds the REST API, the MCP endpoint and the health endpoint from the origin.
* The default origin is `public_url`'s, which the chart sets to the Service's cluster address. A deployment that
  serves the public must set `catalog.baseUrl`.
* The catalogue adds `cratestack-catalog` to the dependencies of `foundya-config` and, through `cratestack`'s `catalog` feature, `foundya-server`.

## Confirmation

`crates/foundya-server/tests/catalog.rs` holds the document, the headers, `HEAD`, `304`, `405` and that no credential is
needed while `/v1` answers `401`. `crates/foundya-config` tests the defaults and each refusal. The shape is in
[the reference](../reference/api-catalog.md).
