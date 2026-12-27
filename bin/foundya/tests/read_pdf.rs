//! The service's own `read-pdf` subcommand is what `serve` starts for each PDF.

use foundya_pdf::ChildReader;
use foundya_testkit::pdf_reader_conformance;

#[tokio::test]
async fn the_binary_reads_a_pdf_as_the_child_of_itself() {
    let program = env!("CARGO_BIN_EXE_foundya").into();
    pdf_reader_conformance!(ChildReader::new(program, vec!["read-pdf".to_owned()]));
}
