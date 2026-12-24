//! tess <data folder> <best|fast> <page segmentation mode> <image>...
//! Prints one JSON line for each image: the words in Tesseract's own order, with box and confidence.

use serde_json::json;
use std::{env, time::Instant};
use tesseract_rs::{TessPageSegMode, TesseractAPI};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();
    let api = TesseractAPI::new();
    api.init(&args[1], &args[2])?;
    api.set_page_seg_mode(match args[3].as_str() {
        "3" => TessPageSegMode::PSM_AUTO,
        "4" => TessPageSegMode::PSM_SINGLE_COLUMN,
        "6" => TessPageSegMode::PSM_SINGLE_BLOCK,
        other => return Err(format!("unknown mode {other}").into()),
    })?;

    for path in &args[4..] {
        let image = image::open(path)?.to_rgb8();
        let (width, height) = (image.width() as i32, image.height() as i32);
        let start = Instant::now();
        api.set_image(&image, width, height, 3, 3 * width)?;
        api.recognize()?;
        let table = api.get_tsv_text(0)?;
        let seconds = start.elapsed().as_secs_f64();

        // Columns: level, page, block, paragraph, line, word, left, top, width, height, confidence, text.
        let items: Vec<_> = table
            .lines()
            .map(|line| line.split('\t').collect::<Vec<_>>())
            .filter(|cells| cells.len() == 12 && cells[0] == "5" && !cells[11].trim().is_empty())
            .map(|cells| {
                let number = |i: usize| cells[i].parse::<f64>().unwrap_or(0.0);
                let (x, y, w, h) = (number(6), number(7), number(8), number(9));
                json!({
                    "text": cells[11],
                    "confidence": number(10) / 100.0,
                    "line": format!("{}.{}.{}", cells[2], cells[3], cells[4]),
                    "box": [[x, y], [x + w, y], [x + w, y + h], [x, y + h]],
                })
            })
            .collect();
        println!(
            "{}",
            json!({ "image": path, "seconds": seconds, "items": items })
        );
    }
    Ok(())
}
