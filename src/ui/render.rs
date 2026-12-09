//! The renderer: KZA draws every pixel of a window itself, so that a frame is the same bytes
//! in `kzrunb run`, in a native program and in the playground. `runtime/kza_render.c` is the
//! same code in C; the tests compare the two pixel for pixel.
//!
//! Rules both follow:
//! - A coordinate in points becomes an integer once: `floor(v × scale × 256 + 0.5)`, in 1/256
//!   of a pixel (clamped to ±2²⁶). Everything after that is integer arithmetic.
//! - Coverage: each pixel row is sampled at 16 heights (`row × 256 + 8 + 16k`); at each, a
//!   shape covers intervals of x, counted exactly in 1/256 pixel. A pixel's coverage is the
//!   sum, 0..=4096, turned into 0..=255 as `(sum × 255 + 2048) / 4096`.
//! - Circles and rounded corners use an integer square root; text is a polygon of the glyph
//!   outlines (quadratic curves cut into lines) filled by the non-zero rule.
//! - Blending: `a = (alpha × coverage + 127) / 255`, then each channel
//!   `(src × a + dst × (255 − a) + 127) / 255`.

use std::collections::HashMap;

use super::font::{font, Face};

/// The same renderer in C, for native programs (after `font::c_array()` and
/// `font::C_SOURCE`).
pub const C_SOURCE: &str = include_str!("../../runtime/kza_render.c");

/// Colours are `0xAARRGGBB`.
pub type Color = u32;

const SUB: i64 = 16;
const LIMIT: i64 = 1 << 26;

/// `floor(a / b)` for `b > 0`.
fn fdiv(a: i64, b: i64) -> i64 {
    a.div_euclid(b)
}

/// The integer square root: the largest `r` with `r × r ≤ n`.
pub fn isqrt(n: u64) -> u64 {
    let (mut x, mut r, mut bit) = (n, 0u64, 1u64 << 62);
    while bit > n {
        bit >>= 2;
    }
    while bit != 0 {
        if x >= r + bit {
            x -= r + bit;
            r = (r >> 1) + bit;
        } else {
            r >>= 1;
        }
        bit >>= 2;
    }
    r
}

/// Points → 1/256 pixel.
fn fixed(v: f64, scale: f64) -> i64 {
    let t = v * scale * 256.0 + 0.5;
    if t.is_nan() {
        0
    } else if t >= LIMIT as f64 {
        LIMIT
    } else if t <= -LIMIT as f64 {
        -LIMIT
    } else {
        t.floor() as i64
    }
}

