#![allow(clippy::expect_used, clippy::panic)] // test support code: a failed expectation is a failed test
//! Conformance suites for the ports of foundya-rs, scripted fakes, and a loopback HTTP stub.
//!
//! * [`engine_conformance!`] holds an [`Engine`](foundya_ports::Engine) to its contract; [`reranker_conformance!`] a
//!   [`Reranker`](foundya_ports::Reranker).
//! * [`pdf_reader_conformance!`] holds a [`PdfReader`](foundya_ports::PdfReader) to its contract, with PDFs that [`pdf`] writes.
//! * [`StubEngine`] and [`StubReranker`] are scripted fakes for the core's tests.
//! * [`StubServer`] is a server on `127.0.0.1` that answers what a test says and records what it was asked, so an
//!   adapter is tested against bytes it parses, never against the network (agent guide, rule 8).

mod cases;
mod cell;
mod pdf;
mod stub_http;
mod stubs;

pub use cases::{QUERY, engine_cases, request, reranker_cases};
pub use pdf::{pdf, pdf_reader_cases};
pub use stub_http::{Recorded, StubResponse, StubServer};
pub use stubs::{StubEngine, StubReranker};

/// Runs the conformance suite of [`Engine`](foundya_ports::Engine) against an adapter.
///
/// `ok` is an expression that builds, with `.await` allowed, an engine arranged to answer [`QUERY`] with one to five
/// hits; `throttled` builds one arranged so the site refuses (a 429). Each case is a `#[tokio::test]`.
///
/// ```ignore
/// foundya_testkit::engine_conformance!(
///     brave,
///     ok: build(Scenario::Ok).await,
///     throttled: build(Scenario::TooMany).await,
/// );
/// ```
#[macro_export]
macro_rules! engine_conformance {
    ($module:ident, ok: $ok:expr, throttled: $throttled:expr $(,)?) => {
        mod $module {
            #[allow(unused_imports)]
            use super::*;

            #[tokio::test]
            async fn engine_answers_within_its_limit_with_http_urls() {
                let engine = $ok;
                $crate::engine_cases::answers_within_limit(&engine).await;
            }

            #[tokio::test]
            async fn engine_has_a_stable_id() {
                let engine = $ok;
                $crate::engine_cases::stable_id(&engine);
            }

            #[tokio::test]
            async fn engine_does_not_run_past_an_expired_deadline() {
                let engine = $ok;
                $crate::engine_cases::expired_deadline(&engine).await;
            }

            #[tokio::test]
            async fn engine_reports_a_refusal_as_throttled_not_as_empty() {
                let engine = $throttled;
                $crate::engine_cases::refusal_is_throttled(&engine).await;
            }
        }
    };
}

/// Runs the conformance suite of [`Reranker`](foundya_ports::Reranker) against an adapter built by `ok`.
#[macro_export]
macro_rules! reranker_conformance {
    ($module:ident, ok: $ok:expr $(,)?) => {
        mod $module {
            #[allow(unused_imports)]
            use super::*;

            #[tokio::test]
            async fn reranker_gives_one_finite_score_per_document_in_order() {
                let reranker = $ok;
                $crate::reranker_cases::one_score_per_document(&reranker).await;
            }

            #[tokio::test]
            async fn reranker_accepts_no_documents() {
                let reranker = $ok;
                $crate::reranker_cases::empty_is_empty(&reranker).await;
            }
        }
    };
}

/// Runs the conformance suite of [`PdfReader`](foundya_ports::PdfReader) against `reader`, one case after another. It is a
/// block and not tests of its own: an adapter that starts its own program again needs a test without the harness.
#[macro_export]
macro_rules! pdf_reader_conformance {
    ($reader:expr) => {{
        let reader = $reader;
        $crate::pdf_reader_cases::reads_every_page(&reader).await;
        $crate::pdf_reader_cases::goes_on_where_it_was_cut(&reader).await;
        $crate::pdf_reader_cases::refuses_what_is_not_there(&reader).await;
    }};
}
