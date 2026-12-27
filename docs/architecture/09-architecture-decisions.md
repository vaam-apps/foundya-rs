# Architecture decisions

The maintainers keep the architecture decision records (ADRs) of this repository in their private context repository.
This index lists them so that a reference such as "ADR 0003" in the code has a title.

| ADR | Decision | Status |
|---|---|---|
| 0001 | A metasearch MCP server over an engine port: engines, the mesh's loop guard, RRF, rerank on demand, scrape versus API | Accepted |
| 0002 | Release the image and the chart to ghcr with release-please | Accepted |
| 0003 | Only `tokio::sync`: no lock, once-cell or channel of `std` anywhere | Accepted |
| 0004 | Serve a public API catalogue at `/.well-known/api-catalog` (RFC 9727) | Accepted |
| 0005 | No authentication of its own; caller headers become OpenTelemetry attributes, never a credential (the owner's decision of 2026-12-03; amends ADR 0001) | Accepted |
| 0006 | `web_fetch` reads PDFs, in a child process with fixed limits | Accepted |

A past decision changes with a dated *Amended* note, never silently.
