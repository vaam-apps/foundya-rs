//! [`LogLayer`]: the `INFO`-and-above events of foundya's own crates as OpenTelemetry logs, with the trace context of the
//! span they were written in and the [`Caller`] of the request that span belongs to.

use std::time::SystemTime;

use opentelemetry::logs::{AnyValue, LogRecord, Logger, Severity};
use opentelemetry::trace::TraceContextExt;
use opentelemetry::{Key, Value};
use opentelemetry_sdk::logs::SdkLogger;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_opentelemetry::OpenTelemetrySpanExt;
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::LookupSpan;

use crate::Caller;

/// The longest text value or body exported; a longer one is cut.
const MAX_TEXT: usize = 256;

fn cut(mut text: String) -> String {
    if text.len() > MAX_TEXT {
        let mut end = MAX_TEXT;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    text
}

#[derive(Default)]
struct Fields {
    message: Option<String>,
    attributes: Vec<(&'static str, AnyValue)>,
}

impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message = Some(cut(value.to_owned()));
        } else {
            self.attributes
                .push((field.name(), AnyValue::String(cut(value.to_owned()).into())));
        }
    }
    fn record_i64(&mut self, field: &Field, value: i64) {
        self.attributes.push((field.name(), AnyValue::Int(value)));
    }
    fn record_u64(&mut self, field: &Field, value: u64) {
        self.attributes.push((
            field.name(),
            AnyValue::Int(i64::try_from(value).unwrap_or(i64::MAX)),
        ));
    }
    fn record_bool(&mut self, field: &Field, value: bool) {
        self.attributes
            .push((field.name(), AnyValue::Boolean(value)));
    }
    fn record_f64(&mut self, field: &Field, value: f64) {
        self.attributes
            .push((field.name(), AnyValue::Double(value)));
    }
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        // `%` and `?` values of foundya's own events: an address, an instance name, a fixed phrase. A secret's `Debug`
        // says nothing (`foundya_domain::Secret`), and no event of this repository carries a query.
        self.record_str(field, &format!("{value:?}"));
    }
}

fn any(value: &Value) -> AnyValue {
    match value {
        Value::Bool(b) => AnyValue::Boolean(*b),
        Value::I64(i) => AnyValue::Int(*i),
        Value::F64(f) => AnyValue::Double(*f),
        other => AnyValue::String(other.as_str().into_owned().into()),
    }
}

/// Exports foundya's events as OpenTelemetry logs. [`crate::install`] adds it when an endpoint is set; a test can add it
/// over a logger of its own.
pub struct LogLayer {
    logger: SdkLogger,
}

impl LogLayer {
    #[must_use]
    pub const fn new(logger: SdkLogger) -> Self {
        Self { logger }
    }
}

impl<S> Layer<S> for LogLayer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        let meta = event.metadata();
        if !meta.target().starts_with(crate::SCOPE) || *meta.level() > Level::INFO {
            return;
        }
        let mut fields = Fields::default();
        event.record(&mut fields);
        let (severity, text) = match *meta.level() {
            Level::ERROR => (Severity::Error, "ERROR"),
            Level::WARN => (Severity::Warn, "WARN"),
            _ => (Severity::Info, "INFO"),
        };
        let mut record = self.logger.create_log_record();
        let now = SystemTime::now();
        record.set_timestamp(now);
        record.set_observed_timestamp(now);
        record.set_severity_number(severity);
        record.set_severity_text(text);
        record.set_target(meta.target().to_owned());
        record.set_body(AnyValue::String(fields.message.unwrap_or_default().into()));
        for (name, value) in fields.attributes {
            record.add_attribute(Key::from_static_str(name), value);
        }
        // The caller of the request this event belongs to: the nearest span that holds one.
        if let Some(scope) = ctx.event_scope(event) {
            for span in scope {
                if let Some(caller) = span.extensions().get::<Caller>() {
                    for kv in caller.attributes() {
                        record.add_attribute(kv.key.clone(), any(&kv.value));
                    }
                    break;
                }
            }
        }
        let context = tracing::Span::current().context();
        let span = context.span();
        let span_context = span.span_context();
        if span_context.is_valid() {
            record.set_trace_context(
                span_context.trace_id(),
                span_context.span_id(),
                Some(span_context.trace_flags()),
            );
        }
        self.logger.emit(record);
    }
}
