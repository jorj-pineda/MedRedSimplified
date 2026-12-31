//! Opens one document at a time and keeps it in memory.
//!
//! The interface receives text and page images. It never receives a file path or sends one.
//! These types do not implement `Debug`, so that document text cannot reach a log by accident.

use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use extraction::{PageImage, PdfError};
use serde::Serialize;
use tauri::ipc::{Channel, Response};
use tauri::{AppHandle, DragDropEvent, State, WebviewWindow};

use crate::page_view::{PageView, page_views};
use crate::reader::{Canceller, OpenPdf, Reader};
#[cfg(feature = "translation")]
use crate::translation::{self, EnglishText};

pub fn library_name() -> String {
    format!("{DLL_PREFIX}pdfium{DLL_SUFFIX}")
}

const MAX_FILE_BYTES: u64 = 100 * 1024 * 1024;

/// The interface has a message for each of these in `src/strings.ts`, except for `Canceled`, which
/// it never gets.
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
    NotProtected,
    TooSlow,
    #[serde(skip)]
    Canceled,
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
    pub id: u32,
    name: String,
    pub pages: Vec<PageView>,
    /// If this is false, the app has no translation, and the interface must not ask for one.
    can_translate: bool,
}

/// What the interface learns when someone drags files over the window. It never includes a path,
/// so the interface has no permission to listen to Tauri's own drag events, which do.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "stage")]
pub enum FileDrag {
    Over,
    Left,
    Dropped { drop: u32 },
}

#[derive(Default)]
struct Drops {
    channel: Option<Channel<FileDrag>>,
    last: u32,
    /// Files from each drop that the interface has not asked for yet.
    waiting: Vec<(u32, Vec<PathBuf>)>,
}

struct OpenDocument {
    id: u32,
    pdf: Arc<OpenPdf>,
    #[cfg(feature = "translation")]
    english: Arc<EnglishText>,
}

impl Drop for OpenDocument {
    /// Another thread may still draw a page of this document. Nobody needs that page any more.
    fn drop(&mut self) {
        self.pdf.stop();
    }
}

/// What `stop_opening` needs to know.
#[derive(Default)]
struct Opening {
    /// Goes up with every stop. A document that started to open before a stop never appears.
    stops: u32,
    canceller: Option<Canceller>,
    /// Waits until the interface shows it. Until then, the old document stays open.
    ready: Option<OpenDocument>,
}

pub struct Documents {
    reader: Reader,
    drops: Mutex<Drops>,
    /// Lock this before `open`.
    opening: Mutex<Opening>,
    open: Mutex<Option<OpenDocument>>,
    last_id: Mutex<u32>,
}

impl Documents {
    pub fn new(reader: Reader) -> Self {
        Self {
            reader,
            drops: Mutex::default(),
            opening: Mutex::default(),
            open: Mutex::default(),
            last_id: Mutex::default(),
        }
    }

    pub fn handle_drag(&self, event: &DragDropEvent) {
        let stage = match event {
            DragDropEvent::Enter { .. } => FileDrag::Over,
            DragDropEvent::Leave => FileDrag::Left,
            DragDropEvent::Drop { paths, .. } => FileDrag::Dropped {
                drop: self.remember_dropped(paths.clone()),
            },
            _ => return,
        };
        if let Some(channel) = &self.drops.lock().unwrap().channel {
            // This fails only when the window is closing.
            let _ = channel.send(stage);
        }
    }

    fn remember_dropped(&self, paths: Vec<PathBuf>) -> u32 {
        let mut drops = self.drops.lock().unwrap();
        drops.last += 1;
        let id = drops.last;
        drops.waiting.push((id, paths));
        id
    }

    /// Gets a document ready for `show`. `stops` is the number of stops when the reader asked for this document.
    fn open(&self, path: &Path, stops: u32) -> Result<DocumentView, OpenError> {
        let result = self.read(path, stops);
        #[cfg(feature = "translation")]
        let result = result.map(|(pages, pdf)| {
            let english = EnglishText::new(&pages);
            (pages, pdf, english)
        });
        let mut opening = self.opening.lock().unwrap();
        if opening.stops != stops {
            return Err(OpenError::Canceled);
        }
        opening.canceller = None;
        #[cfg(feature = "translation")]
        let (pages, pdf, english) = result?;
        #[cfg(not(feature = "translation"))]
        let (pages, pdf) = result?;

        let mut last_id = self.last_id.lock().unwrap();
        *last_id += 1;
        opening.ready = Some(OpenDocument {
            id: *last_id,
            pdf: pdf.into(),
            #[cfg(feature = "translation")]
            english: english.into(),
        });
        Ok(DocumentView {
            id: *last_id,
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            pages,
            can_translate: cfg!(feature = "translation"),
        })
    }

    fn read(&self, path: &Path, stops: u32) -> Result<(Vec<PageView>, OpenPdf), OpenError> {
        let pdf = read_file(path)?;
        let process = self.reader.start()?;
        let mut opening = self.opening.lock().unwrap();
        if opening.stops != stops {
            return Err(OpenError::Canceled);
        }
        opening.canceller = Some(process.canceller());
        drop(opening);
        let (pages, pdf) = process.open(pdf)?;
        Ok((page_views(pages), pdf))
    }

    fn stops(&self) -> u32 {
        self.opening.lock().unwrap().stops
    }

    /// Replaces the open document with the one that is ready.
    fn show(&self, document: u32) {
        let mut opening = self.opening.lock().unwrap();
        if let Some(ready) = opening.ready.take_if(|ready| ready.id == document) {
            *self.open.lock().unwrap() = Some(ready);
        }
    }

    /// Stops the document that opens now. The document that was open before stays.
    fn stop_opening(&self) {
        let mut opening = self.opening.lock().unwrap();
        opening.stops += 1;
        opening.ready = None;
        if let Some(canceller) = opening.canceller.take() {
            canceller.cancel();
        }
    }

