//! The `catalog` block: what `GET /.well-known/api-catalog` lists (ADR 0004, RFC 9727).
//!
//! The block is optional. Without it the service lists its REST API (`/v1`) and its MCP endpoint (`/mcp`) at the origin
//! of `public_url`, each with the `/readyz` status and this repository's documentation. A block may set any key and
//! leave the rest to those defaults. Every URL is resolved to an absolute one here, so the server only writes the
//! document. A refusal names the key and never the value.

use std::collections::BTreeSet;

use serde::Deserialize;
use url::Url;

use crate::{ConfigError, invalid};

/// The path the catalogue is served on (RFC 9727, section 2).
pub const WELL_KNOWN_PATH: &str = "/.well-known/api-catalog";
/// How long a client may keep the answer when the file does not say: five minutes.
pub const DEFAULT_MAX_AGE_SECS: u64 = 300;
/// The longest `max_age_secs` a file may set: one day.
pub const MAX_AGE_LIMIT_SECS: u64 = 86_400;
/// Where the default entries point a person.
const DEFAULT_DOC: &str = "https://github.com/vaam-apps/foundya-rs/blob/main/README.md";

/// Path segments a public catalogue never links to.
const INTERNAL_SEGMENTS: [&str; 6] = ["admin", "internal", "metrics", "debug", "pprof", "actuator"];

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawCatalog {
    base_url: Option<String>,
    apis: Option<Vec<RawApi>>,
    #[serde(default)]
    catalogs: Vec<String>,
    max_age_secs: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawApi {
    anchor: String,
    title: String,
    #[serde(default)]
    service_desc: Vec<RawLink>,
    #[serde(default)]
    service_doc: Vec<RawLink>,
    status: Vec<RawLink>,
    #[serde(default)]
    service_meta: Vec<RawLink>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLink {
    href: String,
    #[serde(rename = "type")]
    media_type: Option<String>,
    title: Option<String>,
}

/// A link target, resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkConfig {
    /// An absolute `http` or `https` URL.
    pub href: String,
    /// The target's media type, if the file says.
    pub media_type: Option<String>,
    /// A short label, if the file says.
    pub title: Option<String>,
}

/// One API, resolved: a context of the Linkset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApiConfig {
    /// The API's root, absolute.
    pub anchor: String,
    /// A name a person reads.
    pub title: String,
    /// `service-desc` targets.
    pub service_desc: Vec<LinkConfig>,
    /// `service-doc` targets.
    pub service_doc: Vec<LinkConfig>,
    /// `status` targets, at least one.
    pub status: Vec<LinkConfig>,
    /// `service-meta` targets.
    pub service_meta: Vec<LinkConfig>,
}

/// The validated catalogue: every URL absolute, every rule checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogConfig {
    /// The catalogue's own URL, `{origin}/.well-known/api-catalog`.
    pub url: String,
    /// The APIs, at least one.
    pub apis: Vec<ApiConfig>,
    /// Other catalogues, absolute.
    pub catalogs: Vec<String>,
    /// Seconds a client may keep the answer.
    pub max_age_secs: u64,
}

struct Resolver<'a> {
    origin: &'a Url,
}

impl Resolver<'_> {
    /// Resolve `raw` against the origin; `query` says whether a query string is allowed (a link may, an anchor may not).
    fn resolve(&self, key: &str, raw: &str, query: bool) -> Result<String, ConfigError> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Err(invalid(key, "must not be empty"));
        }
        let text = if raw.starts_with('/') && !raw.starts_with("//") {
            format!("{}{raw}", self.origin.as_str().trim_end_matches('/'))
        } else {
            raw.to_owned()
        };
        let url = Url::parse(&text)
            .ok()
            .filter(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
            .ok_or_else(|| invalid(key, "expected an absolute http(s) URL or a /path"))?;
        if !url.username().is_empty() || url.password().is_some() {
            return Err(invalid(key, "must not carry credentials"));
        }
        if url.fragment().is_some() {
            return Err(invalid(key, "must not carry a fragment"));
        }
        if !query && url.query().is_some() {
            return Err(invalid(key, "must not carry a query"));
        }
        // Compared after percent-decoding, so `/adm%69n` and `/a%2Fadmin` are refused too.
        let internal = url.path_segments().is_some_and(|mut segments| {
            segments.any(|s| {
                percent_decoded(s).split('/').any(|part| {
                    INTERNAL_SEGMENTS
                        .iter()
                        .any(|n| part.eq_ignore_ascii_case(n))
                })
            })
        });
        if internal {
            return Err(invalid(
                key,
                "names an internal path, which a public catalogue never lists",
            ));
        }
        Ok(url.to_string())
    }

    fn links(
        &self,
        key: &str,
        relation: &str,
        raw: Vec<RawLink>,
    ) -> Result<Vec<LinkConfig>, ConfigError> {
        let mut out = Vec::new();
        for (i, link) in raw.into_iter().enumerate() {
            let at = format!("{key}.{relation}[{i}]");
            if let Some(t) = &link.media_type
                && !(t.contains('/')
                    && t.len() <= 120
                    && t.chars().all(|c| c.is_ascii_graphic() || c == ' '))
            {
                return Err(invalid(
                    format!("{at}.type"),
                    "expected a media type such as application/json",
                ));
            }
            if let Some(t) = &link.title
                && (t.trim().is_empty() || t.chars().count() > 120)
            {
                return Err(invalid(
                    format!("{at}.title"),
                    "expected 1 to 120 characters",
                ));
            }
            out.push(LinkConfig {
                href: self.resolve(&format!("{at}.href"), &link.href, true)?,
                media_type: link.media_type,
                title: link.title,
            });
        }
        Ok(out)
    }
}

