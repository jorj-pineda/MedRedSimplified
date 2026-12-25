//! Finds out in which order the PDF draws its text.
//!
//! PDFium sorts text by its position and does not say which piece came first. So this numbers the
//! pieces in the copy in memory. The number is the width of the line around the letters, which has
//! no effect on the text or its position. The app draws the page from another copy.

use pdfium_render::prelude::*;

/// Numbers each piece of text. Call this before reading the text.
pub fn number_text(page: &mut PdfPage) -> Result<(), PdfiumError> {
    // The changes stay in memory.
    page.set_content_regeneration_strategy(PdfPageContentRegenerationStrategy::Manual);
    number_in(page.objects().iter(), &mut 0)
}

fn number_in(objects: PdfPageObjectsIterator, next: &mut u32) -> Result<(), PdfiumError> {
    for mut object in objects {
        if let Some(group) = object.as_x_object_form_object() {
            number_in(group.iter(), next)?;
        } else if object.as_text_object().is_some() {
            // A 32-bit float holds each whole number up to 16 million exactly.
            object.set_stroke_width(PdfPoints::new(*next as f32))?;
            *next += 1;
        }
    }
    Ok(())
}

pub fn number_of(character: &PdfPageTextChar) -> Result<u32, PdfiumError> {
    Ok(character.text_object()?.stroke_width()?.value as u32)
}