    /// Opens the files from one drop, and forgets that drop and every earlier one.
    fn open_dropped(&self, drop: u32, stops: u32) -> Result<DocumentView, OpenError> {
        let mut drops = self.drops.lock().unwrap();
        let found = drops.waiting.iter().position(|(id, _)| *id == drop);
        let paths = found.map(|index| drops.waiting.swap_remove(index).1);
        drops.waiting.retain(|(id, _)| *id > drop);
        std::mem::drop(drops);
        match paths.as_deref() {
            Some([path]) => self.open(path, stops),
            Some([_, _, ..]) => Err(OpenError::MoreThanOneFile),
            _ => Err(OpenError::CannotReadFile),
        }
    }

    /// The document id stops an image of one document from appearing beside the text of another.
    fn page_image(&self, document: u32, page: usize) -> Result<Vec<u8>, OpenError> {
        let pdf = match &*self.open.lock().unwrap() {
            Some(open) if open.id == document => open.pdf.clone(),
            _ => return Err(OpenError::Unreadable),
        };
        png(&pdf.draw(page)?).map_err(|_| OpenError::Unreadable)
    }

    pub fn is_open(&self) -> bool {
        self.open.lock().unwrap().is_some()
    }

    /// The text to translate. Returns nothing if this document is not open any more.
    #[cfg(feature = "translation")]
    pub fn english(&self, document: u32) -> Option<Arc<EnglishText>> {
        let open = self.open.lock().unwrap();
        let open = open.as_ref().filter(|open| open.id == document)?;
        Some(open.english.clone())
    }

    /// For a new page of the interface, which knows nothing about earlier files.
    pub fn forget_everything(&self) {
        self.drops.lock().unwrap().waiting.clear();
        self.close();
    }

