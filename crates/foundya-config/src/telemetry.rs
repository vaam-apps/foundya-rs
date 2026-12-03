//! The `telemetry` block: where the OpenTelemetry signals go, and which request headers they carry.
//!
//! The caller headers are copied onto telemetry and nothing else. foundya decides nothing from them: it has no
//! authentication of its own, and a header is trusted only as far as the network in front of it is.

use std::collections::BTreeMap;
use std::time::Duration;

use foundya_domain::Secret;
use serde::Deserialize;
use url::Url;

use crate::{ConfigError, duration, invalid, secret};

/// The most caller headers a file may name.
pub const MAX_CALLER_HEADERS: usize = 8;

/// The caller headers when the file names none: the identity stamp of an edge in front of foundya, and the request id.
/// None of them labels a metric.
pub const DEFAULT_CALLER_HEADERS: [(&str, &str); 4] = [
    ("x-edge-sub", "enduser.id"),
    ("x-account-id", "caller.account_id"),
    ("x-edge-kind", "caller.kind"),
    ("x-request-id", "http.request.header.x-request-id"),
];

/// Headers a file may never name as a caller header: credentials, which must never reach telemetry, and the W3C trace
/// context, which foundya reads anyway.
const REFUSED_HEADERS: [&str; 7] = [
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
    "traceparent",
    "tracestate",
    "baggage",
];

/// The most OTLP export headers a file may name.
const MAX_EXPORT_HEADERS: usize = 8;

/// One request header copied onto telemetry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallerHeader {
    /// The header, lower case, such as `x-edge-sub`.
    pub header: String,
    /// The attribute it becomes, such as `enduser.id`.
    pub attribute: String,
    /// Whether it also labels the request metrics. Off unless the file says so: an id per person is too many series.
    pub metric: bool,
}

/// The validated `telemetry` block.
#[derive(Clone, Debug)]
pub struct TelemetryConfig {
    /// The OTLP/HTTP base URL of a collector; `/v1/traces`, `/v1/metrics` and `/v1/logs` are appended. `None`: nothing
    /// is exported, and the logs stay on stderr.
    pub endpoint: Option<Url>,
    /// Headers sent with every export, such as a collector's credential. Values come from `${NAME}` references.
    pub headers: Vec<(String, Secret)>,
    /// `service.name` of every signal.
    pub service_name: String,
    /// `deployment.environment.name` of every signal, when set.
    pub environment: Option<String>,
    /// The share of new traces recorded, 0 to 1. A request that arrives with a trace context follows its parent.
    pub sample_ratio: f64,
    /// How often the metrics are exported.
    pub metric_interval: Duration,
    /// The request headers copied onto spans and logs, in order.
    pub caller: Vec<CallerHeader>,
}