/// `"#rrggbb"`, `"#rrggbbaa"` or a colour's Kazakh name → `0xAARRGGBB`.
pub fn parse_color(text: &str) -> Option<Color> {
    let named = match text {
        "қара" => Some(0xFF00_0000),
        "ақ" => Some(0xFFFF_FFFF),
        "сұр" => Some(0xFF9E_9E9E),
        "қызыл" => Some(0xFFE5_3935),
        "қызғылт сары" => Some(0xFFFB_8C00),
        "сары" => Some(0xFFFD_D835),
        "жасыл" => Some(0xFF43_A047),
        "көгілдір" => Some(0xFF29_B6F6),
        "көк" => Some(0xFF1E_88E5),
        "күлгін" => Some(0xFF8E_24AA),
        "қызғылт" => Some(0xFFEC_407A),
        "қоңыр" => Some(0xFF6D_4C41),
        "мөлдір" => Some(0x0000_0000),
        _ => None,
    };
    if named.is_some() {
        return named;
    }
    let hex = text.strip_prefix('#')?;
    if !(hex.len() == 6 || hex.len() == 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(hex, 16).ok()?;
    Some(if hex.len() == 6 {
        0xFF00_0000 | v
    } else {
        v.rotate_right(8)
    })
}

/// The colours a program can name, for error messages.
pub const COLOR_NAMES: &str =
    "қара, ақ, сұр, қызыл, қызғылт сары, сары, жасыл, көгілдір, көк, күлгін, қызғылт, қоңыр, мөлдір";

/// One pixel row being covered: full pixels go into `diff` (a running sum), the partly
/// covered pixels at the ends of intervals into `extra`; `lo..hi` is what was touched.
struct Row {
    diff: Vec<i64>,
    extra: Vec<i64>,
    lo: usize,
    hi: usize,
}

impl Row {
    fn new(width: usize) -> Row {
        Row {
            diff: vec![0; width + 1],
            extra: vec![0; width + 1],
            lo: usize::MAX,
            hi: 0,
        }
    }

    /// Adds the interval `[xa, xb)` (1/256 pixel) of one sample line.
    fn span(&mut self, xa: i64, xb: i64, width: usize) {
        let xa = xa.max(0);
        let xb = xb.min(width as i64 * 256);
        if xa >= xb {
            return;
        }
        let (pa, pb) = ((xa >> 8) as usize, ((xb - 1) >> 8) as usize);
        self.lo = self.lo.min(pa);
        self.hi = self.hi.max(pb + 1);
        if pa == pb {
            self.extra[pa] += xb - xa;
            return;
        }
        self.extra[pa] += 256 - (xa & 255);
        self.extra[pb] += ((xb - 1) & 255) + 1;
        if pa + 1 < pb {
            self.diff[pa + 1] += 256;
            self.diff[pb] -= 256;
        }
    }

    /// The coverage (0..=255) of the touched pixels, from the first one, which it returns;
    /// the row is clear again afterwards.
    fn take(&mut self, out: &mut Vec<u8>) -> usize {
        out.clear();
        let (lo, hi) = (self.lo, self.hi);
        if lo >= hi {
            return 0;
        }
        let mut run = 0;
        for i in lo..hi {
            run += self.diff[i];
            let sum = (run + self.extra[i]).clamp(0, 4096);
            out.push(((sum * 255 + 2048) / 4096) as u8);
            self.diff[i] = 0;
            self.extra[i] = 0;
        }
        self.lo = usize::MAX;
        self.hi = 0;
        lo
    }
}

/// What a shape covers on one sample line: up to two intervals.
type Spans = [(i64, i64); 2];
const NONE: (i64, i64) = (0, 0);

/// A rectangle with rounded corners (radius 0: sharp), as intervals at height `sy`.
fn round_rect_span(x0: i64, y0: i64, x1: i64, y1: i64, r: i64, sy: i64) -> (i64, i64) {
    if sy < y0 || sy >= y1 || x0 >= x1 {
        return NONE;
    }
    let r = r.min((x1 - x0) / 2).min((y1 - y0) / 2).max(0);
    let d = if sy < y0 + r {
        y0 + r - sy
    } else if sy >= y1 - r {
        sy - (y1 - r)
    } else {
        0
    };
    if d == 0 {
        return (x0, x1);
    }
    let inset = r - isqrt((r * r - d * d).max(0) as u64) as i64;
    (x0 + inset, x1 - inset)
}

fn circle_span(cx: i64, cy: i64, r: i64, sy: i64) -> (i64, i64) {
    let d = sy - cy;
    if r <= 0 || d.abs() > r {
        return NONE;
    }
    let half = isqrt((r * r - d * d) as u64) as i64;
    (cx - half, cx + half)
}

/// The points within `hw` of the segment from (x0, y0) to (x1, y1): a band and two round
/// ends. The three parts of a convex shape meet a line in one interval.
fn capsule_span(x0: i64, y0: i64, x1: i64, y1: i64, hw: i64, sy: i64) -> (i64, i64) {
    let mut lo = i64::MAX;
    let mut hi = i64::MIN;
    let mut take = |(a, b): (i64, i64)| {
        if a < b {
            lo = lo.min(a);
            hi = hi.max(b);
        }
    };
    take(circle_span(x0, y0, hw, sy));
    take(circle_span(x1, y1, hw, sy));
    let (dx, dy) = (x1 - x0, y1 - y0);
    let len2 = dx * dx + dy * dy;
    if len2 > 0 && hw > 0 {
        let len = isqrt(len2 as u64) as i64;
        let ty = sy - y0;
        // |dx·ty − dy·(x − x0)| ≤ hw·len, and 0 ≤ dx·(x − x0) + dy·ty ≤ len².
        let (mut a, mut b) = (i64::MIN, i64::MAX);
        let mut within = true;
        let mut bound = |num_lo: i64, num_hi: i64, den: i64| {
            // num_lo ≤ den·u ≤ num_hi, u = x − x0
            if den == 0 {
                if num_lo > 0 || num_hi < 0 {
                    within = false;
                }
                return;
            }
            let (l, h) = if den > 0 {
                (-fdiv(-num_lo, den), fdiv(num_hi, den))
            } else {
                (-fdiv(num_hi, -den), fdiv(-num_lo, -den))
            };
            a = a.max(l);
            b = b.min(h);
        };
        // −hw·len ≤ dx·ty − dy·u ≤ hw·len  ⇔  dx·ty − hw·len ≤ dy·u ≤ dx·ty + hw·len
        bound(dx * ty - hw * len, dx * ty + hw * len, dy);
        // −dy·ty ≤ dx·u ≤ len² − dy·ty
        bound(-dy * ty, len2 - dy * ty, dx);
        if within && a <= b {
            take((x0 + a, x0 + b + 1));
        }
    }
    if lo < hi {
        (lo, hi)
    } else {
        NONE
    }
}

/// A glyph drawn once at a size: coverage and where it goes from the pen (whole pixels).
struct Mask {
    left: i64,
    top: i64,
    width: usize,
    height: usize,
    alpha: Vec<u8>,
}

/// Cuts the glyph's outline into line segments, in 1/256 pixel, y down, origin at the pen
/// on the baseline.
fn glyph_edges(face: &Face, glyph: u16, size64: i64) -> Vec<(i64, i64, i64, i64)> {
    let upm = face.units_per_em as i64;
    let px = |v: i32| fdiv(v as i64 * size64 * 4, upm);
    let mut edges = Vec::new();
    for contour in face.outline(glyph) {
        let n = contour.len();
        if n < 2 {
            continue;
        }
        let pts: Vec<(i64, i64, bool)> =
            contour.iter().map(|p| (px(p.x), px(-p.y), p.on)).collect();
        // Start on a point on the curve (or between two control points).
        let start = pts.iter().position(|p| p.2).unwrap_or(0);
        let first = if pts[start].2 {
            (pts[start].0, pts[start].1)
        } else {
            let last = pts[n - 1];
            (fdiv(last.0 + pts[0].0, 2), fdiv(last.1 + pts[0].1, 2))
        };
        let mut pen = first;
        // With no point on the curve, the first control point is pts[0], and the loop stops
        // before coming back to it.
        let (mut control, count) = if pts[start].2 {
            (None, n)
        } else {
            (Some((pts[0].0, pts[0].1)), n - 1)
        };
        for k in 1..=count {
            let p = pts[(start + k) % n];
            let point = (p.0, p.1);
            match (p.2, control) {
                (true, None) => {
                    edges.push((pen.0, pen.1, point.0, point.1));
                    pen = point;
                }
                (true, Some(c)) => {
                    quad(&mut edges, pen, c, point);
                    pen = point;
                    control = None;
                }
                (false, None) => control = Some(point),
                (false, Some(c)) => {
                    let mid = (fdiv(c.0 + point.0, 2), fdiv(c.1 + point.1, 2));
                    quad(&mut edges, pen, c, mid);
                    pen = mid;
                    control = Some(point);
                }
            }
        }
        match control {
            Some(c) => quad(&mut edges, pen, c, first),
            None if pen != first => edges.push((pen.0, pen.1, first.0, first.1)),
            None => {}
        }
    }
    edges
}

/// A quadratic curve as line segments, enough that it is off by at most about 1/10 pixel.
fn quad(edges: &mut Vec<(i64, i64, i64, i64)>, p0: (i64, i64), c: (i64, i64), p1: (i64, i64)) {
    let dev = (p0.0 - 2 * c.0 + p1.0).abs() + (p0.1 - 2 * c.1 + p1.1).abs();
    let n = (1 + isqrt((dev / 100) as u64) as i64).min(64);
    let mut prev = p0;
    for i in 1..=n {
        let (a, b, t) = ((n - i) * (n - i), 2 * i * (n - i), i * i);
        let nn = n * n;
        let p = (
            fdiv(a * p0.0 + b * c.0 + t * p1.0, nn),
            fdiv(a * p0.1 + b * c.1 + t * p1.1, nn),
        );
        edges.push((prev.0, prev.1, p.0, p.1));
        prev = p;
    }
}

fn render_mask(edges: &[(i64, i64, i64, i64)]) -> Mask {
    if edges.is_empty() {
        return Mask {
            left: 0,
            top: 0,
            width: 0,
            height: 0,
            alpha: Vec::new(),
        };
    }
    let min_x = edges.iter().map(|e| e.0.min(e.2)).min().unwrap();
    let max_x = edges.iter().map(|e| e.0.max(e.2)).max().unwrap();
    let min_y = edges.iter().map(|e| e.1.min(e.3)).min().unwrap();
    let max_y = edges.iter().map(|e| e.1.max(e.3)).max().unwrap();
    let left = fdiv(min_x, 256);
    let top = fdiv(min_y, 256);
    let width = (fdiv(max_x + 255, 256) - left).max(0) as usize;
    let height = (fdiv(max_y + 255, 256) - top).max(0) as usize;
    let mut alpha = vec![0u8; width * height];
    let mut row = Row::new(width);
    let mut crossings: Vec<(i64, i64)> = Vec::new();
    let mut out = Vec::with_capacity(width);
    for y in 0..height {
        for k in 0..SUB {
            let sy = (top + y as i64) * 256 + 8 + 16 * k;
            crossings.clear();
            for &(x0, y0, x1, y1) in edges {
                if y0 == y1 {
                    continue;
                }
                let (dir, xa, ya, xb, yb) = if y0 < y1 {
                    (1, x0, y0, x1, y1)
                } else {
                    (-1, x1, y1, x0, y0)
                };
                if sy < ya || sy >= yb {
                    continue;
                }
                let x = xa + fdiv((sy - ya) * (xb - xa), yb - ya);
                crossings.push((x - left * 256, dir));
            }
            crossings.sort_unstable();
            let mut winding = 0;
            let mut from = 0;
            for &(x, dir) in &crossings {
                if winding == 0 {
                    from = x;
                }
                winding += dir;
                if winding == 0 {
                    row.span(from, x, width);
                }
            }
        }
        let from = row.take(&mut out);
        alpha[y * width + from..y * width + from + out.len()].copy_from_slice(&out);
    }
    Mask {
        left,
        top,
        width,
        height,
        alpha,
    }
}

/// A window's picture: `width × height` pixels, `0xFFRRGGBB`.
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    /// Pixels per point.
    pub scale: f64,
    pub pixels: Vec<Color>,
    glyphs: HashMap<(bool, u16, i64), Mask>,
    /// Where drawing goes (`қию`): left, top, right, bottom in pixels; the clips it is inside.
    pub clip: [i64; 4],
    clips: Vec<[i64; 4]>,
}

