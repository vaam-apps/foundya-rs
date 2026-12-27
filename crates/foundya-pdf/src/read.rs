//! The parse itself: bytes in, text out.

use foundya_domain::{PdfError, PdfText};
use lopdf::Document;

/// The text of `pdf` from page `from_page` (1 is the first), whole pages of it up to `max_chars` characters. Each page
/// stands under its number. A first page that is longer by itself is cut.
///
/// # Errors
/// [`PdfError`].
pub fn text(pdf: &[u8], from_page: u32, max_chars: usize) -> Result<PdfText, PdfError> {
    let document = Document::load_mem(pdf).map_err(|_| PdfError::Unreadable)?;
    if document.is_encrypted() {
        return Err(PdfError::Locked);
    }
    let numbers: Vec<u32> = document.get_pages().into_keys().collect();
    let pages = u32::try_from(numbers.len()).map_err(|_| PdfError::TooHard)?;
    if pages == 0 {
        return Err(PdfError::Unreadable);
    }
    let from_page = from_page.max(1);
    if from_page > pages {
        return Err(PdfError::NoSuchPage);
    }
    let mut out = String::new();
    let (mut left, mut next_page) = (max_chars, None);
    for number in numbers.into_iter().filter(|number| *number >= from_page) {
        // A page that cannot be read is a page without text: the others still count.
        let page = clean(&document.extract_text(&[number]).unwrap_or_default());
        if page.is_empty() {
            continue;
        }
        let page = format!("[Page {number}]\n{page}\n\n");
        let length = page.chars().count();
        if length > left {
            if out.is_empty() {
                out.extend(page.chars().take(left));
                next_page = (number < pages).then_some(number + 1);
            } else {
                next_page = Some(number);
            }
            break;
        }
        left -= length;
        out.push_str(&page);
    }
    Ok(PdfText {
        text: out.trim_end().to_owned(),
        pages,
        next_page,
    })
}

/// Lines without the space around them, no control characters, and at most one empty line in a row.
fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut empty = true;
    for line in text.lines() {
        let line: String = line.chars().filter(|c| !c.is_control()).collect();
        let line = line.trim();
        if !line.is_empty() || !empty {
            out.push_str(line);
            out.push('\n');
        }
        empty = line.is_empty();
    }
    out.trim_end().to_owned()
}