fn link(href: &str, media_type: Option<&str>) -> RawLink {
    RawLink {
        href: href.to_owned(),
        media_type: media_type.map(str::to_owned),
        title: None,
    }
}

/// The entries a service lists when the file names none: the REST API and the MCP endpoint.
fn default_apis() -> Vec<RawApi> {
    let entry = |anchor: &str, title: &str| RawApi {
        anchor: anchor.to_owned(),
        title: title.to_owned(),
        service_desc: Vec::new(),
        service_doc: vec![link(DEFAULT_DOC, Some("text/html"))],
        status: vec![link("/readyz", None)],
        service_meta: Vec::new(),
    };
    vec![
        entry("/v1", "foundya REST API v1"),
        entry("/mcp", "foundya MCP endpoint"),
    ]
}

/// Build the catalogue from the file's block (or none) and the origin of `public_url`.
pub(crate) fn build(
    raw: Option<RawCatalog>,
    public_url: &str,
) -> Result<CatalogConfig, ConfigError> {
    let raw = raw.unwrap_or_default();
    let origin = match &raw.base_url {
        Some(base) => {
            let url = Url::parse(base.trim()).ok();
            url.filter(|u| {
                matches!(u.scheme(), "http" | "https")
                    && u.host_str().is_some()
                    && u.username().is_empty()
                    && u.password().is_none()
                    && u.query().is_none()
                    && u.fragment().is_none()
                    && matches!(u.path(), "" | "/")
            })
            .ok_or_else(|| {
                invalid(
                    "catalog.base_url",
                    "expected an http(s) origin with no path, query, fragment or credentials",
                )
            })?
        }
        None => {
            // `public_url` is checked by the caller to be an http(s) URL; its origin is where clients reach the service.
            let url = Url::parse(public_url)
                .map_err(|_| invalid("public_url", "must be an http or https URL"))?;
            Url::parse(&url.origin().ascii_serialization())
                .map_err(|_| invalid("public_url", "must be an http or https URL"))?
        }
    };
    let own = format!("{}{WELL_KNOWN_PATH}", origin.as_str().trim_end_matches('/'));
    let max_age_secs = raw.max_age_secs.unwrap_or(DEFAULT_MAX_AGE_SECS);
    if !(1..=MAX_AGE_LIMIT_SECS).contains(&max_age_secs) {
        return Err(invalid(
            "catalog.max_age_secs",
            "expected a whole number of seconds between 1 and 86400",
        ));
    }
    let resolver = Resolver { origin: &origin };
    let mut catalogs = Vec::new();
    for (i, c) in raw.catalogs.iter().enumerate() {
        catalogs.push(resolver.resolve(&format!("catalog.catalogs[{i}]"), c, false)?);
    }
    let raw_apis = raw.apis.unwrap_or_else(default_apis);
    if raw_apis.is_empty() {
        return Err(invalid("catalog.apis", "needs at least one API"));
    }
    let mut seen = BTreeSet::new();
    let mut apis = Vec::new();
    for (i, api) in raw_apis.into_iter().enumerate() {
        let key = format!("catalog.apis[{i}]");
        let title = api.title.trim().to_owned();
        if title.is_empty() || title.chars().count() > 120 {
            return Err(invalid(
                format!("{key}.title"),
                "expected 1 to 120 characters",
            ));
        }
        if api.service_desc.is_empty() && api.service_doc.is_empty() {
            return Err(invalid(&key, "needs a service_desc or a service_doc link"));
        }
        if api.status.is_empty() {
            return Err(invalid(format!("{key}.status"), "needs a status link"));
        }
        let anchor = resolver.resolve(&format!("{key}.anchor"), &api.anchor, false)?;
        if !seen.insert(anchor.clone()) {
            return Err(invalid(format!("{key}.anchor"), "is listed twice"));
        }
        apis.push(ApiConfig {
            anchor,
            title,
            service_desc: resolver.links(&key, "service_desc", api.service_desc)?,
            service_doc: resolver.links(&key, "service_doc", api.service_doc)?,
            status: resolver.links(&key, "status", api.status)?,
            service_meta: resolver.links(&key, "service_meta", api.service_meta)?,
        });
    }
    Ok(CatalogConfig {
        url: own,
        apis,
        catalogs,
        max_age_secs,
    })
}

/// A path segment with its `%XX` escapes decoded; an escape that is not two hex digits is kept as it is.
fn percent_decoded(segment: &str) -> String {
    let hex = |b: Option<&u8>| b.and_then(|b| (*b as char).to_digit(16));
    let bytes = segment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match (bytes[i], hex(bytes.get(i + 1)), hex(bytes.get(i + 2))) {
            (b'%', Some(high), Some(low)) => {
                out.extend(u8::try_from(high * 16 + low));
                i += 3;
            }
            (byte, _, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
