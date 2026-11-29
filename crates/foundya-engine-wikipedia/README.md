# foundya-engine-wikipedia

Wikipedia's search API (`action=query&list=search`) as a foundya `Engine`. Key-less; polite by construction: an
identifying `User-Agent` (`foundya/<version> (+https://github.com/vaam-apps/foundya-rs)`), at most 50 results a call, and
the engine is subject to foundya's per-engine cooldown.

* The edition is `WikipediaConfig::language` (`en` by default); a request's `language` (a tag such as `fr` or `fr-CA`)
  picks another edition when it is 2 or 3 letters.
* Article URLs are `https://<edition>.wikipedia.org/wiki/<Title_with_underscores>`.
* MediaWiki answers an API-level `ratelimited` error with HTTP 200; it is `Throttled` like a 429.
* Encyclopedic: it adds authority for names and concepts, not coverage.

Tests: `cargo test -p foundya-engine-wikipedia`, against the loopback stub, with `engine_conformance!`.
