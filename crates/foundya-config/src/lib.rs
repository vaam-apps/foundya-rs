//! The one YAML configuration file of foundya-rs (ADR 0001).
//!
//! * **One file.** Nothing is configured by environment variable except `HOST` and `PORT` (the listen address, for a
//!   platform that sets them) and the variables the file itself names.
//! * **Secrets are references.** A secret field holds exactly `${NAME}`; the value is read from the environment `NAME`
//!   when the file is loaded. A literal secret in the file is refused, so a key is never in git by accident. A missing
//!   variable is an error naming the variable, never a value.
//! * **The `catalog` block is optional** (ADR 0004): without it the service lists `/v1` and `/mcp` at the origin of
//!   `public_url`.
//! * **Unknown keys are errors**, at every level. A file of an older release that still holds `auth` is refused for that
//!   reason: foundya has no authentication of its own (the owner's decision of 2026-12-03). The network in front of it
//!   decides who reaches it.
//! * **The `telemetry` block is optional.** It names the OTLP collector and the request headers whose values are copied
//!   onto spans, logs and, when asked, metrics. A header named there is never used to decide anything.
//!
//! `Config::parse(yaml, env)` takes the environment as a function, so tests never touch the process's.

mod catalog;
mod telemetry;

use std::net::SocketAddr;
use std::time::Duration;

use foundya_domain::{Classify, EngineId, ErrorClass, InstanceId, Secret};
use serde::Deserialize;

use cratestack_catalog::{CatalogError, CatalogSection};

use crate::catalog::RawCatalog;
use crate::telemetry::RawTelemetry;
pub use crate::telemetry::{
    CallerHeader, DEFAULT_CALLER_HEADERS, MAX_CALLER_HEADERS, TelemetryConfig,
};

/// Why the configuration was refused. It names a field or a variable, never a value.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    /// The file is not the YAML this schema describes.
    #[error("the configuration cannot be read: {0}")]
    Syntax(String),
    /// A field holds a value this schema refuses.
    #[error("{field}: {reason}")]
    Invalid {
        /// The field.
        field: String,
        /// Why.
        reason: &'static str,
    },
    /// The `catalog` block breaks a rule of `cratestack-catalog`. It names the key, never the value.
    #[error("{0}")]
    Catalog(CatalogError),
    /// A `${NAME}` reference names a variable that is not set.
    #[error("{field}: the environment variable {name} is not set")]
    MissingVariable {
        /// The field.
        field: String,
        /// The variable's name.
        name: String,
    },
}

impl Classify for ConfigError {
    /// Every refusal is about the operator's file: [`ErrorClass::Misconfigured`].
    fn class(&self) -> ErrorClass {
        ErrorClass::Misconfigured
    }
}

pub(crate) fn invalid(field: impl Into<String>, reason: &'static str) -> ConfigError {
    ConfigError::Invalid {
        field: field.into(),
        reason,
    }
}

// ---- The file, as written ----

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u32,
    instance: String,
    listen: Option<String>,
    public_url: Option<String>,
    #[serde(default)]
    allowed_hosts: Vec<String>,
    log: Option<String>,
    #[serde(default)]
    limits: RawLimits,
    #[serde(default)]
    engines: Vec<RawEngine>,
    catalog: Option<RawCatalog>,
    telemetry: Option<RawTelemetry>,
    #[serde(default)]
    fetch: RawFetch,
}

