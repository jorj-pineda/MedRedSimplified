//! Test program: an app that a test can kill while its worker is busy.
//!
//! Arguments: the worker program and the PDFium library. The PDF arrives through standard input.

use std::io::Read;
use std::path::Path;

use worker_prototype::client::Worker;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut pdf = Vec::new();
    std::io::stdin().read_to_end(&mut pdf).unwrap();
    let mut worker = Worker::start(Path::new(&args[1]), Path::new(&args[2])).unwrap();
    println!("{}", worker.pid);
    let _ = worker.open(pdf);
    println!("finished");
}
