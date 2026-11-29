//! Merging the ranked lists of several engines.
//!
//! * [`normalize_url`]: the key two engines' addresses of one page share.
//! * [`fuse`]: Reciprocal Rank Fusion (Cormack, Clarke and Büttcher, SIGIR 2009) over those keys.
//!
//! Pure: no I/O, no clock, no randomness. The same lists always fuse to the same answer.

use std::collections::HashMap;

use foundya_domain::{EngineId, Hit, RawHit};
use url::Url;

/// The constant of Reciprocal Rank Fusion. 60 is the value the original paper settled on.
pub const DEFAULT_K: f64 = 60.0;

/// Query parameters that name a campaign or a click, not a page.
const TRACKING: &[&str] = &[
    "fbclid", "gclid", "msclkid", "mc_cid", "mc_eid", "yclid", "igshid", "dclid", "_hsenc", "_hsmi",
];

/// The key a page is deduplicated by, or `None` when `raw` is not an `http` or `https` address with a host.
///
/// * `http` and `https` are one page; the host is lower case and has no leading `www.` and no default port;
/// * the fragment is dropped, and so is a trailing `/` on a path that is not the root;
/// * `utm_*` and the click-tracking parameters are dropped, and the rest are sorted.
#[must_use]
pub fn normalize_url(raw: &str) -> Option<String> {
    let url = Url::parse(raw.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let mut key = String::from("https://");
    key.push_str(host);
    // A port other than the scheme's default is part of the identity; `url` already hides the default one.
    if let Some(port) = url.port() {
        key.push(':');
        key.push_str(&port.to_string());
    }
    let path = url.path();
    key.push_str(if path.len() > 1 {
        path.trim_end_matches('/')
    } else {
        ""
    });
    let mut pairs: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| !k.starts_with("utm_") && !TRACKING.contains(&k.as_ref()))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    pairs.sort();
    if !pairs.is_empty() {
        let mut query = Url::parse("https://x.invalid/").ok()?;
        query
            .query_pairs_mut()
            .extend_pairs(pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())));
        key.push('?');
        key.push_str(query.query().unwrap_or_default());
    }
    Some(key)
}

/// One engine's answer, to fuse.
#[derive(Clone, Copy, Debug)]
pub struct Ranked<'a> {
    /// Who answered.
    pub engine: &'a EngineId,
    /// How much its ranks count: 1.0 is the norm. Not finite or not positive counts as 1.0.
    pub weight: f64,
    /// Its hits, best first.
    pub hits: &'a [RawHit],
}

struct Acc {
    hit: Hit,
    best_rank: usize,
    first_seen: usize,
}

