//! Makes `runtime/kza_font.bin`: the characters KZA draws, from Noto Sans Regular and Bold.
//!
//! Usage: `cargo run --release -- Regular.ttf Bold.ttf OFL.txt ../../runtime/kza_font.bin`
//! (`fetch.sh` downloads the three inputs and runs this).
//!
//! The output is read by `src/ui/font.rs` (Rust) and `runtime/kza_font.c` (C). Everything is
//! little-endian:
//!
//! ```text
//! "KZAF"  u8 version = 1  u8 faces = 2  u16 0
//! u32 notice length, notice (UTF-8: the font's copyright and the SIL Open Font License)
//! each face (Regular, then Bold):
//!   u16 units per em, i16 ascender, i16 descender, i16 line gap
//!   u16 characters, then each: u32 code point, u16 glyph (sorted by code point)
//!   u16 glyphs (glyph 0 is the box drawn for a missing character)
//!   u16 advance width of each glyph
//!   u32 offset of each glyph's outline in the data, and one more: the data's length
//!   the outlines
//! an outline: u16 contours, u16 last point of each contour, then each point:
//!   u8 flags: 1 on the curve, 2 dx is one byte, 4 dy is one byte, 8 dx is 0, 16 dy is 0
//!   dx then dy (i8 or i16, each left out when 0), relative to the previous point
//! ```
//!
//! Composite glyphs (letters built from a base and an accent) are flattened into plain
//! outlines here, so the readers know only one kind of glyph.

use std::collections::BTreeMap;
use std::fs;
use std::process::ExitCode;

/// The characters KZA can draw. Each must be in both fonts.
fn charset() -> Vec<u32> {
    let mut chars: Vec<u32> = Vec::new();
    chars.extend(0x20..=0x7E); // ASCII
    chars.extend(0xA0..=0xFF); // Latin-1: « » ° × ÷ …
    chars.extend(0x100..=0x17F); // Latin Extended-A: the Kazakh Latin alphabet (Ğ Ş Ū Ñ İ ı)
    chars.extend(0x400..=0x4FF); // Cyrillic, all Kazakh letters included
    chars.extend([
        0x2013, 0x2014, 0x2018, 0x2019, 0x201A, 0x201C, 0x201D, 0x201E, 0x2022, 0x2026, 0x2030,
        0x2032, 0x2033, 0x2039, 0x203A, 0x20AC, 0x20B8, 0x20BD, 0x2116, 0x2122, 0x2212,
    ]);
    chars
}

const NOTICE_HEAD: &str = "KZA Sans: a subset of Noto Sans Regular and Bold, made by kza-fontgen \
for the KZA programming language (https://github.com/sadykbekAzamat/kza). The glyph outlines are \
unchanged; composite glyphs are flattened.\n\n";

#[derive(Clone, Copy, Debug, PartialEq)]
struct Point {
    x: i32,
    y: i32,
    on: bool,
}

type Outline = Vec<Vec<Point>>;

struct Ttf<'a> {
    data: &'a [u8],
    tables: BTreeMap<String, (usize, usize)>,
}

fn u16_at(d: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([d[at], d[at + 1]])
}
fn i16_at(d: &[u8], at: usize) -> i16 {
    i16::from_be_bytes([d[at], d[at + 1]])
}
fn u32_at(d: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]])
}

