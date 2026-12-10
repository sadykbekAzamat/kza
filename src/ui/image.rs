//! PNG pictures (KZA 0.8): a decoder with its own inflate, and drawing a picture into a canvas,
//! scaled with integer bilinear filtering. `runtime/kza_image.c` does exactly the same, so a
//! picture is the same pixel for pixel in `kzrunb run`, in executables and in the playground.
//!
//! Every PNG the standard allows is read: grey, RGB, palette, grey + alpha, RGBA; 1 to 16 bits;
//! the five row filters; Adam7 interlacing; `tRNS`. CRCs and the Adler-32 sum are not checked.

use super::render::{Canvas, Color};

/// A decoded picture: `0xAARRGGBB` pixels, alpha not premultiplied, top row first.
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<Color>,
}

pub const NOT_PNG: &str = "PNG емес";
pub const BROKEN: &str = "PNG бүлінген";
pub const TOO_BIG: &str = "сурет тым үлкен (ең көбі 8192 × 8192, барлығы 16 млн нүкте)";
/// `сурет: '<жол>' файлы оқылмады`
pub const CANNOT_READ: &str = "' файлы оқылмады";
/// The start of every picture error: `сурет: '<жол>' — PNG бүлінген`.
pub const PREFIX: &str = "сурет: '";

const MAX_SIDE: usize = 8192;
const MAX_PIXELS: usize = 1 << 24;

// ------------------------------------------------------------------ inflate (as zlib's puff.c)

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u32,
    count: u32,
}

impl Bits<'_> {
    fn bits(&mut self, n: u32) -> Result<u32, &'static str> {
        while self.count < n {
            let byte = *self.data.get(self.pos).ok_or(BROKEN)?;
            self.pos += 1;
            self.buf |= (byte as u32) << self.count;
            self.count += 8;
        }
        let value = self.buf & ((1u32 << n) - 1);
        self.buf = if n == 32 { 0 } else { self.buf >> n };
        self.count -= n;
        Ok(value)
    }
}

/// A canonical Huffman code: how many codes of each length, and the symbols in order.
struct Huffman {
    count: [u16; 16],
    symbol: Vec<u16>,
}

impl Huffman {
    /// From code lengths; how many codes are left unused (0: complete), or an error if more
    /// codes are given than there is room for.
    fn new(lengths: &[u8]) -> Result<(Huffman, i32), &'static str> {
        let mut count = [0u16; 16];
        for &l in lengths {
            count[l as usize] += 1;
        }
        let mut h = Huffman {
            count,
            symbol: vec![0; lengths.len()],
        };
        if count[0] as usize == lengths.len() {
            return Ok((h, 0));
        }
        let mut left: i32 = 1;
        for &c in &count[1..] {
            left = (left << 1) - c as i32;
            if left < 0 {
                return Err(BROKEN);
            }
        }
        let mut offset = [0u16; 16];
        for len in 1..15 {
            offset[len + 1] = offset[len] + count[len];
        }
        for (sym, &l) in lengths.iter().enumerate() {
            if l != 0 {
                h.symbol[offset[l as usize] as usize] = sym as u16;
                offset[l as usize] += 1;
            }
        }
        Ok((h, left))
    }

    fn decode(&self, s: &mut Bits) -> Result<u16, &'static str> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= s.bits(1)? as i32;
            let count = self.count[len] as i32;
            if code - count < first {
                return Ok(self.symbol[(index + (code - first)) as usize]);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(BROKEN)
    }
}

const LBASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEXT: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DBASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DEXT: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

fn codes(
    s: &mut Bits,
    lens: &Huffman,
    dists: &Huffman,
    out: &mut Vec<u8>,
    limit: usize,
) -> Result<(), &'static str> {
    loop {
        let sym = lens.decode(s)? as usize;
        if sym < 256 {
            if out.len() >= limit {
                return Err(BROKEN);
            }
            out.push(sym as u8);
        } else if sym == 256 {
            return Ok(());
        } else {
            let sym = sym - 257;
            if sym >= 29 {
                return Err(BROKEN);
            }
            let len = LBASE[sym] as usize + s.bits(LEXT[sym] as u32)? as usize;
            let dsym = dists.decode(s)? as usize;
            if dsym >= 30 {
                return Err(BROKEN);
            }
            let dist = DBASE[dsym] as usize + s.bits(DEXT[dsym] as u32)? as usize;
            if dist > out.len() || out.len() + len > limit {
                return Err(BROKEN);
            }
            for _ in 0..len {
                out.push(out[out.len() - dist]);
            }
        }
    }
}

