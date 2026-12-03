# Security of a foundya deployment

foundya has no authentication of its own (the owner's decision of 2026-12-03, ADR 0005). This page says what protects
it instead, and how far to trust the caller headers. To report a vulnerability: [SECURITY.md](../SECURITY.md).

## Who may call

**foundya has no authentication of its own.** Anyone who can reach its port can search, and spend your engine quotas
(the owner's decision of 2026-12-03; releases up to 0.2.0 took bearer tokens). Put it where only trusted callers reach it:

- inside a private network, with a NetworkPolicy that admits only your callers (the chart's `networkPolicy`);
- behind mTLS, a service mesh, or your own gateway that authenticates people before it forwards a request.

Never expose the port to the internet as it is.

## Caller headers

**Caller headers are for telemetry only.** Your gateway can say who is calling in request headers. The defaults are
`x-edge-sub`, `x-account-id`, `x-edge-kind` and `x-request-id`; `telemetry.caller` names others. foundya copies them onto
its OpenTelemetry spans and logs. It never uses them to allow or refuse anything. Any caller that reaches the port can write
them, so trust them only as far as you trust that path. Have your gateway remove a client's own copy before it adds its own.

## Related

- [Observability](observability.md): what foundya exports, with the caller headers.
- [The chart](../deploy/foundya/values.yaml): `networkPolicy`, `networkPolicy.extraEgress`.
