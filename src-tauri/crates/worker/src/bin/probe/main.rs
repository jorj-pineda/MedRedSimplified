#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

fn main() {
    #[cfg(target_os = "macos")]
    macos::main();
    #[cfg(windows)]
    windows::main();
}
