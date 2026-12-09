//! Graphics and UI (KZA 0.7): what `терезе`, `мәтін_сал` and the other drawing functions
//! are built from. See `docs/UI.md`.
//!
//! - [`font`]: the font, its glyph outlines and the width of text.
//! - [`render`]: drawing shapes and text into a picture, pixel for pixel like the C runtime.
//! - [`session`]: a program's window, its input and where its frames go.
//! - [`host`]: the main thread that shows a real window for `kzrunb run` (`macos`, `windows`,
//!   `x11`).

pub mod font;
pub mod host;
pub mod image;

/// `жүйе()`: the system the program runs on.
pub fn system_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_family = "wasm") {
        "веб"
    } else {
        "unix"
    }
}
#[cfg(target_os = "macos")]
pub(crate) mod macos;
pub mod render;
pub mod session;
#[cfg(windows)]
pub(crate) mod windows;
#[cfg(unix)]
mod x11;
