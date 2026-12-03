# Context and scope

foundya is one service. Agents call it; it calls search engines over HTTPS.

```mermaid
flowchart LR
  agent["Agent<br/>[Client]<br/>Calls web_search as a tool"]
  op["Operator<br/>[Person]<br/>Writes the YAML file, runs the chart"]
  foundya["foundya<br/>[Rust service, CrateStack]<br/>Fans out, merges, reports per engine"]
  brave["Brave Search API<br/>[External system]<br/>Web results, needs a key"]
  wiki["Wikipedia API<br/>[External system]<br/>Articles, no key"]
  rerank["Reranker<br/>[External model, planned adapter]<br/>Reorders the best candidates"]
  upstream["Another foundya instance<br/>[Planned upstream]<br/>Chains instances into a mesh"]
  front["Your network or proxy<br/>[mTLS, NetworkPolicy, your auth]<br/>Decides who reaches foundya"]
  collector["OpenTelemetry collector<br/>[External system, optional]<br/>Traces, metrics, logs"]
  agent -->|"web_search, MCP or REST"| front
  front -->|"the request, caller headers"| foundya
  foundya -.->|"OTLP/HTTP"| collector
  op -->|"config.yaml, environment variables"| foundya
  foundya -->|"search, HTTPS"| brave
  foundya -->|"search, HTTPS"| wiki
  foundya -.->|"rerank: true only"| rerank
  foundya -.->|"one hop, what is left of the deadline"| upstream
```

| Neighbour | What crosses the boundary | Where in the code |
|---|---|---|
| An agent or any client | `POST /mcp` (MCP, Streamable HTTP) or `POST /v1/$procs/webSearch` (REST). No credential: whoever reaches the listener may search. Out: results and a report per engine | `crates/foundya-server` |
| The network in front | Who reaches foundya at all (mTLS, a NetworkPolicy, the deployer's own auth). It may add caller headers (`x-edge-sub`, `x-account-id`, …) and a W3C `traceparent`; foundya copies them onto telemetry only | `crates/foundya-telemetry` |
| Any client | `GET /.well-known/api-catalog`, `/healthz`, `/readyz` | [API catalogue](../api-catalog.md) |
| An OpenTelemetry collector | Optional. Spans, metrics and logs over OTLP/HTTP, with the caller attributes | `crates/foundya-telemetry` |
| The operator | One YAML file. Secrets are `${ENV}` references; only `HOST`, `PORT` and the variables the file names are read | `crates/foundya-config` |
| Brave Search API | A query and the API key; web results | `crates/foundya-engine-brave` |
| Wikipedia API | A query; articles. No key | `crates/foundya-engine-wikipedia` |
| A reranker | The query and the best candidates; a score each. The adapter is not built yet | `Reranker` in `crates/foundya-ports` |
| Another foundya instance | A request with its visited set and deadline. The upstream adapter is not built yet | `Hops`, `Deadline` in `crates/foundya-domain` |

The image is `ghcr.io/vaam-apps/foundya-rs` and the chart `oci://ghcr.io/vaam-apps/charts/foundya`:
[how releases work](../releases.md).