impl<'a> Ttf<'a> {
    fn parse(data: &'a [u8]) -> Result<Ttf<'a>, String> {
        if data.len() < 12 || u32_at(data, 0) != 0x0001_0000 {
            return Err("not a TrueType font with glyf outlines".into());
        }
        let count = u16_at(data, 4) as usize;
        let mut tables = BTreeMap::new();
        for i in 0..count {
            let at = 12 + 16 * i;
            let tag = String::from_utf8_lossy(&data[at..at + 4]).into_owned();
            tables.insert(
                tag,
                (
                    u32_at(data, at + 8) as usize,
                    u32_at(data, at + 12) as usize,
                ),
            );
        }
        for needed in ["head", "hhea", "hmtx", "maxp", "loca", "glyf", "cmap"] {
            if !tables.contains_key(needed) {
                return Err(format!("no `{needed}` table"));
            }
        }
        Ok(Ttf { data, tables })
    }

    fn table(&self, tag: &str) -> usize {
        self.tables[tag].0
    }

    fn units_per_em(&self) -> u16 {
        u16_at(self.data, self.table("head") + 18)
    }

    fn metrics(&self) -> (i16, i16, i16) {
        let h = self.table("hhea");
        (
            i16_at(self.data, h + 4),
            i16_at(self.data, h + 6),
            i16_at(self.data, h + 8),
        )
    }

    fn glyph_count(&self) -> usize {
        u16_at(self.data, self.table("maxp") + 4) as usize
    }

    fn advance(&self, glyph: u16) -> u16 {
        let long = u16_at(self.data, self.table("hhea") + 34) as usize;
        let i = (glyph as usize).min(long - 1);
        u16_at(self.data, self.table("hmtx") + 4 * i)
    }

    /// The glyph's bytes in `glyf` (empty for a glyph without an outline, like the space).
    fn glyph_bytes(&self, glyph: u16) -> &'a [u8] {
        let long = i16_at(self.data, self.table("head") + 50) == 1;
        let loca = self.table("loca");
        let g = glyph as usize;
        let (start, end) = if long {
            (
                u32_at(self.data, loca + 4 * g) as usize,
                u32_at(self.data, loca + 4 * g + 4) as usize,
            )
        } else {
            (
                u16_at(self.data, loca + 2 * g) as usize * 2,
                u16_at(self.data, loca + 2 * g + 2) as usize * 2,
            )
        };
        let glyf = self.table("glyf");
        &self.data[glyf + start..glyf + end]
    }

    /// Code point → glyph, from the cmap subtable of format 12 or 4.
    fn cmap(&self) -> Result<BTreeMap<u32, u16>, String> {
        let d = self.data;
        let cm = self.table("cmap");
        let mut best: Option<(u16, usize)> = None;
        for i in 0..u16_at(d, cm + 2) as usize {
            let platform = u16_at(d, cm + 4 + 8 * i);
            let encoding = u16_at(d, cm + 6 + 8 * i);
            let sub = cm + u32_at(d, cm + 8 + 8 * i) as usize;
            let format = u16_at(d, sub);
            let unicode = platform == 0 || (platform == 3 && (encoding == 1 || encoding == 10));
            if unicode && (format == 12 || (format == 4 && best.is_none())) {
                best = Some((format, sub));
            }
        }
        let (format, sub) = best.ok_or("no Unicode cmap")?;
        let mut map = BTreeMap::new();
        if format == 12 {
            for g in 0..u32_at(d, sub + 12) as usize {
                let at = sub + 16 + 12 * g;
                let (start, end, first) = (u32_at(d, at), u32_at(d, at + 4), u32_at(d, at + 8));
                for c in start..=end {
                    map.insert(c, (first + c - start) as u16);
                }
            }
        } else {
            let segments = u16_at(d, sub + 6) as usize / 2;
            let ends = sub + 14;
            let starts = ends + 2 * segments + 2;
            let deltas = starts + 2 * segments;
            let ranges = deltas + 2 * segments;
            for k in 0..segments {
                let (start, end) = (u16_at(d, starts + 2 * k), u16_at(d, ends + 2 * k));
                let delta = u16_at(d, deltas + 2 * k);
                let range = u16_at(d, ranges + 2 * k) as usize;
                for c in start..=end {
                    if c == 0xFFFF {
                        continue;
                    }
                    let glyph = if range == 0 {
                        c.wrapping_add(delta)
                    } else {
                        let at = ranges + 2 * k + range + 2 * (c - start) as usize;
                        match u16_at(d, at) {
                            0 => 0,
                            g => g.wrapping_add(delta),
                        }
                    };
                    if glyph != 0 {
                        map.insert(c as u32, glyph);
                    }
                }
            }
        }
        Ok(map)
    }

