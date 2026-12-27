# foundya-ports

The traits of foundya-rs. Implementations live in their own crates; the binary only composes them.

| Port | What | Conformance |
|---|---|---|
| `Engine` | a source of ranked results: `id`, `kind`, `search(&SearchRequest)` | `foundya_testkit::engine_conformance!` |
| `Reranker` | scores documents against a query: one finite score per document, in order | `foundya_testkit::reranker_conformance!` |
| `PdfReader` | the text of a PDF from a page on, at most so many characters, and the page where it goes on | `foundya_testkit::pdf_reader_conformance!` |

All are object safe through `async-trait`, since the set of engines is configuration. A new required method breaks every
implementer: say so in the pull request and here.
