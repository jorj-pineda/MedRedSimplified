//! The worker process. Its only argument is the path of the PDFium library.

use std::path::Path;

use worker_prototype::serve;

fn main() -> std::io::Result<()> {
    let library = std::env::args_os().nth(1).unwrap_or_default();
    let reader = serve::prepare(Path::new(&library));
    serve::run(&reader)
}
