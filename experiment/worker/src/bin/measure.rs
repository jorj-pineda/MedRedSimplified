//! Measures the worker. Arguments: the worker program, the PDFium library, the number of runs, and
//! one or more PDFs. It prints no document text.

use std::path::Path;
use std::time::{Duration, Instant};

use worker_prototype::client::Worker;

struct Run {
    start: Duration,
    open: Duration,
    draw: Duration,
    ready_memory: u64,
    peak_memory: u64,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let runs: usize = args[3].parse().unwrap();
    for path in &args[4..] {
        let pdf = std::fs::read(path).unwrap();
        let results: Vec<Run> = (0..runs).map(|_| run(&args[1], &args[2], &pdf)).collect();
        println!("{path}, {runs} runs: median (lowest to highest)");
        let ms = |value: Duration| value.as_secs_f64() * 1000.0;
        let mb = |value: u64| value as f64 / 1e6;
        show("start, ms", results.iter().map(|r| ms(r.start)).collect());
        show(
            "read text, ms",
            results.iter().map(|r| ms(r.open)).collect(),
        );
        show(
            "draw page 1, ms",
            results.iter().map(|r| ms(r.draw)).collect(),
        );
        show(
            "peak when ready, MB",
            results.iter().map(|r| mb(r.ready_memory)).collect(),
        );
        show(
            "peak at the end, MB",
            results.iter().map(|r| mb(r.peak_memory)).collect(),
        );
    }
}

fn run(program: &str, library: &str, pdf: &[u8]) -> Run {
    let time = Instant::now();
    let mut worker = Worker::start(Path::new(program), Path::new(library)).unwrap();
    let start = time.elapsed();
    let ready_memory = peak_memory(worker.pid);
    let time = Instant::now();
    worker.open(pdf.to_vec()).unwrap();
    let open = time.elapsed();
    let time = Instant::now();
    worker.draw(0).unwrap();
    let draw = time.elapsed();
    Run {
        start,
        open,
        draw,
        ready_memory,
        peak_memory: peak_memory(worker.pid),
    }
}

/// The highest "physical footprint" so far, which is the number that Activity Monitor shows.
fn peak_memory(pid: u32) -> u64 {
    // SAFETY: the structure holds only numbers, and the pointer is valid during the call.
    unsafe {
        let mut usage: libc::rusage_info_v4 = std::mem::zeroed();
        let pointer = (&raw mut usage).cast();
        let result = libc::proc_pid_rusage(pid as i32, libc::RUSAGE_INFO_V4, pointer);
        assert_eq!(result, 0, "could not measure the worker");
        usage.ri_lifetime_max_phys_footprint
    }
}

fn show(name: &str, mut values: Vec<f64>) {
    values.sort_by(f64::total_cmp);
    let (lowest, highest) = (values[0], values[values.len() - 1]);
    println!(
        "  {name}: {:.1} ({lowest:.1} to {highest:.1})",
        values[values.len() / 2]
    );
}
