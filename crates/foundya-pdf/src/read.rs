//! The parse itself: bytes in, text out.

use foundya_domain::{PdfError, PdfText};
use lopdf::{Document, LoadOptions, Object, ObjectId};

/// The most bytes that draw one page. The parser needs about 40 times as much memory for them, and a page of text has far
/// fewer than a drawing.
const MAX_PAGE_BYTES: usize = 2 << 20;
const LARGE_PAGE: &str = "(This page is too large to read.)";

/// The text of `pdf` from page `from_page` (1 is the first), whole pages of it up to `max_chars` characters. Each page
/// stands under its number. A first page that is longer by itself is cut.
///
/// # Errors
/// [`PdfError`].
pub fn text(pdf: &[u8], from_page: u32, max_chars: usize) -> Result<PdfText, PdfError> {
    let document = load(pdf)?;
    if document.is_encrypted() {
        return Err(PdfError::Locked);
    }
    let all = document.get_pages();
    let pages = u32::try_from(all.len()).map_err(|_| PdfError::TooHard)?;
    if pages == 0 {
        return Err(PdfError::Unreadable);
    }
    let from_page = from_page.max(1);
    if from_page > pages {
        return Err(PdfError::NoSuchPage);
    }
    let mut out = String::new();
    let (mut left, mut next_page) = (max_chars, None);
    for (number, id) in all.into_iter().filter(|(number, _)| *number >= from_page) {
        let small = document
            .get_page_content_with_limit(id, MAX_PAGE_BYTES)
            .is_ok();
        let page = if small {
            // A page that cannot be read is a page without text: the others still count.
            clean(&document.extract_text(&[number]).unwrap_or_default())
        } else {
            LARGE_PAGE.to_owned()
        };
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

/// The document without what holds no text, so that a long one fits into the child's memory. The parser repairs a lost page
/// tree only when nothing is left out, so a document without pages is read again, whole.
fn load(pdf: &[u8]) -> Result<Document, PdfError> {
    let options = LoadOptions {
        filter: Some(without_what_has_no_text),
        ..LoadOptions::default()
    };
    match Document::load_mem_with_options(pdf, options) {
        Ok(document) if document.is_encrypted() || document.page_iter().next().is_some() => {
            Ok(document)
        }
        _ => Document::load_mem(pdf).map_err(|_| PdfError::Unreadable),
    }
}

/// Leaves out the elements of the structure tree, the most objects of a tagged document by far, and the bytes of pictures.
fn without_what_has_no_text(id: ObjectId, object: &mut Object) -> Option<(ObjectId, Object)> {
    match object {
        Object::Dictionary(dictionary) => {
            let element = match dictionary.get(b"Type").and_then(Object::as_name) {
                Ok(name) => name == b"StructElem",
                // The type is optional there; the kind and the parent are not.
                Err(_) => dictionary.has(b"S") && dictionary.has(b"P"),
            };
            if element {
                return None;
            }
        }
        Object::Stream(stream) => {
            let kind = stream.dict.get(b"Subtype").and_then(Object::as_name);
            if kind.is_ok_and(|name| name == b"Image") {
                // Not empty: the parser would read an empty one again.
                stream.content = vec![0];
            }
        }
        _ => {}
    }
    // The parser keeps the object itself in one place and what is returned in the other.
    Some((id, object.clone()))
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

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a test that cannot set up should panic")]
mod tests {
    use lopdf::{Stream, dictionary};

    use super::*;

    #[test]
    fn the_pages_stand_without_what_is_left_out() {
        let options = LoadOptions {
            filter: Some(without_what_has_no_text),
            ..LoadOptions::default()
        };
        let pdf = foundya_testkit::pdf(&["one", "two"]);
        let document = Document::load_mem_with_options(&pdf, options).unwrap();
        assert_eq!(document.get_pages().len(), 2);
        assert!(document.extract_text(&[2]).unwrap().contains("two"));
    }

    #[test]
    fn a_page_with_a_large_drawing_does_not_hide_the_others() {
        let drawing = "0 0 m ".repeat(MAX_PAGE_BYTES / 6 + 1);
        let read = text(&foundya_testkit::pdf(&["one", &drawing, "three"]), 1, 1000).unwrap();
        assert_eq!(
            read.text,
            format!("[Page 1]\none\n\n[Page 2]\n{LARGE_PAGE}\n\n[Page 3]\nthree")
        );
    }

    #[test]
    fn structure_and_pictures_are_left_out_and_nothing_else() {
        let filtered = |object: Object| {
            let mut object = object;
            without_what_has_no_text((1, 0), &mut object).map(|(_, kept)| {
                assert_eq!(kept, object);
                kept
            })
        };
        assert!(filtered(dictionary! { "Type" => "StructElem" }.into()).is_none());
        assert!(filtered(dictionary! { "S" => "P", "P" => (2, 0) }.into()).is_none());
        let page: Object = dictionary! { "Type" => "Page", "S" => 1, "P" => 2 }.into();
        assert_eq!(filtered(page.clone()), Some(page));
        let stream = |kind: &str| Stream::new(dictionary! { "Subtype" => kind }, vec![7; 9]);
        let picture = filtered(stream("Image").into()).unwrap();
        assert_eq!(picture.as_stream().unwrap().content.len(), 1);
        let form = filtered(stream("Form").into()).unwrap();
        assert_eq!(form.as_stream().unwrap().content.len(), 9);
    }
}
