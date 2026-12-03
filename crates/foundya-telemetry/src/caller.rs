//! The caller headers: request headers copied onto telemetry, and nothing else.

use std::sync::Arc;

use foundya_config::CallerHeader;
use http::{HeaderMap, HeaderName};
use opentelemetry::{Key, KeyValue};
use tracing_opentelemetry::OpenTelemetrySpanExt;
use tracing_subscriber::registry::{LookupSpan, Registry};

/// The longest header value copied; a longer one is left out, not cut.
pub const MAX_VALUE_LEN: usize = 128;

#[derive(Debug)]
struct Entry {
    header: HeaderName,
    attribute: Key,
    metric: bool,
}

/// The configured caller headers, ready to read a request.
#[derive(Clone, Debug, Default)]
pub struct CallerHeaders {
    entries: Arc<[Entry]>,
}

/// What one request's caller headers said: the attributes of its span and its logs, and the few that also label its
/// metrics.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Caller {
    attributes: Vec<KeyValue>,
    metric: Vec<KeyValue>,
}

impl Caller {
    /// Every attribute read, for the span and its logs.
    #[must_use]
    pub fn attributes(&self) -> &[KeyValue] {
        &self.attributes
    }

    /// The attributes of the headers marked `metric`.
    #[must_use]
    pub fn metric_attributes(&self) -> &[KeyValue] {
        &self.metric
    }
}

/// A value worth copying: exactly one header, 1 to [`MAX_VALUE_LEN`] printable ASCII characters.
fn value<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Option<&'a str> {
    let mut all = headers.get_all(name).iter();
    let (Some(one), None) = (all.next(), all.next()) else {
        return None;
    };
    let text = one.to_str().ok()?.trim();
    ((1..=MAX_VALUE_LEN).contains(&text.len()) && text.bytes().all(|b| (0x20..0x7f).contains(&b)))
        .then_some(text)
}

impl CallerHeaders {
    /// The reader for the configuration's `telemetry.caller` (already validated). A name `http` refuses is skipped.
    #[must_use]
    pub fn new(config: &[CallerHeader]) -> Self {
        let entries: Vec<Entry> = config
            .iter()
            .filter_map(|c| {
                Some(Entry {
                    header: HeaderName::from_bytes(c.header.as_bytes()).ok()?,
                    attribute: Key::new(c.attribute.clone()),
                    metric: c.metric,
                })
            })
            .collect();
        Self {
            entries: entries.into(),
        }
    }

    /// The caller attributes of a request. A header that is absent, repeated, empty, too long or not printable ASCII
    /// is left out.
    #[must_use]
    pub fn read(&self, headers: &HeaderMap) -> Caller {
        let mut caller = Caller::default();
        for entry in self.entries.iter() {
            if let Some(text) = value(headers, &entry.header) {
                let kv = KeyValue::new(entry.attribute.clone(), text.to_owned());
                if entry.metric {
                    caller.metric.push(kv.clone());
                }
                caller.attributes.push(kv);
            }
        }
        caller
    }
}

/// Puts `caller` on `span`: as attributes of the exported span, and where the log exporter finds it for every log
/// written inside the span (or a span under it). Does nothing when the process exports nothing.
pub fn attach(span: &tracing::Span, caller: Caller) {
    if caller.attributes.is_empty() {
        return;
    }
    for kv in &caller.attributes {
        span.set_attribute(kv.key.clone(), kv.value.clone());
    }
    span.with_subscriber(|(id, dispatch)| {
        if let Some(registry) = dispatch.downcast_ref::<Registry>()
            && let Some(data) = registry.span(id)
        {
            data.extensions_mut().insert(caller);
        }
    });
}

#[cfg(test)]
mod tests {
    use http::HeaderValue;

    use super::*;

    fn reader() -> CallerHeaders {
        CallerHeaders::new(&[
            CallerHeader {
                header: "x-edge-sub".into(),
                attribute: "enduser.id".into(),
                metric: false,
            },
            CallerHeader {
                header: "x-edge-kind".into(),
                attribute: "caller.kind".into(),
                metric: true,
            },
        ])
    }

    #[test]
    fn present_headers_become_attributes_and_only_the_marked_ones_label_metrics() {
        let mut h = HeaderMap::new();
        h.insert("x-edge-sub", HeaderValue::from_static("person-1"));
        h.insert("x-edge-kind", HeaderValue::from_static("phone"));
        h.insert("authorization", HeaderValue::from_static("Bearer x"));
        let c = reader().read(&h);
        assert_eq!(
            c.attributes(),
            [
                KeyValue::new("enduser.id", "person-1"),
                KeyValue::new("caller.kind", "phone")
            ]
        );
        assert_eq!(
            c.metric_attributes(),
            [KeyValue::new("caller.kind", "phone")]
        );
    }

    #[test]
    fn an_unusable_value_is_left_out() {
        let long = "a".repeat(MAX_VALUE_LEN + 1);
        let mut h = HeaderMap::new();
        h.insert("x-edge-sub", HeaderValue::from_str(&long).unwrap());
        h.append("x-edge-kind", HeaderValue::from_static("phone"));
        h.append("x-edge-kind", HeaderValue::from_static("desktop"));
        assert_eq!(reader().read(&h), Caller::default());
        let mut h = HeaderMap::new();
        h.insert(
            "x-edge-sub",
            HeaderValue::from_bytes(b"caf\xc3\xa9").unwrap(),
        );
        h.insert("x-edge-kind", HeaderValue::from_static("  "));
        assert_eq!(reader().read(&h), Caller::default());
    }
}