/// A zlib stream's data, which must be exactly `size` bytes.
fn inflate(data: &[u8], size: usize) -> Result<Vec<u8>, &'static str> {
    if data.len() < 2 {
        return Err(BROKEN);
    }
    let (cmf, flg) = (data[0] as u32, data[1] as u32);
    if cmf & 15 != 8 || cmf >> 4 > 7 || ((cmf << 8) | flg) % 31 != 0 || flg & 0x20 != 0 {
        return Err(BROKEN);
    }
    let mut s = Bits {
        data: &data[2..],
        pos: 0,
        buf: 0,
        count: 0,
    };
    let mut out = Vec::with_capacity(size);
    loop {
        let last = s.bits(1)?;
        match s.bits(2)? {
            0 => {
                s.buf = 0;
                s.count = 0;
                let head = s.data.get(s.pos..s.pos + 4).ok_or(BROKEN)?;
                let len = u16::from_le_bytes([head[0], head[1]]);
                let nlen = u16::from_le_bytes([head[2], head[3]]);
                if len != !nlen {
                    return Err(BROKEN);
                }
                s.pos += 4;
                let bytes = s.data.get(s.pos..s.pos + len as usize).ok_or(BROKEN)?;
                if out.len() + bytes.len() > size {
                    return Err(BROKEN);
                }
                out.extend_from_slice(bytes);
                s.pos += len as usize;
            }
            1 => {
                let mut lengths = [0u8; 288];
                for (i, l) in lengths.iter_mut().enumerate() {
                    *l = match i {
                        0..=143 => 8,
                        144..=255 => 9,
                        256..=279 => 7,
                        _ => 8,
                    };
                }
                let (lens, _) = Huffman::new(&lengths)?;
                let (dists, _) = Huffman::new(&[5u8; 30])?;
                codes(&mut s, &lens, &dists, &mut out, size)?;
            }
            2 => {
                let nlen = s.bits(5)? as usize + 257;
                let ndist = s.bits(5)? as usize + 1;
                let ncode = s.bits(4)? as usize + 4;
                if nlen > 286 || ndist > 30 {
                    return Err(BROKEN);
                }
                const ORDER: [usize; 19] = [
                    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                ];
                let mut lengths = [0u8; 320];
                for &o in &ORDER[..ncode] {
                    lengths[o] = s.bits(3)? as u8;
                }
                let (lencode, left) = Huffman::new(&lengths[..19])?;
                if left != 0 {
                    return Err(BROKEN);
                }
                let mut index = 0;
                while index < nlen + ndist {
                    let sym = lencode.decode(&mut s)?;
                    if sym < 16 {
                        lengths[index] = sym as u8;
                        index += 1;
                        continue;
                    }
                    let (value, times) = match sym {
                        16 => {
                            if index == 0 {
                                return Err(BROKEN);
                            }
                            (lengths[index - 1], 3 + s.bits(2)? as usize)
                        }
                        17 => (0, 3 + s.bits(3)? as usize),
                        _ => (0, 11 + s.bits(7)? as usize),
                    };
                    if index + times > nlen + ndist {
                        return Err(BROKEN);
                    }
                    lengths[index..index + times].fill(value);
                    index += times;
                }
                if lengths[256] == 0 {
                    return Err(BROKEN);
                }
                // An incomplete code is allowed only for a single code of length 1.
                let (lens, left) = Huffman::new(&lengths[..nlen])?;
                if left != 0 && nlen != (lens.count[0] + lens.count[1]) as usize {
                    return Err(BROKEN);
                }
                let (dists, left) = Huffman::new(&lengths[nlen..nlen + ndist])?;
                if left != 0 && ndist != (dists.count[0] + dists.count[1]) as usize {
                    return Err(BROKEN);
                }
                codes(&mut s, &lens, &dists, &mut out, size)?;
            }
            _ => return Err(BROKEN),
        }
        if last == 1 {
            break;
        }
    }
    if out.len() != size {
        return Err(BROKEN);
    }
    Ok(out)
}

// ------------------------------------------------------------------ PNG