    /// The glyph's contours, composite glyphs flattened.
    fn outline(&self, glyph: u16, depth: u32) -> Result<Outline, String> {
        if depth > 8 {
            return Err(format!("glyph {glyph}: components nested too deep"));
        }
        let b = self.glyph_bytes(glyph);
        if b.is_empty() {
            return Ok(Vec::new());
        }
        let contours = i16_at(b, 0);
        if contours >= 0 {
            return Ok(simple_outline(b, contours as usize));
        }
        // A composite: components placed with an offset and maybe a scale.
        let mut out = Vec::new();
        let mut at = 10;
        loop {
            let flags = u16_at(b, at);
            let component = u16_at(b, at + 2);
            at += 4;
            let (dx, dy) = if flags & 1 != 0 {
                let v = (i16_at(b, at) as i32, i16_at(b, at + 2) as i32);
                at += 4;
                v
            } else {
                let v = (b[at] as i8 as i32, b[at + 1] as i8 as i32);
                at += 2;
                v
            };
            if flags & 2 == 0 {
                return Err(format!(
                    "glyph {glyph}: components placed by matching points"
                ));
            }
            let f2dot14 = |at: usize| i16_at(b, at) as f64 / 16384.0;
            let (mut xx, mut xy, mut yx, mut yy) = (1.0, 0.0, 0.0, 1.0);
            if flags & 0x08 != 0 {
                xx = f2dot14(at);
                yy = xx;
                at += 2;
            } else if flags & 0x40 != 0 {
                xx = f2dot14(at);
                yy = f2dot14(at + 2);
                at += 4;
            } else if flags & 0x80 != 0 {
                xx = f2dot14(at);
                xy = f2dot14(at + 2);
                yx = f2dot14(at + 4);
                yy = f2dot14(at + 6);
                at += 8;
            }
            for contour in self.outline(component, depth + 1)? {
                out.push(
                    contour
                        .into_iter()
                        .map(|p| {
                            let (x, y) = (p.x as f64, p.y as f64);
                            Point {
                                x: (x * xx + y * yx).round() as i32 + dx,
                                y: (x * xy + y * yy).round() as i32 + dy,
                                on: p.on,
                            }
                        })
                        .collect(),
                );
            }
            if flags & 0x20 == 0 {
                break;
            }
        }
        Ok(out)
    }
}

fn simple_outline(b: &[u8], contours: usize) -> Outline {
    let ends: Vec<usize> = (0..contours)
        .map(|i| u16_at(b, 10 + 2 * i) as usize)
        .collect();
    let points = ends.last().map_or(0, |e| e + 1);
    let instructions = u16_at(b, 10 + 2 * contours) as usize;
    let mut at = 12 + 2 * contours + instructions;
    let mut flags = Vec::with_capacity(points);
    while flags.len() < points {
        let f = b[at];
        at += 1;
        flags.push(f);
        if f & 8 != 0 {
            let repeat = b[at];
            at += 1;
            for _ in 0..repeat {
                flags.push(f);
            }
        }
    }
    let mut read = |short: u8, same: u8| -> Vec<i32> {
        let mut value = 0;
        flags
            .iter()
            .map(|f| {
                if f & short != 0 {
                    let d = b[at] as i32;
                    at += 1;
                    value += if f & same != 0 { d } else { -d };
                } else if f & same == 0 {
                    value += i16_at(b, at) as i32;
                    at += 2;
                }
                value
            })
            .collect()
    };
    let xs = read(2, 16);
    let ys = read(4, 32);
    let mut out = Vec::with_capacity(contours);
    let mut start = 0;
    for end in ends {
        out.push(
            (start..=end)
                .map(|i| Point {
                    x: xs[i],
                    y: ys[i],
                    on: flags[i] & 1 != 0,
                })
                .collect(),
        );
        start = end + 1;
    }
    out
}

/// The font stores each glyph's bounding box: the outline read here, composites flattened,
/// must fill the same box (to a unit: the font rounds scaled components too).
fn check_bounds(font: &Ttf, glyph: u16, outline: &Outline) -> Result<(), String> {
    let b = font.glyph_bytes(glyph);
    if b.is_empty() {
        return Ok(());
    }
    let stored = [i16_at(b, 2), i16_at(b, 4), i16_at(b, 6), i16_at(b, 8)].map(i32::from);
    let points = outline.iter().flatten();
    let found = [
        points.clone().map(|p| p.x).min().unwrap_or(0),
        points.clone().map(|p| p.y).min().unwrap_or(0),
        points.clone().map(|p| p.x).max().unwrap_or(0),
        points.map(|p| p.y).max().unwrap_or(0),
    ];
    if stored.iter().zip(found).any(|(s, f)| (s - f).abs() > 1) {
        return Err(format!(
            "glyph {glyph}: box {found:?}, the font says {stored:?}"
        ));
    }
    Ok(())
}