impl Canvas {
    /// A white canvas `width × height` points large.
    pub fn new(width: f64, height: f64, scale: f64) -> Canvas {
        let w = (fixed(width, scale) / 256).clamp(1, 16384) as usize;
        let h = (fixed(height, scale) / 256).clamp(1, 16384) as usize;
        Canvas {
            width: w,
            height: h,
            scale,
            pixels: vec![0xFFFF_FFFF; w * h],
            glyphs: HashMap::new(),
            clip: [0, 0, w as i64, h as i64],
            clips: Vec::new(),
        }
    }

    /// `қию(х, у, ені, биіктігі)`: drawing only inside this rectangle (its edges rounded to
    /// pixels, as a picture's are) and inside the clip before it.
    pub fn clip(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let px = |v: f64| fdiv(self.fx(v) + 128, 256);
        let [l, t, r, b] = self.clip;
        let left = px(x).clamp(l, r);
        let top = px(y).clamp(t, b);
        let right = px(x + w).clamp(left, r);
        let bottom = px(y + h).clamp(top, b);
        self.clips.push(self.clip);
        self.clip = [left, top, right, bottom];
    }

    /// `қиюды_тоқтат()`: back to the clip before the last `қию` (nothing if there is none).
    pub fn unclip(&mut self) {
        if let Some(clip) = self.clips.pop() {
            self.clip = clip;
        }
    }

