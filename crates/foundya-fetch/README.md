# foundya-fetch

Reads one web page as text, for the `web_fetch` tool. The service runs inside a cluster, so where it may connect is the
whole of its safety.

* `Fetcher::new(Policy)` and `fetch(address, caller, from_page)`: only `http` and `https`, ports 80 and 443, no user name or password, at most 2,048 characters. At most `max_concurrent` pages at once and `max_per_caller` for one caller; more is `FetchError::Busy`. Name lookups are bounded (4).
* The name is asked as a full name (a trailing dot), so a search list never completes it into the cluster. `Page::framed()` puts the address, title, type and text between `BEGIN` and `END` lines with a token chosen for the call.
* The text is built to a cap (50,000 characters, 200 link addresses), never cut after the fact.
* **Names first.** A single label (`kubernetes`), any name with an `svc` label, and the suffixes `.cluster.local`, `.local`,
  `.localhost`, `.internal`, `.localdomain`, `.home.arpa` are refused before any lookup. `Policy::refuse_names` adds more.
* **Addresses after.** The name is resolved here. Every address is then checked. The built-in ranges are loopback, private, shared,
  link-local with cloud metadata, unique-local, multicast, reserved and documentation. They also cover the v4 inside a v6,
  Teredo and Azure's wire server. After them `Policy::refuse_ranges` applies (a pod or service range outside a private block). One refused address
  refuses the name.
* The connection goes to the address that was checked. Redirects are never followed by the client: each hop is read,
  checked again and fetched on a connection of its own, five at most.
* **PDFs**, with `with_pdf(reader)`: up to 10 MiB, three at once, from the page `from_page` on. `Page::pages` says how many
  pages there are and where a cut text goes on. A type that names only bytes is read when the body begins as a PDF. Without a
  reader a PDF is `FetchError::NotText`.
* No cookie, credential, proxy or header of the caller's. 10 s to connect, 20 s a request, 30 s in all, 2 MiB read, 50,000
  characters of text, text types only. No script runs.
* At log level `debug` the HTTP client logs the addresses it connects to. At `info` nothing of an address is logged.
* `FetchError` is `Classify` (`Invalid` or `Unavailable`) and never holds the address it refused.

Tests: `cargo test -p foundya-fetch`, against a server on loopback that the tests exempt by address. No network.
