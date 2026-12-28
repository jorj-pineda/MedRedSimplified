//! Messages between the app and the worker: one kind byte, a four-byte length, then the payload.
//! All numbers are little-endian.
//!
//! The app must not trust a response, because a harmful PDF could take over the worker.

use std::io::{self, ErrorKind, Read, Write};
use std::ops::RangeInclusive;

use extraction::{Bounds, Line, Page, PageImage, PdfError, Token};

/// The app refuses larger files before it starts a worker.
pub const MAX_REQUEST: u32 = 100 * 1024 * 1024;
const MAX_IMAGE_WIDTH: u32 = 1600;
const MAX_IMAGE_HEIGHT: u32 = 2400;
const MAX_IMAGE: u32 = 8 + MAX_IMAGE_WIDTH * MAX_IMAGE_HEIGHT * 4;

/// Limits for a whole document. The README compares them with 200 dense pages.
pub const MAX_LINES: usize = 100_000;
pub const MAX_TOKENS: usize = 1_000_000;
pub const MAX_TEXT_BYTES: usize = 8 * 1024 * 1024;
/// The reader returns at most 100 unread areas and 100 changed rows for each page.
pub const MAX_UNREAD: usize = extraction::MAX_PAGES * 100;
pub const MAX_CHANGED_ROWS: usize = extraction::MAX_PAGES * 100;
/// The size of an answer that reaches every limit above.
const MAX_PAGES_ANSWER: u32 = (4
    + extraction::MAX_PAGES * 20
    + MAX_LINES * 5
    + MAX_TOKENS * 21
    + MAX_TEXT_BYTES
    + (MAX_UNREAD + MAX_CHANGED_ROWS) * 16) as u32;

/// The largest page in the PDF 1.7 standard, in points. This is 200 inches.
const MAX_PAGE_SIZE: f32 = 14_400.0;
/// Text can lie outside its page, but not this far. The reader puts a form field with an unknown
/// place at about -10 million.
const MAX_COORDINATE: f32 = 16_000_000.0;

pub enum Request {
    /// Keeps the PDF in the worker and reads all its pages.
    Open(Vec<u8>),
    /// Draws one page of the open PDF, counted from zero.
    Draw(u32),
}

pub enum Response {
    /// The sandbox works, so the app may send a document.
    Ready,
    SandboxFailed,
    Pages(Vec<Page>),
    Image(PageImage),
    Failed(PdfError),
}

#[derive(Debug)]
pub struct Malformed;

impl Request {
    pub fn write(&self, output: &mut impl Write) -> io::Result<()> {
        match self {
            Request::Open(pdf) => write_frame(output, 1, pdf),
            Request::Draw(page) => write_frame(output, 2, &page.to_le_bytes()),
        }
    }

    /// Returns nothing when the app has closed the pipe.
    pub fn read(input: &mut impl Read) -> io::Result<Option<Self>> {
        let Some((kind, payload)) = read_frame(input, max_request)? else {
            return Ok(None);
        };
        let request = match kind {
            1 => Request::Open(payload),
            2 => Request::Draw(Fields(&payload).last_u32().map_err(invalid)?),
            _ => return Err(invalid(Malformed)),
        };
        Ok(Some(request))
    }
}

impl Response {
    pub fn write(&self, output: &mut impl Write) -> io::Result<()> {
        match self {
            Response::Ready => write_frame(output, 1, &[]),
            Response::SandboxFailed => write_frame(output, 2, &[]),
            Response::Pages(pages) => write_frame(output, 3, &encode_pages(pages)),
            Response::Image(image) => {
                let mut payload = Vec::with_capacity(image.rgba.len() + 8);
                payload.extend(image.width.to_le_bytes());
                payload.extend(image.height.to_le_bytes());
                payload.extend(&image.rgba);
                write_frame(output, 4, &payload)
            }
            Response::Failed(error) => write_frame(output, 5, &[error_code(error)]),
        }
    }

    /// Returns nothing when the worker has stopped.
    pub fn read(input: &mut impl Read) -> io::Result<Option<Self>> {
        let Some((kind, payload)) = read_frame(input, max_response)? else {
            return Ok(None);
        };
        decode_response(kind, &payload).map(Some).map_err(invalid)
    }
}

