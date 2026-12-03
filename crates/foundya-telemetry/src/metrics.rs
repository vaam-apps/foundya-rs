//! The instruments foundya records into. They come from the global meter provider, which [`crate::install`] sets when
//! the configuration names an endpoint; otherwise they record nothing.

use opentelemetry::KeyValue;
use opentelemetry::metrics::Histogram;

use crate::Caller;
use crate::SCOPE;

/// The bucket boundaries of the HTTP semantic conventions, in seconds.
const SECONDS: [f64; 14] = [
    0.005, 0.01, 0.025, 0.05, 0.075, 0.1, 0.25, 0.5, 0.75, 1.0, 2.5, 5.0, 7.5, 10.0,
];

/// The request and engine histograms. Every label is from a closed set (a method, a route, a status, an engine name
/// from the configuration), plus the caller headers the configuration marks `metric`.
#[derive(Clone, Debug)]
pub struct Instruments {
    requests: Histogram<f64>,
    engines: Histogram<f64>,
}

impl Default for Instruments {
    fn default() -> Self {
        Self::new()
    }
}

impl Instruments {
    /// The instruments of the global meter provider. Build them after [`crate::install`].
    #[must_use]
    pub fn new() -> Self {
        let meter = opentelemetry::global::meter(SCOPE);
        Self {
            requests: meter
                .f64_histogram("http.server.request.duration")
                .with_unit("s")
                .with_description("How long foundya took to answer a request.")
                .with_boundaries(SECONDS.to_vec())
                .build(),
            engines: meter
                .f64_histogram("foundya.engine.duration")
                .with_unit("s")
                .with_description("How long one engine took within a search, by its outcome.")
                .with_boundaries(SECONDS.to_vec())
                .build(),
        }
    }

    /// One answered request.
    pub fn request(
        &self,
        method: &'static str,
        route: &'static str,
        status: u16,
        seconds: f64,
        caller: &Caller,
    ) {
        let mut labels = vec![
            KeyValue::new("http.request.method", method),
            KeyValue::new("http.route", route),
            KeyValue::new("http.response.status_code", i64::from(status)),
        ];
        labels.extend_from_slice(caller.metric_attributes());
        self.requests.record(seconds, &labels);
    }

    /// One engine's part of a search: `status` is `answered` or the error class.
    pub fn engine(&self, engine: &str, status: &str, seconds: f64) {
        self.engines.record(
            seconds,
            &[
                KeyValue::new("foundya.engine", engine.to_owned()),
                KeyValue::new("foundya.engine.status", status.to_owned()),
            ],
        );
    }
}