const PASSES: [(usize, usize, usize, usize); 7] = [
    (0, 0, 8, 8),
    (4, 0, 8, 8),
    (0, 4, 4, 8),
    (2, 0, 4, 4),
    (0, 2, 2, 4),
    (1, 0, 2, 2),
    (0, 1, 1, 2),
];

fn be32(b: &[u8]) -> usize {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize
}

/// Reverses the row filters in place: `data` is rows of `1 + row` bytes.
fn unfilter(data: &mut [u8], rows: usize, row: usize, bpp: usize) -> Result<(), &'static str> {
    for y in 0..rows {
        let start = y * (row + 1);
        let filter = data[start];
        for i in 0..row {
            let at = start + 1 + i;
            let a = if i >= bpp { data[at - bpp] as i32 } else { 0 };
            let b = if y > 0 { data[at - row - 1] as i32 } else { 0 };
            let c = if y > 0 && i >= bpp {
                data[at - row - 1 - bpp] as i32
            } else {
                0
            };
            let add = match filter {
                0 => 0,
                1 => a,
                2 => b,
                3 => (a + b) >> 1,
                4 => {
                    let p = a + b - c;
                    let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
                    if pa <= pb && pa <= pc {
                        a
                    } else if pb <= pc {
                        b
                    } else {
                        c
                    }
                }
                _ => return Err(BROKEN),
            };
            data[at] = (data[at] as i32 + add) as u8;
        }
    }
    Ok(())
}

