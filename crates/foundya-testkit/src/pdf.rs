//! PDFs for tests, written here, and the cases of a [`PdfReader`](foundya_ports::PdfReader).

use std::fmt::Write as _;

/// A PDF with one page for each of `pages`, which says that text (plain letters, no brackets).
#[must_use]
pub fn pdf(pages: &[&str]) -> Vec<u8> {
    let kids: String = (0..pages.len())
        .map(|i| format!("{} 0 R ", 4 + i * 2))
        .collect();
    let mut objects = vec![
        "<</Type/Catalog/Pages 2 0 R>>".to_owned(),
        format!("<</Type/Pages/Count {}/Kids[{kids}]>>", pages.len()),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>".to_owned(),
    ];
    for (i, text) in pages.iter().enumerate() {
        objects.push(format!(
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F1 3 0 R>>>>/Contents {} 0 R>>",
            5 + i * 2
        ));
        let content = format!("BT /F1 12 Tf 72 720 Td ({text}) Tj ET");
        objects.push(format!(
            "<</Length {}>>\nstream\n{content}\nendstream",
            content.len()
        ));
    }
    let mut out = "%PDF-1.4\n".to_owned();
    let mut places = String::new();
    for (i, object) in objects.iter().enumerate() {
        let _ = writeln!(places, "{:010} 00000 n ", out.len());
        let _ = write!(out, "{} 0 obj\n{object}\nendobj\n", i + 1);
    }
    let (start, size) = (out.len(), objects.len() + 1);
    let _ = write!(
        out,
        "xref\n0 {size}\n0000000000 65535 f \n{places}trailer\n<</Size {size}/Root 1 0 R>>\nstartxref\n{start}\n%%EOF\n"
    );
    out.into_bytes()
}

/// The cases of a [`PdfReader`](foundya_ports::PdfReader).
pub mod pdf_reader_cases {
    use foundya_domain::PdfError;
    use foundya_ports::PdfReader;

    use super::pdf;

    /// Every page is there, under its number.
    pub async fn reads_every_page(reader: &dyn PdfReader) {
        let read = reader
            .read(pdf(&["first words", "second words"]), 1, 1000)
            .await
            .expect("the PDF is read");
        assert_eq!((read.pages, read.next_page), (2, None));
        assert_eq!(read.text, "[Page 1]\nfirst words\n\n[Page 2]\nsecond words");
    }

    /// A long PDF is cut between pages, says where it goes on, and goes on there. A page longer than all is cut itself.
    pub async fn goes_on_where_it_was_cut(reader: &dyn PdfReader) {
        let file = pdf(&["first words", "second words", "third words"]);
        let read = reader.read(file.clone(), 1, 50).await.expect("read");
        assert_eq!(read.next_page, Some(3), "{read:?}");
        assert!(read.text.ends_with("second words"));
        let rest = reader.read(file.clone(), 3, 50).await.expect("read");
        assert_eq!(rest.next_page, None);
        assert_eq!(rest.text, "[Page 3]\nthird words");
        let short = reader.read(file, 1, 14).await.expect("read");
        assert_eq!(
            (short.text.as_str(), short.next_page),
            ("[Page 1]\nfirst", Some(2))
        );
    }

    /// What is no PDF, and a page that is not there, are refused.
    pub async fn refuses_what_is_not_there(reader: &dyn PdfReader) {
        for bytes in [&b""[..], b"%PDF-1.4\nnothing", b"<html></html>"] {
            assert_eq!(
                reader.read(bytes.to_vec(), 1, 1000).await,
                Err(PdfError::Unreadable)
            );
        }
        assert_eq!(
            reader.read(pdf(&["one"]), 2, 1000).await,
            Err(PdfError::NoSuchPage)
        );
    }
}