fn encode_outline(outline: &Outline, out: &mut Vec<u8>) {
    out.extend((outline.len() as u16).to_le_bytes());
    let mut last = 0usize;
    for contour in outline {
        last += contour.len();
        out.extend(((last - 1) as u16).to_le_bytes());
    }
    let (mut px, mut py) = (0, 0);
    for p in outline.iter().flatten() {
        let (dx, dy) = (p.x - px, p.y - py);
        (px, py) = (p.x, p.y);
        let mut flags = p.on as u8;
        let mut bytes = Vec::new();
        for (d, small, zero) in [(dx, 2u8, 8u8), (dy, 4, 16)] {
            if d == 0 {
                flags |= zero;
            } else if (-128..=127).contains(&d) {
                flags |= small;
                bytes.push(d as i8 as u8);
            } else {
                bytes.extend((d as i16).to_le_bytes());
            }
        }
        out.push(flags);
        out.extend(bytes);
    }
}

fn face(font: &Ttf, wanted: &[u32], out: &mut Vec<u8>) -> Result<(usize, Vec<u32>), String> {
    let cmap = font.cmap()?;
    let missing: Vec<u32> = wanted
        .iter()
        .copied()
        .filter(|c| !cmap.contains_key(c))
        .collect();
    // New glyph numbers: 0 for the font's own glyph 0, then in order of first use.
    let mut order = vec![0u16];
    let mut renumber = BTreeMap::from([(0u16, 0u16)]);
    let mut chars = Vec::new();
    for &c in wanted {
        if let Some(&g) = cmap.get(&c) {
            let next = order.len() as u16;
            let n = *renumber.entry(g).or_insert_with(|| {
                order.push(g);
                next
            });
            chars.push((c, n));
        }
    }
    let (asc, desc, gap) = font.metrics();
    for v in [font.units_per_em() as i16, asc, desc, gap] {
        out.extend(v.to_le_bytes());
    }
    out.extend((chars.len() as u16).to_le_bytes());
    for (c, g) in &chars {
        out.extend(c.to_le_bytes());
        out.extend(g.to_le_bytes());
    }
    out.extend((order.len() as u16).to_le_bytes());
    for &g in &order {
        out.extend(font.advance(g).to_le_bytes());
    }
    let mut data = Vec::new();
    let mut offsets = Vec::with_capacity(order.len() + 1);
    for &g in &order {
        offsets.push(data.len() as u32);
        let outline = font.outline(g, 0)?;
        check_bounds(font, g, &outline)?;
        encode_outline(&outline, &mut data);
    }
    offsets.push(data.len() as u32);
    for o in offsets {
        out.extend(o.to_le_bytes());
    }
    out.extend(&data);
    assert!(font.glyph_count() > 0);
    Ok((order.len(), missing))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [regular, bold, license, output] = args.as_slice() else {
        eprintln!("usage: kza-fontgen Regular.ttf Bold.ttf OFL.txt kza_font.bin");
        return ExitCode::from(2);
    };
    let run = || -> Result<String, String> {
        let read = |p: &String| fs::read(p).map_err(|e| format!("{p}: {e}"));
        let (regular, bold) = (read(regular)?, read(bold)?);
        let license = String::from_utf8(read(license)?).map_err(|_| "OFL.txt is not UTF-8")?;
        let wanted = charset();
        let notice = format!("{NOTICE_HEAD}{license}");
        let mut out = b"KZAF".to_vec();
        out.extend([1u8, 2, 0, 0]);
        out.extend((notice.len() as u32).to_le_bytes());
        out.extend(notice.as_bytes());
        let mut report = String::new();
        for (name, bytes) in [("Regular", &regular), ("Bold", &bold)] {
            let font = Ttf::parse(bytes)?;
            let before = out.len();
            let (glyphs, missing) = face(&font, &wanted, &mut out)?;
            let missing: String = missing.iter().filter_map(|&c| char::from_u32(c)).collect();
            report += &format!(
                "{name}: {glyphs} glyphs, {} bytes; not in the font: {:?}\n",
                out.len() - before,
                missing
            );
        }
        fs::write(output, &out).map_err(|e| format!("{output}: {e}"))?;
        Ok(format!("{report}{output}: {} bytes", out.len()))
    };
    match run() {
        Ok(report) => {
            println!("{report}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("kza-fontgen: {e}");
            ExitCode::FAILURE
        }
    }
}