/// The longest payload of each kind. A kind that does not exist has no payload.
fn max_request(kind: u8) -> u32 {
    match kind {
        1 => MAX_REQUEST,
        2 => 4,
        _ => 0,
    }
}

fn max_response(kind: u8) -> u32 {
    match kind {
        3 => MAX_PAGES_ANSWER,
        4 => MAX_IMAGE,
        5 => 1,
        _ => 0,
    }
}

fn decode_response(kind: u8, payload: &[u8]) -> Result<Response, Malformed> {
    match (kind, payload) {
        (1, []) => Ok(Response::Ready),
        (2, []) => Ok(Response::SandboxFailed),
        (3, _) => decode_pages(payload).map(Response::Pages),
        (4, _) => decode_image(payload).map(Response::Image),
        (5, [code]) => error_from_code(*code).map(Response::Failed),
        _ => Err(Malformed),
    }
}

pub(crate) fn invalid(_: Malformed) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "malformed message")
}

pub(crate) fn write_frame(output: &mut impl Write, kind: u8, payload: &[u8]) -> io::Result<()> {
    let length = u32::try_from(payload.len()).map_err(|_| invalid(Malformed))?;
    output.write_all(&[kind])?;
    output.write_all(&length.to_le_bytes())?;
    output.write_all(payload)?;
    output.flush()
}