    /// A new frame starts without a clip.
    pub fn reset_clip(&mut self) {
        self.clips.clear();
        self.clip = [0, 0, self.width as i64, self.height as i64];
    }

    fn fx(&self, v: f64) -> i64 {
        fixed(v, self.scale)
    }

    /// `фон(түс)`: the whole canvas (a transparent colour blends like any other).
    pub fn clear(&mut self, color: Color) {
        let [l, t, r, b] = self.clip;
        if color >> 24 == 255 {
            for y in t..b {
                let row = y as usize * self.width;
                self.pixels[row + l as usize..row + r as usize].fill(color);
            }
        } else {
            let (w, h) = (self.width as i64 * 256, self.height as i64 * 256);
            self.fill(0, h, 0, w, color, |sy| {
                [round_rect_span(0, 0, w, h, 0, sy), NONE]
            });
        }
    }

    /// Covers rows `top..bottom` and columns `left..right` (1/256 pixel) with what `spans`
    /// gives at each sample line.
    fn fill(
        &mut self,
        top: i64,
        bottom: i64,
        left: i64,
        right: i64,
        color: Color,
        spans: impl Fn(i64) -> Spans,
    ) {
        if color >> 24 == 0 || top >= bottom || left >= right {
            return;
        }
        let [cl, ct, cr, cb] = self.clip;
        let row_from = fdiv(top, 256).max(ct);
        let row_to = (fdiv(bottom - 1, 256) + 1).min(cb);
        if row_from >= row_to || right <= cl * 256 || left >= cr * 256 {
            return;
        }
        let mut row = Row::new(self.width);
        let mut out = Vec::with_capacity(self.width);
        for y in row_from..row_to {
            for k in 0..SUB {
                let sy = y * 256 + 8 + 16 * k;
                for (a, b) in spans(sy) {
                    if a < b {
                        row.span(a, b, self.width);
                    }
                }
            }
            let from = row.take(&mut out) as i64;
            let (lo, hi) = (from.max(cl), (from + out.len() as i64).min(cr));
            if lo < hi {
                let start = y as usize * self.width;
                blend_row(
                    &mut self.pixels[start + lo as usize..start + hi as usize],
                    &out[(lo - from) as usize..(hi - from) as usize],
                    color,
                );
            }
        }
    }

