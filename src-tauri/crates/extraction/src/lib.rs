//! Reads text and its position from the text layer of a PDF.
//!
//! These types do not implement `Debug`, so that document text cannot reach a log by accident.

use std::fmt;
use std::path::Path;

use pdfium_render::prelude::*;

/// Stands in for a character that the PDF draws but does not identify.
pub const UNKNOWN_CHARACTER: char = '\u{FFFD}';

/// PDFium reports a hyphen that ends a line as this control character, without a line break.
const LINE_END_HYPHEN: char = '\u{2}';

pub struct Page {
    /// Size in points. One point is 1/72 inch.
    pub width: f32,
    pub height: f32,
    /// Lines in the order that the PDF draws them, which can differ from reading order.
    pub lines: Vec<Line>,
}

pub struct Line {
    pub tokens: Vec<Token>,
}

impl Line {
    /// The text of the line, with one space between tokens.
    pub fn text(&self) -> String {
        let words: Vec<&str> = self.tokens.iter().map(|t| t.text.as_str()).collect();
        words.join(" ")
    }
}

/// A run of characters without spaces, copied exactly from the PDF.
pub struct Token {
    pub text: String,
    pub bounds: Bounds,
    /// The PDF contains this text but does not draw it. Scans with a text layer use hidden text.
    pub hidden: bool,
}

/// A box in PDF page coordinates: points from the bottom-left corner, before page rotation.
#[derive(Clone, Copy)]
pub struct Bounds {
    pub left: f32,
    pub bottom: f32,
    pub right: f32,
    pub top: f32,
}

#[derive(Debug, PartialEq)]
pub enum PdfError {
    /// The PDFium library is missing or does not match this app.
    LibraryUnavailable,
    NotAPdf,
    PasswordProtected,
    /// PDFium opened the file but could not read all of it.
    Unreadable,
}

impl fmt::Display for PdfError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            PdfError::LibraryUnavailable => "the PDFium library could not be loaded",
            PdfError::NotAPdf => "the file is not a valid PDF",
            PdfError::PasswordProtected => "the PDF needs a password",
            PdfError::Unreadable => "the PDF could not be read completely",
        })
    }
}

impl std::error::Error for PdfError {}

/// Holds the loaded PDFium library. Create one for the whole process.
pub struct PdfReader {
    pdfium: Pdfium,
}

impl PdfReader {
    pub fn load(library: &Path) -> Result<Self, PdfError> {
        let bindings =
            Pdfium::bind_to_library(library).map_err(|_| PdfError::LibraryUnavailable)?;
        Ok(Self {
            pdfium: Pdfium::new(bindings),
        })
    }

    /// Reads every page. If one page fails, the whole read fails.
    /// PDFium does not report damage inside a page, so this cannot detect missing text there.
    pub fn read(&self, pdf: &[u8]) -> Result<Vec<Page>, PdfError> {
        let document = self
            .pdfium
            .load_pdf_from_byte_slice(pdf, None)
            .map_err(open_error)?;
        let pages = document.pages();
        (0..pages.len())
            .map(|index| read_page(&pages.get(index)?))
            .collect::<Result<_, PdfiumError>>()
            .map_err(|_| PdfError::Unreadable)
    }
}

fn open_error(error: PdfiumError) -> PdfError {
    use PdfiumInternalError::{FormatError, PasswordError};
    match error {
        PdfiumError::PdfiumLibraryInternalError(FormatError) => PdfError::NotAPdf,
        PdfiumError::PdfiumLibraryInternalError(PasswordError) => PdfError::PasswordProtected,
        _ => PdfError::Unreadable,
    }
}

fn read_page(page: &PdfPage) -> Result<Page, PdfiumError> {
    let mut lines = LineBuilder::default();
    let text = page.text()?;
    for character in text.chars().iter() {
        // pdfium-render 0.9.8 returns the opposite of what this name says.
        let is_identified = character.has_unicode_map_error()?;
        let value = match character.unicode_char() {
            Some(value) if is_identified => value,
            _ => UNKNOWN_CHARACTER,
        };
        match value {
            '\r' | '\n' => lines.end_line(),
            _ if value.is_whitespace() => lines.end_token(),
            LINE_END_HYPHEN => {
                lines.push('-', &character)?;
                lines.end_line();
            }
            _ if value.is_control() => lines.push(UNKNOWN_CHARACTER, &character)?,
            _ => lines.push(value, &character)?,
        }
    }
    lines.end_line();
    Ok(Page {
        width: page.width().value,
        height: page.height().value,
        lines: lines.finished,
    })
}

#[derive(Default)]
struct LineBuilder {
    finished: Vec<Line>,
    tokens: Vec<Token>,
    token: Option<Token>,
}

impl LineBuilder {
    fn push(&mut self, value: char, source: &PdfPageTextChar) -> Result<(), PdfiumError> {
        let area = source.loose_bounds()?;
        let area = Bounds {
            left: area.left().value,
            bottom: area.bottom().value,
            right: area.right().value,
            top: area.top().value,
        };
        let hidden = source.render_mode()? == PdfPageTextRenderMode::Invisible;

        // Hidden and visible text never share a token.
        if self.token.as_ref().is_some_and(|t| t.hidden != hidden) {
            self.end_token();
        }
        let token = self.token.get_or_insert_with(|| Token {
            text: String::new(),
            bounds: area,
            hidden,
        });
        token.text.push(value);
        token.bounds.left = token.bounds.left.min(area.left);
        token.bounds.bottom = token.bounds.bottom.min(area.bottom);
        token.bounds.right = token.bounds.right.max(area.right);
        token.bounds.top = token.bounds.top.max(area.top);
        Ok(())
    }

    fn end_token(&mut self) {
        self.tokens.extend(self.token.take());
    }

    fn end_line(&mut self) {
        self.end_token();
        if !self.tokens.is_empty() {
            let tokens = std::mem::take(&mut self.tokens);
            self.finished.push(Line { tokens });
        }
    }
}
