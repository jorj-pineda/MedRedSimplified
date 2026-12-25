//! Prototype of a sandboxed PDF worker for macOS. `client` runs in the app, and the rest runs in
//! the worker process.
//!
//! Types that hold document content do not implement `Debug`, so that it cannot reach a log.

#[cfg(not(target_os = "macos"))]
compile_error!("this prototype only has a macOS sandbox");

pub mod client;
pub mod protocol;
pub mod sandbox;
pub mod serve;
