//! KZA's font: Noto Sans Regular and Bold, about 600 characters each (Latin, Cyrillic with
//! every Kazakh letter, punctuation), from `runtime/kza_font.bin`. The format is described in
//! `tools/fontgen/src/main.rs`, which makes the file. `runtime/kza_font.c` reads the same
//! bytes for native programs; the two must agree on every number (the tests compare them).

use std::sync::OnceLock;

/// The font file, as made by `tools/fontgen`.
pub const DATA: &[u8] = include_bytes!("../../runtime/kza_font.bin");

/// The C reader of the same file, for native programs that draw (after [`c_array`]).
pub const C_SOURCE: &str = include_str!("../../runtime/kza_font.c");

/// A point of a glyph's outline, in font units (y up). Between two points on the curve the
/// outline is a line; a point off the curve is the control point of a quadratic curve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
    pub on: bool,
}

/// A glyph's outline: closed contours.
pub type Outline = Vec<Vec<Point>>;

/// Regular or Bold.
pub struct Face {
    pub units_per_em: u16,
    pub ascender: i16,
    pub descender: i16,
    pub line_gap: i16,
    /// `(code point u32, glyph u16)` records, sorted by code point.
    chars: &'static [u8],
    advances: &'static [u8],
    offsets: &'static [u8],
    outlines: &'static [u8],
}

pub struct Font {
    pub regular: Face,
    pub bold: Face,
    /// The font's copyright and licence (SIL Open Font License 1.1).
    pub notice: &'static str,
}

fn u16_at(d: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([d[at], d[at + 1]])
}

fn u32_at(d: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]])
}

/// The font, read once.
pub fn font() -> &'static Font {
    static FONT: OnceLock<Font> = OnceLock::new();
    FONT.get_or_init(|| parse(DATA))
}

fn parse(d: &'static [u8]) -> Font {
    assert!(
        d.starts_with(b"KZAF") && d[4] == 1 && d[5] == 2,
        "kza_font.bin: unknown format"
    );
    let notice_len = u32_at(d, 8) as usize;
    let notice = std::str::from_utf8(&d[12..12 + notice_len]).expect("the notice is UTF-8");
    let mut at = 12 + notice_len;
    let mut face = || {
        let (units_per_em, ascender, descender, line_gap) = (
            u16_at(d, at),
            u16_at(d, at + 2) as i16,
            u16_at(d, at + 4) as i16,
            u16_at(d, at + 6) as i16,
        );
        let char_count = u16_at(d, at + 8) as usize;
        let chars = &d[at + 10..at + 10 + 6 * char_count];
        at += 10 + 6 * char_count;
        let glyphs = u16_at(d, at) as usize;
        let advances = &d[at + 2..at + 2 + 2 * glyphs];
        let offsets = &d[at + 2 + 2 * glyphs..at + 2 + 6 * glyphs + 4];
        at += 6 + 6 * glyphs;
        let len = u32_at(offsets, 4 * glyphs) as usize;
        let outlines = &d[at..at + len];
        at += len;
        Face {
            units_per_em,
            ascender,
            descender,
            line_gap,
            chars,
            advances,
            offsets,
            outlines,
        }
    };
    let regular = face();
    let bold = face();
    Font {
        regular,
        bold,
        notice,
    }
}

impl Font {
    pub fn face(&self, bold: bool) -> &Face {
        if bold {
            &self.bold
        } else {
            &self.regular
        }
    }
}

impl Face {
    pub fn glyph_count(&self) -> usize {
        self.advances.len() / 2
    }

