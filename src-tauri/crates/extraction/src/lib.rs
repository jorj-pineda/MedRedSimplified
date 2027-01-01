//! Reads text and its position from the text layer of a PDF, and draws its pages.
//!
//! These types do not implement `Debug`, so that document text cannot reach a log by accident.

mod covered;
mod damage;
mod last_page;
mod layout;
mod order;
mod removal;
mod repeats;
mod rules;
mod symbols;
mod unread;

use std::collections::HashSet;
use std::fmt;
use std::path::Path;

use covered::Source;
use layout::{Field, FieldValue, Glyph, Item, ReadLine};
use pdfium_render::prelude::*;
use rules::{Rule, Rules};
use unread::{Drawing, Letter, Shown};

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
    /// The rows of a table that the PDF draws one column at a time are not put back together. The
    /// text cannot show which cells belong together: one test with results in two units looks the
    /// same as two tests.
    pub lines: Vec<Line>,
    /// Areas that a person must read on the page itself: scans, pictures, handwriting, drawn check
    /// boxes, comments, and text that is covered, too pale, or crossed out. This is one box for the whole page
    /// if the page has no visible text, or if the app cannot check it. A blank page has none. Logos
    /// and other drawings count too. An area can miss small marks, and marks on top of text.
    pub unread: Vec<Bounds>,
    /// Rows of a form with text to the right of a filled field. The lines have another order there
    /// than the page, but nothing is missing. If a page has more than 100, this is one box around
    /// them.
    pub changed_rows: Vec<Bounds>,
}

pub struct Line {
    pub tokens: Vec<Token>,
    /// How many quarter turns to the left the text has on the drawn page, from 0 to 3. It is 0 for
    /// text that a person reads without turning the page.
    pub quarter_turns: usize,
}

impl Line {
    /// The text of the line, with one space between tokens.
    pub fn text(&self) -> String {
        let words: Vec<&str> = self.tokens.iter().map(|t| t.text.as_str()).collect();
        words.join(" ")
    }
}

/// A run of characters without spaces, copied from the PDF, with these additions:
/// - A raised fraction is written as `1/2`. Other small raised digits become `³`.
/// - Digits stacked above each other become one `UNKNOWN_CHARACTER`.
/// - A form field gives its value. A check box gives `☑` or `☐`, and a round button `◉` or `○`.
///   Their bounds are the box of the whole field.
pub struct Token {
    pub text: String,
    pub bounds: Bounds,
    /// The PDF contains this text but the page does not show it. Scans with a text layer use text
    /// without ink. This is also true if the page covers all of its text. If it covers only some
    /// words, their text is `UNKNOWN_CHARACTER` instead, so that a gap stays where they were.
    /// This does not detect text that is off the page.
    pub hidden: bool,
    /// The PDF says that every letter of this token has a bold font. False means that it is not
    /// known: some PDFs do not name their fonts, or make letters bold by drawing them twice or
    /// with an outline. The value of a form field is always false.
    pub is_bold: bool,
    /// Drawn lines may keep this token apart from the one before it on the line, as the sides of
    /// two boxes do. Then a dose may not belong to the medicine before it. PDFs do not name their
    /// boxes, so the cells of a table can also have this mark. Without it, the tokens can still
    /// belong apart. If the letters of one token stand far apart, the lines can also be inside it,
    /// so the first token of a line can have the mark. A token also has it if a gap inside is wide
    /// for one word, as in `Take10mg` or `55`, because the PDF may show `Take 10 mg` or `5 5`.
    pub may_be_apart: bool,
}

/// A box in points from the bottom-left corner of the page as `draw` shows it, after rotation and
/// cropping. Text outside the visible area has a box outside the page.
#[derive(Clone, Copy, PartialEq)]
pub struct Bounds {
    pub left: f32,
    pub bottom: f32,
    pub right: f32,
    pub top: f32,
}

impl Bounds {
    /// The box in a copy of the page where text with these turns runs from left to right.
    pub fn turned_upright(self, quarter_turns: usize) -> Bounds {
        Placement::turned(quarter_turns).area(self)
    }

    fn union(self, other: Bounds) -> Bounds {
        Bounds {
            left: self.left.min(other.left),
            bottom: self.bottom.min(other.bottom),
            right: self.right.max(other.right),
            top: self.top.max(other.top),
        }
    }
}

