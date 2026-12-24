//! paddle <detection.onnx> <recognition.onnx> <dictionary.txt> <threads> <longest side> <image>...
//! <longest side> limits the image that finds the text. Recognition always reads the full image.
//! Prints one JSON line for each image: the text regions in reading order, with box and confidence.

use oar_ocr::core::config::OrtSessionConfig;
use oar_ocr::prelude::*;
use oar_ocr::processors::LimitType;
use serde_json::json;
use std::{env, time::Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();
    // The detection settings of PaddleOCR's own PP-OCRv5 pipeline, which uses 4000 for the longest side. The defaults of this crate
    // shrink each page to 960 pixels, which is too small for a page of 10-point text.
    let detection = TextDetectionConfig {
        score_threshold: 0.3,
        box_threshold: 0.6,
        unclip_ratio: 1.5,
        max_candidates: 1000,
        limit_side_len: Some(64),
        limit_type: Some(LimitType::Min),
        max_side_len: Some(args[5].parse()?),
    };
    let threads: usize = args[4].parse()?;
    let engine = OAROCRBuilder::new(args[1].as_str(), args[2].as_str(), args[3].as_str())
        .text_detection_config(detection)
        .text_recognition_config(TextRecognitionConfig {
            score_threshold: 0.0,
        })
        .ort_session(OrtSessionConfig::default().with_intra_threads(threads))
        .build()?;

    for path in &args[6..] {
        let image = load_image(path)?;
        let start = Instant::now();
        let pages = engine.predict(&[image])?;
        let seconds = start.elapsed().as_secs_f64();
        let items: Vec<_> = pages[0]
            .text_regions
            .iter()
            .filter_map(|region| {
                let text = region.text.as_ref()?;
                let corners: Vec<_> = region.bounding_box.points.iter().map(|p| [p.x, p.y]).collect();
                Some(json!({ "text": text.as_ref(), "confidence": region.confidence, "box": corners }))
            })
            .collect();
        println!(
            "{}",
            json!({ "image": path, "seconds": seconds, "items": items })
        );
    }
    Ok(())
}
