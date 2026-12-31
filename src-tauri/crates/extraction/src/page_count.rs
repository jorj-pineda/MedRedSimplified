//! Finds pages that a PDF has but does not count. PDFium believes the number of pages in the file,
//! and leaves out the pages after it without an error.

use pdfium_render::prelude::*;

/// How many pages the lists of pages name, whatever number the file gives. This holds a copy of the
/// file in memory until it is done.
pub fn count_listed_pages(pdfium: &Pdfium, document: &PdfDocument) -> Result<usize, PdfiumError> {
    // Many PDFs pack their list of pages. The copy that PDFium writes never does.
    let mut copy = document.save_to_bytes()?;
    remove_counts(&mut copy);
    // Without a number, PDFium counts the pages.
    let document = pdfium.load_pdf_from_byte_vec(copy, None)?;
    Ok(document.pages().len().max(0) as usize)
}

/// Writes zeros over every `/Count`. The length stays the same, because a PDF names the place of each
/// of its objects.
fn remove_counts(pdf: &mut [u8]) {
    const NAME: &[u8] = b"/Count";
    let mut at = 0;
    while at + NAME.len() <= pdf.len() {
        if !pdf[at..].starts_with(NAME) {
            at += 1;
            continue;
        }
        at += NAME.len();
        while pdf.get(at).is_some_and(u8::is_ascii_whitespace) {
            at += 1;
        }
        while pdf.get(at).is_some_and(u8::is_ascii_digit) {
            pdf[at] = b'0';
            at += 1;
        }
    }
}