impl From<PdfRect> for Bounds {
    fn from(area: PdfRect) -> Self {
        Bounds {
            left: area.left().value,
            bottom: area.bottom().value,
            right: area.right().value,
            top: area.top().value,
        }
    }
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

    /// Reads every page. If one page fails, if a part of the PDF is damaged, or if the PDF names
    /// fewer pages than it has, the whole read fails.
    pub fn read(&self, pdf: &[u8]) -> Result<Vec<Page>, PdfError> {
        let document = self.open(pdf)?;
        let pages = document.pages();
        if damage::is_damaged(pdf) {
            return Err(PdfError::Unreadable);
        }
        if usize::try_from(pages.len()).is_ok_and(|count| count > MAX_PAGES) {
            return Err(PdfError::TooManyPages);
        }
        if !last_page::is_last_page_last(&self.pdfium, pdf).unwrap_or(false) {
            return Err(PdfError::Unreadable);
        }
        let mut checks_left = rules::MOST_CHECKS;
        (0..pages.len())
            .map(|index| read_page(pages, index, &mut checks_left))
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

fn read_page(
    pages: &PdfPages,
    index: PdfPageIndex,
    checks_left: &mut usize,
) -> Result<Page, PdfiumError> {
    let page = &mut pages.get(index)?;
    let (width, height) = (page.width().value, page.height().value);
    let drawn = Placement::on_drawn_page(page)?;
    let rules = rules::read_rules(page, checks_left)?;
    // This and the steps below change the copy of the page in memory.
    let drawing = Drawing::new(page, rules.as_deref());
    let rotation = page.rotation()?;
    let page_turns = match rotation {
        PdfPageRenderRotation::None => 0,
        PdfPageRenderRotation::Degrees90 => 1,
        PdfPageRenderRotation::Degrees180 => 2,
        PdfPageRenderRotation::Degrees270 => 3,
    };
    repeats::keep_repeated_text(page);
    order::number_text(page)?;
    let mut lines = Vec::new();
    let mut letters_of = Vec::new();
    let mut letters = Vec::new();
    let mut read = HashSet::new();
    // The fields go with the first text only.
    let mut changed_rows = Vec::new();
    let mut fields = Some(read_fields(page, page_turns != 0)?);
    for turns in directions(page, page_turns)? {
        // PDFium puts text in order by how the page is turned, so this turns the copy in memory
        // until the text is upright.
        page.set_rotation(match turns {
            0 => PdfPageRenderRotation::None,
            1 => PdfPageRenderRotation::Degrees90,
            2 => PdfPageRenderRotation::Degrees180,
            _ => PdfPageRenderRotation::Degrees270,
        });
        let upright = Placement::turned(turns);
        let turn = |rule: &Rule| Rule {
            from: upright.point(rule.from.0, rule.from.1),
            to: upright.point(rule.to.0, rule.to.1),
            ..*rule
        };
        let list = rules.as_ref().map(|rules| rules.iter().map(turn).collect());
        let mut items = read_items(page, turns)?;
        let stored = Placement::turned(4 - turns);
        let line_turns = (turns + 4 - page_turns) % 4;
        read.extend(items.iter().filter_map(|item| match item {
            Item::Glyph(glyph) => Some(glyph.order),
            _ => None,
        }));
        for item in &mut items {
            let Item::Glyph(glyph) = item else {
                continue;
            };
            if glyph.hidden {
                continue;
            }
            glyph.letter = Some(letters.len());
            letters.push(Letter {
                value: glyph.value,
                area: drawn.area(stored.area(glyph.area)),
                ink: drawn.area(stored.area(glyph.ink)),
                quarter_turns: line_turns,
                base: glyph.baseline - glyph.area.bottom,
                slope: glyph.slope,
                size: glyph.size,
                order: glyph.order,
            });
        }
        let mut found = read_lines(items, Rules::new(list, checks_left));
        if let Some(mut fields) = fields.take() {
            for field in &mut fields {
                field.area = field.area.map(|area| area.turned_upright(turns));
            }
            let (with_fields, rows) = layout::add_fields(found, fields);
            found = with_fields;
            changed_rows.extend(rows.iter().map(|row| drawn.area(stored.area(*row))));
        }
        for ReadLine { mut line, letters } in found {
            line.quarter_turns = line_turns;
            for token in &mut line.tokens {
                token.bounds = drawn.area(stored.area(token.bounds));
            }
            lines.push(line);
            letters_of.push(letters);
        }
    }
    let place = |rule: &Rule| Rule {
        from: drawn.point(rule.from.0, rule.from.1),
        to: drawn.point(rule.to.0, rule.to.1),
        bend: rule.bend.map(|bend| bend.map(|(x, y)| drawn.point(x, y))),
        ..*rule
    };
    let rules: Option<Vec<Rule>> = rules.map(|rules| rules.iter().map(place).collect());
    let notes = read_notes(page, page_turns != 0)
        .map(|notes| notes.iter().map(|area| drawn.area(*area)).collect());
    let unread = unread::find_unread(Shown {
        drawing,
        size: (width, height),
        lines: &lines,
        letters_of: &letters_of,
        letters: &letters,
        read: &read,
        source: Source {
            pages,
            index,
            rotation,
            drawn: &drawn,
        },
        rules,
        notes,
        checks_left,
    });
    let is_unknown = |token: &Token| token.text.chars().all(|value| value == UNKNOWN_CHARACTER);
    let covered: Vec<bool> = unread.covered.into_iter().flatten().collect();
    let tokens = lines.iter().flat_map(|line| &line.tokens);
    let shows_text = tokens
        .zip(&covered)
        .any(|(token, is_covered)| !token.hidden && !is_covered && !is_unknown(token));
    let tokens = lines.iter_mut().flat_map(|line| &mut line.tokens);
    for (token, _) in tokens.zip(covered).filter(|(_, is_covered)| *is_covered) {
        if shows_text {
            token.text = UNKNOWN_CHARACTER.to_string();
        } else {
            token.hidden = true;
        }
    }
    if changed_rows.len() > unread::MOST_AREAS {
        changed_rows = changed_rows
            .into_iter()
            .reduce(Bounds::union)
            .into_iter()
            .collect();
    }
    Ok(Page {
        width,
        height,
        lines,
        unread: unread.areas,
        changed_rows,
    })
}

fn read_lines(mut items: Vec<Item>, mut rules: Rules) -> Vec<ReadLine> {
    let mut lines = LineBuilder::default();
    let mut last: Option<Glyph> = None;
    layout::mark_close_words(&mut items);
    let items = layout::keep_raised_digits(&items);
    for item in layout::separate_sloping_rows(&items) {
        match item {
            Item::Glyph(glyph) => {
                // PDFium can join a digit to one above or below it, or to one far to its left.
                let elsewhere = last.is_some_and(|last| {
                    let area = last.area;
                    let shared = area.right.min(glyph.area.right) - area.left.max(glyph.area.left);
                    let is_stacked = shared > 0.2 * (area.right - area.left)
                        && glyph.height_above(&last).abs() > 0.3 * glyph.size;
                    let is_back = area.left - glyph.area.left > glyph.size;
                    glyph.size > 0.0 && (is_stacked || is_back)
                });
                if elsewhere {
                    lines.end_line();
                    last = None;
                }
                let is_apart = last
                    .is_some_and(|last| layout::may_be_apart(&last, &glyph, &mut rules))
                    || glyph.may_be_apart;
                last = Some(glyph);
                lines.push(glyph, is_apart);
            }
            Item::Space => lines.end_token(),
            Item::LineEnd => {
                lines.end_line();
                last = None;
            }
        }
    }
    lines.end_line();
    lines.finished
}

/// The directions of the text on the page, as quarter turns to the left before page rotation.
/// Text that a person sees upright comes first, and then the most common direction.
fn directions(page: &PdfPage, page_turns: usize) -> Result<Vec<usize>, PdfiumError> {
    let mut counts = [0; 4];
    for character in page.text()?.chars().iter() {
        if !character.unicode_char().is_some_and(char::is_whitespace) {
            counts[quarter_turns_of(&character)] += 1;
        }
    }
    // A page without text can have form fields.
    let mut found: Vec<usize> = (0..4)
        .filter(|turns| counts[*turns] > 0 || counts == [0; 4] && *turns == page_turns)
        .collect();
    found.sort_by_key(|turns| (*turns != page_turns, std::cmp::Reverse(counts[*turns])));
    Ok(found)
}

fn quarter_turns_of(character: &PdfPageTextChar) -> usize {
    let (x, y) = direction_of(character);
    match x.abs() >= y.abs() {
        true if x >= 0.0 => 0,
        true => 2,
        false if y > 0.0 => 1,
        false => 3,
    }
}

/// Where the text goes next. A negative font size turns the text around, and some PDFs use it
/// together with a turned matrix to draw upright text.
fn direction_of(character: &PdfPageTextChar) -> (f32, f32) {
    let sign = character.unscaled_font_size().value.signum();
    match character.matrix() {
        Ok(matrix) => (matrix.a() * sign, matrix.b() * sign),
        Err(_) => (1.0, 0.0),
    }
}

/// Moves positions from one way to place the page to another.
struct Placement {
    /// The place that becomes zero.
    zero: (f32, f32),
    /// How far one point to the right, and one point up, move.
    right: (f32, f32),
    up: (f32, f32),
}

impl Placement {
    /// Makes text with this many quarter turns to the left run from left to right.
    fn turned(quarter_turns: usize) -> Self {
        let (right, up) = match quarter_turns % 4 {
            0 => ((1.0, 0.0), (0.0, 1.0)),
            1 => ((0.0, -1.0), (1.0, 0.0)),
            2 => ((-1.0, 0.0), (0.0, -1.0)),
            _ => ((0.0, 1.0), (-1.0, 0.0)),
        };
        let zero = (0.0, 0.0);
        Self { zero, right, up }
    }

    /// From the positions in the PDF to the page as it is drawn. A PDF can rotate its pages, and
    /// the visible area can start anywhere.
    fn on_drawn_page(page: &PdfPage) -> Result<Self, PdfiumError> {
        /// Further away, a position is not exact enough to tell two digits apart.
        const FARTHEST: f32 = 1_000_000.0;
        const PIXELS: i32 = 1000;
        let image = PdfRenderConfig::new().set_fixed_size(PIXELS, PIXELS);
        let stored = |x: i32, y: i32| {
            let (x, y) = page.pixels_to_points(x, y, &image)?;
            Ok::<_, PdfiumError>((x.value, y.value))
        };
        let zero = stored(0, PIXELS)?;
        let (right, top) = (stored(PIXELS, PIXELS)?, stored(0, 0)?);
        // Each edge of the drawn page, divided so that its own end is at the full width or height.
        let edge = |end: (f32, f32), length: f32| {
            let (x, y) = (end.0 - zero.0, end.1 - zero.1);
            let scale = length / (x * x + y * y);
            (x * scale, y * scale)
        };
        let across = edge(right, page.width().value);
        let along = edge(top, page.height().value);
        let corners = [zero, right, top];
        let is_exact = corners.iter().all(|(x, y)| x.abs().max(y.abs()) < FARTHEST);
        let numbers = [across.0, across.1, along.0, along.1];
        if !is_exact || !numbers.iter().all(|number| number.is_finite()) {
            return Err(PdfiumError::PdfiumLibraryInternalError(
                PdfiumInternalError::PageError,
            ));
        }
        Ok(Self {
            zero,
            right: (across.0, along.0),
            up: (across.1, along.1),
        })
    }

    fn point(&self, x: f32, y: f32) -> (f32, f32) {
        let (x, y) = (x - self.zero.0, y - self.zero.1);
        let new_x = x * self.right.0 + y * self.up.0;
        (new_x, x * self.right.1 + y * self.up.1)
    }

    fn area(&self, area: Bounds) -> Bounds {
        let a = self.point(area.left, area.bottom);
        let b = self.point(area.right, area.top);
        Bounds {
            left: a.0.min(b.0),
            bottom: a.1.min(b.1),
            right: a.0.max(b.0),
            top: a.1.max(b.1),
        }
    }
}

/// Reads the text of one direction. Other text ends the line.
fn read_items(page: &PdfPage, quarter_turns: usize) -> Result<Vec<Item>, PdfiumError> {
    let upright = &Placement::turned(quarter_turns);
    let mut items = Vec::new();
    let text = page.text()?;
    // PDFium reports a failure as a negative count, which would otherwise look like an empty page.
    if text.len() < 0 {
        return Err(PdfiumError::PdfiumLibraryInternalError(
            PdfiumInternalError::Unknown,
        ));
    }
    let characters = text.chars();
    let mut characters = characters.iter().peekable();
    let has_direction = |character: &PdfPageTextChar| quarter_turns_of(character) == quarter_turns;
    while let Some(character) = characters.next() {
        // PDFium splits a character above U+FFFF into two entries.
        let second_half = characters.next_if(|next| join_halves(&character, next).is_some());
        if let Some(second_half) = second_half {
            if !has_direction(&character) {
                items.push(Item::LineEnd);
                continue;
            }
            let value = join_halves(&character, &second_half).unwrap_or(UNKNOWN_CHARACTER);
            let mut glyph = read_glyph(value, &character, upright)?;
            glyph.area = glyph.area.union(upright.area(bounds_of(&second_half)?));
            items.push(Item::Glyph(glyph));
            continue;
        }

        // pdfium-render 0.9.8 returns the opposite of what this name says.
        let is_identified = character.has_unicode_map_error()?;
        let value = match character.unicode_char() {
            Some(value @ '\u{F000}'..='\u{F0FF}') if is_identified => {
                symbols::read(value, &character.font_name()).unwrap_or(value)
            }
            Some(value) if is_identified => value,
            _ => UNKNOWN_CHARACTER,
        };
        match value {
            '\r' | '\n' => items.push(Item::LineEnd),
            _ if value.is_whitespace() => items.push(Item::Space),
            _ if !has_direction(&character) => items.push(Item::LineEnd),
            LINE_END_HYPHEN if character.is_hyphen()? => {
                items.push(Item::Glyph(read_glyph('-', &character, upright)?));
                items.push(Item::LineEnd);
            }
            _ => {
                let shown = if value.is_control() {
                    UNKNOWN_CHARACTER
                } else {
                    value
                };
                items.push(Item::Glyph(read_glyph(shown, &character, upright)?));
            }
        }
    }
    Ok(items)
}

fn read_glyph(
    value: char,
    source: &PdfPageTextChar,
    upright: &Placement,
) -> Result<Glyph, PdfiumError> {
    let (x, y) = source.origin()?;
    let origin = upright.point(x.value, y.value);
    let matrix = source.matrix()?;
    let (right, rise) = direction_of(source);
    let (right, rise) = upright.point(right, rise);
    // The height at a right angle to the line. Leaning letters are longer, but not higher, and
    // `scaled_font_size` is zero for sideways text.
    let area = matrix.a() * matrix.d() - matrix.b() * matrix.c();
    let height = area.abs() / matrix.a().hypot(matrix.b());
    let or_zero = |number: f32| if number.is_finite() { number } else { 0.0 };
    let loose = source.loose_bounds()?;
    let tight = source.tight_bounds()?;
    Ok(Glyph {
        value,
        area: upright.area(loose.into()),
        ink: upright.area(tight.into()),
        origin_x: origin.0,
        baseline: origin.1,
        slope: or_zero(rise / right),
        size: source.unscaled_font_size().value.abs() * or_zero(height),
        hidden: is_hidden(source)?,
        is_bold: is_bold(source),
        may_be_apart: false,
        // PDFium only knows the ink of a character that the PDF names in another way.
        has_width: tight != loose,
        order: order::number_of(source)?,
        letter: None,
    })
}

/// The page image shows form fields and typed notes, but PDFium leaves them out of the text.
fn read_fields(page: &PdfPage, is_turned: bool) -> Result<Vec<Field>, PdfiumError> {
    let mut fields = Vec::new();
    for annotation in page.annotations().iter() {
        if annotation.is_hidden() || annotation.is_printable_but_not_viewable() {
            continue;
        }
        let mark = |checked: Result<bool, PdfiumError>, on, off| match checked {
            Ok(checked) => FieldValue::Mark(if checked { on } else { off }),
            Err(_) => FieldValue::Unknown,
        };
        let text = |value: Option<String>| FieldValue::Text(value.unwrap_or_default());
        let value = match annotation.as_form_field() {
            Some(PdfFormField::Text(field)) if field.is_password() => FieldValue::Unknown,
            Some(PdfFormField::Text(field)) => text(field.value()),
            Some(PdfFormField::ComboBox(field)) => text(field.value()),
            Some(PdfFormField::ListBox(field)) => text(field.value()),
            Some(PdfFormField::Checkbox(field)) => mark(field.is_checked(), '☑', '☐'),
            Some(PdfFormField::RadioButton(field)) => mark(field.is_checked(), '◉', '○'),
            Some(PdfFormField::PushButton(_)) => continue,
            Some(PdfFormField::Signature(_) | PdfFormField::Unknown(_)) => FieldValue::Unknown,
            None => match annotation.annotation_type() {
                PdfPageAnnotationType::FreeText | PdfPageAnnotationType::Stamp => {
                    FieldValue::Unknown
                }
                _ => continue,
            },
        };
        // A field can stay upright when its page turns, and then it is drawn somewhere else.
        let area = if is_turned && !annotation.is_rotatable() {
            None
        } else {
            Some(annotation.bounds()?.into())
        };
        fields.push(Field { value, area });
    }
    Ok(fields)
}

/// Places where a reader program drew or wrote something on the page, such as a line through a
/// word. Fields, typed notes and stamps are part of the text already.
fn read_notes(page: &PdfPage, is_turned: bool) -> Result<Vec<Bounds>, PdfiumError> {
    use PdfPageAnnotationType::*;
    let mut notes = Vec::new();
    for annotation in page.annotations().iter() {
        let has_comment = annotation.contents().is_some_and(|text| !text.is_empty());
        let is_known = match annotation.annotation_type() {
            Link | Popup | Widget | FreeText | Stamp => true,
            Highlight | Underline => !has_comment,
            _ => false,
        };
        if is_known || annotation.is_hidden() || annotation.is_printable_but_not_viewable() {
            continue;
        }
        // A note can stay upright when its page turns, and then it is drawn somewhere else.
        if is_turned && !annotation.is_rotatable() {
            return Err(PdfiumError::PdfiumLibraryInternalError(
                PdfiumInternalError::Unknown,
            ));
        }
        notes.push(annotation.bounds()?.into());
    }
    Ok(notes)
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
    Ok(character.loose_bounds()?.into())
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

/// The weight that PDFium reports is not used, because it is 0 for the fonts that every PDF reader
/// has, such as Helvetica-Bold.
fn is_bold(character: &PdfPageTextChar) -> bool {
    let name = character.font_name().to_lowercase();
    // A PDF that holds only some letters of a font puts six random letters and a plus before the name.
    let name = name.rsplit('+').next().unwrap_or_default();
    // A family can have such a word in its name, but the style comes last.
    let style = name.rsplit(['-', ',', ' ']).next().unwrap_or_default();
    character.font_is_bold_reenforced()
        || name.contains("bold")
        || (style.len() < name.len()
            && ["black", "blk", "heavy", "demi", "bd"]
                .iter()
                .any(|bold| style.starts_with(bold)))
}

#[derive(Default)]
struct LineBuilder {
    finished: Vec<ReadLine>,
    tokens: Vec<(Token, Vec<usize>)>,
    token: Option<(Token, Vec<usize>)>,
}

impl LineBuilder {
    fn push(&mut self, glyph: Glyph, may_be_apart: bool) {
        // Hidden and visible text never share a token.
        if self
            .token
            .as_ref()
            .is_some_and(|(token, _)| token.hidden != glyph.hidden)
        {
            self.end_token();
        }
        let new = || Token {
            text: String::new(),
            bounds: glyph.area,
            hidden: glyph.hidden,
            is_bold: true,
            may_be_apart: false,
        };
        let (token, letters) = self.token.get_or_insert_with(|| (new(), Vec::new()));
        letters.extend(glyph.letter);
        token.is_bold &= glyph.is_bold;
        token.may_be_apart |= may_be_apart;
        token.text.push(glyph.value);
        token.bounds = token.bounds.union(glyph.area);
    }

    fn end_token(&mut self) {
        self.tokens.extend(self.token.take());
    }

    fn end_line(&mut self) {
        self.end_token();
        if !self.tokens.is_empty() {
            let (tokens, letters) = std::mem::take(&mut self.tokens).into_iter().unzip();
            let line = Line {
                tokens,
                quarter_turns: 0,
            };
            self.finished.push(ReadLine { line, letters });
        }
    }
}