pub(crate) fn read_frame(
    input: &mut impl Read,
    limit: impl Fn(u8) -> u32,
) -> io::Result<Option<(u8, Vec<u8>)>> {
    let mut kind = [0];
    loop {
        match input.read(&mut kind) {
            Ok(0) => return Ok(None),
            Ok(_) => break,
            // A signal arrived. The other calls below try again by themselves.
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    let mut length = [0; 4];
    input.read_exact(&mut length)?;
    let length = u32::from_le_bytes(length);
    if length > limit(kind[0]) {
        return Err(invalid(Malformed));
    }
    // The limit is small enough to reserve all of it, also for a false length. If this grew as bytes
    // arrive, macOS would keep up to 16 MB for each page that the app draws.
    let mut payload = Vec::new();
    payload.try_reserve_exact(length as usize)?;
    input.take(length.into()).read_to_end(&mut payload)?;
    if payload.len() != length as usize {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(Some((kind[0], payload)))
}

fn encode_pages(pages: &[Page]) -> Vec<u8> {
    let mut out = Vec::new();
    push_length(&mut out, pages.len());
    for page in pages {
        push_floats(&mut out, &[page.width, page.height]);
        push_length(&mut out, page.lines.len());
        for line in &page.lines {
            out.push(line.quarter_turns as u8);
            push_length(&mut out, line.tokens.len());
            for token in &line.tokens {
                push_bounds(&mut out, token.bounds);
                let marks = [token.hidden, token.is_bold, token.may_be_apart];
                out.push(
                    (0..)
                        .zip(marks)
                        .map(|(bit, mark)| u8::from(mark) << bit)
                        .sum(),
                );
                push_length(&mut out, token.text.len());
                out.extend(token.text.as_bytes());
            }
        }
        for areas in [&page.unread, &page.changed_rows] {
            push_length(&mut out, areas.len());
            for area in areas {
                push_bounds(&mut out, *area);
            }
        }
    }
    out
}

/// A length that does not fit would need a message above the size limit, which `write_frame`
/// refuses, so cutting it here cannot reach the app.
fn push_length(out: &mut Vec<u8>, length: usize) {
    out.extend((length as u32).to_le_bytes());
}

fn push_floats(out: &mut Vec<u8>, values: &[f32]) {
    for value in values {
        out.extend(value.to_le_bytes());
    }
}

fn push_bounds(out: &mut Vec<u8>, bounds: Bounds) {
    push_floats(out, &[bounds.left, bounds.bottom, bounds.right, bounds.top]);
}

/// Checks every count against what is left of its limit before it reserves memory.
fn decode_pages(payload: &[u8]) -> Result<Vec<Page>, Malformed> {
    let mut fields = Fields(payload);
    let mut pages_left = extraction::MAX_PAGES;
    let mut lines_left = MAX_LINES;
    let mut tokens_left = MAX_TOKENS;
    let mut text_left = MAX_TEXT_BYTES;
    let mut unread_left = MAX_UNREAD;
    let mut changed_rows_left = MAX_CHANGED_ROWS;

    let page_count = fields.count(&mut pages_left)?;
    let mut pages = Vec::with_capacity(page_count);
    for _ in 0..page_count {
        let (width, height) = (fields.page_size()?, fields.page_size()?);
        let line_count = fields.count(&mut lines_left)?;
        let mut lines = Vec::with_capacity(line_count);
        for _ in 0..line_count {
            let quarter_turns = match fields.byte()? {
                turns @ 0..=3 => turns.into(),
                _ => return Err(Malformed),
            };
            let token_count = fields.count(&mut tokens_left)?;
            let mut tokens = Vec::with_capacity(token_count);
            for _ in 0..token_count {
                tokens.push(fields.token(&mut text_left)?);
            }
            lines.push(Line {
                tokens,
                quarter_turns,
            });
        }
        let mut areas = |left: &mut usize| -> Result<Vec<Bounds>, Malformed> {
            let count = fields.count(left)?;
            (0..count).map(|_| fields.bounds()).collect()
        };
        let unread = areas(&mut unread_left)?;
        let changed_rows = areas(&mut changed_rows_left)?;
        pages.push(Page {
            width,
            height,
            lines,
            unread,
            changed_rows,
        });
    }
    if !fields.0.is_empty() {
        return Err(Malformed);
    }
    Ok(pages)
}

fn decode_image(payload: &[u8]) -> Result<PageImage, Malformed> {
    let mut fields = Fields(payload);
    let (width, height) = (fields.u32()?, fields.u32()?);
    let sizes_fit =
        (1..=MAX_IMAGE_WIDTH).contains(&width) && (1..=MAX_IMAGE_HEIGHT).contains(&height);
    if !sizes_fit || fields.0.len() != width as usize * height as usize * 4 {
        return Err(Malformed);
    }
    Ok(PageImage {
        width,
        height,
        rgba: fields.0.to_vec(),
    })
}

/// The part of a message that is not decoded yet.
struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8], Malformed> {
        let (taken, rest) = self.0.split_at_checked(length).ok_or(Malformed)?;
        self.0 = rest;
        Ok(taken)
    }

    fn u32(&mut self) -> Result<u32, Malformed> {
        let bytes = self.take(4)?.try_into().map_err(|_| Malformed)?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn last_u32(&mut self) -> Result<u32, Malformed> {
        let value = self.u32()?;
        if self.0.is_empty() {
            Ok(value)
        } else {
            Err(Malformed)
        }
    }

    /// Reads how many things follow, and takes them off what is left of their limit.
    fn count(&mut self, left: &mut usize) -> Result<usize, Malformed> {
        let count = self.u32()? as usize;
        *left = left.checked_sub(count).ok_or(Malformed)?;
        Ok(count)
    }

    /// Refuses infinity and NaN too, because they fit in no range.
    fn f32(&mut self, range: RangeInclusive<f32>) -> Result<f32, Malformed> {
        let value = f32::from_bits(self.u32()?);
        if range.contains(&value) {
            Ok(value)
        } else {
            Err(Malformed)
        }
    }

    fn page_size(&mut self) -> Result<f32, Malformed> {
        self.f32(f32::MIN_POSITIVE..=MAX_PAGE_SIZE)
    }

    fn coordinate(&mut self) -> Result<f32, Malformed> {
        self.f32(-MAX_COORDINATE..=MAX_COORDINATE)
    }

    fn byte(&mut self) -> Result<u8, Malformed> {
        Ok(self.take(1)?[0])
    }

    fn bounds(&mut self) -> Result<Bounds, Malformed> {
        let bounds = Bounds {
            left: self.coordinate()?,
            bottom: self.coordinate()?,
            right: self.coordinate()?,
            top: self.coordinate()?,
        };
        if bounds.left > bounds.right || bounds.bottom > bounds.top {
            return Err(Malformed);
        }
        Ok(bounds)
    }

    fn token(&mut self, text_left: &mut usize) -> Result<Token, Malformed> {
        let bounds = self.bounds()?;
        let marks = self.byte()?;
        if marks > 0b111 {
            return Err(Malformed);
        }
        let length = self.count(text_left)?;
        let text = std::str::from_utf8(self.take(length)?).map_err(|_| Malformed)?;
        // The reader replaces control characters, so none can come from an honest worker.
        if text.chars().any(char::is_control) {
            return Err(Malformed);
        }
        Ok(Token {
            text: text.to_string(),
            bounds,
            hidden: marks & 0b001 != 0,
            is_bold: marks & 0b010 != 0,
            may_be_apart: marks & 0b100 != 0,
        })
    }
}

fn error_code(error: &PdfError) -> u8 {
    match error {
        PdfError::LibraryUnavailable => 1,
        PdfError::NotAPdf => 2,
        PdfError::PasswordProtected => 3,
        PdfError::TooManyPages => 4,
        PdfError::Unreadable => 5,
    }
}

fn error_from_code(code: u8) -> Result<PdfError, Malformed> {
    match code {
        1 => Ok(PdfError::LibraryUnavailable),
        2 => Ok(PdfError::NotAPdf),
        3 => Ok(PdfError::PasswordProtected),
        4 => Ok(PdfError::TooManyPages),
        5 => Ok(PdfError::Unreadable),
        _ => Err(Malformed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refuses(kind: u8, payload: &[u8]) -> bool {
        let mut bytes = Vec::new();
        write_frame(&mut bytes, kind, payload).unwrap();
        Response::read(&mut bytes.as_slice()).is_err()
    }

    #[test]
    fn refuses_malformed_responses() {
        assert!(refuses(9, &[]), "unknown kind");
        assert!(refuses(1, &[0]), "extra byte");
        assert!(refuses(5, &[99]), "unknown error");
        assert!(refuses(3, &u32::MAX.to_le_bytes()), "missing pages");

        let mut not_a_number = 1u32.to_le_bytes().to_vec();
        push_floats(&mut not_a_number, &[f32::NAN, 1.0]);
        push_length(&mut not_a_number, 0);
        assert!(refuses(3, &not_a_number));

        let image = |width: u32, height: u32, bytes: usize| {
            let mut payload = width.to_le_bytes().to_vec();
            payload.extend(height.to_le_bytes());
            payload.resize(8 + bytes, 0);
            payload
        };
        assert!(!refuses(4, &image(1, 1, 4)));
        assert!(refuses(4, &image(1, 2, 4)), "too few pixels");
        assert!(refuses(4, &image(0x8000_0000, 2, 0)), "size overflows");

        let largest = image(MAX_IMAGE_WIDTH, MAX_IMAGE_HEIGHT, MAX_IMAGE as usize - 8);
        assert!(!refuses(4, &largest));

        let too_long = [&[3][..], &u32::MAX.to_le_bytes()].concat();
        assert!(Response::read(&mut too_long.as_slice()).is_err());
        let cut_short = [&[3][..], &8u32.to_le_bytes(), &[0; 3]].concat();
        assert!(Response::read(&mut cut_short.as_slice()).is_err());
    }
    /// Fails the test if anything reads past the header of a message.
    struct OnlyHeader<'a>(&'a [u8]);

    impl Read for OnlyHeader<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            assert!(!self.0.is_empty(), "read a payload that is too long");
            self.0.read(buffer)
        }
    }

    #[test]
    fn refuses_a_long_answer_before_reading_it() {
        let limits = [
            (1, 0),
            (2, 0),
            (3, MAX_PAGES_ANSWER),
            (4, MAX_IMAGE),
            (5, 1),
            (9, 0),
        ];
        for (kind, limit) in limits {
            let header = [&[kind][..], &(limit + 1).to_le_bytes()].concat();
            let error = Response::read(&mut OnlyHeader(&header)).err().unwrap();
            assert_eq!(error.kind(), ErrorKind::InvalidData, "kind {kind}");
        }
    }

    /// One page, with one line for each list of tokens.
    fn page(size: [f32; 2], lines: &[&[(&str, [f32; 4])]]) -> Vec<u8> {
        let token = |(text, b): &(&str, [f32; 4])| Token {
            text: text.to_string(),
            bounds: Bounds {
                left: b[0],
                bottom: b[1],
                right: b[2],
                top: b[3],
            },
            hidden: false,
            is_bold: false,
            may_be_apart: false,
        };
        let lines = lines.iter().map(|tokens| Line {
            tokens: tokens.iter().map(token).collect(),
            quarter_turns: 0,
        });
        encode_pages(&[Page {
            width: size[0],
            height: size[1],
            lines: lines.collect(),
            unread: Vec::new(),
            changed_rows: Vec::new(),
        }])
    }

    #[test]
    fn refuses_sizes_and_boxes_that_make_no_sense() {
        const BOX: [f32; 4] = [10.0, 10.0, 20.0, 20.0];
        let letter = [612.0, 792.0];
        assert!(!refuses(3, &page(letter, &[&[("5", BOX)]])));
        assert!(!refuses(3, &page([14_400.0, 1.0], &[])));
        for size in [
            [0.0, 792.0],
            [612.0, 0.0],
            [-612.0, 792.0],
            [612.0, 14_401.0],
            [f32::INFINITY, 792.0],
            [612.0, f32::NAN],
        ] {
            assert!(refuses(3, &page(size, &[])), "page {size:?}");
        }
        // Off the page, and a character without a width.
        for bounds in [[-50.0, -50.0, -40.0, -40.0], [10.0, 10.0, 10.0, 10.0]] {
            assert!(!refuses(3, &page(letter, &[&[("5", bounds)]])));
        }
        for bounds in [
            [20.0, 10.0, 10.0, 20.0],
            [10.0, 20.0, 20.0, 10.0],
            [-1.7e7, 10.0, 20.0, 20.0],
            [10.0, 10.0, 1.7e7, 20.0],
            [10.0, 10.0, 20.0, f32::NAN],
        ] {
            assert!(refuses(3, &page(letter, &[&[("5", bounds)]])), "{bounds:?}");
        }
    }

    #[test]
    fn refuses_control_characters() {
        let text = |text: &str| page([612.0, 792.0], &[&[(text, [0.0; 4])]]);
        for good in ["5\u{FFFD}mg", "d\u{ed}as", "\u{4e2d}", "38\u{b0}"] {
            assert!(!refuses(3, &text(good)), "{good}");
        }
        for bad in ["\0", "a\u{1b}[31m", "a\nb", "\u{7f}", "\u{85}"] {
            assert!(refuses(3, &text(bad)), "{bad:?}");
        }
    }

    #[test]
    fn limits_a_whole_document() {
        let empty_lines = |count: usize| {
            let mut payload = page([612.0, 792.0], &[]);
            payload.truncate(12);
            push_length(&mut payload, count);
            payload.resize(payload.len() + count * 5, 0);
            // No unread areas and no changed rows.
            push_length(&mut payload, 0);
            push_length(&mut payload, 0);
            payload
        };
        assert!(!refuses(3, &empty_lines(MAX_LINES)));
        assert!(refuses(3, &empty_lines(MAX_LINES + 1)));

        // Two lines, so that this fails if each line has its own limit.
        let tokens = |count: usize| {
            let line = vec![("", [0.0; 4]); count / 2];
            page([612.0, 792.0], &[&line, &line])
        };
        assert!(!refuses(3, &tokens(MAX_TOKENS)));
        assert!(refuses(3, &tokens(MAX_TOKENS + 2)));

        let text = |count: usize| {
            let word = "a".repeat(count / 2);
            page([612.0, 792.0], &[&[(&word, [0.0; 4]), (&word, [0.0; 4])]])
        };
        assert!(!refuses(3, &text(MAX_TEXT_BYTES)));
        assert!(refuses(3, &text(MAX_TEXT_BYTES + 2)));

        let areas = |unread: usize, changed_rows: usize| {
            let mut payload = page([612.0, 792.0], &[]);
            payload.truncate(16);
            for count in [unread, changed_rows] {
                push_length(&mut payload, count);
                payload.resize(payload.len() + count * 16, 0);
            }
            payload
        };
        assert!(!refuses(3, &areas(MAX_UNREAD, MAX_CHANGED_ROWS)));
        assert!(refuses(3, &areas(MAX_UNREAD + 1, 0)));
        assert!(refuses(3, &areas(0, MAX_CHANGED_ROWS + 1)));

        let pages = |count: usize| {
            let mut payload = Vec::new();
            push_length(&mut payload, count);
            for _ in 0..count {
                payload.extend(&page([612.0, 792.0], &[])[4..]);
            }
            payload
        };
        assert!(!refuses(3, &pages(extraction::MAX_PAGES)));
        assert!(refuses(3, &pages(extraction::MAX_PAGES + 1)));
    }

    #[test]
    fn keeps_every_mark_and_refuses_unknown_ones() {
        let bounds = |left: f32| Bounds {
            left,
            bottom: 1.0,
            right: 9.0,
            top: 2.0,
        };
        for number in 0..8_u8 {
            let has = |bit: u8| number >> bit & 1 == 1;
            let token = Token {
                text: "5".to_string(),
                bounds: bounds(3.0),
                hidden: has(0),
                is_bold: has(1),
                may_be_apart: has(2),
            };
            let quarter_turns = usize::from(number % 4);
            let payload = encode_pages(&[Page {
                width: 612.0,
                height: 792.0,
                lines: vec![Line {
                    tokens: vec![token],
                    quarter_turns,
                }],
                unread: vec![bounds(4.0), bounds(5.0)],
                changed_rows: vec![bounds(6.0)],
            }]);
            let page = &decode_pages(&payload).unwrap()[0];
            let (line, token) = (&page.lines[0], &page.lines[0].tokens[0]);
            assert_eq!(line.quarter_turns, quarter_turns);
            let marks = [token.hidden, token.is_bold, token.may_be_apart];
            assert_eq!(marks, [has(0), has(1), has(2)]);
            let lefts = |areas: &[Bounds]| areas.iter().map(|area| area.left).collect::<Vec<_>>();
            assert_eq!(lefts(&page.unread), [4.0, 5.0]);
            assert_eq!(lefts(&page.changed_rows), [6.0]);

            // The turns of the line come after the page size and the number of lines.
            let turns = 4 + 8 + 4;
            let marks = turns + 1 + 4 + 16;
            for (place, wrong) in [(turns, 4), (marks, 8)] {
                let mut payload = payload.clone();
                payload[place] = wrong;
                assert!(refuses(3, &payload));
            }
            // A changed row and an unread area that are inside out.
            let changed_row = payload.len() - 16;
            for place in [changed_row, changed_row - 4 - 16] {
                let mut payload = payload.clone();
                payload[place..place + 4].copy_from_slice(&10_f32.to_le_bytes());
                assert!(refuses(3, &payload));
            }
        }
    }

    /// Reports a signal before every read.
    struct Interrupted<'a>(&'a [u8], bool);

    impl Read for Interrupted<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            self.1 = !self.1;
            if self.1 {
                return Err(ErrorKind::Interrupted.into());
            }
            self.0.read(buffer)
        }
    }

    /// Pipes give a few bytes at a time. macOS does not use the memory of a growing buffer again.
    #[test]
    fn reads_an_answer_into_one_piece_of_memory() {
        let mut frame = Vec::new();
        write_frame(&mut frame, 4, &[7; 100_000]).unwrap();
        let mut pipe = Interrupted(&frame, false);
        let (_, payload) = read_frame(&mut pipe, max_response).unwrap().unwrap();
        assert_eq!(payload, [7; 100_000]);
        assert_eq!(payload.capacity(), payload.len());
    }

    #[test]
    fn reads_again_after_a_signal() {
        let ready = [1, 0, 0, 0, 0];
        let result = Response::read(&mut Interrupted(&ready, false));
        assert!(matches!(result, Ok(Some(Response::Ready))));
        assert!(matches!(
            Response::read(&mut Interrupted(&[], false)),
            Ok(None)
        ));
    }
}