    /// The glyph for a character; 0 (a box) when the font does not have it.
    pub fn glyph(&self, c: char) -> u16 {
        let (mut lo, mut hi) = (0, self.chars.len() / 6);
        while lo < hi {
            let mid = (lo + hi) / 2;
            let code = u32_at(self.chars, 6 * mid);
            if code == c as u32 {
                return u16_at(self.chars, 6 * mid + 4);
            }
            if code < c as u32 {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        0
    }

    pub fn has(&self, c: char) -> bool {
        self.glyph(c) != 0
    }

    /// How far the pen moves after the glyph, in font units.
    pub fn advance(&self, glyph: u16) -> u16 {
        u16_at(self.advances, 2 * glyph as usize)
    }

    pub fn outline(&self, glyph: u16) -> Outline {
        let start = u32_at(self.offsets, 4 * glyph as usize) as usize;
        let d = &self.outlines[start..];
        let contours = u16_at(d, 0) as usize;
        let mut ends: Vec<usize> = (0..contours)
            .map(|i| u16_at(d, 2 + 2 * i) as usize)
            .collect();
        let mut at = 2 + 2 * contours;
        let (mut x, mut y) = (0i32, 0i32);
        let mut out = Vec::with_capacity(contours);
        let mut contour = Vec::new();
        let total = ends.last().map_or(0, |e| e + 1);
        ends.reverse();
        for i in 0..total {
            let flags = d[at];
            at += 1;
            for (value, small, zero) in [(&mut x, 2u8, 8u8), (&mut y, 4, 16)] {
                if flags & zero != 0 {
                } else if flags & small != 0 {
                    *value += d[at] as i8 as i32;
                    at += 1;
                } else {
                    *value += u16_at(d, at) as i16 as i32;
                    at += 2;
                }
            }
            contour.push(Point {
                x,
                y,
                on: flags & 1 != 0,
            });
            if ends.last() == Some(&i) {
                ends.pop();
                out.push(std::mem::take(&mut contour));
            }
        }
        out
    }

    /// The widest line of `text`, in font units. A tab is four spaces; other control
    /// characters take no room (a character the font lacks is a box and does).
    pub fn text_units(&self, text: &str) -> u64 {
        let space = self.advance(self.glyph(' ')) as u64;
        let mut widest = 0;
        let mut line = 0u64;
        for c in text.chars() {
            match c {
                '\n' => {
                    widest = widest.max(line);
                    line = 0;
                }
                '\t' => line += 4 * space,
                c if (c as u32) < 0x20 => {}
                c => line += self.advance(self.glyph(c)) as u64,
            }
        }
        widest.max(line)
    }

    /// Font units → points, for text `size` points high (the size of the em square).
    pub fn scale(&self, units: u64, size: f64) -> f64 {
        units as f64 * size / self.units_per_em as f64
    }

    /// From one line's top to the next one's, for text `size` points high.
    pub fn line_height(&self, size: f64) -> f64 {
        let units = self.ascender as i64 - self.descender as i64 + self.line_gap as i64;
        units as f64 * size / self.units_per_em as f64
    }
}

/// `мәтін_ені(мәтін, өлшем)`: how wide the text is in points.
pub fn text_width(text: &str, size: f64, bold: bool) -> f64 {
    let face = font().face(bold);
    face.scale(face.text_units(text), size)
}

/// The font file as a C array, `kza_font_data`, for `runtime/kza_font.c`.
pub fn c_array() -> String {
    let mut out = String::with_capacity(DATA.len() * 4 + 200);
    out.push_str(
        "/* runtime/kza_font.bin: Noto Sans, SIL Open Font License 1.1 (kzrunb licenses) */\n",
    );
    out.push_str(&format!(
        "#define KZA_FONT_SIZE {}\nstatic const unsigned char kza_font_data[KZA_FONT_SIZE] = {{\n",
        DATA.len()
    ));
    for chunk in DATA.chunks(32) {
        let line: Vec<String> = chunk.iter().map(|b| b.to_string()).collect();
        out.push_str(&line.join(","));
        out.push_str(",\n");
    }
    out.push_str("};\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kazakh_letter_is_in_both_faces() {
        for c in "ӘәҒғҚқҢңӨөҰұҮүҺһІіАаЯяЁёÄäĞğŞşŪūÑñİı«»—…№₸".chars()
        {
            assert!(font().regular.has(c), "{c} in Regular");
            assert!(font().bold.has(c), "{c} in Bold");
        }
        assert!(
            !font().regular.has('→'),
            "arrows are drawn as shapes, not text"
        );
        assert_eq!(font().regular.glyph('→'), 0);
    }

    #[test]
    fn metrics_and_widths() {
        let f = font();
        assert_eq!(f.regular.units_per_em, 1000);
        assert!(f.regular.ascender > 0 && f.regular.descender < 0);
        let w = text_width("Сәлем, әлем!", 16.0, false);
        assert!(w > 60.0 && w < 120.0, "{w}");
        assert!(text_width("Сәлем", 16.0, true) > text_width("Сәлем", 16.0, false));
        assert_eq!(text_width("", 16.0, false), 0.0);
        assert_eq!(
            text_width("аб\nа", 10.0, false),
            text_width("аб", 10.0, false)
        );
        assert_eq!(
            text_width("\t", 10.0, false),
            4.0 * text_width(" ", 10.0, false)
        );
        // Twice the size, twice the width.
        assert_eq!(
            text_width("KZA", 32.0, false),
            2.0 * text_width("KZA", 16.0, false)
        );
        assert!(f.regular.line_height(16.0) > 16.0);
    }

    #[test]
    fn outlines() {
        let f = &font().regular;
        let o = f.outline(f.glyph('О'));
        assert_eq!(o.len(), 2, "О has an outer and an inner contour");
        assert!(o.iter().all(|c| c.len() > 3));
        assert!(f.outline(f.glyph(' ')).is_empty());
        // Ә is a composite in Noto Sans: flattened by the generator.
        assert!(!f.outline(f.glyph('Ә')).is_empty());
        for g in 0..f.glyph_count() as u16 {
            for p in f.outline(g).iter().flatten() {
                assert!(p.x.abs() < 3000 && p.y.abs() < 3000, "glyph {g}");
            }
        }
        assert!(
            !f.outline(0).is_empty(),
            "glyph 0 is the box for missing characters"
        );
    }

    #[test]
    fn notice_and_c_array() {
        assert!(font().notice.contains("SIL OPEN FONT LICENSE Version 1.1"));
        assert!(font().notice.contains("Noto Project Authors"));
        let c = c_array();
        assert!(c.is_ascii());
        assert!(c.contains(&format!("#define KZA_FONT_SIZE {}", DATA.len())));
    }
}
