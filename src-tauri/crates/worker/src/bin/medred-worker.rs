//! The worker process. Its only argument is the path of the PDFium library.

fn main() -> std::io::Result<()> {
    let library = std::env::args_os().nth(1).unwrap_or_default();
    let reader = worker::serve::prepare(std::path::Path::new(&library));
    worker::serve::run(&reader)
}
