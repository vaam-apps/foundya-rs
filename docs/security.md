# Security of a foundya deployment

foundya has no authentication of its own (the owner's decision of 2026-12-03, ADR 0005). This page says what protects
it instead, and how far to trust the caller headers. To report a vulnerability: [SECURITY.md](../SECURITY.md).

## Who may call

**foundya has no authentication of its own.** Anyone who can reach its port can search, and spend your engine quotas
(the owner's decision of 2026-12-03; releases up to 0.2.0 took bearer tokens). Put it where only trusted callers reach it:

- inside a private network, with a NetworkPolicy that admits only your callers (the chart's `networkPolicy`);
- behind mTLS, a service mesh, or your own gateway that authenticates people before it forwards a request.

Never expose the port to the internet as it is.

## The page reader

`web_fetch` makes this service connect to an address a caller names, so a caller could try to reach the cluster through
it. Four rules stop that, each with a test (`crates/foundya-fetch`):

- Some names are refused by shape before any lookup. That covers one label (`kubernetes`) and any name with an `svc`
  label. It also covers the suffixes `.cluster.local`, `.local`, `.localhost`, `.internal`, `.localdomain` and `.home.arpa`.
- The name is resolved here and every address is checked: loopback, private, shared, link-local (cloud metadata),
  unique-local, multicast, reserved, and the v4 inside a v6. One refused address refuses the name.
- The connection goes to the address that was checked, never to the name again. A redirect is never followed by the
  client: each hop is checked the same way and fetched on its own connection.
- No cookie, credential, proxy or caller header goes out. Only ports 80 and 443 are read.
- At most `fetch.max_concurrent` pages are read at once. One caller gets `fetch.max_per_caller` of them. The caller is the
  `x-edge-sub` header, and a caller can write another value, so the total is the guard. The answer is "busy". Name lookups are bounded too.
- The page is read into text while it is built: at most 50,000 characters and 200 addresses of links, whatever the markup.
- The answer frames what the page said between a `BEGIN` and an `END` line. Each call has its own token. The address,
  title and type are inside the frame. The page cannot write the token, so it cannot end its own frame.
- `web_fetch` is MCP only. The REST route is not mounted.

A PDF is a program for its reader, so a stranger's file could try to break the parser. Each one is read in a child process
(`crates/foundya-pdf`):

- The child gets the PDF and nothing else: no environment variable, so no key of an engine.
- The system ends it at 192 MiB of memory or 10 s of processor time, and foundya after 15 s. The service goes on.
- A PDF has at most 10 MiB. Three are held at once, and one is read at a time.
- The child is no full sandbox. It keeps the user, the files and the network of the container. The parser is memory-safe
  Rust, and the chart's container has no write access and no privileges.
- The container needs room for the child beside the service: the chart's memory limit is 384 MiB.

The chart's NetworkPolicy is the second wall, and it is on by default. Ingress is `networkPolicy.allowFrom` only (empty
admits nobody). Egress is DNS to the resolver pods only. It is also TCP 80 and 443 to anywhere but the private, shared, loopback,
link-local, reserved and benchmarking ranges and `networkPolicy.clusterCIDRs`. Pod and service ranges
that are not in a private block go in `fetch.refuse_ranges`, and your own domains in `fetch.refuse_names`
(`config.example.yaml`). A page's text comes back under a line that says it is untrusted.

## What the logs show

At the default level (`info`) foundya logs no address a caller asked for. At `debug` the HTTP client logs the addresses it
connects to, so the pages a caller reads are in the logs. Keep `debug` for a short look, and treat those logs as holding
what callers read.

## Caller headers

**Caller headers are for telemetry only.** Your gateway can say who is calling in request headers. The defaults are
`x-edge-sub`, `x-account-id`, `x-edge-kind` and `x-request-id`; `telemetry.caller` names others. foundya copies them onto
its OpenTelemetry spans and logs. It never uses them to allow or refuse anything. Any caller that reaches the port can write
them, so trust them only as far as you trust that path. Have your gateway remove a client's own copy before it adds its own.

## Related

- [Observability](observability.md): what foundya exports, with the caller headers.
- [The chart](../deploy/foundya/values.yaml): `networkPolicy`, `networkPolicy.extraEgress`.