    /// `тіктөртбұрыш(х, у, ені, биіктігі, түс, радиус)`
    pub fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, radius: f64, color: Color) {
        let (x0, y0, x1, y1, r) = (
            self.fx(x),
            self.fx(y),
            self.fx(x + w),
            self.fx(y + h),
            self.fx(radius),
        );
        self.fill(y0, y1, x0, x1, color, |sy| {
            [round_rect_span(x0, y0, x1, y1, r, sy), NONE]
        });
    }

    /// `жиек(х, у, ені, биіктігі, қалыңдық, түс, радиус)`: the outline, `thickness` inside
    /// the rectangle.
    #[allow(clippy::too_many_arguments)] // the arguments of `жиек`, one for one
    pub fn frame(
        &mut self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        thickness: f64,
        radius: f64,
        color: Color,
    ) {
        let (x0, y0, x1, y1) = (self.fx(x), self.fx(y), self.fx(x + w), self.fx(y + h));
        let (t, r) = (self.fx(thickness).max(0), self.fx(radius).max(0));
        self.fill(y0, y1, x0, x1, color, |sy| {
            let (a, b) = round_rect_span(x0, y0, x1, y1, r, sy);
            if a >= b {
                return [NONE, NONE];
            }
            let (c, d) = round_rect_span(x0 + t, y0 + t, x1 - t, y1 - t, (r - t).max(0), sy);
            if c >= d {
                [(a, b), NONE]
            } else {
                [(a, c.min(b)), (d.max(a), b)]
            }
        });
    }

    /// `шеңбер(х, у, радиус, түс)`
    pub fn circle(&mut self, x: f64, y: f64, radius: f64, color: Color) {
        let (cx, cy, r) = (self.fx(x), self.fx(y), self.fx(radius));
        self.fill(cy - r, cy + r + 1, cx - r, cx + r + 1, color, |sy| {
            [circle_span(cx, cy, r, sy), NONE]
        });
    }

    /// `сызық(х1, у1, х2, у2, қалыңдық, түс)`: round ends.
    pub fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, thickness: f64, color: Color) {
        let (ax, ay, bx, by) = (self.fx(x1), self.fx(y1), self.fx(x2), self.fx(y2));
        let hw = self.fx(thickness).max(0) / 2;
        let (top, bottom) = (ay.min(by) - hw, ay.max(by) + hw + 1);
        let (left, right) = (ax.min(bx) - hw, ax.max(bx) + hw + 1);
        self.fill(top, bottom, left, right, color, |sy| {
            [capsule_span(ax, ay, bx, by, hw, sy), NONE]
        });
    }

    /// `мәтін_сал(мәтін, х, у, өлшем, түс, қалың)`: (х, у) is the top left of the first line.
    /// `сурет_сал`: a picture over `x, y, w, h` points (edges rounded to pixels, as shapes are).
    pub fn image(&mut self, image: &super::image::Image, x: f64, y: f64, w: f64, h: f64) {
        let px = |v: f64| fdiv(self.fx(v) + 128, 256);
        let (left, top, right, bottom) = (px(x), px(y), px(x + w), px(y + h));
        super::image::draw(self, image, left, top, right, bottom);
    }

    pub fn text(&mut self, text: &str, x: f64, y: f64, size: f64, color: Color, bold: bool) {
        let face = font().face(bold);
        let size64 = fdiv(self.fx(size), 4).clamp(0, 64 * 1024);
        if size64 == 0 || color >> 24 == 0 {
            return;
        }
        let upm = face.units_per_em as i64;
        let line = fdiv(
            (face.ascender as i64 - face.descender as i64 + face.line_gap as i64) * size64 * 4,
            upm,
        );
        let start_x = self.fx(x);
        let mut pen_x = start_x;
        let mut baseline = self.fx(y) + fdiv(face.ascender as i64 * size64 * 4, upm);
        let space = face.advance(face.glyph(' ')) as i64;
        for c in text.chars() {
            match c {
                '\n' => {
                    pen_x = start_x;
                    baseline += line;
                    continue;
                }
                '\t' => {
                    pen_x += fdiv(4 * space * size64 * 4, upm);
                    continue;
                }
                c if (c as u32) < 0x20 => continue,
                _ => {}
            }
            let glyph = face.glyph(c);
            let ox = fdiv(pen_x + 128, 256);
            let oy = fdiv(baseline + 128, 256);
            let mask = self
                .glyphs
                .entry((bold, glyph, size64))
                .or_insert_with(|| render_mask(&glyph_edges(face, glyph, size64)));
            blend_mask(&mut self.pixels, self.width, self.clip, mask, ox, oy, color);
            pen_x += fdiv(face.advance(glyph) as i64 * size64 * 4, upm);
        }
        if self.glyphs.len() > 4096 {
            self.glyphs.clear();
        }
    }

    /// FNV-1a of the pixels: the frame hash the tests compare.
    pub fn hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &p in &self.pixels {
            h = (h ^ p as u64).wrapping_mul(0x0100_0000_01b3);
        }
        h
    }

    /// The picture as a binary PPM file.
    pub fn ppm(&self) -> Vec<u8> {
        let mut out = format!("P6\n{} {}\n255\n", self.width, self.height).into_bytes();
        for &p in &self.pixels {
            out.extend([(p >> 16) as u8, (p >> 8) as u8, p as u8]);
        }
        out
    }
}