/// Fuses ranked lists: a page's score is the sum, over the engines that returned it, of `weight / (k + rank)` with
/// `rank` counted from 1. A page an engine lists twice counts once, at its best rank; a hit with an unusable URL is
/// dropped. The result is best first; ties go to the page more engines agree on, then to the one seen first.
///
/// The title is the one the best-ranked engine gave (the first non-empty on a tie), and the snippet the longest.
#[must_use]
pub fn fuse(lists: &[Ranked<'_>], k: f64) -> Vec<Hit> {
    let k = if k.is_finite() && k >= 0.0 {
        k
    } else {
        DEFAULT_K
    };
    let mut by_key: HashMap<String, usize> = HashMap::new();
    let mut accs: Vec<Acc> = Vec::new();
    for list in lists {
        let weight = if list.weight.is_finite() && list.weight > 0.0 {
            list.weight
        } else {
            1.0
        };
        let mut seen_here: Vec<usize> = Vec::new();
        for (i, raw) in list.hits.iter().enumerate() {
            let Some(key) = normalize_url(&raw.url) else {
                continue;
            };
            let rank = i + 1;
            let slot = *by_key.entry(key).or_insert_with(|| {
                accs.push(Acc {
                    hit: Hit {
                        url: raw.url.clone(),
                        title: String::new(),
                        snippet: String::new(),
                        engines: Vec::new(),
                        score: 0.0,
                    },
                    best_rank: usize::MAX,
                    first_seen: accs.len(),
                });
                accs.len() - 1
            });
            if seen_here.contains(&slot) {
                continue;
            }
            seen_here.push(slot);
            let acc = &mut accs[slot];
            #[allow(clippy::cast_precision_loss)]
            {
                acc.hit.score += weight / (k + rank as f64);
            }
            if rank < acc.best_rank {
                acc.hit.url.clone_from(&raw.url);
                acc.best_rank = rank;
                if !raw.title.is_empty() {
                    acc.hit.title.clone_from(&raw.title);
                }
            }
            if acc.hit.title.is_empty() {
                acc.hit.title.clone_from(&raw.title);
            }
            if raw.snippet.chars().count() > acc.hit.snippet.chars().count() {
                acc.hit.snippet.clone_from(&raw.snippet);
            }
            if !acc.hit.engines.contains(list.engine) {
                acc.hit.engines.push(list.engine.clone());
            }
        }
    }
    accs.sort_by(|a, b| {
        b.hit
            .score
            .total_cmp(&a.hit.score)
            .then_with(|| b.hit.engines.len().cmp(&a.hit.engines.len()))
            .then_with(|| a.first_seen.cmp(&b.first_seen))
    });
    accs.into_iter().map(|a| a.hit).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> EngineId {
        EngineId::new(s).unwrap()
    }

    fn hits(urls: &[&str]) -> Vec<RawHit> {
        urls.iter()
            .map(|u| RawHit::new(*u, format!("t {u}"), ""))
            .collect()
    }

    #[test]
    fn normalisation_makes_one_page_one_key() {
        let same = [
            "https://www.Example.com/a/?utm_source=x&b=2&a=1#frag",
            "http://example.com/a?a=1&b=2",
            "https://example.com:443/a/?fbclid=zzz&a=1&b=2",
        ];
        let keys: Vec<_> = same.iter().map(|u| normalize_url(u).unwrap()).collect();
        assert!(keys.windows(2).all(|w| w[0] == w[1]), "{keys:?}");
    }

    #[test]
    fn normalisation_keeps_what_tells_pages_apart() {
        assert_ne!(
            normalize_url("https://a.example/x"),
            normalize_url("https://a.example/y")
        );
        assert_ne!(
            normalize_url("https://a.example/x?id=1"),
            normalize_url("https://a.example/x?id=2")
        );
        assert_ne!(
            normalize_url("https://a.example:8443/x"),
            normalize_url("https://a.example/x")
        );
        assert_eq!(
            normalize_url("https://a.example/").unwrap(),
            "https://a.example"
        );
    }

    #[test]
    fn normalisation_refuses_what_is_not_a_web_page() {
        for bad in [
            "",
            "not a url",
            "ftp://a.example/x",
            "javascript:alert(1)",
            "mailto:a@b.example",
            "data:text/html,x",
        ] {
            assert_eq!(normalize_url(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_page_two_engines_agree_on_beats_a_page_one_engine_ranks_first() {
        let (a, b) = (id("a"), id("b"));
        let la = hits(&["https://only-a.example/", "https://both.example/"]);
        let lb = hits(&[
            "https://x.example/",
            "https://www.both.example/?utm_medium=m",
        ]);
        let fused = fuse(
            &[
                Ranked {
                    engine: &a,
                    weight: 1.0,
                    hits: &la,
                },
                Ranked {
                    engine: &b,
                    weight: 1.0,
                    hits: &lb,
                },
            ],
            DEFAULT_K,
        );
        assert_eq!(fused[0].url, "https://both.example/");
        assert_eq!(fused[0].engines, vec![a, b]);
        let expected = 1.0 / 62.0 + 1.0 / 62.0;
        assert!((fused[0].score - expected).abs() < 1e-12);
    }

    #[test]
    fn a_page_listed_twice_by_one_engine_counts_once_at_its_best_rank() {
        let a = id("a");
        let la = hits(&[
            "https://p.example/",
            "https://q.example/",
            "https://p.example/?utm_x=1",
        ]);
        let fused = fuse(
            &[Ranked {
                engine: &a,
                weight: 1.0,
                hits: &la,
            }],
            60.0,
        );
        assert_eq!(fused.len(), 2);
        assert!((fused[0].score - 1.0 / 61.0).abs() < 1e-12);
    }

    #[test]
    fn weights_move_the_order_and_a_bad_weight_is_one() {
        let (a, b) = (id("a"), id("b"));
        let la = hits(&["https://a.example/"]);
        let lb = hits(&["https://b.example/"]);
        let heavy = fuse(
            &[
                Ranked {
                    engine: &a,
                    weight: 1.0,
                    hits: &la,
                },
                Ranked {
                    engine: &b,
                    weight: 3.0,
                    hits: &lb,
                },
            ],
            60.0,
        );
        assert_eq!(heavy[0].url, "https://b.example/");
        let bad = fuse(
            &[
                Ranked {
                    engine: &a,
                    weight: f64::NAN,
                    hits: &la,
                },
                Ranked {
                    engine: &b,
                    weight: -2.0,
                    hits: &lb,
                },
            ],
            60.0,
        );
        assert_eq!(
            bad[0].url, "https://a.example/",
            "equal scores keep the first seen first"
        );
    }

    #[test]
    fn unusable_urls_are_dropped_and_fusion_is_deterministic() {
        let a = id("a");
        let la = vec![
            RawHit::new("ftp://x/", "t", ""),
            RawHit::new("https://ok.example/", "t", "a long snippet"),
        ];
        let one = fuse(
            &[Ranked {
                engine: &a,
                weight: 1.0,
                hits: &la,
            }],
            60.0,
        );
        let two = fuse(
            &[Ranked {
                engine: &a,
                weight: 1.0,
                hits: &la,
            }],
            60.0,
        );
        assert_eq!(one, two);
        assert_eq!(one.len(), 1);
        assert!(
            (one[0].score - 1.0 / 62.0).abs() < 1e-12,
            "the dropped hit still held rank 1"
        );
        assert_eq!(one[0].snippet, "a long snippet");
    }

    #[test]
    fn the_title_is_the_best_ranked_engines_and_the_snippet_the_longest() {
        let (a, b) = (id("a"), id("b"));
        let la = vec![RawHit::new("https://z.example/", "", "short")];
        let lb = vec![
            RawHit::new("https://x.example/", "x", ""),
            RawHit::new("https://z.example/", "B title", "a much longer snippet"),
        ];
        let fused = fuse(
            &[
                Ranked {
                    engine: &a,
                    weight: 1.0,
                    hits: &la,
                },
                Ranked {
                    engine: &b,
                    weight: 1.0,
                    hits: &lb,
                },
            ],
            60.0,
        );
        let z = fused.iter().find(|h| h.url.contains("z.example")).unwrap();
        assert_eq!(z.title, "B title");
        assert_eq!(z.snippet, "a much longer snippet");
    }
}
