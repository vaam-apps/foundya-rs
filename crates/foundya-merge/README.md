# foundya-merge

Merges the ranked lists of several engines.

* `normalize_url(raw) -> Option<String>`: the key one page's addresses share. `http` and `https` are one page; the host
  is lower case without `www.` and a default port; the fragment, a trailing `/`, `utm_*` and click-tracking parameters
  are dropped; the remaining parameters are sorted. Anything that is not an `http` or `https` address with a host is
  `None`.
* `fuse(&[Ranked], k) -> Vec<Hit>`: Reciprocal Rank Fusion. A page's score is the sum over engines of
  `weight / (k + rank)`, ranks from 1, `k` = 60 by default. Ties go to the page more engines agree on, then to the one
  seen first, so the answer is deterministic.

Method: Cormack, Clarke and Büttcher, *Reciprocal Rank Fusion outperforms Condorcet and individual rank learning
methods*, SIGIR 2009. No code of another project is copied; see `docs/adr/0001-*` for the prior art that was read.

Tests: `cargo test -p foundya-merge`.