/// Reads a PNG.
pub fn decode(png: &[u8]) -> Result<Image, &'static str> {
    if png.len() < 8 || &png[..8] != b"\x89PNG\r\n\x1a\n" {
        return Err(NOT_PNG);
    }
    let mut pos = 8;
    let mut header: Option<(usize, usize, u8, u8, u8)> = None;
    let (mut palette, mut trns, mut idat): (&[u8], &[u8], Vec<u8>) = (&[], &[], Vec::new());
    loop {
        let head = png.get(pos..pos + 8).ok_or(BROKEN)?;
        let len = be32(head);
        let kind = &head[4..8];
        let data = png.get(pos + 8..pos + 8 + len).ok_or(BROKEN)?;
        if png.len() < pos + 12 + len {
            return Err(BROKEN);
        }
        pos += 12 + len;
        if header.is_none() && kind != b"IHDR" {
            return Err(BROKEN);
        }
        match kind {
            b"IHDR" => {
                if len != 13 || header.is_some() {
                    return Err(BROKEN);
                }
                let (w, h) = (be32(data), be32(&data[4..]));
                let (depth, color) = (data[8], data[9]);
                if data[10] != 0 || data[11] != 0 || data[12] > 1 || w == 0 || h == 0 {
                    return Err(BROKEN);
                }
                let fits = matches!(
                    (color, depth),
                    (0, 1 | 2 | 4 | 8 | 16)
                        | (2, 8 | 16)
                        | (3, 1 | 2 | 4 | 8)
                        | (4, 8 | 16)
                        | (6, 8 | 16)
                );
                if !fits {
                    return Err(BROKEN);
                }
                if w > MAX_SIDE || h > MAX_SIDE || w * h > MAX_PIXELS {
                    return Err(TOO_BIG);
                }
                header = Some((w, h, depth, color, data[12]));
            }
            b"PLTE" => {
                if len % 3 != 0 || len == 0 || len > 768 {
                    return Err(BROKEN);
                }
                palette = data;
            }
            b"tRNS" => trns = data,
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => break,
            _ => {}
        }
    }
    let (w, h, depth, color, interlace) = header.ok_or(BROKEN)?;
    if color == 3 && palette.is_empty() {
        return Err(BROKEN);
    }
    let channels = match color {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        _ => 4,
    };
    let bits = channels * depth as usize;
    let bpp = bits.div_ceil(8).max(1);
    let row_bytes = |pw: usize| (pw * bits).div_ceil(8);
    // (x0, y0, dx, dy, width, height) of each pass; one for the whole picture.
    let passes: Vec<(usize, usize, usize, usize, usize, usize)> = if interlace == 1 {
        PASSES
            .iter()
            .map(|&(x0, y0, dx, dy)| {
                let pw = if w > x0 { (w - x0).div_ceil(dx) } else { 0 };
                let ph = if h > y0 { (h - y0).div_ceil(dy) } else { 0 };
                (x0, y0, dx, dy, pw, ph)
            })
            .filter(|p| p.4 > 0 && p.5 > 0)
            .collect()
    } else {
        vec![(0, 0, 1, 1, w, h)]
    };
    let size: usize = passes.iter().map(|p| p.5 * (1 + row_bytes(p.4))).sum();
    let mut raw = inflate(&idat, size)?;
    // tRNS: the transparent grey or colour (as samples), or the palette's alpha values.
    let key: Option<[u32; 3]> = match (color, trns.len()) {
        (0, 2) => {
            let g = u16::from_be_bytes([trns[0], trns[1]]) as u32;
            Some([g, g, g])
        }
        (2, 6) => Some([
            u16::from_be_bytes([trns[0], trns[1]]) as u32,
            u16::from_be_bytes([trns[2], trns[3]]) as u32,
            u16::from_be_bytes([trns[4], trns[5]]) as u32,
        ]),
        _ => None,
    };
    let entries = palette.len() / 3;
    let alphas: &[u8] = if color == 3 && trns.len() <= entries {
        trns
    } else {
        &[]
    };
    let mut pixels = vec![0u32; w * h];
    let mut start = 0;
    for &(x0, y0, dx, dy, pw, ph) in &passes {
        let row = row_bytes(pw);
        let part = &mut raw[start..start + ph * (row + 1)];
        unfilter(part, ph, row, bpp)?;
        for j in 0..ph {
            let line = &part[j * (row + 1) + 1..(j + 1) * (row + 1)];
            let sample = |i: usize| -> u32 {
                match depth {
                    16 => u16::from_be_bytes([line[2 * i], line[2 * i + 1]]) as u32,
                    8 => line[i] as u32,
                    d => {
                        let d = d as usize;
                        let shift = 8 - d - (i * d) % 8;
                        ((line[i * d / 8] >> shift) & ((1u8 << d) - 1)) as u32
                    }
                }
            };
            let hi = |v: u32| if depth == 16 { v >> 8 } else { v };
            for i in 0..pw {
                let s = i * channels;
                let pixel = match color {
                    0 => {
                        let v = sample(s);
                        let g = if depth < 8 {
                            v * 255 / ((1 << depth) - 1)
                        } else {
                            hi(v)
                        };
                        let a = if key == Some([v, v, v]) { 0 } else { 255 };
                        (a << 24) | (g << 16) | (g << 8) | g
                    }
                    2 => {
                        let (r, g, b) = (sample(s), sample(s + 1), sample(s + 2));
                        let a = if key == Some([r, g, b]) { 0 } else { 255 };
                        (a << 24) | (hi(r) << 16) | (hi(g) << 8) | hi(b)
                    }
                    3 => {
                        let index = sample(s) as usize;
                        if index >= entries {
                            return Err(BROKEN);
                        }
                        let p = &palette[index * 3..index * 3 + 3];
                        let a = alphas.get(index).copied().unwrap_or(255) as u32;
                        (a << 24) | ((p[0] as u32) << 16) | ((p[1] as u32) << 8) | p[2] as u32
                    }
                    4 => {
                        let g = hi(sample(s));
                        (hi(sample(s + 1)) << 24) | (g << 16) | (g << 8) | g
                    }
                    _ => {
                        (hi(sample(s + 3)) << 24)
                            | (hi(sample(s)) << 16)
                            | (hi(sample(s + 1)) << 8)
                            | hi(sample(s + 2))
                    }
                };
                pixels[(y0 + j * dy) * w + x0 + i * dx] = pixel;
            }
        }
        start += ph * (row + 1);
    }
    Ok(Image {
        width: w,
        height: h,
        pixels,
    })
}

// ------------------------------------------------------------------ writing PNG (0.10)

