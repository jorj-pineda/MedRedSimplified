//! Reads PDFs in a separate process that has no way out. `client` runs in the app, and the rest runs
//! in the worker process. Only macOS has a sandbox so far. On Windows, the worker does not start.
//!
//! Types that hold document content do not implement `Debug`, so that it cannot reach a log.

#[cfg(target_os = "macos")]
pub mod client;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod process;
pub mod protocol;
#[cfg(target_os = "macos")]
pub mod sandbox;
#[cfg(target_os = "macos")]
pub mod serve;
