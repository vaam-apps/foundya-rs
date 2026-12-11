# foundya-fetch

Reads one web page as text, for the `web_fetch` tool. The service runs inside a cluster, so where it may connect is the
whole of its safety.

* `Fetcher::new(Policy)` and `fetch(address)`: only `http` and `https`, no user name or password, at most 2,048 characters.
* **Names first.** A single label (`kubernetes`), any name with an `svc` label, and the suffixes `.cluster.local`, `.local`,
  `.localhost`, `.internal`, `.localdomain`, `.home.arpa` are refused before any lookup. `Policy::refuse_names` adds more.
* **Addresses after.** The name is resolved here and every address is checked: loopback, private, shared, link-local (cloud
  metadata), unique-local, multicast, reserved, documentation, the v4 inside a v6, Teredo, Azure's wire server, then
  `Policy::refuse_ranges` (a pod or service range outside a private block). One refused address refuses the name.
* The connection goes to the address that was checked. Redirects are never followed by the client: each hop is read,
  checked again and fetched on a connection of its own, five at most.
* No cookie, credential, proxy or header of the caller's. 10 s to connect, 20 s a request, 30 s in all, 2 MiB read, 50,000
  characters of text, text types only. No script runs.
* `FetchError` is `Classify` (`Invalid` or `Unavailable`) and never holds the address it refused.

Tests: `cargo test -p foundya-fetch`, against a server on loopback that the tests exempt by address. No network.
