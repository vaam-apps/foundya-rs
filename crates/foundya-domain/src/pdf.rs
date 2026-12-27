//! What a PDF reader answers.

use crate::{Classify, ErrorClass};

/// The text of some pages of a PDF.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfText {
    /// The text, each page under its number. Empty when the pages hold none, as in a scan.
    pub text: String,
    /// How many pages the PDF has.
    pub pages: u32,
    /// The page to ask for next, when the text was cut.
    pub next_page: Option<u32>,
}

/// Why a PDF was not read. It never holds what the file said.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PdfError {
    /// Not a PDF, or a broken one.
    #[error("The PDF cannot be read: it is broken.")]
    Unreadable,
    /// It asks for a password.
    #[error("The PDF is protected by a password.")]
    Locked,
    /// The page asked for is after the last one.
    #[error("The PDF has no such page: it ends before.")]
    NoSuchPage,
    /// It takes more memory or time than a PDF may.
    #[error("The PDF is too complicated to read here.")]
    TooHard,
}

impl Classify for PdfError {
    fn class(&self) -> ErrorClass {
        ErrorClass::Invalid
    }
}
