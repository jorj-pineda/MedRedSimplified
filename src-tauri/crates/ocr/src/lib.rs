//! Reads printed English text from a page image with PP-OCRv5, on this computer.
//!
//! The engine makes mistakes, and it is often confident about them. This crate never corrects or
//! guesses a value. It marks the pieces that need care, and the app must show the page image beside
//! every value.
//!
//! Types that hold text do not implement `Debug`, so that it cannot reach a log by accident.

mod marks;
mod rows;

use std::fmt;
use std::path::Path;
use std::sync::OnceLock;

pub use extraction::{Bounds, PageImage};
use image::RgbImage;
pub use marks::Care;
use oar_ocr::core::config::OrtSessionConfig;
use oar_ocr::core::inference::set_ort_environment;
use oar_ocr::oarocr::{OAROCR, OAROCRBuilder};
use oar_ocr::predictors::{TextDetectionConfig, TextRecognitionConfig};
use oar_ocr::processors::LimitType;
use rows::Found;

/// The longest side of an image that `Reader::read` accepts, in pixels.
pub const MAX_IMAGE_SIDE: u32 = 10_000;
/// The largest number of pixels that `Reader::read` accepts. The app must shrink a larger photo.
pub const MAX_IMAGE_PIXELS: u64 = 25_000_000;

/// The engine looks for text on a copy of this size, and then reads the text from the full image.
/// A larger copy needs four times the memory and gave more mistakes. See docs/ocr.md.
const FIND_TEXT_SIDE: u32 = 1600;
const MAX_THREADS: usize = 4;

/// Text that stands on one printed line, from left to right.
///
/// **The engine can miss an `H` or `L` flag completely.** Nothing here can show that, because a
/// missing flag leaves no text, no confidence, and no box. The app must show the image of the whole
/// row, from `bounds`, and must never say that a result has no flag.
pub struct Line {
    /// At least one piece.
    pub pieces: Vec<Piece>,
}

impl Line {
    /// The text of the line, with one space between pieces.
    pub fn text(&self) -> String {
        let texts: Vec<&str> = self.pieces.iter().map(|p| p.text.as_str()).collect();
        texts.join(" ")
    }

    /// The area of all pieces. Text that the engine missed can lie outside it, so show the full
    /// width of the page at this height.
    pub fn bounds(&self) -> Bounds {
        let mut area = self.pieces[0].bounds;
        for Piece { bounds, .. } in &self.pieces {
            area.left = area.left.min(bounds.left);
            area.bottom = area.bottom.min(bounds.bottom);
            area.right = area.right.max(bounds.right);
            area.top = area.top.max(bounds.top);
        }
        area
    }
}

/// One or more words that the engine read together, such as a table cell or a whole sentence.
pub struct Piece {
    /// Exactly what the engine read. Empty if it found text but could not read it.
    pub text: String,
    /// On a tilted page, this upright box also covers a part of the lines above and below.
    pub bounds: Bounds,
    /// From 0 to 1. A high number does not mean that the text is right.
    pub confidence: f32,
    pub care: Care,
    /// The piece before it on the line may belong to another column of the page. Then "Digoxin 88 mcg"
    /// and "STOP taking Montelukast" look like one line. The app must not read the two together.
    pub may_be_apart: bool,
}

#[derive(Debug, PartialEq)]
pub enum OcrError {
    /// A model file is missing or damaged, or the engine could not start.
    EngineUnavailable,
    /// ONNX Runtime needs a processor with AVX2. Nearly all PCs since 2013 have it.
    ProcessorTooOld,
    /// The image has no pixels, or its size does not match its data.
    BadImage,
    /// The image is larger than `MAX_IMAGE_SIDE` or `MAX_IMAGE_PIXELS`.
    ImageTooLarge,
    /// The engine stopped while it read the image.
    Failed,
}

impl fmt::Display for OcrError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            OcrError::EngineUnavailable => "the text reader could not be started",
            OcrError::ProcessorTooOld => "the text reader does not work on this processor",
            OcrError::BadImage => "the image is empty or damaged",
            OcrError::ImageTooLarge => "the image is too large",
            OcrError::Failed => "the image could not be read",
        })
    }
}

impl std::error::Error for OcrError {}

/// Holds the loaded models. Drop it to free their memory before loading the language model.
///
/// The app can then use that memory again, but macOS still counts about 450 MB for the app. Only the
/// end of the process gives it back. See docs/ocr.md.
pub struct Reader {
    engine: OAROCR,
}

