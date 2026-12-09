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

/// The screen's size in points over X11 (Linux, and macOS with `KZA_UI_X11=1`): `Some` when X11
/// is this system's way and a server answers, `Some((0, 0))` when it is but none does; `None`
/// where X11 is not used.
#[cfg(unix)]
pub(crate) fn x11_screen() -> Option<(i64, i64)> {
    x11::wanted().then(|| x11::screen_size().unwrap_or((0, 0)))
}
#[cfg(unix)]
pub(crate) mod x11_clip;
