use std::sync::Arc;

use cratestack::JsonCodec;
use cratestack::axum::Router;
use cratestack::axum::http::StatusCode;
use cratestack::axum::routing::get;
use cratestack::catalog::{Catalog, CatalogErrors, CatalogSection};
use cratestack::mcp::{CredentialPresence, ProtectedResource, StreamableHttpServer};
use foundya_config::AuthConfig;
use foundya_core::Searcher;
use url::Url;

use crate::auth::TokenAuth;
use crate::generated::cratestack_schema;
use crate::procedures::Procedures;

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
#[derive(Clone, Debug)]
pub struct ServerOptions {
    /// The URL clients reach the MCP endpoint at, such as `http://foundya.search.svc:8080/mcp`. Its host and port are the
    /// `Host` the endpoint accepts (a DNS-rebinding guard), and the `resource` of the MCP metadata.
    pub public_url: Url,
    /// More `Host` values to accept, such as the pod's address for a probe.
    pub extra_hosts: Vec<String>,
    /// Who may call.
    pub auth: AuthConfig,
    /// What `/.well-known/api-catalog` lists (ADR 0004).
    pub catalog: CatalogSection,
}

/// Where the REST procedures are mounted.
pub const REST_PREFIX: &str = "/v1";

/// The whole HTTP surface.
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

    let auth = TokenAuth::new(&options.auth);
    let registry = Procedures {
        searcher: Arc::clone(&searcher),
    };
    let db = cratestack_schema::Cratestack::builder().build();

    // The REST procedures.
    let rest = cratestack_schema::axum::router(
        db,
        registry.clone(),
        (),
        JsonCodec,
        auth.clone(),
        cratestack::DEFAULT_BODY_LIMIT_BYTES,
    );

    // The MCP tool.
    let tools = cratestack_schema::mcp::tools(db, registry, ());
    // A shared secret has no authorization server; the issuer list names this endpoint's own origin, which is what the
    // metadata document says a client must ask: the operator who gave it the token.
    let resource = ProtectedResource::new(options.public_url.as_str(), [origin.clone()]);
    let mut hosts = vec![authority];
    hosts.extend(options.extra_hosts.iter().cloned());
    let mut builder = StreamableHttpServer::builder(tools, auth.clone(), [origin], resource)
        .with_allowed_hosts(hosts);
    if auth.is_anonymous() {
        builder = builder.with_credential_presence(CredentialPresence::provider_decides());
    }
    let mcp = builder
        .build()
        .map_err(|e| ServerError::Mcp(e.to_string()))?;

    let catalog = Catalog::from_section(&options.catalog).map_err(ServerError::Catalog)?;
    let ready = Arc::clone(&searcher);
    Ok(Router::new()
        .nest(REST_PREFIX, rest)
        .nest_service("/mcp", mcp.service())
        .merge(mcp.metadata_router())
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
        ))
}
