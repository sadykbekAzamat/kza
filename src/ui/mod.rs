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
#[cfg(target_os = "macos")]
mod macos;
pub mod render;
pub mod session;
#[cfg(windows)]
mod windows;
#[cfg(unix)]
mod x11;
