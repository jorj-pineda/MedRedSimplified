//! Opens one document at a time and keeps it in memory.
//!
//! The interface receives text and page images. It never receives a file path or sends one.
//! These types do not implement `Debug`, so that document text cannot reach a log by accident.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use extraction::{Page, PageImage, PdfError, PdfReader};
use serde::Serialize;
use tauri::ipc::Response;
use tauri::{State, WebviewWindow};

const MAX_FILE_BYTES: u64 = 100 * 1024 * 1024;

/// The interface has a message for each of these in `src/strings.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OpenError {
    MoreThanOneFile,
    CannotReadFile,
    FileTooLarge,
    TooManyPages,
    NotAPdf,
    PasswordProtected,
    Unreadable,
    ReaderUnavailable,
}

impl From<PdfError> for OpenError {
    fn from(error: PdfError) -> Self {
        match error {
            PdfError::LibraryUnavailable => OpenError::ReaderUnavailable,
            PdfError::NotAPdf => OpenError::NotAPdf,
            PdfError::PasswordProtected => OpenError::PasswordProtected,
            PdfError::TooManyPages => OpenError::TooManyPages,
            PdfError::Unreadable => OpenError::Unreadable,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentView {
    id: u32,
    name: String,
    pages: Vec<PageView>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PageView {
    /// Only text that the page shows.
    lines: Vec<String>,
    /// The PDF contains text that the page does not show, and `lines` leaves it out.
    has_hidden_text: bool,
}

impl From<Page> for PageView {
    fn from(mut page: Page) -> Self {
        let mut has_hidden_text = false;
        for line in &mut page.lines {
            let count = line.tokens.len();
            line.tokens.retain(|token| !token.hidden);
            has_hidden_text |= line.tokens.len() < count;
        }
        page.lines.retain(|line| !line.tokens.is_empty());
        PageView {
            lines: page.lines.iter().map(|line| line.text()).collect(),
            has_hidden_text,
        }
    }
}

struct OpenDocument {
    id: u32,
    pdf: Arc<[u8]>,
}

pub struct Documents {
    reader: Option<PdfReader>,
    dropped: Mutex<Vec<PathBuf>>,
    open: Mutex<Option<OpenDocument>>,
    last_id: Mutex<u32>,
}

impl Documents {
    pub fn new(reader: Option<PdfReader>) -> Self {
        Self {
            reader,
            dropped: Mutex::default(),
            open: Mutex::default(),
            last_id: Mutex::default(),
        }
    }

    pub fn remember_dropped(&self, paths: Vec<PathBuf>) {
        *self.dropped.lock().unwrap() = paths;
    }

    /// Replaces the open document. If this fails, no document is open.
    fn open(&self, path: &Path) -> Result<DocumentView, OpenError> {
        self.close();
        let reader = self.reader.as_ref().ok_or(OpenError::ReaderUnavailable)?;
        let pdf = read_file(path)?;
        let pages = reader.read(&pdf)?;

        let mut last_id = self.last_id.lock().unwrap();
        *last_id += 1;
        *self.open.lock().unwrap() = Some(OpenDocument {
            id: *last_id,
            pdf: pdf.into(),
        });
        Ok(DocumentView {
            id: *last_id,
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            pages: pages.into_iter().map(PageView::from).collect(),
        })
    }

    fn open_dropped(&self) -> Result<DocumentView, OpenError> {
        let paths = std::mem::take(&mut *self.dropped.lock().unwrap());
        match paths.as_slice() {
            [path] => self.open(path),
            [] => Err(OpenError::CannotReadFile),
            _ => Err(OpenError::MoreThanOneFile),
        }
    }

    /// The document id stops an image of one document from appearing beside the text of another.
    fn page_image(&self, document: u32, page: usize) -> Result<Vec<u8>, OpenError> {
        let reader = self.reader.as_ref().ok_or(OpenError::ReaderUnavailable)?;
        let pdf = match &*self.open.lock().unwrap() {
            Some(open) if open.id == document => open.pdf.clone(),
            _ => return Err(OpenError::Unreadable),
        };
        png(&reader.draw(&pdf, page)?).map_err(|_| OpenError::Unreadable)
    }

    fn close(&self) {
        *self.open.lock().unwrap() = None;
    }
}

fn read_file(path: &Path) -> Result<Vec<u8>, OpenError> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|_| OpenError::CannotReadFile)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(OpenError::FileTooLarge);
    }
    Ok(bytes)
}

fn png(image: &PageImage) -> Result<Vec<u8>, png::EncodingError> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_compression(png::Compression::Fast);
    encoder.write_header()?.write_image_data(&image.rgba)?;
    Ok(bytes)
}

/// Shows the system file picker. Returns nothing if the user cancels.
#[tauri::command]
pub async fn choose_document(
    window: WebviewWindow,
    documents: State<'_, Documents>,
) -> Result<Option<DocumentView>, OpenError> {
    let file = rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .add_filter("PDF", &["pdf"])
        .pick_file()
        .await;
    file.map(|file| documents.open(file.path())).transpose()
}

