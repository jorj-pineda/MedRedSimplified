//! Reads PDFs in a separate process that has no way out. `client` runs in the app, and the rest runs
//! in the worker process.
//!
//! Types that hold document content do not implement `Debug`, so that it cannot reach a log.

pub mod client;
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod process;
pub mod protocol;
#[cfg(target_os = "macos")]
pub mod sandbox;
pub mod serve;

#[cfg(windows)]
pub use process::let_worker_read;
