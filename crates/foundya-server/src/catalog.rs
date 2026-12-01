//! `GET` and `HEAD /.well-known/api-catalog`: the public catalogue of the APIs this service serves (ADR 0003, RFC 9727).
//!
//! [`Catalog::new`] writes the document once from the validated [`CatalogConfig`] (every rule is checked when the file is
//! loaded, in `foundya-config`), so a request copies a few hundred bytes. [`Catalog::router`] is the route: merged
//! beside the CrateStack routes, it needs no token.

use std::sync::Arc;

use cratestack::axum::Router;
use cratestack::axum::body::{Body, Bytes};
use cratestack::axum::extract::State;
use cratestack::axum::http::{HeaderMap, HeaderValue, Method, Response, StatusCode, header};
use cratestack::axum::routing::any;
use foundya_config::catalog::{ApiConfig, CatalogConfig, LinkConfig, WELL_KNOWN_PATH};
use serde::Serialize;
use sha2::{Digest, Sha256};

/// The media type of the document (RFC 9727, section 4.2).
pub const MEDIA_TYPE: &str = "application/linkset+json";
/// The profile that marks a Linkset as an API catalogue (RFC 9727, section 4.2).
pub const PROFILE: &str = "https://www.rfc-editor.org/info/rfc9727";

#[derive(Serialize)]
struct Linkset {
    linkset: Vec<Context>,
}

/// A link context object. An empty relation is left out (RFC 9264 allows no empty array).
#[derive(Serialize, Default)]
struct Context {
    anchor: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    item: Vec<Target>,
    #[serde(rename = "api-catalog", skip_serializing_if = "Vec::is_empty")]
    api_catalog: Vec<Target>,
    #[serde(rename = "service-desc", skip_serializing_if = "Vec::is_empty")]
    service_desc: Vec<Target>,
    #[serde(rename = "service-doc", skip_serializing_if = "Vec::is_empty")]
    service_doc: Vec<Target>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    status: Vec<Target>,
    #[serde(rename = "service-meta", skip_serializing_if = "Vec::is_empty")]
    service_meta: Vec<Target>,
}

#[derive(Serialize)]
struct Target {
    href: String,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    media_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
}

fn targets(links: &[LinkConfig]) -> Vec<Target> {
    links
        .iter()
        .map(|l| Target {
            href: l.href.clone(),
            media_type: l.media_type.clone(),
            title: l.title.clone(),
        })
        .collect()
}

fn context(api: &ApiConfig) -> Context {
    Context {
        anchor: api.anchor.clone(),
        service_desc: targets(&api.service_desc),
        service_doc: targets(&api.service_doc),
        status: targets(&api.status),
        service_meta: targets(&api.service_meta),
        ..Context::default()
    }
}

/// The answer of `/.well-known/api-catalog`, built once. Cloning shares it.
#[derive(Clone)]
pub struct Catalog {
    inner: Arc<Inner>,
}

struct Inner {
    body: Bytes,
    content_type: HeaderValue,
    link: HeaderValue,
    cache_control: HeaderValue,
    etag: HeaderValue,
    url: String,
}

impl std::fmt::Debug for Catalog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Catalog")
            .field("url", &self.inner.url)
            .finish_non_exhaustive()
    }
}

impl Catalog {
    /// Write the document and its headers.
    ///
    /// # Errors
    ///
    /// A fixed sentence when the document or a header cannot be written. A configuration `foundya-config` accepted does not
    /// reach this.
    pub fn new(config: &CatalogConfig) -> Result<Self, &'static str> {
        let mut linkset = vec![Context {
            anchor: config.url.clone(),
            item: config
                .apis
                .iter()
                .map(|api| Target {
                    href: api.anchor.clone(),
                    media_type: None,
                    title: Some(api.title.clone()),
                })
                .collect(),
            api_catalog: config
                .catalogs
                .iter()
                .map(|href| Target {
                    href: href.clone(),
                    media_type: None,
                    title: None,
                })
                .collect(),
            ..Context::default()
        }];
        linkset.extend(config.apis.iter().map(context));
        let body = serde_json::to_vec(&Linkset { linkset })
            .map_err(|_| "the catalogue document could not be written")?;
        let digest = Sha256::digest(&body);
        let hex: String = digest.iter().take(16).map(|b| format!("{b:02x}")).collect();
        let header = |value: String| {
            HeaderValue::from_str(&value).map_err(|_| "a catalogue header could not be written")
        };
        Ok(Self {
            inner: Arc::new(Inner {
                content_type: header(format!("{MEDIA_TYPE}; profile=\"{PROFILE}\""))?,
                link: header(format!("<{}>; rel=\"api-catalog\"", config.url))?,
                cache_control: header(format!("public, max-age={}", config.max_age_secs))?,
                etag: header(format!("\"{hex}\""))?,
                url: config.url.clone(),
                body: Bytes::from(body),
            }),
        })
    }

    /// The catalogue's own URL.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.inner.url
    }

    /// The document, as served.
    #[must_use]
    pub fn body(&self) -> &Bytes {
        &self.inner.body
    }

    /// `200` with the document, `304` when `If-None-Match` names the current `ETag`, `405` with `Allow: GET, HEAD` for
    /// any other method. `HEAD` has the headers of `GET` and no body.
    #[must_use]
    pub fn response(&self, method: &Method, request_headers: &HeaderMap) -> Response<Bytes> {
        let inner = &*self.inner;
        let mut response = Response::new(Bytes::new());
        if method != Method::GET && method != Method::HEAD {
            *response.status_mut() = StatusCode::METHOD_NOT_ALLOWED;
            response
                .headers_mut()
                .insert(header::ALLOW, HeaderValue::from_static("GET, HEAD"));
            return response;
        }
        let headers = response.headers_mut();
        headers.insert(header::LINK, inner.link.clone());
        headers.insert(header::CACHE_CONTROL, inner.cache_control.clone());
        headers.insert(header::ETAG, inner.etag.clone());
        headers.insert(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        );
        if etag_matches(request_headers, &inner.etag) {
            *response.status_mut() = StatusCode::NOT_MODIFIED;
            return response;
        }
        let headers = response.headers_mut();
        headers.insert(header::CONTENT_TYPE, inner.content_type.clone());
        headers.insert(header::CONTENT_LENGTH, HeaderValue::from(inner.body.len()));
        if method == Method::GET {
            *response.body_mut() = inner.body.clone();
        }
        response
    }

    /// The route. It carries no authentication: the catalogue is public.
    pub fn router(&self) -> Router {
        Router::new()
            .route(WELL_KNOWN_PATH, any(serve))
            .with_state(self.clone())
    }
}

async fn serve(
    State(catalog): State<Catalog>,
    method: Method,
    headers: HeaderMap,
) -> Response<Body> {
    catalog.response(&method, &headers).map(Body::from)
}

/// Whether `If-None-Match` names `etag` (weak comparison, RFC 9110 section 13.1.2), or `*`.
fn etag_matches(headers: &HeaderMap, etag: &HeaderValue) -> bool {
    let Ok(current) = etag.to_str() else {
        return false;
    };
    headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .any(|candidate| candidate == "*" || candidate.trim_start_matches("W/") == current)
}