/// A PNG file of a picture (`терезе_суретін_сақта`, `суретке_түсір`): 8-bit RGB — the pictures
/// written (windows, cameras) are opaque, so alpha is left out. The same bytes as
/// `kza_png_encode` in runtime/kza_image.c: each row's filter is the one whose bytes have the
/// smallest sum of absolute values (as signed bytes; the first on a tie), then one deflate
/// block with the fixed Huffman codes and a greedy LZ77 ([`deflate_fixed`]).
pub fn encode_png(width: usize, height: usize, pixels: &[Color]) -> Vec<u8> {
    let row = width * 3;
    let mut raw = Vec::with_capacity((row + 1) * height);
    let mut prev = vec![0u8; row];
    let mut cur = vec![0u8; row];
    let mut best = vec![0u8; row];
    let mut trial = vec![0u8; row];
    for y in 0..height {
        for x in 0..width {
            let p = pixels[y * width + x];
            cur[x * 3] = (p >> 16) as u8;
            cur[x * 3 + 1] = (p >> 8) as u8;
            cur[x * 3 + 2] = p as u8;
        }
        let mut best_kind = 0u8;
        let mut best_sum = u64::MAX;
        for kind in 0..5u8 {
            let mut sum = 0u64;
            for i in 0..row {
                let a = if i >= 3 { cur[i - 3] } else { 0 };
                let b = prev[i];
                let c = if i >= 3 { prev[i - 3] } else { 0 };
                let predicted = match kind {
                    0 => 0,
                    1 => a,
                    2 => b,
                    3 => ((a as u16 + b as u16) / 2) as u8,
                    _ => paeth(a, b, c),
                };
                let v = cur[i].wrapping_sub(predicted);
                trial[i] = v;
                sum += if v < 128 { v as u64 } else { 256 - v as u64 };
            }
            if sum < best_sum {
                best_sum = sum;
                best_kind = kind;
                best.copy_from_slice(&trial);
            }
        }
        raw.push(best_kind);
        raw.extend_from_slice(&best);
        std::mem::swap(&mut prev, &mut cur);
    }
    let mut zlib = vec![0x78, 0x01];
    zlib.extend(deflate_fixed(&raw));
    zlib.extend(adler32(&raw).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = Vec::with_capacity(13);
    header.extend((width as u32).to_be_bytes());
    header.extend((height as u32).to_be_bytes());
    header.extend([8, 2, 0, 0, 0]);
    png_chunk(&mut out, b"IHDR", &header);
    png_chunk(&mut out, b"IDAT", &zlib);
    png_chunk(&mut out, b"IEND", &[]);
    out
}

/// The Paeth predictor of PNG's filter 4.
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (ia, ib, ic) = (a as i32, b as i32, c as i32);
    let p = ia + ib - ic;
    let (pa, pb, pc) = ((p - ia).abs(), (p - ib).abs(), (p - ic).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    out.extend(kind);
    out.extend(data);
    let mut crc = !0u32;
    for &byte in kind.iter().chain(data) {
        crc = CRC_TABLE[((crc ^ byte as u32) & 255) as usize] ^ (crc >> 8);
    }
    out.extend((!crc).to_be_bytes());
}

const CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut n = 0;
    while n < 256 {
        let mut c = n as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                0xedb8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        table[n] = c;
        n += 1;
    }
    table
};

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &byte in chunk {
            a += byte as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

/// Bits into bytes, the first bit the lowest (deflate's order).
struct BitWriter {
    out: Vec<u8>,
    bits: u64,
    count: u32,
}

impl BitWriter {
    fn put(&mut self, value: u32, count: u32) {
        self.bits |= (value as u64) << self.count;
        self.count += count;
        while self.count >= 8 {
            self.out.push(self.bits as u8);
            self.bits >>= 8;
            self.count -= 8;
        }
    }

    /// A Huffman code: its bits go first the highest.
    fn code(&mut self, code: u32, length: u32) {
        let mut reversed = 0;
        for i in 0..length {
            reversed |= ((code >> i) & 1) << (length - 1 - i);
        }
        self.put(reversed, length);
    }

    /// A literal or length symbol (0–287) with the fixed codes.
    fn symbol(&mut self, s: u32) {
        match s {
            0..=143 => self.code(0x30 + s, 8),
            144..=255 => self.code(0x190 + s - 144, 9),
            256..=279 => self.code(s - 256, 7),
            _ => self.code(0xc0 + s - 280, 8),
        }
    }
}

const LENGTH_BASE: [u32; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LENGTH_EXTRA: [u32; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DISTANCE_BASE: [u32; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DISTANCE_EXTRA: [u32; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

/// Where a 3-byte string was last seen: 15 bits of its Fibonacci hash.
fn lz_hash(data: &[u8], at: usize) -> usize {
    let v = ((data[at] as u32) << 16) | ((data[at + 1] as u32) << 8) | data[at + 2] as u32;
    (v.wrapping_mul(2_654_435_761) >> 17) as usize
}

/// One final deflate block with the fixed Huffman codes. Greedy LZ77: at each place the only
/// candidate is where the same three bytes were last seen (within 32 KB); a match of 3 or more
/// bytes (at most 258) is taken, and every place it covers is remembered.
pub fn deflate_fixed(data: &[u8]) -> Vec<u8> {
    let n = data.len();
    let mut head = vec![0u32; 1 << 15]; // place + 1; 0: none
    let mut w = BitWriter {
        out: Vec::with_capacity(n / 2 + 16),
        bits: 0,
        count: 0,
    };
    w.put(1, 1); // the last block
    w.put(1, 2); // fixed codes
    let mut i = 0;
    while i < n {
        let mut length = 0;
        let mut distance = 0;
        if i + 3 <= n {
            let seen = head[lz_hash(data, i)] as usize;
            if seen > 0 && i - (seen - 1) <= 32768 {
                let from = seen - 1;
                let most = (n - i).min(258);
                let mut l = 0;
                while l < most && data[from + l] == data[i + l] {
                    l += 1;
                }
                if l >= 3 {
                    length = l;
                    distance = i - from;
                }
            }
        }
        if length >= 3 {
            let k = LENGTH_BASE
                .iter()
                .rposition(|&b| b as usize <= length)
                .unwrap();
            w.symbol(257 + k as u32);
            w.put(length as u32 - LENGTH_BASE[k], LENGTH_EXTRA[k]);
            let d = DISTANCE_BASE
                .iter()
                .rposition(|&b| b as usize <= distance)
                .unwrap();
            w.code(d as u32, 5);
            w.put(distance as u32 - DISTANCE_BASE[d], DISTANCE_EXTRA[d]);
            for p in i..i + length {
                if p + 3 <= n {
                    head[lz_hash(data, p)] = p as u32 + 1;
                }
            }
            i += length;
        } else {
            w.symbol(data[i] as u32);
            if i + 3 <= n {
                head[lz_hash(data, i)] = i as u32 + 1;
            }
            i += 1;
        }
    }
    w.symbol(256);
    if w.count > 0 {
        w.out.push(w.bits as u8);
    }
    w.out
}

// ------------------------------------------------------------------ files

thread_local! {
    /// Pictures already read, by path (`сурет_сал` runs every frame).
    static LOADED: std::cell::RefCell<std::collections::HashMap<String, std::rc::Rc<Image>>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// The picture in the PNG file at `path` (read once); the error is the program's message.
pub fn load(path: &str) -> Result<std::rc::Rc<Image>, String> {
    // 0.10: a camera's newest frame (docs/MEDIA.md).
    if path.starts_with(crate::media::PREFIX) {
        return crate::media::picture(path);
    }
    if let Some(image) = LOADED.with(|l| l.borrow().get(path).cloned()) {
        return Ok(image);
    }
    let bytes = crate::files::read(path).map_err(|_| format!("{PREFIX}{path}{CANNOT_READ}"))?;
    let image = std::rc::Rc::new(decode(&bytes).map_err(|why| format!("{PREFIX}{path}' — {why}"))?);
    LOADED.with(|l| l.borrow_mut().insert(path.to_string(), image.clone()));
    Ok(image)
}

/// The size to draw a picture at (points): `width` / `height` below 0 (or NaN) mean its own
/// size (a pixel a point), or in proportion to the other one.
pub fn size_of(image: &Image, width: f64, height: f64) -> (f64, f64) {
    let (iw, ih) = (image.width as f64, image.height as f64);
    match (width >= 0.0, height >= 0.0) {
        (true, true) => (width, height),
        (true, false) => (width, width * ih / iw),
        (false, true) => (height * iw / ih, height),
        (false, false) => (iw, ih),
    }
}

/// A small copy of a picture, `size × size`: each pixel the average of the pixels it covers
/// (weighted by their opacity), not premultiplied.
pub fn shrunk(image: &Image, size: usize) -> Vec<Color> {
    let (w, h) = (image.width, image.height);
    let mut out = Vec::with_capacity(size * size);
    for y in 0..size {
        let (y0, y1) = (y * h / size, ((y + 1) * h / size).max(y * h / size + 1));
        for x in 0..size {
            let (x0, x1) = (x * w / size, ((x + 1) * w / size).max(x * w / size + 1));
            let (mut a, mut r, mut g, mut b) = (0u64, 0u64, 0u64, 0u64);
            for sy in y0..y1 {
                for &p in &image.pixels[sy * w + x0..sy * w + x1] {
                    let pa = (p >> 24) as u64;
                    a += pa;
                    r += ((p >> 16) & 255) as u64 * pa;
                    g += ((p >> 8) & 255) as u64 * pa;
                    b += (p & 255) as u64 * pa;
                }
            }
            let count = ((y1 - y0) * (x1 - x0)) as u64;
            let color = |c: u64| (c + a / 2).checked_div(a).unwrap_or(0) as u32;
            let alpha = ((a + count / 2) / count) as u32;
            out.push(alpha << 24 | color(r) << 16 | color(g) << 8 | color(b));
        }
    }
    out
}

/// The window icon of a program on Linux (`_NET_WM_ICON`: width, height and the pixels, for
/// 64, 32 and 16 pixels) from its PNG; none if the PNG cannot be read.
pub fn window_icon(png: &[u8]) -> Option<Vec<u32>> {
    let image = decode(png).ok()?;
    let mut icon = Vec::new();
    for size in [64, 32, 16] {
        icon.extend([size as u32, size as u32]);
        icon.extend(shrunk(&image, size));
    }
    Some(icon)
}

// ------------------------------------------------------------------ drawing

/// A picture's colour premultiplied by its alpha: `[a, r, g, b]`.
fn premultiplied(p: Color) -> [u32; 4] {
    let a = p >> 24;
    let pm = |c: u32| (c * a + 127) / 255;
    [a, pm((p >> 16) & 255), pm((p >> 8) & 255), pm(p & 255)]
}

/// Where destination pixel `i` of `n` samples a source of `size` pixels: 16.16 fixed point.
fn sample_at(i: i64, n: i64, size: i64) -> i64 {
    ((2 * i + 1) * size * 65536 / (2 * n) - 32768).clamp(0, (size - 1) * 65536)
}

/// Draws `image` into the canvas over `left..right × top..bottom` (pixels), scaled with integer
/// bilinear filtering of premultiplied colour, blended over what is there.
pub fn draw(canvas: &mut Canvas, image: &Image, left: i64, top: i64, right: i64, bottom: i64) {
    let (dw, dh) = (right - left, bottom - top);
    if dw <= 0 || dh <= 0 {
        return;
    }
    let cw = canvas.width as i64;
    let [cl, ct, cr, cb] = canvas.clip;
    let (sw, sh) = (image.width as i64, image.height as i64);
    for y in top.max(ct)..bottom.min(cb) {
        let sy = sample_at(y - top, dh, sh);
        let (y0, wy) = ((sy >> 16) as usize, ((sy >> 8) & 255) as u32);
        let y1 = (y0 + 1).min(image.height - 1);
        for x in left.max(cl)..right.min(cr) {
            let sx = sample_at(x - left, dw, sw);
            let (x0, wx) = ((sx >> 16) as usize, ((sx >> 8) & 255) as u32);
            let x1 = (x0 + 1).min(image.width - 1);
            let at = |xx: usize, yy: usize| premultiplied(image.pixels[yy * image.width + xx]);
            let (p00, p01, p10, p11) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
            let mut v = [0u32; 4];
            for c in 0..4 {
                let top_row = p00[c] * (256 - wx) + p01[c] * wx;
                let bottom_row = p10[c] * (256 - wx) + p11[c] * wx;
                v[c] = (top_row * (256 - wy) + bottom_row * wy + 32768) >> 16;
            }
            let a = v[0];
            if a == 0 {
                continue;
            }
            let i = (y * cw + x) as usize;
            let d = canvas.pixels[i];
            let mix = |s: u32, shift: u32| (s * 255 + ((d >> shift) & 255) * (255 - a) + 127) / 255;
            canvas.pixels[i] =
                0xFF00_0000 | (mix(v[1], 16) << 16) | (mix(v[2], 8) << 8) | mix(v[3], 0);
        }
    }
}

#[cfg(test)]
mod tests {
    /// Writing PNG (0.10): what the encoder writes, the decoder reads back — noise, gradients,
    /// one colour, rows repeating, long runs (matches of 258), distances near 32 KB, sizes from
    /// 1×1; alpha is left out (read back as opaque).
    #[test]
    fn written_pngs_read_back() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for case in 0..60 {
            let width = 1 + (next() % 97) as usize + if case % 7 == 0 { 300 } else { 0 };
            let height = 1 + (next() % 61) as usize;
            let kind = case % 5;
            let pixels: Vec<super::Color> = (0..width * height)
                .map(|i| {
                    let (x, y) = ((i % width) as u32, (i / width) as u32);
                    let rgb = match kind {
                        0 => next() as u32,
                        1 => (x * 255 / width as u32) << 16 | (y * 3) << 8 | (x ^ y),
                        2 => 0x00_3a_7b_c4,
                        3 => [0x00ff_0000, 0x0000_ff00, 0x0000_00ff][(x / 5 % 3) as usize],
                        _ => {
                            if next() % 9 == 0 {
                                next() as u32
                            } else {
                                0x00_10_20_30
                            }
                        }
                    };
                    (next() as u32 & 0xff00_0000) | (rgb & 0x00ff_ffff)
                })
                .collect();
            let png = super::encode_png(width, height, &pixels);
            let image = super::decode(&png).unwrap_or_else(|e| panic!("case {case}: {e}"));
            assert_eq!((image.width, image.height), (width, height), "case {case}");
            for (i, (&got, &want)) in image.pixels.iter().zip(&pixels).enumerate() {
                assert_eq!(got, want | 0xff00_0000, "case {case}, pixel {i}");
            }
        }
        // Matches far back and as long as they come.
        let mut data = vec![0u8; 70_000];
        for (i, b) in data.iter_mut().enumerate() {
            *b = (i % 32_771 % 253) as u8;
        }
        let packed = super::deflate_fixed(&data);
        assert!(packed.len() < data.len() / 4, "{}", packed.len());
        let mut zlib = vec![0x78, 0x01];
        zlib.extend(packed);
        zlib.extend(super::adler32(&data).to_be_bytes());
        assert_eq!(super::inflate(&zlib, data.len()).unwrap(), data);
    }

    use super::*;

    /// Every kind of PNG (tests/images, written for these tests with every colour type, bit
    /// depth, filter, interlacing and tRNS) gives the pixels it was made of.
    #[test]
    fn every_kind_of_png() {
        let cases: [(&str, usize, usize, u64); 20] = [
            ("rgba8", 7, 5, 0x29700ad86790f5f0),
            ("rgb8-trns", 6, 4, 0x444ab5a9b9e3df8c),
            ("rgb16", 5, 3, 0x1d1f6d9cf8e69eb5),
            ("rgba16-adam7", 9, 9, 0xe1ef649649c53adc),
            ("gray1", 13, 3, 0xfcd857c6241e6141),
            ("gray2", 9, 4, 0x193c97cc5f80ce22),
            ("gray4-trns", 7, 6, 0x65800a1ce3d5366e),
            ("gray8-adam7", 11, 10, 0x77ea4ed18441a632),
            ("gray16-trns", 4, 4, 0xeb98735589621edf),
            ("ga8", 6, 6, 0xefea8af25d2f7142),
            ("ga16", 3, 5, 0xdd0aea82a8958238),
            ("pal1", 10, 2, 0x613743e15cce4bf5),
            ("pal2-adam7", 8, 8, 0xff4b6eaff17a84b0),
            ("pal4-trns", 6, 5, 0x0e5507354253827a),
            ("pal8-trns", 16, 3, 0x701adf3028cbd00b),
            ("rgb8-stored", 20, 20, 0xac719696a08f4cbf),
            ("one", 1, 1, 0xd35c53114a211ec1),
            ("gray8-adam7-small", 3, 3, 0x6c175c70cd34e969),
            ("rgb8-big", 64, 48, 0x29ec8fda4035ee09),
            ("kza64", 64, 64, 0xd5bb0cd64840e3ae),
        ];
        for (name, w, h, hash) in cases {
            let path = format!("{}/tests/images/{name}.png", env!("CARGO_MANIFEST_DIR"));
            let image =
                decode(&std::fs::read(path).unwrap()).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!((image.width, image.height), (w, h), "{name}");
            let mut fnv: u64 = 0xcbf2_9ce4_8422_2325;
            for &p in &image.pixels {
                fnv = (fnv ^ p as u64).wrapping_mul(0x0100_0000_01b3);
            }
            assert_eq!(fnv, hash, "{name}");
        }
    }

    #[test]
    fn a_wrong_file_is_not_a_picture() {
        assert_eq!(decode(b"GIF89a").err(), Some(NOT_PNG));
        let mut png = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/images/rgba8.png"
        ))
        .unwrap();
        png.truncate(png.len() - 30);
        assert_eq!(decode(&png).err(), Some(BROKEN));
    }
}
