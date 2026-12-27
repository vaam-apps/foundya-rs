# foundya-domain

The types of foundya-rs, with no I/O and no async runtime.

| Type | What |
|---|---|
| `Query`, `SearchRequest` | what is asked: a bounded query, a limit of 1 to 50, an optional language |
| `Hops` | the mesh's loop guard: hops remaining and the instances visited; travels with the request |
| `Deadline` | the instant the whole answer is due; each hop gets what is left of it |
| `RawHit`, `Hit` | one engine's result, and a merged one with its engines and fused score |
| `EngineId`, `InstanceId` | names of `a-z0-9_-`, 1 to 40 characters |
| `PdfText`, `PdfError` | what a `PdfReader` answers, and why a PDF was not read |
| `EngineError`, `RerankError`, `InvalidInput` | errors, each with an `ErrorClass` through `Classify`; none holds a refused value |

Tests: `cargo test -p foundya-domain`.
