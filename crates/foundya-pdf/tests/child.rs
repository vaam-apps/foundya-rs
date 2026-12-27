//! The reader over real child processes. No harness: this program is the child too, as the service is.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test that cannot set up should panic"
)]

use std::time::{Duration, Instant};

use foundya_domain::PdfError;
use foundya_pdf::{ChildReader, run_child};
use foundya_ports::PdfReader as _;
use foundya_testkit::{pdf, pdf_reader_conformance};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("read-pdf") => {
            assert_eq!(std::env::vars().count(), 0, "the child knows no secret");
            run_child(args[2].parse().unwrap(), args[3].parse().unwrap()).unwrap();
        }
        // What a hostile file could make of the child.
        Some("dies") => std::process::exit(134),
        Some("hangs") => loop {
            std::thread::park();
        },
        // Cargo lists the tests of a target with `--list`.
        Some("--list") => {}
        _ => tokio::runtime::Runtime::new().unwrap().block_on(all()),
    }
}

fn reader(how: &str) -> ChildReader {
    ChildReader::new(std::env::current_exe().unwrap(), vec![how.to_owned()])
}

async fn all() {
    pdf_reader_conformance!(reader("read-pdf"));

    // A child that ends or never answers is a PDF that is too hard, and the next PDF is read.
    let dead = reader("dies").read(pdf(&["x"]), 1, 100).await;
    assert_eq!(dead, Err(PdfError::TooHard));
    let started = Instant::now();
    let stuck = reader("hangs").read(pdf(&["x"]), 1, 100).await;
    assert_eq!(stuck, Err(PdfError::TooHard));
    assert!(started.elapsed() < Duration::from_secs(20));

    // More bytes than the child may hold.
    let reader = reader("read-pdf");
    let huge = reader.read(vec![b' '; 200 << 20], 1, 100).await;
    assert_eq!(huge, Err(PdfError::TooHard));
    // Pages nested without end.
    let nested = [b"%PDF-1.4\n1 0 obj\n".to_vec(), vec![b'['; 9 << 20]].concat();
    let refused = reader.read(nested, 1, 100).await;
    assert!(refused.is_err(), "{refused:?}");
    // A file of the largest size a page reader sends, all of it one page's text.
    let huge = "word ".repeat(2 << 20);
    let read = reader.read(pdf(&[&huge, "end"]), 1, 50_000).await.unwrap();
    assert_eq!(
        read.text,
        "[Page 1]\n(This page is too large to read.)\n\n[Page 2]\nend"
    );
    // The most text one page may have is cut, not refused.
    let long = "word ".repeat(400_000);
    let read = reader.read(pdf(&[&long, "end"]), 1, 50_000).await.unwrap();
    assert_eq!(
        (read.text.chars().count(), read.next_page),
        (50_000, Some(2))
    );
    assert!(reader.read(pdf(&["still here"]), 1, 100).await.is_ok());
}
