//! Graphics and UI (KZA 0.7): what `терезе`, `мәтін_сал` and the other drawing functions
//! are built from. See `docs/UI.md`.
//!
//! - [`font`]: the font, its glyph outlines and the width of text.
//! - [`render`]: drawing shapes and text into a picture, pixel for pixel like the C runtime.
//! - [`session`]: a program's window, its input and where its frames go.

pub mod font;
pub mod render;
pub mod session;
