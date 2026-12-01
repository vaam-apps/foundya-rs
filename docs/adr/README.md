# Decisions

Architecture decision records. Change a past decision with a dated *Amended* note, never silently.

| ADR | Decision | Status |
|---|---|---|
| [0001](0001-a-metasearch-mcp-server-over-an-engine-port.md) | A metasearch MCP server over an engine port: engines, the mesh's loop guard, RRF, rerank on demand, scrape versus API | Accepted |
| [0002](0002-release-the-image-and-the-chart-to-ghcr.md) | Release the image and the chart to ghcr with release-please | Accepted |
| [0003](0003-only-tokio-sync-no-std-locks.md) | Only `tokio::sync`: no lock, once-cell or channel of `std` anywhere | Accepted |
| [0004](0004-serve-a-public-api-catalogue.md) | Serve a public API catalogue at `/.well-known/api-catalog` (RFC 9727) | Accepted |
