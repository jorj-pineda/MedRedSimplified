//! Keeps text that repeats the text near it.
//!
//! Some PDFs draw a word twice, almost in the same place, to make it bold. PDFium reads such text
//! once. But on a tight or slightly crooked page, it also takes a line for a second copy of the
//! same line above it. Two medicines with the same directions would then show only one of them.
//!
//! PDFium only leaves out text that has exactly the font size of the text it repeats. So this
//! changes the size of a repeat by less than a millionth in the copy in memory. Nothing moves.

use std::collections::VecDeque;

use pdfium_render::prelude::*;

/// PDFium compares text with the five pieces before it.
pub const NEIGHBORS: usize = 5;

/// Two copies closer than this are one bold text or its shadow, compared with the text size.
const SAME_PLACE: f32 = 0.5;

/// A piece of text, in the space of the group that holds it.
pub struct Piece {
    matrix: PdfMatrix,
    /// The font size in the PDF.
    size: f32,
    /// The font size that PDFium compares.
    compared_size: f32,
}

impl Piece {
    pub fn of(text: &PdfPageTextObject) -> Option<Self> {
        let size = text.unscaled_font_size().value;
        Some(Self {
            matrix: text.matrix().ok()?,
            size,
            compared_size: size,
        })
    }

    /// How far this is from a copy that makes one bold text with it, compared with the text size.
    pub fn distance_as_copy(&self, other: &Piece) -> Option<f32> {
        if self.size != other.size {
            return None;
        }
        // Measure along the line and across it, however the text is turned.
        let m = &self.matrix;
        let (x, y) = (other.matrix.e() - m.e(), other.matrix.f() - m.f());
        let length_scale = m.a().hypot(m.b());
        let height_scale = (m.a() * m.d() - m.b() * m.c()).abs() / length_scale;
        // In narrow letters, the same shadow is wider compared with a letter.
        let along = (x * m.a() + y * m.b()) / length_scale / length_scale.max(height_scale);
        let across = (y * m.a() - x * m.b()) / length_scale / height_scale;
        let limit = SAME_PLACE * self.size.abs();
        (along.abs() <= limit && across.abs() <= limit).then_some(along.hypot(across))
    }
}

/// Makes PDFium read each line that repeats another one. Call this before reading the text.
pub fn keep_repeated_text(page: &mut PdfPage) {
    // The changes stay in memory.
    page.set_content_regeneration_strategy(PdfPageContentRegenerationStrategy::Manual);
    keep_in(page.objects().iter());
}

fn keep_in(objects: PdfPageObjectsIterator) {
    let mut before: VecDeque<Piece> = VecDeque::new();
    for object in objects {
        if let Some(group) = object.as_x_object_form_object() {
            keep_in(group.iter());
            continue;
        }
        let Some(text) = object.as_text_object() else {
            continue;
        };
        let Some(mut piece) = Piece::of(text) else {
            continue;
        };
        let copy = before
            .iter()
            .filter_map(|other| Some((piece.distance_as_copy(other)?, other.compared_size)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let size = match copy {
            // PDFium compares the letters, and leaves this out if they are the same.
            Some((_, size)) => size,
            None => {
                let mut size = piece.size;
                // After the largest number comes infinity, which has no next number.
                while size.is_finite() && before.iter().any(|other| other.compared_size == size) {
                    size = size.next_up();
                }
                size
            }
        };
        // PDFium refuses to set a negative size. Such text stays as it is.
        if size != piece.size && text.set_unscaled_font_size(PdfPoints::new(size)).is_ok() {
            piece.compared_size = size;
        }
        if before.len() == NEIGHBORS {
            before.pop_front();
        }
        before.push_back(piece);
    }
}