impl Reader {
    /// `folder` holds the files from scripts/fetch-ocr.py.
    pub fn load(folder: &Path) -> Result<Self, OcrError> {
        #[cfg(target_arch = "x86_64")]
        if !std::arch::is_x86_feature_detected!("avx2") {
            return Err(OcrError::ProcessorTooOld);
        }
        if !start_without_telemetry() {
            return Err(OcrError::EngineUnavailable);
        }

        // These are the settings that docs/ocr.md tested.
        let find_text = TextDetectionConfig {
            score_threshold: 0.3,
            box_threshold: 0.6,
            unclip_ratio: 1.5,
            max_candidates: 1000,
            limit_side_len: Some(64),
            limit_type: Some(LimitType::Min),
            max_side_len: Some(FIND_TEXT_SIDE),
        };
        // Keep text with a low confidence, so that the app can show it with a mark.
        let read_text = TextRecognitionConfig {
            score_threshold: 0.0,
        };
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(MAX_THREADS));
        let engine = OAROCRBuilder::new(
            folder.join("find-text.onnx"),
            folder.join("read-text.onnx"),
            folder.join("characters.txt"),
        )
        .text_detection_config(find_text)
        .text_recognition_config(read_text)
        .ort_session(OrtSessionConfig::default().with_intra_threads(threads))
        .build()
        .map_err(|_| OcrError::EngineUnavailable)?;
        Ok(Self { engine })
    }

    /// Reads one page. The lines are in order from top to bottom, and a page without text has none.
    ///
    /// `page_width` and `page_height` are the size of the page in points, as in `extraction::Page`.
    /// The positions use the same points as `extraction`, from the bottom-left corner of the image.
    ///
    /// The page must be upright. A tilt of a few degrees is fine. In a photo taken at a strong angle,
    /// this can put pieces of different table rows into one line.
    pub fn read(
        &self,
        image: &PageImage,
        page_width: f32,
        page_height: f32,
    ) -> Result<Vec<Line>, OcrError> {
        let pixels = without_transparency(image)?;
        // The engine's errors can describe the image, so they stop here.
        let page = self
            .engine
            .predict(&[pixels])
            .map_err(|_| OcrError::Failed)?
            .pop()
            .ok_or(OcrError::Failed)?;

        let found = page
            .text_regions
            .into_iter()
            .map(|region| Found {
                text: region.text.as_deref().unwrap_or_default().to_string(),
                confidence: region.confidence.unwrap_or(0.0),
                corners: region
                    .bounding_box
                    .points
                    .iter()
                    .map(|p| (p.x, p.y))
                    .collect(),
                may_be_apart: false,
            })
            .collect();

        let across = page_width / image.width as f32;
        let up = page_height / image.height as f32;
        let to_piece = |found: Found| {
            let (left, top, right, bottom) = found.edges();
            Piece {
                care: Care::new(&found.text, found.confidence),
                bounds: Bounds {
                    left: left * across,
                    bottom: page_height - bottom * up,
                    right: right * across,
                    top: page_height - top * up,
                },
                confidence: found.confidence,
                may_be_apart: found.may_be_apart,
                text: found.text,
            }
        };
        Ok(rows::group(found)
            .into_iter()
            .map(|row| Line {
                pieces: row.into_iter().map(to_piece).collect(),
            })
            .collect())
    }
}

/// The library from scripts/fetch-ocr.py cannot send usage data. This also asks ONNX Runtime to turn
/// telemetry off. It does not make Microsoft's Windows library safe to use.
///
/// Returns false if that failed. The engine must not start then.
fn start_without_telemetry() -> bool {
    static STARTED: OnceLock<bool> = OnceLock::new();
    *STARTED.get_or_init(|| {
        // SAFETY: this is only unsafe if another thread reads or changes environment variables
        // through C code at the same moment. It runs once, before ONNX Runtime starts its threads.
        unsafe { std::env::set_var("ORT_DISABLE_TELEMETRY", "1") };
        // On Windows, `ort` turns on event tracing unless the app says no.
        let Ok(environment) = ort::init().with_telemetry(false).build() else {
            return false;
        };
        environment.set_log_level(ort::logging::LogLevel::Error);
        // This fails if other code has already started the engine with its own settings.
        set_ort_environment(environment).is_ok()
    })
}

/// Checks the size of the image, and puts it on white paper.
fn without_transparency(image: &PageImage) -> Result<RgbImage, OcrError> {
    let (width, height) = (image.width, image.height);
    let pixels = u64::from(width) * u64::from(height);
    if width.max(height) > MAX_IMAGE_SIDE || pixels > MAX_IMAGE_PIXELS {
        return Err(OcrError::ImageTooLarge);
    }
    if pixels == 0 || image.rgba.len() as u64 != pixels * 4 {
        return Err(OcrError::BadImage);
    }
    let mut rgb = Vec::with_capacity(image.rgba.len() / 4 * 3);
    for pixel in image.rgba.as_chunks::<4>().0 {
        let alpha = u32::from(pixel[3]);
        for color in &pixel[..3] {
            rgb.push(((u32::from(*color) * alpha + 255 * (255 - alpha)) / 255) as u8);
        }
    }
    RgbImage::from_raw(width, height, rgb).ok_or(OcrError::BadImage)
}