/// The `fetch` block: what the page reader refuses beyond its built-in rule.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawFetch {
    #[serde(default)]
    refuse_ranges: Vec<String>,
    #[serde(default)]
    refuse_names: Vec<String>,
    max_concurrent: Option<usize>,
    max_per_caller: Option<usize>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawLimits {
    engine_timeout: Option<String>,
    deadline: Option<String>,
    max_results: Option<usize>,
    max_hops: Option<u8>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum RawEngine {
    Brave {
        id: Option<String>,
        api_key: String,
        weight: Option<f64>,
    },
    Wikipedia {
        id: Option<String>,
        language: Option<String>,
        weight: Option<f64>,
    },
}

// ---- The configuration, validated ----

/// One engine to build.
#[derive(Clone, Debug)]
pub enum EngineConfig {
    /// The Brave Search API.
    Brave {
        /// The engine's name.
        id: EngineId,
        /// The subscription token.
        api_key: Secret,
        /// Its weight in the merge.
        weight: f64,
    },
    /// Wikipedia's search API.
    Wikipedia {
        /// The engine's name.
        id: EngineId,
        /// The default edition.
        language: String,
        /// Its weight in the merge.
        weight: f64,
    },
}

/// The limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The longest one engine may take.
    pub engine_timeout: Duration,
    /// The longest a whole search may take.
    pub deadline: Duration,
    /// The most results an answer holds.
    pub max_results: usize,
    /// The hops a request with none stated may make.
    pub max_hops: u8,
}

/// The validated configuration.
#[derive(Clone, Debug)]
pub struct Config {
    /// This instance's name.
    pub instance: InstanceId,
    /// Where to listen.
    pub listen: SocketAddr,
    /// The URL clients reach the MCP endpoint at (its host and port are the `Host` it accepts).
    pub public_url: String,
    /// More `Host` values to accept (`host` or `host:port`).
    pub allowed_hosts: Vec<String>,
    /// The `tracing` filter directive, such as `info` or `foundya_core=debug,info`.
    pub log: String,
    /// The limits.
    pub limits: Limits,
    /// The engines, in order.
    pub engines: Vec<EngineConfig>,
    /// What `/.well-known/api-catalog` lists: the file's `catalog`, or the defaults derived from `public_url` (ADR 0004).
    pub catalog: CatalogSection,
    /// Where telemetry goes, and which request headers it carries.
    pub telemetry: TelemetryConfig,
    /// What the page reader refuses beyond its built-in rule: the pod and service ranges of the cluster that are not in a
    /// private block, and name suffixes.
    pub fetch: foundya_fetch::Policy,
}

impl Config {
    /// Parses and validates `yaml`; `env` reads the environment variables the file's `${NAME}` references name.
    ///
    /// # Errors
    ///
    /// [`ConfigError`].
    pub fn parse(yaml: &str, env: &dyn Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let file: File =
            serde_saphyr::from_str(yaml).map_err(|e| ConfigError::Syntax(e.to_string()))?;
        if file.version != 1 {
            return Err(invalid("version", "must be 1"));
        }
        let instance = InstanceId::new(file.instance)
            .map_err(|_| invalid("instance", "must be 1 to 40 of a-z, 0-9, - and _"))?;
        let mut listen = parse_listen(file.listen.as_deref().unwrap_or("0.0.0.0:8080"))?;
        if let Some(host) = env("HOST").filter(|h| !h.is_empty()) {
            let ip = host
                .parse()
                .map_err(|_| invalid("HOST", "is not an IP address"))?;
            listen.set_ip(ip);
        }
        if let Some(port) = env("PORT").filter(|p| !p.is_empty()) {
            listen.set_port(
                port.parse()
                    .map_err(|_| invalid("PORT", "is not a port number"))?,
            );
        }
        let public_url = file
            .public_url
            .unwrap_or_else(|| format!("http://127.0.0.1:{}/mcp", listen.port()));
        if !(public_url.starts_with("http://") || public_url.starts_with("https://"))
            || public_url.contains(char::is_whitespace)
        {
            return Err(invalid("public_url", "must be an http or https URL"));
        }
        for host in &file.allowed_hosts {
            if host.is_empty() || host.contains(['/', ' ', '@']) {
                return Err(invalid("allowed_hosts", "must be host or host:port"));
            }
        }
        let log = file.log.unwrap_or_else(|| "info".to_owned());
        let limits = limits(file.limits)?;
        if file.engines.is_empty() {
            return Err(invalid("engines", "needs at least one engine"));
        }
        let mut engines = Vec::new();
        let mut seen: Vec<EngineId> = Vec::new();
        for (i, raw) in file.engines.into_iter().enumerate() {
            let at = format!("engines[{i}]");
            let engine = engine(raw, &at, env)?;
            let id = match &engine {
                EngineConfig::Brave { id, .. } | EngineConfig::Wikipedia { id, .. } => id.clone(),
            };
            if seen.contains(&id) {
                return Err(invalid(format!("{at}.id"), "is used by another engine"));
            }
            seen.push(id);
            engines.push(engine);
        }
        let catalog = catalog::build(file.catalog, &public_url)?;
        let telemetry = telemetry::build(file.telemetry, env)?;
        let fetch = fetch(file.fetch)?;
        Ok(Self {
            instance,
            listen,
            public_url,
            allowed_hosts: file.allowed_hosts,
            log,
            limits,
            engines,
            catalog,
            telemetry,
            fetch,
        })
    }
}

