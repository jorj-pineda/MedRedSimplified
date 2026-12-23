//! Reads text and its position from the text layer of a PDF, and draws its pages.
//!
//! These types do not implement `Debug`, so that document text cannot reach a log by accident.

use std::fmt;
use std::path::Path;

use pdfium_render::prelude::*;

/// Stands in for a character that the PDF draws but does not identify.
pub const UNKNOWN_CHARACTER: char = '\u{FFFD}';

/// PDFium reports a hyphen that ends a line as this control character, without a line break.
const LINE_END_HYPHEN: char = '\u{2}';

pub const MAX_PAGES: usize = 200;

/// Page images fit in this box, in pixels. A US Letter page is drawn at about 190 pixels per inch.
const MAX_IMAGE_WIDTH: f32 = 1600.0;
const MAX_IMAGE_HEIGHT: f32 = 2400.0;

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
    /// The PDF contains this text but draws it with no ink. Scans with a text layer use hidden text.
    /// This does not detect text that is covered, off the page, or the same color as the page.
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

pub struct PageImage {
    pub width: u32,
    pub height: u32,
    /// Four bytes per pixel, from the top-left corner.
    pub rgba: Vec<u8>,
}

#[derive(Debug, PartialEq)]
pub enum PdfError {
    /// The PDFium library is missing or does not match this app.
    LibraryUnavailable,
    NotAPdf,
    PasswordProtected,
    /// The PDF has more than `MAX_PAGES` pages.
    TooManyPages,
    /// PDFium opened the file but could not read all of it.
    Unreadable,
}

impl fmt::Display for PdfError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            PdfError::LibraryUnavailable => "the PDFium library could not be loaded",
            PdfError::NotAPdf => "the file is not a valid PDF",
            PdfError::PasswordProtected => "the PDF needs a password",
            PdfError::TooManyPages => "the PDF has too many pages",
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
        let document = self.open(pdf)?;
        let pages = document.pages();
        if usize::try_from(pages.len()).is_ok_and(|count| count > MAX_PAGES) {
            return Err(PdfError::TooManyPages);
        }
        (0..pages.len())
            .map(|index| read_page(&pages.get(index)?))
            .collect::<Result<_, PdfiumError>>()
            .map_err(|_| PdfError::Unreadable)
    }

    /// Draws one page, counted from zero.
    pub fn draw(&self, pdf: &[u8], page: usize) -> Result<PageImage, PdfError> {
        let document = self.open(pdf)?;
        let index = page.try_into().map_err(|_| PdfError::Unreadable)?;
        draw_page(document.pages(), index).map_err(|_| PdfError::Unreadable)
    }

    fn open<'a>(&'a self, pdf: &'a [u8]) -> Result<PdfDocument<'a>, PdfError> {
        self.pdfium
            .load_pdf_from_byte_slice(pdf, None)
            .map_err(open_error)
    }
}

fn draw_page(pages: &PdfPages, index: PdfPageIndex) -> Result<PageImage, PdfiumError> {
    let page = pages.get(index)?;
    let (width, height) = (page.width().value, page.height().value);
    let scale = (MAX_IMAGE_WIDTH / width).min(MAX_IMAGE_HEIGHT / height);
    // A very narrow page would otherwise round to a width of zero.
    let pixels = |length: f32| (length * scale).round().max(1.0) as i32;
    let size = PdfRenderConfig::new().set_fixed_size(pixels(width), pixels(height));
    let bitmap = page.render_with_config(&size)?;
    Ok(PageImage {
        width: bitmap.width() as u32,
        height: bitmap.height() as u32,
        rgba: bitmap.as_rgba_bytes(),
    })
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
    // PDFium reports a failure as a negative count, which would otherwise look like an empty page.
    if text.len() < 0 {
        return Err(PdfiumError::PdfiumLibraryInternalError(
            PdfiumInternalError::Unknown,
        ));
    }
    let characters = text.chars();
    let mut characters = characters.iter().peekable();
    while let Some(character) = characters.next() {
        // PDFium splits a character above U+FFFF into two entries.
        let second_half = characters.next_if(|next| join_halves(&character, next).is_some());
        if let Some(second_half) = second_half {
            let value = join_halves(&character, &second_half).unwrap_or(UNKNOWN_CHARACTER);
            lines.push(value, &character)?;
            lines.widen(bounds_of(&second_half)?);
            continue;
        }

        // pdfium-render 0.9.8 returns the opposite of what this name says.
        let is_identified = character.has_unicode_map_error()?;
        let value = match character.unicode_char() {
            Some(value) if is_identified => value,
            _ => UNKNOWN_CHARACTER,
        };
        match value {
            '\r' | '\n' => lines.end_line(),
            _ if value.is_whitespace() => lines.end_token(),
            LINE_END_HYPHEN if character.is_hyphen()? => {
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

fn join_halves(first: &PdfPageTextChar, second: &PdfPageTextChar) -> Option<char> {
    let first = u16::try_from(first.unicode_value()).ok()?;
    let second = u16::try_from(second.unicode_value()).ok()?;
    let is_pair = (0xD800..0xDC00).contains(&first) && (0xDC00..0xE000).contains(&second);
    if !is_pair {
        return None;
    }
    char::decode_utf16([first, second]).next()?.ok()
}

fn bounds_of(character: &PdfPageTextChar) -> Result<Bounds, PdfiumError> {
    let area = character.loose_bounds()?;
    Ok(Bounds {
        left: area.left().value,
        bottom: area.bottom().value,
        right: area.right().value,
        top: area.top().value,
    })
}

fn is_hidden(character: &PdfPageTextChar) -> Result<bool, PdfiumError> {
    use PdfPageTextRenderMode::*;
    let (fills, strokes) = match character.render_mode()? {
        FilledUnstroked | FilledUnstrokedClipping => (true, false),
        StrokedUnfilled | StrokedUnfilledClipping => (false, true),
        FilledThenStroked | FilledThenStrokedClipping => (true, true),
        Invisible | InvisibleClipping => (false, false),
        Unknown => return Ok(true),
    };
    let fill_shows = fills && character.fill_color()?.alpha() > 0;
    let stroke_shows = strokes && character.stroke_color()?.alpha() > 0;
    Ok(!fill_shows && !stroke_shows)
}

#[derive(Default)]
struct LineBuilder {
    finished: Vec<Line>,
    tokens: Vec<Token>,
    token: Option<Token>,
}

impl LineBuilder {
    fn push(&mut self, value: char, source: &PdfPageTextChar) -> Result<(), PdfiumError> {
        let area = bounds_of(source)?;
        let hidden = is_hidden(source)?;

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
        self.widen(area);
        Ok(())
    }

    /// Extends the current token to cover `area`.
    fn widen(&mut self, area: Bounds) {
        if let Some(Token { bounds, .. }) = &mut self.token {
            bounds.left = bounds.left.min(area.left);
            bounds.bottom = bounds.bottom.min(area.bottom);
            bounds.right = bounds.right.max(area.right);
            bounds.top = bounds.top.max(area.top);
        }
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
