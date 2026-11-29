# foundya-engine-brave

The Brave Search API as a foundya `Engine`: `GET /res/v1/web/search?q=&count=&search_lang=` with the key in
`X-Subscription-Token`. `count` is at most 20 (*verified 2026-11-29*, Brave's web search documentation).

* `BraveConfig::new(Secret)` refuses an empty key. The key is a `Secret`: sent in the header, never in a URL, an error or
  `Debug`.
* A 401 is `Misconfigured`; a 429 or 403 is `Throttled`; an answer with no `web` section is an empty list.
* Brave's API is a separate product from the Brave browser or Brave Search subscriptions; the account must include the
  Search API (*unverified* for any given account: the owner's account is stated to include it).

Tests: `cargo test -p foundya-engine-brave`, against the loopback stub, with `engine_conformance!`.
