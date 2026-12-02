//! The `catalog` block: what `GET /.well-known/api-catalog` lists (ADR 0004, RFC 9727).
//!
//! The rules and the shape of the block belong to `cratestack-catalog`. This module keeps what is foundya's: every key
//! of the block is optional, and a key the file leaves out takes a default derived from `public_url`. Without the block
//! the service lists its REST API (`/v1`) and its MCP endpoint (`/mcp`) at the origin of `public_url`, each with the
//! `/readyz` status and this repository's documentation. The result is a [`CatalogSection`], checked by the crate's
//! rules before it is returned; a refusal names the key and never the value.

use cratestack_catalog::{ApiSection, CatalogSection, LinkSection};
use serde::Deserialize;
use url::Url;

use crate::{ConfigError, invalid};

/// Where the default entries point a person.
const DEFAULT_DOC: &str = "https://github.com/vaam-apps/foundya-rs/blob/main/README.md";

/// The block as written: the crate's section with every key optional, camelCase and strict like the crate's own.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct RawCatalog {
    base_url: Option<String>,
    apis: Option<Vec<ApiSection>>,
    #[serde(default)]
    catalogs: Vec<String>,
    max_age_secs: Option<u64>,
}

/// The entries a service lists when the file names none: the REST API and the MCP endpoint.
fn default_apis() -> Vec<ApiSection> {
    let entry = |anchor: &str, title: &str| ApiSection {
        anchor: anchor.to_owned(),
        title: title.to_owned(),
        service_doc: vec![LinkSection::new(DEFAULT_DOC).with_media_type("text/html")],
        status: vec![LinkSection::new("/readyz")],
        ..ApiSection::default()
    };
    vec![
        entry("/v1", "foundya REST API v1"),
        entry("/mcp", "foundya MCP endpoint"),
    ]
}

/// Build the section from the file's block (or none) and `public_url`, then check it.
pub(crate) fn build(
    raw: Option<RawCatalog>,
    public_url: &str,
) -> Result<CatalogSection, ConfigError> {
    let raw = raw.unwrap_or_default();
    let base_url = match raw.base_url {
        Some(base) => base,
        // `public_url` is where clients reach the service; its origin is where the well-known path sits.
        None => Url::parse(public_url)
            .map(|u| u.origin().ascii_serialization())
            .map_err(|_| invalid("public_url", "must be an http or https URL"))?,
    };
    let section = CatalogSection {
        base_url,
        apis: raw.apis.unwrap_or_else(default_apis),
        catalogs: raw.catalogs,
        max_age_secs: raw.max_age_secs,
    };
    match section.rules("catalog").into_iter().next() {
        Some(refusal) => Err(ConfigError::Catalog(refusal)),
        None => Ok(section),
    }
}