fn blend(dst: Color, color: Color, coverage: u8) -> Color {
    let a = ((color >> 24) * coverage as u32 + 127) / 255;
    if a == 0 {
        return dst;
    }
    let mix = |shift: u32| {
        let s = (color >> shift) & 255;
        let d = (dst >> shift) & 255;
        ((s * a + d * (255 - a) + 127) / 255) << shift
    };
    0xFF00_0000 | mix(16) | mix(8) | mix(0)
}

fn blend_row(pixels: &mut [Color], coverage: &[u8], color: Color) {
    for (p, &c) in pixels.iter_mut().zip(coverage) {
        if c != 0 {
            *p = blend(*p, color, c);
        }
    }
}

fn blend_mask(
    pixels: &mut [Color],
    width: usize,
    clip: [i64; 4],
    m: &Mask,
    ox: i64,
    oy: i64,
    color: Color,
) {
    let [cl, ct, cr, cb] = clip;
    for my in 0..m.height {
        let y = oy + m.top + my as i64;
        if y < ct || y >= cb {
            continue;
        }
        for mx in 0..m.width {
            let x = ox + m.left + mx as i64;
            let c = m.alpha[my * m.width + mx];
            if c != 0 && x >= cl && x < cr {
                let i = y as usize * width + x as usize;
                pixels[i] = blend(pixels[i], color, c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_square_root() {
        for n in [
            0u64,
            1,
            2,
            3,
            4,
            15,
            16,
            17,
            1 << 40,
            (1 << 52) - 1,
            u64::MAX,
        ] {
            let r = isqrt(n);
            assert!(
                r * r <= n && (r + 1).checked_mul(r + 1).map_or(true, |s| s > n),
                "{n}"
            );
        }
    }

    #[test]
    fn colors() {
        assert_eq!(parse_color("#ff8000"), Some(0xFFFF_8000));
        assert_eq!(parse_color("#FF800080"), Some(0x80FF_8000));
        assert_eq!(parse_color("қызыл"), Some(0xFFE5_3935));
        assert_eq!(parse_color("мөлдір"), Some(0));
        for bad in ["", "#12345", "#gg0000", "red", "#1234567"] {
            assert_eq!(parse_color(bad), None, "{bad}");
        }
    }

    #[test]
    fn shapes_cover_what_they_should() {
        let mut c = Canvas::new(40.0, 20.0, 1.0);
        c.clear(0xFF00_0000);
        c.rect(10.0, 5.0, 10.0, 10.0, 0.0, 0xFFFF_FFFF);
        // Inside, outside, exactly on whole pixels: no anti-aliasing.
        assert_eq!(c.pixels[7 * 40 + 12], 0xFFFF_FFFF);
        assert_eq!(c.pixels[7 * 40 + 9], 0xFF00_0000);
        assert_eq!(c.pixels[7 * 40 + 20], 0xFF00_0000);
        // Half a pixel: half the colour.
        let mut c = Canvas::new(4.0, 1.0, 1.0);
        c.clear(0xFF00_0000);
        c.rect(0.0, 0.0, 1.5, 1.0, 0.0, 0xFFFF_FFFF);
        assert_eq!(c.pixels[1], 0xFF80_8080);
        // A circle of area π r²: its coverage adds up to about that.
        let mut c = Canvas::new(64.0, 64.0, 1.0);
        c.clear(0xFF00_0000);
        c.circle(32.0, 32.0, 20.0, 0xFFFF_FFFF);
        let area: f64 = c.pixels.iter().map(|p| (p & 255) as f64 / 255.0).sum();
        assert!((area - std::f64::consts::PI * 400.0).abs() < 4.0, "{area}");
        // Text leaves ink, and twice the scale gives twice the pixels across.
        let mut c = Canvas::new(80.0, 30.0, 1.0);
        c.text("Сәлем", 2.0, 2.0, 16.0, 0xFF00_0000, false);
        assert!(c.pixels.iter().any(|&p| p != 0xFFFF_FFFF));
        assert_eq!(Canvas::new(80.0, 30.0, 2.0).width, 160);
    }

    #[test]
    fn clips_nest_and_end() {
        let mut c = Canvas::new(20.0, 10.0, 1.0);
        c.clear(0xFF00_0000);
        c.clip(2.0, 1.0, 10.0, 5.0);
        c.clip(-5.0, 3.0, 9.4, 100.0); // inside the first: x 2..4, y 3..6
        assert_eq!(c.clip, [2, 3, 4, 6]);
        c.clear(0xFFFF_FFFF);
        c.text("Ж", -2.0, 0.0, 30.0, 0xFFFF_0000, true);
        let inked = |c: &Canvas| -> Vec<(usize, usize)> {
            (0..c.pixels.len())
                .filter(|&i| c.pixels[i] != 0xFF00_0000)
                .map(|i| (i % c.width, i / c.width))
                .collect()
        };
        assert!(inked(&c)
            .iter()
            .all(|&(x, y)| (2..4).contains(&x) && (3..6).contains(&y)));
        assert_eq!(inked(&c).len(), 6);
        c.unclip();
        assert_eq!(c.clip, [2, 1, 12, 6]);
        c.rect(0.0, 0.0, 20.0, 10.0, 0.0, 0xFF00_FF00);
        assert_eq!(inked(&c).len(), 50);
        // Undone once too often: nothing; a clip of no size draws nothing.
        c.unclip();
        c.unclip();
        assert_eq!(c.clip, [0, 0, 20, 10]);
        c.clip(5.0, 5.0, -3.0, f64::NAN);
        c.clear(0xFFFF_FFFF);
        assert_eq!(inked(&c).len(), 50);
        c.reset_clip();
        c.clear(0xFFFF_FFFF);
        assert_eq!(inked(&c).len(), 200);
    }
}
