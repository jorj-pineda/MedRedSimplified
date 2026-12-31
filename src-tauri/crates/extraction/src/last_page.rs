//! Finds pages that a PDF has but does not count. PDFium believes the number of pages in the file,
//! and leaves out the pages after it without an error.

use pdfium_render::prelude::*;

/// The width and height of the mark, in points. No paper has this size.
const MARK: (f32, f32) = (123.25, 321.75);

/// Whether the last page that PDFium gives is also the last page in the file. This holds a copy of
/// the file in memory until it is done.
pub fn is_last_page_last(pdfium: &Pdfium, pdf: &[u8]) -> Result<bool, PdfiumError> {
    // The new page goes to the end of the list of pages. PDFium finds it by its place in that list
    // only after it opens the file again. If the list has more pages, one of them comes first.
    let mut document = pdfium.load_pdf_from_byte_slice(pdf, None)?;
    let count = document.pages().len();
    let size = PdfPagePaperSize::Custom(PdfPoints::new(MARK.0), PdfPoints::new(MARK.1));
    document.pages_mut().create_page_at_end(size)?;
    let copy = document.save_to_bytes()?;
    drop(document);

    let document = pdfium.load_pdf_from_byte_vec(copy, None)?;
    let Ok(next) = document.pages().get(count) else {
        return Ok(false);
    };
    // A list of pages can give its pages a margin or a turn. It cannot change the paper of the new
    // page, which has its own.
    let paper = next.boundaries().media()?.bounds;
    let is_near = |length: PdfPoints, mark: f32| (length.value - mark).abs() < 0.01;
    Ok(is_near(paper.width(), MARK.0) && is_near(paper.height(), MARK.1))
}