fn fetch(raw: RawFetch) -> Result<foundya_fetch::Policy, ConfigError> {
    let mut refuse_ranges = Vec::new();
    for range in &raw.refuse_ranges {
        refuse_ranges.push(foundya_fetch::Cidr::parse(range).map_err(|_| {
            invalid(
                "fetch.refuse_ranges",
                "each must be an address or a range such as 10.96.0.0/12",
            )
        })?);
    }
    for name in &raw.refuse_names {
        let name = name.trim_matches('.');
        if name.is_empty()
            || name.contains(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-'))
        {
            return Err(invalid(
                "fetch.refuse_names",
                "each must be a domain such as corp.example",
            ));
        }
    }
    let defaults = foundya_fetch::Policy::default();
    let max_concurrent = raw.max_concurrent.unwrap_or(defaults.max_concurrent);
    let max_per_caller = raw.max_per_caller.unwrap_or(defaults.max_per_caller);
    if !(1..=64).contains(&max_concurrent) {
        return Err(invalid("fetch.max_concurrent", "must be 1 to 64"));
    }
    if !(1..=max_concurrent).contains(&max_per_caller) {
        return Err(invalid(
            "fetch.max_per_caller",
            "must be 1 to fetch.max_concurrent",
        ));
    }
    Ok(foundya_fetch::Policy {
        refuse_ranges,
        refuse_names: raw.refuse_names,
        max_concurrent,
        max_per_caller,
    })
}

fn parse_listen(value: &str) -> Result<SocketAddr, ConfigError> {
    value.parse().map_err(|_| {
        invalid(
            "listen",
            "must be an IP address and a port, such as 0.0.0.0:8080",
        )
    })
}

fn limits(raw: RawLimits) -> Result<Limits, ConfigError> {
    let engine_timeout = raw
        .engine_timeout
        .as_deref()
        .map_or(Ok(Duration::from_secs(4)), |v| {
            duration("limits.engine_timeout", v)
        })?;
    let deadline = raw
        .deadline
        .as_deref()
        .map_or(Ok(Duration::from_secs(8)), |v| {
            duration("limits.deadline", v)
        })?;
    if engine_timeout > deadline {
        return Err(invalid(
            "limits.engine_timeout",
            "must not exceed limits.deadline",
        ));
    }
    let max_results = raw.max_results.unwrap_or(20);
    if !(1..=50).contains(&max_results) {
        return Err(invalid("limits.max_results", "must be 1 to 50"));
    }
    let max_hops = raw.max_hops.unwrap_or(1);
    if max_hops > 4 {
        return Err(invalid("limits.max_hops", "must be 0 to 4"));
    }
    Ok(Limits {
        engine_timeout,
        deadline,
        max_results,
        max_hops,
    })
}

/// `500ms`, `4s`, `2m`: a whole number and a unit, from 1 ms to 10 minutes.
pub(crate) fn duration(field: &str, value: &str) -> Result<Duration, ConfigError> {
    let (digits, unit) = value.split_at(
        value
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(value.len()),
    );
    let n: u64 = digits
        .parse()
        .map_err(|_| invalid(field, "must be a number and a unit: 500ms, 4s or 2m"))?;
    let d = match unit {
        "ms" => Duration::from_millis(n),
        "s" => Duration::from_secs(n),
        "m" => Duration::from_secs(n.saturating_mul(60)),
        _ => {
            return Err(invalid(
                field,
                "must be a number and a unit: 500ms, 4s or 2m",
            ));
        }
    };
    if d < Duration::from_millis(1) || d > Duration::from_secs(600) {
        return Err(invalid(field, "must be from 1ms to 10m"));
    }
    Ok(d)
}

fn engine(
    raw: RawEngine,
    at: &str,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<EngineConfig, ConfigError> {
    let name = |id: Option<String>, default: &str| {
        EngineId::new(id.unwrap_or_else(|| default.to_owned()))
            .map_err(|_| invalid(format!("{at}.id"), "must be 1 to 40 of a-z, 0-9, - and _"))
    };
    let weight = |w: Option<f64>| match w {
        None => Ok(1.0),
        Some(w) if w.is_finite() && (0.01..=100.0).contains(&w) => Ok(w),
        Some(_) => Err(invalid(format!("{at}.weight"), "must be from 0.01 to 100")),
    };
    match raw {
        RawEngine::Brave {
            id,
            api_key,
            weight: w,
        } => Ok(EngineConfig::Brave {
            id: name(id, "brave")?,
            api_key: secret(&format!("{at}.api_key"), &api_key, env)?,
            weight: weight(w)?,
        }),
        RawEngine::Wikipedia {
            id,
            language,
            weight: w,
        } => {
            let language = language.unwrap_or_else(|| "en".to_owned());
            if !((2..=3).contains(&language.len())
                && language.bytes().all(|b| b.is_ascii_alphabetic()))
            {
                return Err(invalid(format!("{at}.language"), "must be 2 or 3 letters"));
            }
            Ok(EngineConfig::Wikipedia {
                id: name(id, "wikipedia")?,
                language: language.to_ascii_lowercase(),
                weight: weight(w)?,
            })
        }
    }
}

/// A secret field is exactly `${NAME}`, `NAME` of `A-Z`, `0-9` and `_`.
pub(crate) fn secret(
    field: &str,
    value: &str,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Secret, ConfigError> {
    let name = value
        .strip_prefix("${")
        .and_then(|v| v.strip_suffix('}'))
        .filter(|n| {
            !n.is_empty()
                && n.bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        })
        .ok_or_else(|| {
            invalid(
                field,
                "must be a ${NAME} reference to an environment variable, never the secret itself",
            )
        })?;
    match env(name) {
        Some(v) if !v.trim().is_empty() => Ok(Secret::new(v.trim())),
        _ => Err(ConfigError::MissingVariable {
            field: field.to_owned(),
            name: name.to_owned(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        move |k| map.get(k).cloned()
    }

    const GOOD: &str = r#"
version: 1
instance: foundya-a
engines:
  - kind: brave
    api_key: "${BRAVE_API_KEY}"
    weight: 2
  - kind: wikipedia
    language: FR
"#;

    fn good_env() -> impl Fn(&str) -> Option<String> {
        env_of(&[("BRAVE_API_KEY", "brave-key")])
    }

    #[test]
    fn a_good_file_parses_and_resolves_secrets_from_the_environment() {
        let c = Config::parse(GOOD, &good_env()).unwrap();
        assert_eq!(c.instance.as_str(), "foundya-a");
        assert_eq!(c.listen, "0.0.0.0:8080".parse().unwrap());
        assert_eq!(c.limits.deadline, Duration::from_secs(8));
        match &c.engines[0] {
            EngineConfig::Brave {
                api_key, weight, ..
            } => {
                assert_eq!(api_key.expose(), "brave-key");
                assert!((weight - 2.0).abs() < f64::EPSILON);
            }
            EngineConfig::Wikipedia { .. } => panic!("brave first"),
        }
        assert!(
            matches!(&c.engines[1], EngineConfig::Wikipedia { language, .. } if language == "fr")
        );
        assert!(!format!("{c:?}").contains("brave-key"));
    }

    #[test]
    fn the_fetch_block_names_extra_ranges_and_names_and_refuses_what_is_not_one() {
        let c = Config::parse(GOOD, &good_env()).unwrap();
        assert_eq!(c.fetch, foundya_fetch::Policy::default());
        let with = |block: &str| Config::parse(&format!("{GOOD}fetch:\n{block}"), &good_env());
        let c = with(
            "  refuse_ranges: [10.96.0.0/12, \"fd00:10::/32\"]\n  refuse_names: [corp.example]\n",
        )
        .unwrap();
        assert_eq!(c.fetch.refuse_ranges.len(), 2);
        assert_eq!(c.fetch.refuse_names, ["corp.example"]);
        assert_eq!((c.fetch.max_concurrent, c.fetch.max_per_caller), (8, 2));
        let c = with("  max_concurrent: 12\n  max_per_caller: 3\n").unwrap();
        assert_eq!((c.fetch.max_concurrent, c.fetch.max_per_caller), (12, 3));
        for bad in [
            "  refuse_ranges: [\"10.0.0.0/33\"]\n",
            "  refuse_ranges: [nonsense]\n",
            "  refuse_names: [\"a b\"]\n",
            "  refuse_names: [\"\"]\n",
            "  allow: [x]\n",
            "  max_concurrent: 0\n",
            "  max_concurrent: 99\n",
            "  max_concurrent: 4\n  max_per_caller: 5\n",
        ] {
            assert!(with(bad).is_err(), "{bad}");
        }
    }

    fn with_catalog(block: &str) -> Result<Config, ConfigError> {
        Config::parse(&format!("{GOOD}catalog:\n{block}"), &good_env())
    }

    const API: &str = "  apis:\n    - anchor: /v1\n      title: Search\n      serviceDoc: [{href: \"https://docs.example.test/search\"}]\n      status: [{href: /readyz}]\n";

    #[test]
    fn the_catalogue_defaults_to_the_origin_of_public_url_and_the_two_apis() {
        let c = Config::parse(GOOD, &good_env()).unwrap();
        assert_eq!(c.catalog.base_url, "http://127.0.0.1:8080");
        let anchors: Vec<_> = c.catalog.apis.iter().map(|a| a.anchor.as_str()).collect();
        assert_eq!(anchors, ["/v1", "/mcp"]);
        assert_eq!(c.catalog.apis[0].status[0].href, "/readyz");
        assert_eq!(c.catalog.max_age_secs, None);
        let named = GOOD.replace(
            "engines:",
            "public_url: https://search.example.test/mcp\nengines:",
        );
        let c = Config::parse(&named, &good_env()).unwrap();
        assert_eq!(c.catalog.base_url, "https://search.example.test");
    }

    #[test]
    fn a_catalog_block_sets_what_it_names_and_leaves_the_rest_to_the_defaults() {
        let c = with_catalog(&format!("  baseUrl: https://search.example.test\n{API}")).unwrap();
        assert_eq!(c.catalog.base_url, "https://search.example.test");
        assert_eq!(c.catalog.apis.len(), 1);
        assert_eq!(c.catalog.apis[0].anchor, "/v1");
        let c = with_catalog("  maxAgeSecs: 60\n  catalogs: [\"https://other.example.test/.well-known/api-catalog\"]\n").unwrap();
        assert_eq!(c.catalog.max_age_secs, Some(60));
        assert_eq!(c.catalog.apis.len(), 2);
        assert_eq!(c.catalog.catalogs.len(), 1);
    }

    #[test]
    fn the_snake_case_keys_of_the_first_release_are_refused() {
        for key in ["base_url: https://search.example.test", "max_age_secs: 60"] {
            let e = with_catalog(&format!("  {key}\n")).unwrap_err();
            assert!(e.to_string().contains("cannot be read"), "{e}");
        }
        let e = with_catalog(&API.replace("serviceDoc", "service_doc")).unwrap_err();
        assert!(e.to_string().contains("cannot be read"), "{e}");
    }

    #[test]
    fn a_catalog_refusal_is_misconfigured() {
        let e = with_catalog("  maxAgeSecs: 0\n").unwrap_err();
        assert_eq!(e.class(), ErrorClass::Misconfigured);
    }

    #[test]
    fn the_catalogue_refuses_an_operator_path_credentials_a_fragment_and_never_quotes_the_value() {
        for (href, reason) in [
            ("/admin/zzz", "names an internal path"),
            ("/v1/Internal/zzz", "names an internal path"),
            ("/metrics", "names an internal path"),
            ("/debug/zzz", "names an internal path"),
            ("/pprof/zzz", "names an internal path"),
            ("/actuator/zzz", "names an internal path"),
            ("/adm%69n/zzz", "names an internal path"),
            ("/%61dmin", "names an internal path"),
            ("/v1/a%2Fmetrics", "names an internal path"),
            (
                "https://user:zzz@host.example.test/readyz",
                "must not carry credentials",
            ),
            ("/readyz#zzz", "must not carry a fragment"),
            (
                "ftp://host.example.test/zzz",
                "expected an absolute http(s) URL or a /path",
            ),
        ] {
            let block = API.replace("{href: /readyz}", &format!("{{href: \"{href}\"}}"));
            let e = with_catalog(&block).unwrap_err();
            let ConfigError::Catalog(refusal) = &e else {
                panic!("{href}: {e:?}")
            };
            assert_eq!(refusal.key(), "catalog.apis[0].status[0].href", "{href}");
            assert_eq!(
                refusal.to_string(),
                format!(
                    "catalog.apis[0].status[0].href: {}",
                    match reason {
                        "names an internal path" =>
                            "names an internal path, which a public catalogue never lists",
                        other => other,
                    }
                ),
                "{href}"
            );
            assert!(!e.to_string().contains("zzz"), "{e}");
        }
    }

    #[test]
    fn the_catalogue_checks_the_origin_the_anchor_and_the_required_relations() {
        let base = |v: &str| {
            with_catalog(&format!("  baseUrl: {v}\n"))
                .unwrap_err()
                .to_string()
        };
        for v in [
            "https://host.example.test/path",
            "https://u:zzz@host.example.test",
            "nonsense",
        ] {
            let e = base(v);
            assert!(e.starts_with("catalog.baseUrl: "), "{e}");
            assert!(!e.contains("zzz") && !e.contains("nonsense"), "{e}");
        }
        let msg = |block: String| with_catalog(&block).unwrap_err().to_string();
        assert!(
            msg(API.replace("/v1", "/v1?x=1"))
                .contains("catalog.apis[0].anchor: must not carry a query")
        );
        assert!(
            msg(API.replace(
                "serviceDoc: [{href: \"https://docs.example.test/search\"}]",
                ""
            ))
            .contains("catalog.apis[0]: needs a serviceDesc or a serviceDoc link")
        );
        assert!(
            msg(API.replace("status: [{href: /readyz}]", "status: []"))
                .contains("catalog.apis[0].status: needs a status link")
        );
        assert!(msg("  apis: []\n".to_owned()).contains("catalog.apis: name at least one API"));
        assert!(
            msg(format!("{API}{}", &API["  apis:\n".len()..]))
                .contains("catalog.apis[1].anchor: is listed twice")
        );
        assert!(msg("  maxAgeSecs: 0\n".to_owned()).contains("catalog.maxAgeSecs"));
        assert!(msg("  maxAgeSecs: 86401\n".to_owned()).contains("catalog.maxAgeSecs"));
        assert!(msg("  basUrl: x\n".to_owned()).contains("cannot be read"));
    }

    #[test]
    fn host_and_port_are_honoured_and_nothing_else_is() {
        let env = env_of(&[
            ("BRAVE_API_KEY", "k"),
            ("HOST", "127.0.0.1"),
            ("PORT", "9000"),
            ("FOUNDYA_LISTEN", "1.2.3.4:1"),
        ]);
        assert_eq!(
            Config::parse(GOOD, &env).unwrap().listen,
            "127.0.0.1:9000".parse().unwrap()
        );
        let bad = env_of(&[("BRAVE_API_KEY", "k"), ("PORT", "http")]);
        assert!(Config::parse(GOOD, &bad).is_err());
    }

    #[test]
    fn a_missing_variable_is_named_and_a_literal_secret_is_refused() {
        let e = Config::parse(GOOD, &env_of(&[])).unwrap_err();
        assert_eq!(
            e,
            ConfigError::MissingVariable {
                field: "engines[0].api_key".into(),
                name: "BRAVE_API_KEY".into()
            }
        );
        let literal = GOOD.replace("${BRAVE_API_KEY}", "BSAliteralkey");
        let e = Config::parse(&literal, &good_env()).unwrap_err();
        assert!(e.to_string().contains("api_key") && !e.to_string().contains("BSAliteralkey"));
    }

    #[test]
    fn a_file_with_the_auth_block_of_an_older_release_is_refused() {
        for block in [
            "auth:\n  tokens: [\"${FOUNDYA_TOKEN}\"]\n",
            "auth:\n  anonymous: true\n",
        ] {
            let e = Config::parse(&format!("{GOOD}{block}"), &good_env()).unwrap_err();
            assert!(
                matches!(&e, ConfigError::Syntax(m) if m.contains("auth")),
                "{e}"
            );
        }
    }

    #[test]
    fn unknown_keys_and_bad_values_are_refused() {
        for bad in [
            GOOD.replace("version: 1", "version: 2"),
            GOOD.replace("instance: foundya-a", "instance: Foundya"),
            format!("{GOOD}extra: 1\n"),
            GOOD.replace("language: FR", "language: french"),
            GOOD.replace("weight: 2", "weight: 0"),
            GOOD.replace("kind: wikipedia", "kind: google"),
            format!("{GOOD}limits:\n  engine_timeout: 9s\n  deadline: 2s\n"),
            format!("{GOOD}limits:\n  max_results: 99\n"),
            format!("{GOOD}limits:\n  deadline: 4 seconds\n"),
        ] {
            assert!(
                Config::parse(&bad, &good_env()).is_err(),
                "accepted:\n{bad}"
            );
        }
    }

    #[test]
    fn two_engines_may_not_share_a_name() {
        let twice = format!("{GOOD}  - kind: wikipedia\n");
        assert!(Config::parse(&twice, &good_env()).is_err());
        let renamed =
            format!("{GOOD}  - kind: wikipedia\n    id: wikipedia-de\n    language: de\n");
        assert_eq!(
            Config::parse(&renamed, &good_env()).unwrap().engines.len(),
            3
        );
    }

    #[test]
    fn durations() {
        assert_eq!(duration("f", "500ms").unwrap(), Duration::from_millis(500));
        assert_eq!(duration("f", "2m").unwrap(), Duration::from_secs(120));
        for bad in ["", "s", "4", "4h", "0s", "11m", "-1s", "1.5s"] {
            assert!(duration("f", bad).is_err(), "{bad}");
        }
    }
}

#[cfg(test)]
mod example {
    use super::*;

    #[test]
    fn the_example_file_is_valid_and_holds_no_secret() {
        let text = include_str!("../../../config.example.yaml");
        let env = |name: &str| match name {
            "BRAVE_API_KEY" => Some("k".to_owned()),
            _ => None,
        };
        let config = Config::parse(text, &env).unwrap();
        assert_eq!(config.engines.len(), 2);
        assert_eq!(config.public_url, "http://foundya.search.svc:8080/mcp");
    }
}
