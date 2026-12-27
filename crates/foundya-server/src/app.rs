use std::sync::Arc;

use cratestack::JsonCodec;
use cratestack::axum::Router;
use cratestack::axum::http::StatusCode;
use cratestack::axum::middleware::{from_fn, from_fn_with_state};
use cratestack::axum::response::IntoResponse;
use cratestack::axum::routing::get;
use cratestack::catalog::{Catalog, CatalogErrors, CatalogSection};
use cratestack::mcp::{CredentialPresence, ProtectedResource, StreamableHttpServer};
use foundya_config::CallerHeader;
use foundya_core::Searcher;
use foundya_fetch::{Fetcher, Policy};
use foundya_ports::PdfReader;
use foundya_telemetry::{CallerHeaders, Instruments};
use url::Url;

use crate::auth::OpenAccess;
use crate::generated::cratestack_schema;
use crate::procedures::Procedures;
use crate::telemetry::{Observe, observe};

/// Why the server could not be built.
#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    /// The public URL is not an `http` or `https` URL with a host.
    #[error("public_url: must be an http or https URL with a host")]
    PublicUrl,
    /// CrateStack refused the MCP configuration.
    #[error("the MCP server cannot be configured: {0}")]
    Mcp(String),
    /// The API catalogue could not be written.
    #[error("the API catalogue cannot be written: {0}")]
    Catalog(CatalogErrors),
}

/// What the server needs beyond the searcher.
#[derive(Clone)]
pub struct ServerOptions {
    /// The URL clients reach the MCP endpoint at, such as `http://foundya.search.svc:8080/mcp`. Its host and port are the
    /// `Host` the endpoint accepts (a DNS-rebinding guard), and the `resource` of the MCP metadata.
    pub public_url: Url,
    /// More `Host` values to accept, such as the pod's address for a probe.
    pub extra_hosts: Vec<String>,
    /// The request headers copied onto telemetry (the configuration's `telemetry.caller`). Never used to decide
    /// anything.
    pub caller: Vec<CallerHeader>,
    /// What `/.well-known/api-catalog` lists (ADR 0004).
    pub catalog: CatalogSection,
    /// What the page reader refuses beyond its built-in rule (the configuration's `fetch`).
    pub fetch: Policy,
    /// What reads a PDF for the page reader. Without it a PDF is refused as no text page.
    pub pdf: Option<Arc<dyn PdfReader>>,
}

/// Where the REST procedures are mounted.
pub const REST_PREFIX: &str = "/v1";

/// The whole HTTP surface. Build it after `foundya_telemetry::install`, whose meter provider the request and engine
/// metrics record into.
///
/// # Errors
///
/// [`ServerError`] when the public URL or the MCP configuration is unusable.
pub fn router(searcher: Arc<Searcher>, options: &ServerOptions) -> Result<Router, ServerError> {
    let host = options
        .public_url
        .host_str()
        .ok_or(ServerError::PublicUrl)?;
    if !matches!(options.public_url.scheme(), "http" | "https") {
        return Err(ServerError::PublicUrl);
    }
    let authority = options
        .public_url
        .port()
        .map_or_else(|| host.to_owned(), |p| format!("{host}:{p}"));
    let origin = format!("{}://{authority}", options.public_url.scheme());

    let instruments = Arc::new(Instruments::new());
    let mut fetcher = Fetcher::new(options.fetch.clone());
    if let Some(pdf) = &options.pdf {
        fetcher = fetcher.with_pdf(Arc::clone(pdf));
    }
    let registry = Procedures {
        searcher: Arc::clone(&searcher),
        instruments: Arc::clone(&instruments),
        fetcher: Arc::new(fetcher),
    };
    let db = cratestack_schema::Cratestack::builder().build();

    // The REST procedures. The tools are MCP only: a route that makes this pod connect to a caller's address (`fetchTool`) is not
    // mounted beside the search, where nothing says who may use it.
    let rest =
        cratestack_schema::axum::router(
            db,
            registry.clone(),
            (),
            JsonCodec,
            OpenAccess,
            cratestack::DEFAULT_BODY_LIMIT_BYTES,
        )
        .layer(from_fn(
            |request: cratestack::axum::extract::Request,
             next: cratestack::axum::middleware::Next| async move {
                let path = request.uri().path();
                if path.ends_with("/fetchTool") || path.ends_with("/searchTool") {
                    return StatusCode::NOT_FOUND.into_response();
                }
                next.run(request).await
            },
        ));

    // The MCP tools.
    let tools = cratestack_schema::mcp::tools(db, registry, ());
    // CrateStack's builder takes the protected-resource metadata of an OAuth resource. foundya has no authorization
    // server and asks for no credential (`provider_decides` with a provider that accepts everyone), so the metadata
    // router is not mounted: no `/.well-known/oauth-protected-resource` claims a token is needed.
    let resource = ProtectedResource::new(options.public_url.as_str(), [origin.clone()]);
    let mut hosts = vec![authority];
    hosts.extend(options.extra_hosts.iter().cloned());
    let mcp = StreamableHttpServer::builder(tools, OpenAccess, [origin], resource)
        .with_allowed_hosts(hosts)
        .with_credential_presence(CredentialPresence::provider_decides())
        .build()
        .map_err(|e| ServerError::Mcp(e.to_string()))?;

    let catalog = Catalog::from_section(&options.catalog).map_err(ServerError::Catalog)?;
    let ready = Arc::clone(&searcher);
    Ok(Router::new()
        .nest(REST_PREFIX, rest)
        .nest_service("/mcp", mcp.service())
        .merge(catalog.router())
        .route("/healthz", get(|| async { "ok" }))
        .route(
            "/readyz",
            get(move || {
                let ready = Arc::clone(&ready);
                async move {
                    if ready.engine_ids().next().is_some() {
                        (StatusCode::OK, "ready")
                    } else {
                        (StatusCode::SERVICE_UNAVAILABLE, "no engine")
                    }
                }
            }),
        )
        .layer(from_fn_with_state(
            Observe {
                caller: CallerHeaders::new(&options.caller),
                instruments,
            },
            observe,
        )))
}
