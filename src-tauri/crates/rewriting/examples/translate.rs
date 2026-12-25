//! Translates each line of a text file and prints the result. Use it to test a change to the
//! prompt, the model, or the checks. It prints document text, so use invented text only.
//!
//! cargo run --release -p rewriting --example translate -- <model.gguf> <text file>

use std::path::Path;
use std::time::Instant;

use rewriting::{DateOrder, Model, Translation};

fn main() {
    let mut arguments = std::env::args().skip(1);
    let (Some(model), Some(file)) = (arguments.next(), arguments.next()) else {
        panic!("usage: translate <model.gguf> <text file>");
    };
    let text = std::fs::read_to_string(file).expect("cannot read the text file");
    let dates = DateOrder::of_document(&text);

    let start = Instant::now();
    let model = Model::load(Path::new(&model), || true).expect("cannot load the model");
    println!("Loaded in {:.1} s\n", start.elapsed().as_secs_f32());

    let start = Instant::now();
    let (mut translated, mut total) = (0, 0);
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        total += 1;
        println!("{line}");
        match model.translate(line, dates, || true) {
            Translation::Verified(rewrite) => {
                translated += 1;
                println!("  {}", rewrite.text());
            }
            Translation::Original(reason) => println!("  ORIGINAL: {reason:?}"),
        }
    }
    let seconds = start.elapsed().as_secs_f32();
    println!("\nTranslated {translated} of {total} lines in {seconds:.1} s");
}