    /// Also stops a document that still opens, because nobody waits for it any more.
    pub fn close(&self) {
        self.stop_opening();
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

/// Stopping is not an error for the interface.
fn unless_canceled(
    result: Result<DocumentView, OpenError>,
) -> Result<Option<DocumentView>, OpenError> {
    match result {
        Err(OpenError::Canceled) => Ok(None),
        result => result.map(Some),
    }
}

/// Shows the system file picker. Returns nothing if the user cancels, also while the file opens.
#[tauri::command]
pub async fn choose_document(
    window: WebviewWindow,
    documents: State<'_, Documents>,
) -> Result<Option<DocumentView>, OpenError> {
    let stops = documents.stops();
    let file = rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .add_filter("PDF", &["pdf"])
        .pick_file()
        .await;
    match file {
        Some(file) => unless_canceled(documents.open(file.path(), stops)),
        None => Ok(None),
    }
}

/// Starts sending drag news to the interface. A second call replaces the first.
#[tauri::command]
pub fn watch_file_drags(documents: State<Documents>, channel: Channel<FileDrag>) {
    documents.drops.lock().unwrap().channel = Some(channel);
}

/// Returns nothing if the user cancels.
#[tauri::command(async)]
pub fn open_dropped(
    documents: State<Documents>,
    drop: u32,
) -> Result<Option<DocumentView>, OpenError> {
    unless_canceled(documents.open_dropped(drop, documents.stops()))
}

/// The interface calls this right before it shows a document that it opened.
#[tauri::command]
pub fn show_document(_app: AppHandle, documents: State<Documents>, document: u32) {
    documents.show(document);
    #[cfg(feature = "translation")]
    translation::free_unused_model(&_app);
}

#[tauri::command]
pub fn stop_opening(documents: State<Documents>) {
    documents.stop_opening();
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
pub fn close_document(_app: AppHandle, documents: State<Documents>) {
    documents.close();
    #[cfg(feature = "translation")]
    translation::free_unused_model(&_app);
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::page_view::{ImageBox, Value};
    use extraction::{PdfReader, UNKNOWN_CHARACTER};
    use std::sync::LazyLock;

    pub static DOCUMENTS: LazyLock<Mutex<Documents>> = LazyLock::new(|| {
        // Cargo also builds the app for the test in the `tests` folder.
        let app = build_folder().join(PROGRAM);
        // Like Tauri, which gives the app a path that starts with `\\?\` on Windows.
        let library = build_folder().join(library_name()).canonicalize().unwrap();
        let reader = Reader::new(app, library);
        Mutex::new(Documents::new(reader))
    });

    /// Reads in this process, for tests that do not need `Documents`.
    static DIRECT: LazyLock<PdfReader> =
        LazyLock::new(|| PdfReader::load(&build_folder().join(library_name())).unwrap());

    pub const PROGRAM: &str = if cfg!(windows) {
        "medred-simplified.exe"
    } else {
        "medred-simplified"
    };

    /// The folder with the PDFium copy that ships with the app. It is somewhere above the test
    /// program. How far above depends on the version of Cargo.
    pub fn build_folder() -> PathBuf {
        let program = std::env::current_exe().unwrap();
        let mut folders = program.ancestors();
        let folder = folders.find(|folder| folder.join(library_name()).exists());
        folder.expect("no PDFium copy").to_path_buf()
    }

    /// The pages as the reader sends them to the app, with marks that `DocumentView` leaves out.
    pub fn read_pages(documents: &Documents, path: &Path) -> Vec<extraction::Page> {
        let process = documents.reader.start().unwrap();
        process.open(read_file(path).unwrap()).unwrap().0
    }

    impl Documents {
        pub fn open_now(&self, path: &Path) -> Result<DocumentView, OpenError> {
            let view = self.open(path, self.stops())?;
            self.show(view.id);
            Ok(view)
        }
    }

    pub fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures")
            .join(name)
    }

    #[test]
    fn sends_the_exact_text_of_a_document() {
        let documents = DOCUMENTS.lock().unwrap();
        for name in ["discharge-summary", "lab-report"] {
            let view = documents
                .open_now(&fixture(&format!("{name}.pdf")))
                .unwrap();
            let json = serde_json::to_value(&view).unwrap();
            let pages = json["pages"].as_array().unwrap();
            let joined = |line: &serde_json::Value| -> String {
                let parts = line.as_array().unwrap().iter();
                parts.map(|part| part["text"].as_str().unwrap()).collect()
            };
            let found: Vec<String> = pages
                .iter()
                .flat_map(|page| page["lines"].as_array().unwrap())
                .map(joined)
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

    /// Every value on every page, with its text and its page number.
    fn values(view: &DocumentView) -> Vec<(usize, &str, &Value)> {
        let pages = view.pages.iter().enumerate();
        let parts = pages.flat_map(|(number, page)| {
            let parts = page.lines.iter().flatten();
            parts.map(move |part| (number, part))
        });
        let values = parts.filter_map(|(number, part)| {
            let value = part.value.as_ref()?;
            Some((number, part.text.as_str(), value))
        });
        values.collect()
    }

    #[test]
    fn explains_the_values_of_both_fixtures_in_both_languages() {
        let documents = DOCUMENTS.lock().unwrap();
        let explained = |view: &DocumentView, text: &str| {
            let values = values(view);
            let (_, _, value) = values.iter().find(|(_, found, _)| *found == text).unwrap();
            let explanation = value.explanation.as_ref().unwrap();
            (explanation.en.clone(), explanation.es.clone())
        };
        let view = documents
            .open_now(&fixture("discharge-summary.pdf"))
            .unwrap();
        for (text, english, spanish) in [
            (
                "PO TID",
                "by mouth, three times a day",
                "por la boca, tres veces al día",
            ),
            (
                "PO BID",
                "by mouth, twice a day",
                "por la boca, dos veces al día",
            ),
            ("once daily", "", "una vez al día"),
            (
                "every 6 hours as needed",
                "",
                "cada 6 horas, solo si lo necesita",
            ),
            ("more than 3,000 mg", "", "más de 3,000 mg"),
            ("0.125 mg", "", ""),
            ("03/04/2026", "", "mes/día/año"),
        ] {
            let expected = (english.to_string(), spanish.to_string());
            assert_eq!(explained(&view, text), expected, "{text}");
        }
        assert!(
            values(&view)
                .iter()
                .all(|(_, _, v)| v.explanation.is_some())
        );

        let view = documents.open_now(&fixture("lab-report.pdf")).unwrap();
        let unclear = (
            "it is not clear which number is the month".to_string(),
            "no está claro qué número es el mes".to_string(),
        );
        assert_eq!(explained(&view, "03/04/2026"), unclear);
        for text in ["11.6", "3.4", "<0.01 ng/mL", "0.90 mg/dL"] {
            assert_eq!(explained(&view, text), Default::default(), "{text}");
        }
    }

    /// Whether the page has dark ink in the box, and none in a thin frame around it.
    fn holds_the_ink(image: &PageImage, place: &ImageBox) -> bool {
        let (width, height) = (image.width as f32, image.height as f32);
        let is_dark = |x: f32, y: f32| {
            let (x, y) = (x.round() as usize, y.round() as usize);
            let pixel = (y * image.width as usize + x) * 4;
            image.rgba.get(pixel).is_some_and(|red| *red < 128)
        };
        let (left, top) = (place.left * width, place.top * height);
        let (right, bottom) = (left + place.width * width, top + place.height * height);
        let steps =
            |from: f32, to: f32| (0..=100).map(move |i| from + (to - from) * i as f32 / 100.0);
        let has_ink = steps(top, bottom).any(|y| steps(left, right).any(|x| is_dark(x, y)));
        // Two pixels outside. The space between words is about seven pixels wide.
        let has_clean_sides =
            !steps(top, bottom).any(|y| is_dark(left - 2.0, y) || is_dark(right + 2.0, y));
        has_ink && has_clean_sides
    }

    #[test]
    fn puts_the_box_of_every_fixture_value_on_its_ink() {
        let documents = DOCUMENTS.lock().unwrap();
        for name in ["discharge-summary.pdf", "lab-report.pdf"] {
            let pdf = std::fs::read(fixture(name)).unwrap();
            let view = documents.open_now(&fixture(name)).unwrap();
            let reader = &*DIRECT;
            let images: Vec<PageImage> = (0..view.pages.len())
                .map(|page| reader.draw(&pdf, page).unwrap())
                .collect();
            for (page, text, value) in values(&view) {
                assert!(!value.boxes.is_empty(), "{text}");
                for place in &value.boxes {
                    assert!(holds_the_ink(&images[page], place), "{text}");
                }
            }
        }
    }

    /// One page with the given drawing commands, and `settings` in the page object.
    fn small_pdf(settings: &str, commands: &str) -> Vec<u8> {
        let length = commands.len();
        format!(
            "%PDF-1.4
1 0 obj <</Type/Catalog/Pages 2 0 R>> endobj
2 0 obj <</Type/Pages/Kids[3 0 R]/Count 1>> endobj
3 0 obj <</Type/Page/Parent 2 0 R {settings} /Contents 4 0 R/Resources<</Font<</F1 5 0 R>>>>>> endobj
4 0 obj <</Length {length}>> stream
{commands}
endstream endobj
5 0 obj <</Type/Font/Subtype/Type1/BaseFont/Helvetica>> endobj
trailer <</Root 1 0 R>>
"
        )
        .into_bytes()
    }

    #[test]
    fn puts_the_box_on_the_ink_of_a_rotated_or_cropped_page() {
        let reader = &*DIRECT;
        for settings in [
            "/MediaBox[0 0 612 792]",
            "/MediaBox[0 0 612 792]/Rotate 90",
            "/MediaBox[0 0 612 792]/Rotate 180",
            "/MediaBox[0 0 612 792]/Rotate -90",
            "/MediaBox[0 0 612 792]/CropBox[0 0 500 700]",
            "/MediaBox[0 0 612 792]/CropBox[50 60 562 742]",
            "/MediaBox[0 0 612 792]/CropBox[50 60 562 742]/Rotate 90",
            "/MediaBox[0 0 612 792]/CropBox[50 60 562 742]/Rotate 270",
            "/MediaBox[-50 -60 562 742]",
            "/MediaBox[50 842 662 60]/Rotate 180",
            "/MediaBox[0 0 612 792]/UserUnit 2",
        ] {
            let pdf = small_pdf(settings, "BT /F1 20 Tf 100 600 Td (BID) Tj ET");
            let image = reader.draw(&pdf, 0).unwrap();
            let views = page_views(reader.read(&pdf).unwrap());
            let value = views[0].lines[0][0].value.as_ref().unwrap();
            assert_eq!(value.boxes.len(), 1, "{settings}");
            assert!(holds_the_ink(&image, &value.boxes[0]), "{settings}");
        }
        // The visible area leaves the text out.
        let settings = "/MediaBox[0 0 612 792]/CropBox[0 0 612 500]";
        let pdf = small_pdf(settings, "BT /F1 20 Tf 100 600 Td (BID) Tj ET");
        let views = page_views(reader.read(&pdf).unwrap());
        assert!(
            views[0].lines[0][0]
                .value
                .as_ref()
                .unwrap()
                .boxes
                .is_empty()
        );
    }

    #[test]
    fn finds_the_same_values_on_a_turned_page() {
        let reader = &*DIRECT;
        // The text of each part with its Spanish explanation.
        let parts = |pdf: &[u8]| -> Vec<(String, Option<String>)> {
            let views = page_views(reader.read(pdf).unwrap());
            let parts = views.into_iter().flat_map(|view| view.lines).flatten();
            let spanish = |value: Value| value.explanation.map_or("unclear".into(), |e| e.es);
            parts
                .map(|part| (part.text, part.value.map(spanish)))
                .collect()
        };
        for name in [
            "discharge-summary.pdf",
            "form-fields.pdf",
            "lab-columns.pdf",
            "lab-report.pdf",
            "raised-fractions.pdf",
        ] {
            let pdf = std::fs::read(fixture(name)).unwrap();
            let upright = parts(&pdf);
            let places: Vec<usize> = (0..pdf.len())
                .filter(|start| pdf[*start..].starts_with(b"/Rotate 0"))
                .collect();
            assert!(!places.is_empty(), "{name}");
            for rotation in [b"/Rotate 90 ", b"/Rotate 180", b"/Rotate 270"] {
                // PDFium repairs the places of the objects, which move by two bytes.
                let mut turned = pdf.clone();
                for start in places.iter().rev() {
                    turned.splice(start..&(start + 9), *rotation);
                }
                assert!(parts(&turned) == upright, "{name}");
            }
        }
    }

    #[test]
    fn puts_the_box_on_the_ink_of_a_page_far_from_the_zero_point() {
        let reader = &*DIRECT;
        let settings = "/MediaBox[750000 0 750612 792]";
        let read = |digits: &str| {
            let pdf = small_pdf(settings, &format!("BT /F1 12 Tf {digits} ET"));
            let views = page_views(reader.read(&pdf).unwrap());
            (reader.draw(&pdf, 0).unwrap(), views)
        };
        let (_, views) = read("750100 300 Td (5) Tj 47 0 Td (9) Tj");
        let (only_the_first, _) = read("750100 300 Td (5) Tj");
        let first = views[0].lines[0][0].value.as_ref().unwrap();
        assert!(holds_the_ink(&only_the_first, &first.boxes[0]));

        for rotation in [0, 90, 180, 270] {
            let settings = format!("/MediaBox[-1000001 0 -999389 792]/Rotate {rotation}");
            assert!(
                reader.read(&small_pdf(&settings, "")).is_err(),
                "{rotation}"
            );
        }
    }

    #[test]
    fn puts_one_box_around_all_words_of_a_value_on_a_turned_page() {
        let reader = &*DIRECT;
        for rotation in [0, 90, 180, 270] {
            let settings = format!("/MediaBox[0 0 612 792]/Rotate {rotation}");
            let text = |text: &str| {
                small_pdf(
                    &settings,
                    &format!("BT /F1 20 Tf 100 600 Td ({text}) Tj ET"),
                )
            };
            let views = page_views(reader.read(&text("every 6 hours")).unwrap());
            let boxes = &views[0].lines[0][0].value.as_ref().unwrap().boxes;
            assert_eq!(boxes.len(), 1, "{rotation}");
            // Where the ink is, as parts of the image.
            let image = reader.draw(&text("every 6 hours"), 0).unwrap();
            let pixels = image.rgba.chunks(4).enumerate();
            let dark = pixels.filter(|(_, pixel)| pixel[0] < 128).map(|(at, _)| {
                let (x, y) = (at as u32 % image.width, at as u32 / image.width);
                (
                    x as f32 / image.width as f32,
                    y as f32 / image.height as f32,
                )
            });
            let place = &boxes[0];
            let (mut left, mut top, mut right, mut bottom) = (1.0_f32, 1.0_f32, 0.0_f32, 0.0_f32);
            for (x, y) in dark {
                (left, right) = (left.min(x), right.max(x));
                (top, bottom) = (top.min(y), bottom.max(y));
            }
            // The box is around the ink, and at most the height of the text larger.
            let sides = [
                left - place.left,
                top - place.top,
                place.left + place.width - right,
                place.top + place.height - bottom,
            ];
            assert!(
                sides.iter().all(|side| (-0.002..0.02).contains(side)),
                "{rotation} {sides:?}"
            );
        }
    }

    #[test]
    fn puts_a_form_field_that_does_not_turn_with_its_page_last_without_a_box() {
        let reader = &*DIRECT;
        for (rotation, flags, count) in [
            (0, 20, 1),
            (90, 4, 1),
            (90, 20, 0),
            (180, 20, 0),
            (270, 20, 0),
        ] {
            let field = format!(
                "<</Type/Annot/Subtype/Widget/FT/Tx/T(a)/F {flags}/Rect[150 400 280 424]/V(every 6 hours)>>"
            );
            // Text that is upright on the drawn page, with "daily" on the first line.
            let matrix = ["1 0 0 1", "0 1 -1 0", "-1 0 0 -1", "0 -1 1 0"][rotation / 90];
            let commands = format!(
                "BT /F1 12 Tf {matrix} 300 300 Tm (daily with food) Tj 0 -20 Td (Call us) Tj ET"
            );
            let settings = format!("/MediaBox[0 0 612 792]/Rotate {rotation}/Annots[20 0 R]");
            let pdf = String::from_utf8(small_pdf(&settings, &commands)).unwrap();
            let pdf = pdf
                .replace("/Type/Catalog", "/Type/Catalog/AcroForm<</Fields[20 0 R]>>")
                .replace("trailer", &format!("20 0 obj {field} endobj\ntrailer"));
            let views = page_views(reader.read(pdf.as_bytes()).unwrap());
            // The first part of each line, with its Spanish explanation and number of boxes.
            let first_parts = views[0].lines.iter().map(|line| {
                let value = line[0].value.as_ref();
                let spanish = value.map(|value| value.explanation.as_ref().unwrap().es.as_str());
                (
                    line[0].text.as_str(),
                    spanish,
                    value.map_or(0, |value| value.boxes.len()),
                )
            });
            let mut expected = vec![
                ("daily", Some("todos los días"), 1),
                ("Call us", None, 0),
                ("every 6 hours", Some("cada 6 horas"), count),
            ];
            // A field with a known place goes where it is: here, above the text.
            if count == 1 {
                expected.rotate_right(1);
            }
            assert_eq!(
                first_parts.collect::<Vec<_>>(),
                expected,
                "{rotation} {flags}"
            );
        }
    }

    #[test]
    fn puts_the_box_on_the_ink_of_a_crooked_page() {
        let reader = &*DIRECT;
        // Three degrees. The value is far from the zero point, where a wrong turn moves it most.
        let commands = "BT /F1 12 Tf 0.99863 0.05234 -0.05234 0.99863 400 700 Tm (BID) Tj ET";
        let pdf = small_pdf("/MediaBox[0 0 612 792]", commands);
        let image = reader.draw(&pdf, 0).unwrap();
        let views = page_views(reader.read(&pdf).unwrap());
        let value = views[0].lines[0][0].value.as_ref().unwrap();
        assert_eq!(value.boxes.len(), 1);
        assert!(holds_the_ink(&image, &value.boxes[0]));
        // The text is about 24 points wide, and the page is 612.
        assert!(value.boxes[0].width * 612.0 < 30.0);
    }

    #[test]
    fn puts_the_box_on_the_ink_of_a_line_that_repeats() {
        let reader = &*DIRECT;
        // PDFium leaves out the second and third line on most of these pages. The lines slope by
        // three degrees.
        let lines: String = (0..3)
            .map(|row| {
                format!(
                    "BT /F1 12 Tf 0 {} Td (Take it with food every 6 hours) Tj ET ",
                    -14 * row
                )
            })
            .collect();
        for (settings, width, matrix) in [
            (
                "/MediaBox[0 0 612 792]",
                612.0,
                "0.99863 0.05234 -0.05234 0.99863 400 700",
            ),
            (
                "/MediaBox[0 0 612 792]/CropBox[100 100 600 700]",
                500.0,
                "0.99863 0.05234 -0.05234 0.99863 400 600",
            ),
            (
                "/MediaBox[0 -90000 612 -89208]",
                612.0,
                "0.99863 0.05234 -0.05234 0.99863 400 -89300",
            ),
            (
                "/MediaBox[0 0 612 792]/Rotate 90",
                792.0,
                "-0.05234 0.99863 -0.99863 -0.05234 300 200",
            ),
            (
                "/MediaBox[0 0 612 792]/Rotate 180",
                612.0,
                "-0.99863 -0.05234 0.05234 -0.99863 300 200",
            ),
        ] {
            let direct = small_pdf(settings, &format!("q {matrix} cm {lines} Q"));
            // The same page with its text inside a group that is turned and half as large.
            let commands = format!("q 0 2 -2 0 0 0 cm {matrix} cm {lines} Q");
            let group = format!(
                "20 0 obj <</Type/XObject/Subtype/Form/BBox[-200000 -200000 200000 200000]/Resources<</Font<</F1 5 0 R>>>>/Length {}>> stream\n{commands}\nendstream endobj\ntrailer",
                commands.len()
            );
            let grouped = small_pdf(settings, "q 0 -.5 .5 0 0 0 cm /Group Do Q");
            let grouped = String::from_utf8(grouped)
                .unwrap()
                .replace("/Resources<<", "/Resources<</XObject<</Group 20 0 R>>")
                .replace("trailer", &group);
            for pdf in [direct, grouped.into_bytes()] {
                let image = reader.draw(&pdf, 0).unwrap();
                let views = page_views(reader.read(&pdf).unwrap());
                let boxes: Vec<&ImageBox> = views[0]
                    .lines
                    .iter()
                    .flatten()
                    .filter_map(|part| part.value.as_ref())
                    .flat_map(|value| &value.boxes)
                    .collect();
                assert_eq!(boxes.len(), 3, "{settings}");
                for place in &boxes {
                    assert!(holds_the_ink(&image, place), "{settings}");
                }
                // Each line has its own box, one line lower than the box before.
                for pair in boxes.windows(2) {
                    let distance = (pair[1].top - pair[0].top) * image.height as f32;
                    let line = 14.0 * image.width as f32 / width;
                    assert!((distance - line).abs() < 2.0, "{settings} {distance}");
                }
            }
        }
    }

    #[test]
    fn explains_a_value_on_a_page_that_is_stored_sideways() {
        let reader = &*DIRECT;
        // The text runs up the stored page, and /Rotate turns it upright.
        let settings = "/MediaBox[0 0 612 792]/Rotate 90";
        let commands = "BT /F1 12 Tf 0 1 -1 0 300 200 Tm (Take it every 6 hours) Tj ET";
        let pdf = small_pdf(settings, commands);
        let image = reader.draw(&pdf, 0).unwrap();
        let views = page_views(reader.read(&pdf).unwrap());
        let part = views[0].lines[0].last().unwrap();
        assert_eq!(part.text, "every 6 hours");
        let value = part.value.as_ref().unwrap();
        assert_eq!(value.explanation.as_ref().unwrap().es, "cada 6 horas");
        assert_eq!(value.boxes.len(), 1);
        assert!(holds_the_ink(&image, &value.boxes[0]));
    }

    #[test]
    fn tells_a_column_from_a_wide_space() {
        let reader = &*DIRECT;
        // The Spanish of each value on a page with "every 6 hours".
        let explained = |commands: String| -> Vec<Option<String>> {
            let pdf = small_pdf("/MediaBox[0 0 612 792]", &commands);
            let views = page_views(reader.read(&pdf).unwrap());
            let values = views[0].lines[0]
                .iter()
                .filter_map(|part| part.value.as_ref());
            let spanish = values.map(|value| Some(value.explanation.as_ref()?.es.clone()));
            spanish.collect()
        };
        for size in [6.0, 9.0, 11.0, 14.0, 24.0] {
            // Justified text makes each space wider. `Tw` adds to a normal space of 0.28.
            for extra in [0.0, 0.1, 0.2, 0.3, 0.4] {
                let wide = extra * size;
                let commands =
                    format!("BT /F1 {size} Tf {wide} Tw 50 700 Td (every 6 hours) Tj ET");
                let expected = [Some("cada 6 horas".to_string())];
                assert_eq!(explained(commands), expected, "{size} {extra}");
            }
            // "Every" is about 2.4 times as wide as the font size.
            for gap in [1.0, 1.5, 2.5, 6.0] {
                let next = (2.4 + gap) * size;
                let commands =
                    format!("BT /F1 {size} Tf 50 700 Td (every) Tj {next} 0 Td (6 hours) Tj ET");
                assert_eq!(explained(commands), [None, None], "{size} {gap}");
            }
        }
    }

    /// The `worker` crate tests that stopping also works in the middle of a document.
    #[test]
    fn closing_a_document_stops_its_process() {
        let documents = DOCUMENTS.lock().unwrap();
        let current = || documents.open.lock().unwrap().as_ref().unwrap().pdf.clone();
        // Like a thread that is about to draw a page.
        documents
            .open_now(&fixture("discharge-summary.pdf"))
            .unwrap();
        let first = current();
        assert!(first.draw(0).is_ok());
        documents.open_now(&fixture("lab-report.pdf")).unwrap();
        assert!(first.draw(0).is_err());
        let second = current();
        assert!(second.draw(0).is_ok());
        documents.close();
        assert!(second.draw(0).is_err());
    }

    /// A small file that keeps PDFium busy for a long time: six levels of forms, where each one
    /// draws the next one twenty times.
    fn slow_pdf() -> Vec<u8> {
        let draw = "/X Do ".repeat(20);
        let mut pdf = "%PDF-1.4
1 0 obj <</Type/Catalog/Pages 2 0 R>> endobj
2 0 obj <</Type/Pages/Kids[3 0 R]/Count 1>> endobj
3 0 obj <</Type/Page/Parent 2 0 R/MediaBox[0 0 99 99]/Contents 4 0 R/Resources<</XObject<</X 5 0 R>>>>>> endobj
"
        .to_string();
        for number in 4..11 {
            let next = number + 1;
            pdf += &format!(
                "{number} 0 obj <</Type/XObject/Subtype/Form/BBox[0 0 99 99]/Resources<</XObject<</X {next} 0 R>>>>/Length {}>> stream
{draw}
endstream endobj
",
                draw.len()
            );
        }
        pdf += "11 0 obj <</Type/XObject/Subtype/Form/BBox[0 0 99 99]/Length 12>> stream
0 0 1 1 re f
endstream endobj
trailer <</Root 1 0 R>>
";
        pdf.into_bytes()
    }

    #[test]
    fn stops_a_document_that_opens_and_keeps_the_old_one() {
        use std::time::{Duration, Instant};

        let documents = DOCUMENTS.lock().unwrap();
        let old = documents.open_now(&fixture("lab-report.pdf")).unwrap();
        let path = std::env::temp_dir().join(format!("medred-slow-{}.pdf", std::process::id()));
        std::fs::write(&path, slow_pdf()).unwrap();
        let stop_after = |stop: fn(&Documents)| {
            std::thread::scope(|scope| {
                let opening = scope.spawn(|| documents.open_now(&path).err());
                std::thread::sleep(Duration::from_millis(500));
                assert!(!opening.is_finished(), "the document was too fast");
                let time = Instant::now();
                stop(&documents);
                assert_eq!(opening.join().unwrap(), Some(OpenError::Canceled));
                assert!(time.elapsed() < Duration::from_secs(1));
            });
        };
        stop_after(Documents::stop_opening);
        assert!(documents.page_image(old.id, 0).is_ok());
        // The page of the interface can reload while a document opens.
        stop_after(Documents::close);
        assert!(!documents.is_open());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn keeps_the_old_document_until_the_new_one_is_shown() {
        let documents = DOCUMENTS.lock().unwrap();
        let old = documents.open_now(&fixture("lab-report.pdf")).unwrap();
        let open = || {
            let path = fixture("discharge-summary.pdf");
            documents.open(&path, documents.stops()).unwrap().id
        };
        // The interface has not heard of the new document when the reader stops it.
        let stopped = open();
        assert!(documents.page_image(old.id, 0).is_ok());
        documents.stop_opening();
        documents.show(stopped);
        assert!(documents.page_image(old.id, 0).is_ok());
        assert!(documents.page_image(stopped, 0).is_err());

        let shown = open();
        documents.show(shown);
        assert!(documents.page_image(old.id, 0).is_err());
        assert!(documents.page_image(shown, 0).is_ok());
    }

    #[test]
    fn a_new_page_of_the_interface_gets_no_earlier_file() {
        let documents = DOCUMENTS.lock().unwrap();
        let drop = documents.remember_dropped(vec![fixture("lab-report.pdf")]);
        documents.open_now(&fixture("lab-report.pdf")).unwrap();
        let ready = documents.open(&fixture("lab-report.pdf"), documents.stops());
        documents.forget_everything();
        documents.show(ready.unwrap().id);
        assert!(!documents.is_open());
        let late = documents.open_dropped(drop, documents.stops()).err();
        assert_eq!(late, Some(OpenError::CannotReadFile));
    }

    #[test]
    fn a_stop_before_the_file_is_read_counts_too() {
        let documents = DOCUMENTS.lock().unwrap();
        documents.close();
        let stops = documents.stops();
        documents.stop_opening();
        let result = documents.open(&fixture("lab-report.pdf"), stops);
        assert!(matches!(unless_canceled(result), Ok(None)));
        assert!(!documents.is_open());
        assert!(documents.open_now(&fixture("lab-report.pdf")).is_ok());
    }

    #[test]
    fn says_that_a_part_of_the_app_is_missing() {
        let error = |program: PathBuf, library: PathBuf| {
            let documents = Documents::new(Reader::new(program, library));
            documents.open_now(&fixture("lab-report.pdf")).err()
        };
        let app = build_folder().join(PROGRAM);
        let missing = || PathBuf::from("/no/such/file");
        let expected = Some(OpenError::ReaderUnavailable);
        assert_eq!(error(app, missing()), expected);
        let library = build_folder().join(library_name());
        assert_eq!(error(missing(), library), expected);
    }

    #[test]
    fn does_not_explain_a_struck_out_medicine_but_keeps_the_next_one() {
        let reader = &*DIRECT;
        let text =
            "BT /F1 11 Tf 13 TL 60 700 Td (Zorvexa 5 mg BID) Tj T* (Aspirin 81 mg BID) Tj ET";
        let line = "58 703.5 m 170 703.5 l S";
        let pdf = small_pdf("/MediaBox[0 0 612 792]", &format!("{text} {line}"));
        let view = page_views(reader.read(&pdf).unwrap()).remove(0);
        let parts = |line: usize| -> Vec<(&str, Option<&str>)> {
            let values = view.lines[line].iter().filter_map(|part| {
                let explanation = part.value.as_ref()?.explanation.as_ref();
                Some((part.text.as_str(), explanation.map(|text| text.es.as_str())))
            });
            values.collect()
        };
        assert_eq!(parts(0), [("5 mg", Some("")), ("BID", None)]);
        let next = [
            ("Aspirin", Some("")),
            ("81 mg", Some("")),
            ("BID", Some("dos veces al día")),
        ];
        assert_eq!(parts(1), next);
        assert_eq!(view.unread_lines, [0]);
        assert_eq!(view.unread.len(), 1);
    }

    #[test]
    fn only_draws_pages_of_the_open_document() {
        let documents = DOCUMENTS.lock().unwrap();
        let first = documents
            .open_now(&fixture("discharge-summary.pdf"))
            .unwrap();
        let image = documents.page_image(first.id, 0).unwrap();
        assert!(image.starts_with(b"\x89PNG"));

        let second = documents.open_now(&fixture("lab-report.pdf")).unwrap();
        assert!(documents.page_image(first.id, 0).is_err());
        assert!(documents.page_image(second.id, 0).is_ok());

        // A close forgets the document. A file that does not open changes nothing.
        assert!(documents.open_now(&fixture("lab-report.txt")).is_err());
        assert!(documents.page_image(second.id, 0).is_ok());
        assert!(documents.is_open());
        documents.close();
        assert!(!documents.is_open());
        assert!(documents.page_image(second.id, 0).is_err());
    }

    #[test]
    fn explains_why_a_file_does_not_open() {
        let documents = DOCUMENTS.lock().unwrap();
        let error = |path: PathBuf| documents.open_now(&path).err();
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

    /// A PDF with one page for each of these drawing commands. The font `F2` does not say which
    /// letters it draws.
    fn pdf_with_pages(pages: &[&str]) -> Vec<u8> {
        let kids: Vec<String> = (0..pages.len())
            .map(|page| format!("{} 0 R", 10 + 2 * page))
            .collect();
        let mut pdf = format!(
            "%PDF-1.4
1 0 obj <</Type/Catalog/Pages 2 0 R>> endobj
2 0 obj <</Type/Pages/Kids[{}]/Count {}>> endobj
3 0 obj <</Type/Font/Subtype/Type1/BaseFont/Helvetica>> endobj
4 0 obj <</Type/Font/Subtype/Type3/FontBBox[0 0 1000 1000]/FontMatrix[.001 0 0 .001 0 0]
/FirstChar 65/LastChar 65/Widths[600]/Encoding<</Type/Encoding/Differences[65/odd]>>
/CharProcs<</odd 5 0 R>>>> endobj
5 0 obj <</Length 37>> stream
600 0 0 0 600 700 d1 0 0 500 700 re f
endstream endobj
",
            kids.join(" "),
            pages.len()
        );
        for (page, commands) in pages.iter().enumerate() {
            let (id, contents, length) = (10 + 2 * page, 11 + 2 * page, commands.len());
            pdf += &format!(
                "{id} 0 obj <</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Contents {contents} 0 R
/Resources<</Font<</F1 3 0 R/F2 4 0 R>>>>>> endobj
{contents} 0 obj <</Length {length}>> stream
{commands}
endstream endobj
"
            );
        }
        pdf += "trailer <</Root 1 0 R>>\n";
        pdf.into_bytes()
    }

    #[test]
    fn tells_what_it_could_not_read_on_each_page_of_a_mixed_document() {
        const TEXT: &str = "BT /F1 12 Tf 54 700 Td (Zorvexa 5 mg daily) Tj ET";
        const PICTURE: &str = "BI /W 4 /H 4 /CS /G /BPC 8 /F /AHx ID
            00FF00FF FF00FF00 00FF00FF FF00FF00 > EI Q";
        let picture = |x: u32, y: u32| format!("q 40 0 0 40 {x} {y} cm {PICTURE} ");
        let scan: String = (1..10).map(|row| picture(100, 70 * row)).collect();
        let with_picture = format!("{TEXT} {}", picture(300, 300));
        let with_unknown =
            "BT /F1 12 Tf 54 700 Td (Take ) Tj /F2 12 Tf (A) Tj /F1 12 Tf ( tablet) Tj ET";
        let pdf = pdf_with_pages(&[TEXT, &scan, &with_picture, with_unknown, ""]);
        let pages = page_views(DIRECT.read(&pdf).unwrap());
        let found: Vec<(bool, bool, bool)> = pages
            .iter()
            .map(|page| {
                let mut parts = page.lines.iter().flatten();
                let has_unknown = parts.any(|part| part.text.contains(UNKNOWN_CHARACTER));
                (page.is_unread, !page.unread.is_empty(), has_unknown)
            })
            .collect();
        let expected = [
            (false, false, false),
            (true, true, false),
            (false, true, false),
            // No outline: only the character tells that a word is missing.
            (false, false, true),
            (false, false, false),
        ];
        assert_eq!(found, expected);
    }

    #[test]
    fn tells_a_pdf_by_its_content_and_not_by_its_name() {
        let documents = DOCUMENTS.lock().unwrap();
        let error = |name: &str, content: &[u8]| {
            let name = format!("medred-{}-{name}", std::process::id());
            let path = std::env::temp_dir().join(name);
            std::fs::write(&path, content).unwrap();
            let result = documents.open_now(&path).err();
            std::fs::remove_file(path).unwrap();
            result
        };
        let pdf = pdf_with_pages(&["BT /F1 12 Tf 54 700 Td (Rest.) Tj ET"]);
        assert_eq!(error("letter.pdf", &pdf), None);
        assert_eq!(error("letter.txt", &pdf), None);
        assert_eq!(error("letter", &pdf), None);
        let not_a_pdf = Some(OpenError::NotAPdf);
        assert_eq!(error("text.pdf", b"Take 5 mg daily"), not_a_pdf);
        let picture = std::fs::read(fixture("scans/lab-report-1-noisy.png")).unwrap();
        assert_eq!(error("picture.pdf", &picture), not_a_pdf);
        assert_eq!(error("empty.pdf", b""), not_a_pdf);
        assert_eq!(error("half.pdf", &pdf[..pdf.len() / 2]), not_a_pdf);
    }

    #[test]
    fn opens_the_files_from_the_drop_that_was_asked_for() {
        let documents = DOCUMENTS.lock().unwrap();
        let first = documents.remember_dropped(vec![fixture("lab-report.pdf")]);
        let second = documents.remember_dropped(vec![fixture("discharge-summary.pdf")]);
        let view = documents.open_dropped(first, documents.stops()).unwrap();
        assert_eq!(view.name, "lab-report.pdf");
        let view = documents.open_dropped(second, documents.stops()).unwrap();
        assert_eq!(view.name, "discharge-summary.pdf");
        assert!(documents.drops.lock().unwrap().waiting.is_empty());
        let again = documents.open_dropped(second, documents.stops()).err();
        assert_eq!(again, Some(OpenError::CannotReadFile));
    }

    #[test]
    fn a_drop_of_several_files_keeps_the_open_document() {
        let documents = DOCUMENTS.lock().unwrap();
        let open = documents.open_now(&fixture("lab-report.pdf")).unwrap();
        let drop = documents.remember_dropped(vec![fixture("a.pdf"), fixture("b.pdf")]);
        let result = documents.open_dropped(drop, documents.stops()).err();
        assert_eq!(result, Some(OpenError::MoreThanOneFile));
        assert!(documents.page_image(open.id, 0).is_ok());
    }

    #[test]
    fn tells_the_interface_about_a_drop_without_its_path() {
        let news = serde_json::to_value(FileDrag::Dropped { drop: 7 }).unwrap();
        assert_eq!(news, serde_json::json!({ "stage": "dropped", "drop": 7 }));
        let news = serde_json::to_value(FileDrag::Over).unwrap();
        assert_eq!(news, serde_json::json!({ "stage": "over" }));
    }

    #[test]
    fn explains_the_values_in_form_fields() {
        let documents = DOCUMENTS.lock().unwrap();
        let view = documents.open_now(&fixture("form-fields.pdf")).unwrap();
        let parts: Vec<_> = view.pages[0].lines.iter().flatten().collect();
        let value = |text: &str| {
            let part = parts.iter().find(|part| part.text == text);
            part.and_then(|part| part.value.as_ref()).expect(text)
        };
        let explanation = value("once daily").explanation.as_ref().unwrap();
        // Plain English needs no explanation.
        assert_eq!(explanation.en, "");
        assert_eq!(explanation.es, "una vez al día");
        // One box, not one for each word.
        for text in ["Lisinopril", "10 mg", "once daily", "04/15/2026"] {
            assert_eq!(value(text).boxes.len(), 1, "{text}");
        }
    }
}
