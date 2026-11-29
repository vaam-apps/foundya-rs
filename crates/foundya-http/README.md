# foundya-http

What every HTTP-backed engine adapter shares, so each adapter is only its URL and its parser.

* `client(user_agent)`: one `reqwest` client (rustls; at most three redirects; no cookies).
* `Fetch::get(url, headers)`: one GET within the request's `Deadline` and the engine's own timeout, body capped at
  2 MiB, returning text or an `EngineError`.
* `error_for_status(status)`: 429 and 403 are `Throttled` (the cooldown reads that), 401 `Misconfigured`, 5xx
  `Unavailable`, any other failure `Unreadable`.
* `USER_AGENT`: `foundya/<version> (+repository)`. Wikimedia's API etiquette requires an identifying agent.

The process installs rustls's crypto provider once (`foundya` installs ring); tests do it themselves. No error here holds a
URL, a header or a body.

Tests: `cargo test -p foundya-http` (against `foundya-testkit`'s loopback stub, never the network).