#[tauri::command(async)]
pub fn open_dropped(documents: State<Documents>) -> Result<DocumentView, OpenError> {
    documents.open_dropped()
}

/// Returns the page as a PNG file.
#[tauri::command(async)]
pub fn page_image(
    documents: State<Documents>,
    document: u32,
    page: usize,
) -> Result<Response, OpenError> {
    documents.page_image(document, page).map(Response::new)
}

#[tauri::command]
pub fn close_document(documents: State<Documents>) {
    documents.close();
}

#[cfg(test)]
mod tests {
    use super::*;
    use extraction::{Bounds, Line, Token};
    use std::sync::LazyLock;

    static DOCUMENTS: LazyLock<Mutex<Documents>> = LazyLock::new(|| {
        let library = if cfg!(windows) {
            "pdfium/bin/pdfium.dll"
        } else {
            "pdfium/lib/libpdfium.dylib"
        };
        let library = Path::new(env!("CARGO_MANIFEST_DIR")).join(library);
        Mutex::new(Documents::new(Some(PdfReader::load(&library).unwrap())))
    });

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures")
            .join(name)
    }

    #[test]
    fn sends_the_exact_text_of_a_document() {
        let documents = DOCUMENTS.lock().unwrap();
        for name in ["discharge-summary", "lab-report"] {
            let view = documents.open(&fixture(&format!("{name}.pdf"))).unwrap();
            let json = serde_json::to_value(&view).unwrap();
            let pages = json["pages"].as_array().unwrap();
            let found: Vec<&str> = pages
                .iter()
                .flat_map(|page| page["lines"].as_array().unwrap())
                .map(|line| line.as_str().unwrap())
                .collect();
            let text = std::fs::read_to_string(fixture(&format!("{name}.txt"))).unwrap();
            let expected: Vec<String> = text
                .lines()
                .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
                .collect();
            assert_eq!(found, expected);
            assert_eq!(json["name"], format!("{name}.pdf"));
            assert!(pages.iter().all(|page| page["hasHiddenText"] == false));
        }
    }

    #[test]
    fn leaves_out_hidden_text_and_says_so() {
        let token = |text: &str, hidden| Token {
            text: text.to_string(),
            bounds: Bounds {
                left: 0.0,
                bottom: 0.0,
                right: 1.0,
                top: 1.0,
            },
            hidden,
        };
        let view = PageView::from(Page {
            width: 612.0,
            height: 792.0,
            lines: vec![
                Line {
                    tokens: vec![token("5", false), token("0", true), token("mg", false)],
                },
                Line {
                    tokens: vec![token("secret", true)],
                },
            ],
        });
        assert_eq!(view.lines, ["5 mg"]);
        assert!(view.has_hidden_text);
    }

    #[test]
    fn only_draws_pages_of_the_open_document() {
        let documents = DOCUMENTS.lock().unwrap();
        let first = documents.open(&fixture("discharge-summary.pdf")).unwrap();
        let image = documents.page_image(first.id, 0).unwrap();
        assert!(image.starts_with(b"\x89PNG"));

        let second = documents.open(&fixture("lab-report.pdf")).unwrap();
        assert!(documents.page_image(first.id, 0).is_err());
        assert!(documents.page_image(second.id, 0).is_ok());

        // A failed open and a close both forget the document.
        assert!(documents.open(&fixture("lab-report.txt")).is_err());
        assert!(documents.page_image(second.id, 0).is_err());
        let third = documents.open(&fixture("lab-report.pdf")).unwrap();
        documents.close();
        assert!(documents.page_image(third.id, 0).is_err());
    }

    #[test]
    fn explains_why_a_file_does_not_open() {
        let documents = DOCUMENTS.lock().unwrap();
        let error = |path: PathBuf| documents.open(&path).err();
        assert_eq!(error(fixture("lab-report.txt")), Some(OpenError::NotAPdf));
        assert_eq!(error(fixture("no.pdf")), Some(OpenError::CannotReadFile));
        assert_eq!(error(fixture("")), Some(OpenError::CannotReadFile));

        // The file is empty on disk but reports a size above the limit.
        let large = std::env::temp_dir().join(format!("medred-large-{}", std::process::id()));
        let file = File::create(&large).unwrap();
        file.set_len(MAX_FILE_BYTES + 1).unwrap();
        let result = error(large.clone());
        std::fs::remove_file(large).unwrap();
        assert_eq!(result, Some(OpenError::FileTooLarge));
    }

    #[test]
    fn opens_a_dropped_file_once_and_only_one_at_a_time() {
        let documents = DOCUMENTS.lock().unwrap();
        documents.remember_dropped(vec![fixture("lab-report.pdf")]);
        assert!(documents.open_dropped().is_ok());
        let again = documents.open_dropped().err();
        assert_eq!(again, Some(OpenError::CannotReadFile));

        documents.remember_dropped(vec![fixture("a.pdf"), fixture("b.pdf")]);
        let several = documents.open_dropped().err();
        assert_eq!(several, Some(OpenError::MoreThanOneFile));
    }
}
