# foundya-config

The one YAML configuration file of foundya-rs. `Config::parse(yaml, &env)` returns a validated `Config` or a
`ConfigError` that names a field or a variable and never a value.

```yaml
version: 1
instance: foundya            # this instance's name, what the mesh's visited set holds
listen: 0.0.0.0:8080         # HOST and PORT, when set, replace the address and the port
public_url: http://foundya.search.svc:8080/mcp   # how clients reach /mcp; its host[:port] is the Host it accepts
allowed_hosts: []            # more Host values to accept (a probe by pod address)
log: info                    # a tracing filter directive
limits:                      # all optional
  engine_timeout: 4s         # 500ms, 4s or 2m
  deadline: 8s               # the whole search
  max_results: 20            # 1 to 50
  max_hops: 1                # 0 to 4: the hops a request with none stated may make
engines:                     # at least one; each may set `id` and `weight` (0.01 to 100)
  - kind: brave
    api_key: "${BRAVE_API_KEY}"
  - kind: wikipedia
    language: en
catalog:                     # optional (ADR 0004): what /.well-known/api-catalog lists
  baseUrl: https://search.example.test   # default: the origin of public_url
  apis:                      # default: /v1 (REST) and /mcp (MCP), each with status /readyz
    - anchor: /v1
      title: Search REST API v1
      serviceDoc: [{href: "https://docs.example.test/search", type: text/html}]
      status: [{href: /readyz}]
  # catalogs: []             # other catalogues (the api-catalog relation); maxAgeSecs: 300 (1 to 86400)
telemetry:                   # optional: OpenTelemetry (foundya-telemetry)
  endpoint: http://otel-collector.observability.svc:4318   # OTLP/HTTP base URL; absent: nothing is exported
  headers: {authorization: "${OTLP_AUTH}"}   # optional export headers, ${NAME} references only; needs endpoint
  service_name: foundya      # service.name (default foundya)
  environment: production    # deployment.environment.name, when set
  sample_ratio: 1.0          # 0 to 1, for traces that arrive with no parent
  metric_interval: 30s       # 1s to 10m
  caller:                    # request headers copied onto spans and logs (at most 8); these are the defaults
    - {header: x-edge-sub, attribute: enduser.id}
    - {header: x-account-id, attribute: caller.account_id}
    - {header: x-edge-kind, attribute: caller.kind}      # `metric: true` also labels the request histogram
    - {header: x-request-id, attribute: http.request.header.x-request-id}
```

* **There is no `auth` block.** foundya authenticates no one (the owner's decision of 2026-12-03). The parser refuses an
  older file that still holds `auth`, as an unknown key. Delete the block, and protect the listener from the network
  ([Security](../../docs/security.md)).
* foundya copies a caller header onto telemetry and nothing else. A header name is lower case. The parser refuses
  `authorization`, `proxy-authorization`, `cookie`, `set-cookie`, `traceparent`, `tracestate` and `baggage`. `caller: []`
  reads none.

* A secret field is exactly `${NAME}` (`A-Z`, `0-9`, `_`): its value comes from the environment variable `NAME`. A literal
  secret is refused, so a key is never in git by accident.
* The `catalog` block is optional, and so is each key in it. Its keys are camelCase (`baseUrl`, `serviceDoc`, `maxAgeSecs`), as
  `cratestack-catalog` reads them (ADR 0004). A key the file leaves out takes foundya's default: the origin of `public_url`, and
  the APIs `/v1` and `/mcp`. `Config::catalog` is a `cratestack_catalog::CatalogSection`, checked at load by the crate's rules:
  no `admin`, `internal`, `metrics`, `debug`, `pprof` or `actuator` path segment (after percent-decoding), no credentials or
  fragment in a link, no query in an anchor. A refusal is `ConfigError::Catalog`: it names the key, never the value
  ([the reference](../../docs/api-catalog.md)). The `/path` values stay as written; the server's `Catalog` makes them absolute.
* Every `ConfigError` is `Classify`: `ErrorClass::Misconfigured`.
* Unknown keys are errors at every level. `HOST` and `PORT` are the only variables read that the file does not name.

Tests: `cargo test -p foundya-config`.