impl Default for TelemetryConfig {
    /// Nothing exported; the default caller headers.
    fn default() -> Self {
        Self {
            endpoint: None,
            headers: Vec::new(),
            service_name: "foundya".to_owned(),
            environment: None,
            sample_ratio: 1.0,
            metric_interval: Duration::from_secs(30),
            caller: DEFAULT_CALLER_HEADERS
                .iter()
                .map(|(header, attribute)| CallerHeader {
                    header: (*header).to_owned(),
                    attribute: (*attribute).to_owned(),
                    metric: false,
                })
                .collect(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawTelemetry {
    endpoint: Option<String>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    service_name: Option<String>,
    environment: Option<String>,
    sample_ratio: Option<f64>,
    metric_interval: Option<String>,
    caller: Option<Vec<RawCaller>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCaller {
    header: String,
    attribute: String,
    #[serde(default)]
    metric: bool,
}

/// A header name as HTTP/2 sends it: lower case letters, digits and `-`.
fn header_name(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !value.starts_with('-')
}

/// An attribute key: lower case letters, digits, `.`, `_` and `-`, starting with a letter.
fn attribute_name(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value.starts_with(|c: char| c.is_ascii_lowercase())
        && value.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
        })
}

/// A resource value: 1 to 64 of letters, digits, `.`, `_` and `-`.
fn label(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn endpoint(value: &str) -> Result<Url, ConfigError> {
    const WHY: &str =
        "must be an http or https URL with a host, and no credentials, query or fragment";
    let url = Url::parse(value).map_err(|_| invalid("telemetry.endpoint", WHY))?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid("telemetry.endpoint", WHY));
    }
    Ok(url)
}

fn callers(raw: Vec<RawCaller>) -> Result<Vec<CallerHeader>, ConfigError> {
    if raw.len() > MAX_CALLER_HEADERS {
        return Err(invalid("telemetry.caller", "names more than 8 headers"));
    }
    let mut out: Vec<CallerHeader> = Vec::new();
    for (i, c) in raw.into_iter().enumerate() {
        let at = format!("telemetry.caller[{i}]");
        if !header_name(&c.header) {
            return Err(invalid(
                format!("{at}.header"),
                "must be 1 to 64 of lower case a-z, 0-9 and -",
            ));
        }
        if REFUSED_HEADERS.contains(&c.header.as_str()) {
            return Err(invalid(
                format!("{at}.header"),
                "names a credential or the trace context, which never become attributes",
            ));
        }
        if !attribute_name(&c.attribute) {
            return Err(invalid(
                format!("{at}.attribute"),
                "must be 1 to 64 of lower case a-z, 0-9, ., _ and -, starting with a letter",
            ));
        }
        if out.iter().any(|o| o.header == c.header) {
            return Err(invalid(format!("{at}.header"), "is named twice"));
        }
        if out.iter().any(|o| o.attribute == c.attribute) {
            return Err(invalid(format!("{at}.attribute"), "is named twice"));
        }
        out.push(CallerHeader {
            header: c.header,
            attribute: c.attribute,
            metric: c.metric,
        });
    }
    Ok(out)
}

pub(crate) fn build(
    raw: Option<RawTelemetry>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<TelemetryConfig, ConfigError> {
    let mut config = TelemetryConfig::default();
    let Some(raw) = raw else {
        return Ok(config);
    };
    config.endpoint = raw.endpoint.as_deref().map(endpoint).transpose()?;
    if raw.headers.len() > MAX_EXPORT_HEADERS {
        return Err(invalid("telemetry.headers", "names more than 8 headers"));
    }
    for (name, reference) in raw.headers {
        if !header_name(&name) {
            return Err(invalid(
                "telemetry.headers",
                "a name must be 1 to 64 of lower case a-z, 0-9 and -",
            ));
        }
        let value = secret(&format!("telemetry.headers.{name}"), &reference, env)?;
        config.headers.push((name, value));
    }
    if !config.headers.is_empty() && config.endpoint.is_none() {
        return Err(invalid("telemetry.headers", "needs telemetry.endpoint"));
    }
    if let Some(name) = raw.service_name {
        if !label(&name) {
            return Err(invalid(
                "telemetry.service_name",
                "must be 1 to 64 of letters, digits, ., _ and -",
            ));
        }
        config.service_name = name;
    }
    if let Some(environment) = raw.environment {
        if !label(&environment) {
            return Err(invalid(
                "telemetry.environment",
                "must be 1 to 64 of letters, digits, ., _ and -",
            ));
        }
        config.environment = Some(environment);
    }
    if let Some(ratio) = raw.sample_ratio {
        if !(ratio.is_finite() && (0.0..=1.0).contains(&ratio)) {
            return Err(invalid("telemetry.sample_ratio", "must be from 0 to 1"));
        }
        config.sample_ratio = ratio;
    }
    if let Some(interval) = raw.metric_interval {
        let interval = duration("telemetry.metric_interval", &interval)?;
        if interval < Duration::from_secs(1) {
            return Err(invalid(
                "telemetry.metric_interval",
                "must be from 1s to 10m",
            ));
        }
        config.metric_interval = interval;
    }
    if let Some(caller) = raw.caller {
        config.caller = callers(caller)?;
    }
    Ok(config)
}

#[cfg(test)]
mod tests {
    use crate::{Config, ConfigError};

    const BASE: &str = "version: 1\ninstance: me\nengines: [{kind: wikipedia}]\n";

    fn parse(block: &str) -> Result<Config, ConfigError> {
        let env = |name: &str| (name == "OTLP_AUTH").then(|| "Basic c2VjcmV0".to_owned());
        Config::parse(&format!("{BASE}telemetry:\n{block}"), &env)
    }

    fn refused(block: &str) -> String {
        parse(block).unwrap_err().to_string()
    }

    #[test]
    fn without_the_block_nothing_is_exported_and_the_edge_stamp_is_read() {
        let c = Config::parse(BASE, &|_| None).unwrap().telemetry;
        assert!(c.endpoint.is_none());
        let headers: Vec<_> = c.caller.iter().map(|h| h.header.as_str()).collect();
        assert_eq!(
            headers,
            ["x-edge-sub", "x-account-id", "x-edge-kind", "x-request-id"]
        );
        assert!(c.caller.iter().all(|h| !h.metric));
        assert_eq!(c.service_name, "foundya");
    }

    #[test]
    fn a_full_block_parses_and_keeps_the_export_credential_out_of_debug() {
        let c = parse(
            "  endpoint: http://collector.observability.svc:4318\n  headers: {authorization: \"${OTLP_AUTH}\"}\n  service_name: foundya-eu\n  environment: production\n  sample_ratio: 0.25\n  metric_interval: 10s\n  caller:\n    - {header: x-edge-sub, attribute: enduser.id}\n    - {header: x-edge-kind, attribute: caller.kind, metric: true}\n",
        )
        .unwrap()
        .telemetry;
        assert_eq!(
            c.endpoint.as_ref().map(url::Url::as_str),
            Some("http://collector.observability.svc:4318/")
        );
        assert_eq!(c.headers[0].1.expose(), "Basic c2VjcmV0");
        assert!(!format!("{c:?}").contains("c2VjcmV0"));
        assert_eq!(c.environment.as_deref(), Some("production"));
        assert!((c.sample_ratio - 0.25).abs() < f64::EPSILON);
        assert_eq!(c.caller.len(), 2);
        assert!(c.caller[1].metric && !c.caller[0].metric);
        assert!(parse("  caller: []\n").unwrap().telemetry.caller.is_empty());
    }

    #[test]
    fn bad_values_are_refused_and_never_quoted() {
        for (block, field) in [
            ("  endpoint: ftp://zzz.example\n", "telemetry.endpoint"),
            (
                "  endpoint: https://u:zzz@c.example\n",
                "telemetry.endpoint",
            ),
            ("  endpoint: https://c.example/?zzz\n", "telemetry.endpoint"),
            ("  headers: {authorization: zzz}\n", "telemetry.headers"),
            (
                "  endpoint: https://c.example\n  headers: {Authorization: \"${OTLP_AUTH}\"}\n",
                "telemetry.headers",
            ),
            ("  sample_ratio: 1.5\n", "telemetry.sample_ratio"),
            ("  metric_interval: 10ms\n", "telemetry.metric_interval"),
            ("  service_name: \"zzz zzz\"\n", "telemetry.service_name"),
            (
                "  caller: [{header: authorization, attribute: zzz}]\n",
                "telemetry.caller[0].header",
            ),
            (
                "  caller: [{header: traceparent, attribute: zzz}]\n",
                "telemetry.caller[0].header",
            ),
            (
                "  caller: [{header: X-Edge-Sub, attribute: zzz}]\n",
                "telemetry.caller[0].header",
            ),
            (
                "  caller: [{header: x-a, attribute: Zzz}]\n",
                "telemetry.caller[0].attribute",
            ),
            (
                "  caller: [{header: x-a, attribute: a}, {header: x-a, attribute: b}]\n",
                "telemetry.caller[1].header",
            ),
            (
                "  caller: [{header: x-a, attribute: a}, {header: x-b, attribute: a}]\n",
                "telemetry.caller[1].attribute",
            ),
        ] {
            let e = refused(block);
            assert!(e.starts_with(field), "{block}: {e}");
            assert!(!e.contains("zzz"), "{block}: {e}");
        }
        let many: String = (0..9)
            .map(|i| format!("    - {{header: x-{i}, attribute: a{i}}}\n"))
            .collect();
        assert!(refused(&format!("  caller:\n{many}")).starts_with("telemetry.caller"));
        assert!(refused("  unknown: 1\n").contains("cannot be read"));
        let e =
            parse("  endpoint: https://c.example\n  headers: {authorization: \"${MISSING}\"}\n")
                .unwrap_err();
        assert!(matches!(e, ConfigError::MissingVariable { .. }), "{e}");
    }
}
