//! Reads one page image, and prints the lines, the marks, and the time.
//!
//! cargo run --release -p ocr --example read -- <image.png>
//!
//! This prints the text, so use invented text only.

use std::error::Error;
use std::path::Path;
use std::time::Instant;

use ocr::{Care, Reader};

#[path = "../tests/common/mod.rs"]
mod common;

fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args().nth(1).ok_or("name a PNG file")?;
    let image = common::open(Path::new(&path))?;
    let start = Instant::now();
    let reader = Reader::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ocr-files"))?;
    println!("loaded in {:.2} s", start.elapsed().as_secs_f32());

    let start = Instant::now();
    let lines = reader.read(&image, 612.0, 792.0)?;
    let seconds = start.elapsed().as_secs_f32();
    for piece in lines.iter().flat_map(|line| &line.pieces) {
        let Care {
            low_confidence,
            letter_for_digit,
            unusual_number,
            flag,
        } = piece.care;
        let marks: String = [
            (low_confidence, " [low confidence]"),
            (letter_for_digit, " [letter for digit]"),
            (unusual_number, " [unusual number]"),
            (flag, " [flag]"),
            (piece.may_be_apart, " [may be apart]"),
        ]
        .into_iter()
        .filter_map(|(is_set, name)| is_set.then_some(name))
        .collect();
        println!("{:.3} {}{marks}", piece.confidence, piece.text);
    }
    println!("{} lines, read in {seconds:.2} s", lines.len());
    Ok(())
}
