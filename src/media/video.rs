//! Video (0.10, docs/MEDIA.md): `бейне_жазу(камера, жол)` records a camera — and the
//! microphone's sound when there is one — into a QuickTime `.mov`: Motion JPEG and 16-bit PCM.
//! Both are written here, byte for byte as `runtime/kza_media.c` does:
//!
//! - [`encode_jpeg`]: baseline JPEG, 4:2:0 (AVFoundation decodes Motion JPEG only with 4:2:0
//!   chroma), quality 85, the standard tables of the JPEG standard's Annex K, libjpeg's
//!   integer DCT (`jfdctint`) — integers only, so the same numbers everywhere;
//! - [`header`] and [`moov`]: `ftyp`, an `mdat` with a 64-bit size (the frames as they come,
//!   then the sound in one chunk), and the `moov` box after it, written when the recording
//!   stops. Every timescale is 44 100 (a sample of sound): a frame lasts until the next.

/// The JPEG standard's tables (Annex K), in natural order.
const LUMA_QUANT: [u32; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56,
    14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113,
    92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
];
const CHROMA_QUANT: [u32; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99,
    47, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
];
/// The natural place of each coefficient in zigzag order.
const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];
const DC_LUMA_BITS: [u8; 16] = [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0];
const DC_CHROMA_BITS: [u8; 16] = [0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0];
const DC_VALUES: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
const AC_LUMA_BITS: [u8; 16] = [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 0x7d];
const AC_LUMA_VALUES: [u8; 162] = [
    0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07,
    0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08, 0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0,
    0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28,
    0x29, 0x2a, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49,
    0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69,
    0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89,
    0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7,
    0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5,
    0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2,
    0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8,
    0xf9, 0xfa,
];
const AC_CHROMA_BITS: [u8; 16] = [0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 0x77];
const AC_CHROMA_VALUES: [u8; 162] = [
    0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71,
    0x13, 0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33, 0x52, 0xf0,
    0x15, 0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26,
    0x27, 0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48,
    0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68,
    0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87,
    0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5,
    0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3,
    0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda,
    0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8,
    0xf9, 0xfa,
];

/// The quality (libjpeg's scale: 50 is the standard's tables).
pub const QUALITY: u32 = 85;

/// A table scaled to [`QUALITY`] (`jpeg_quality_scaling`), in natural order.
fn scaled(table: &[u32; 64]) -> [u32; 64] {
    let scale = if QUALITY < 50 {
        5000 / QUALITY
    } else {
        200 - QUALITY * 2
    };
    table.map(|q| ((q * scale + 50) / 100).clamp(1, 255))
}

/// Canonical Huffman codes (code, length) for each symbol.
fn huffman(bits: &[u8; 16], values: &[u8]) -> [(u32, u32); 256] {
    let mut codes = [(0, 0); 256];
    let mut code = 0u32;
    let mut k = 0;
    for (i, &count) in bits.iter().enumerate() {
        for _ in 0..count {
            codes[values[k] as usize] = (code, i as u32 + 1);
            code += 1;
            k += 1;
        }
        code <<= 1;
    }
    codes
}

/// The entropy-coded bits, the first the highest, a 0xFF followed by 0x00.
struct Bits {
    out: Vec<u8>,
    bits: u32,
    count: u32,
}

impl Bits {
    fn put(&mut self, value: u32, count: u32) {
        for i in (0..count).rev() {
            self.bits = (self.bits << 1) | ((value >> i) & 1);
            self.count += 1;
            if self.count == 8 {
                let byte = self.bits as u8;
                self.out.push(byte);
                if byte == 0xff {
                    self.out.push(0);
                }
                self.bits = 0;
                self.count = 0;
            }
        }
    }

    /// The last byte filled with 1s.
    fn finish(&mut self) {
        if self.count > 0 {
            let fill = 8 - self.count;
            self.put((1 << fill) - 1, fill);
        }
    }
}

const FIX_0_298631336: i32 = 2446;
const FIX_0_390180644: i32 = 3196;
const FIX_0_541196100: i32 = 4433;
const FIX_0_765366865: i32 = 6270;
const FIX_0_899976223: i32 = 7373;
const FIX_1_175875602: i32 = 9633;
const FIX_1_501321110: i32 = 12299;
const FIX_1_847759065: i32 = 15137;
const FIX_1_961570560: i32 = 16069;
const FIX_2_053119869: i32 = 16819;
const FIX_2_562915447: i32 = 20995;
const FIX_3_072711026: i32 = 25172;
const CONST_BITS: i32 = 13;
const PASS1_BITS: i32 = 2;

fn descale(x: i32, n: i32) -> i32 {
    (x + (1 << (n - 1))) >> n
}

/// libjpeg's `jpeg_fdct_islow`: the 8 × 8 forward DCT in place, scaled up by 8.
fn fdct(d: &mut [i32; 64]) {
    for pass in 0..2 {
        for i in 0..8 {
            let at = |k: usize| if pass == 0 { i * 8 + k } else { k * 8 + i };
            let (tmp0, tmp7) = (d[at(0)] + d[at(7)], d[at(0)] - d[at(7)]);
            let (tmp1, tmp6) = (d[at(1)] + d[at(6)], d[at(1)] - d[at(6)]);
            let (tmp2, tmp5) = (d[at(2)] + d[at(5)], d[at(2)] - d[at(5)]);
            let (tmp3, tmp4) = (d[at(3)] + d[at(4)], d[at(3)] - d[at(4)]);
            let (tmp10, tmp13) = (tmp0 + tmp3, tmp0 - tmp3);
            let (tmp11, tmp12) = (tmp1 + tmp2, tmp1 - tmp2);
            let shift = if pass == 0 {
                CONST_BITS - PASS1_BITS
            } else {
                CONST_BITS + PASS1_BITS
            };
            if pass == 0 {
                d[at(0)] = (tmp10 + tmp11) << PASS1_BITS;
                d[at(4)] = (tmp10 - tmp11) << PASS1_BITS;
            } else {
                d[at(0)] = descale(tmp10 + tmp11, PASS1_BITS);
                d[at(4)] = descale(tmp10 - tmp11, PASS1_BITS);
            }
            let z1 = (tmp12 + tmp13) * FIX_0_541196100;
            d[at(2)] = descale(z1 + tmp13 * FIX_0_765366865, shift);
            d[at(6)] = descale(z1 - tmp12 * FIX_1_847759065, shift);
            let (z1, z2, z3, z4) = (tmp4 + tmp7, tmp5 + tmp6, tmp4 + tmp6, tmp5 + tmp7);
            let z5 = (z3 + z4) * FIX_1_175875602;
            let (t4, t5) = (tmp4 * FIX_0_298631336, tmp5 * FIX_2_053119869);
            let (t6, t7) = (tmp6 * FIX_3_072711026, tmp7 * FIX_1_501321110);
            let (z1, z2) = (-z1 * FIX_0_899976223, -z2 * FIX_2_562915447);
            let (z3, z4) = (-z3 * FIX_1_961570560 + z5, -z4 * FIX_0_390180644 + z5);
            d[at(7)] = descale(t4 + z1 + z3, shift);
            d[at(5)] = descale(t5 + z2 + z4, shift);
            d[at(3)] = descale(t6 + z2 + z3, shift);
            d[at(1)] = descale(t7 + z1 + z4, shift);
        }
    }
}

struct Tables {
    quant: [[u32; 64]; 2],
    dc: [[(u32, u32); 256]; 2],
    ac: [[(u32, u32); 256]; 2],
}

fn tables() -> &'static Tables {
    static TABLES: std::sync::OnceLock<Tables> = std::sync::OnceLock::new();
    TABLES.get_or_init(|| Tables {
        quant: [scaled(&LUMA_QUANT), scaled(&CHROMA_QUANT)],
        dc: [
            huffman(&DC_LUMA_BITS, &DC_VALUES),
            huffman(&DC_CHROMA_BITS, &DC_VALUES),
        ],
        ac: [
            huffman(&AC_LUMA_BITS, &AC_LUMA_VALUES),
            huffman(&AC_CHROMA_BITS, &AC_CHROMA_VALUES),
        ],
    })
}

/// How many bits a coefficient takes, and those bits.
fn category(v: i32) -> (u32, u32) {
    let size = 32 - v.unsigned_abs().leading_zeros();
    let bits = if v < 0 {
        (v - 1) as u32 & ((1u32 << size) - 1)
    } else {
        v as u32
    };
    (size, bits)
}

/// One 8 × 8 block (samples less 128): DCT, quantization, Huffman codes. `prev`: the
/// component's last DC.
fn block(out: &mut Bits, samples: &mut [i32; 64], table: usize, prev: &mut i32) {
    let t = tables();
    fdct(samples);
    let mut zz = [0i32; 64];
    for (k, &natural) in ZIGZAG.iter().enumerate() {
        let q = (t.quant[table][natural] * 8) as i32;
        let v = samples[natural];
        zz[k] = if v < 0 {
            -((-v + q / 2) / q)
        } else {
            (v + q / 2) / q
        };
    }
    let diff = zz[0] - *prev;
    *prev = zz[0];
    let (size, bits) = category(diff);
    let (code, length) = t.dc[table][size as usize];
    out.put(code, length);
    out.put(bits, size);
    let mut run = 0;
    for &v in &zz[1..] {
        if v == 0 {
            run += 1;
            continue;
        }
        while run > 15 {
            let (code, length) = t.ac[table][0xf0];
            out.put(code, length);
            run -= 16;
        }
        let (size, bits) = category(v);
        let (code, length) = t.ac[table][((run << 4) | size) as usize];
        out.put(code, length);
        out.put(bits, size);
        run = 0;
    }
    if run > 0 {
        let (code, length) = t.ac[table][0];
        out.put(code, length);
    }
}

fn segment(out: &mut Vec<u8>, marker: u8, body: &[u8]) {
    out.extend([0xff, marker]);
    out.extend(((body.len() + 2) as u16).to_be_bytes());
    out.extend(body);
}

/// A baseline JPEG of `width × height` pixels (`0x..RRGGBB`), 4:2:0. `kza_jpeg_encode` is the
/// same.
pub fn encode_jpeg(width: usize, height: usize, pixels: &[u32]) -> Vec<u8> {
    let t = tables();
    let mut out = vec![0xff, 0xd8];
    let mut dqt = Vec::with_capacity(130);
    for (id, quant) in t.quant.iter().enumerate() {
        dqt.push(id as u8);
        dqt.extend(ZIGZAG.iter().map(|&n| quant[n] as u8));
    }
    segment(&mut out, 0xdb, &dqt);
    let mut sof = vec![8];
    sof.extend((height as u16).to_be_bytes());
    sof.extend((width as u16).to_be_bytes());
    sof.extend([3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
    segment(&mut out, 0xc0, &sof);
    let mut dht = Vec::new();
    for (class_id, bits, values) in [
        (0x00, &DC_LUMA_BITS, &DC_VALUES[..]),
        (0x10, &AC_LUMA_BITS, &AC_LUMA_VALUES[..]),
        (0x01, &DC_CHROMA_BITS, &DC_VALUES[..]),
        (0x11, &AC_CHROMA_BITS, &AC_CHROMA_VALUES[..]),
    ] {
        dht.push(class_id);
        dht.extend(bits);
        dht.extend(values);
    }
    segment(&mut out, 0xc4, &dht);
    segment(&mut out, 0xda, &[3, 1, 0x00, 2, 0x11, 3, 0x11, 0, 63, 0]);
    // Y, Cb and Cr of a pixel (edges repeat the last row and column).
    let ycc = |x: usize, y: usize| {
        let p = pixels[y.min(height - 1) * width + x.min(width - 1)];
        let (r, g, b) = (
            ((p >> 16) & 255) as i32,
            ((p >> 8) & 255) as i32,
            (p & 255) as i32,
        );
        (
            (19595 * r + 38470 * g + 7471 * b + 32768) >> 16,
            (-11059 * r - 21709 * g + 32768 * b + (128 << 16) + 32767) >> 16,
            (32768 * r - 27439 * g - 5329 * b + (128 << 16) + 32767) >> 16,
        )
    };
    let mut bits = Bits {
        out: Vec::with_capacity(width * height / 2),
        bits: 0,
        count: 0,
    };
    let mut prev = [0i32; 3];
    let mut samples = [0i32; 64];
    for my in (0..height).step_by(16) {
        for mx in (0..width).step_by(16) {
            for (bx, by) in [(0, 0), (8, 0), (0, 8), (8, 8)] {
                for (i, sample) in samples.iter_mut().enumerate() {
                    *sample = ycc(mx + bx + i % 8, my + by + i / 8).0 - 128;
                }
                block(&mut bits, &mut samples, 0, &mut prev[0]);
            }
            for (c, last) in prev.iter_mut().enumerate().skip(1) {
                for (i, sample) in samples.iter_mut().enumerate() {
                    let (x, y) = (mx + (i % 8) * 2, my + (i / 8) * 2);
                    let pick = |x: usize, y: usize| if c == 1 { ycc(x, y).1 } else { ycc(x, y).2 };
                    let sum = pick(x, y) + pick(x + 1, y) + pick(x, y + 1) + pick(x + 1, y + 1);
                    *sample = ((sum + 2) >> 2) - 128;
                }
                block(&mut bits, &mut samples, 1, last);
            }
        }
    }
    bits.finish();
    out.extend(bits.out);
    out.extend([0xff, 0xd9]);
    out
}

// ------------------------------------------------------------------ QuickTime

/// Every timescale: a sample of sound.
pub const TIMESCALE: u32 = 44_100;
/// `ftyp` and `mdat`'s header (with its 64-bit size): where the data starts.
pub const HEADER_SIZE: u64 = 36;

/// The start of a `.mov`: `ftyp`, then `mdat` whose size [`mdat_size`] gives when it ends.
pub fn header() -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_SIZE as usize);
    out.extend(20u32.to_be_bytes());
    out.extend(b"ftypqt  ");
    out.extend(0x200u32.to_be_bytes());
    out.extend(b"qt  ");
    out.extend(1u32.to_be_bytes());
    out.extend(b"mdat");
    out.extend(HEADER_SIZE.saturating_sub(20).to_be_bytes()); // an empty mdat so far
    out
}

/// The bytes at [`MDAT_SIZE_AT`] once the data is `data` bytes long.
pub fn mdat_size(data: u64) -> [u8; 8] {
    (16 + data).to_be_bytes()
}

/// Where the `mdat`'s 64-bit size is.
pub const MDAT_SIZE_AT: u64 = 28;

fn boxed(kind: &[u8; 4], parts: &[&[u8]]) -> Vec<u8> {
    let size: usize = 8 + parts.iter().map(|p| p.len()).sum::<usize>();
    let mut out = Vec::with_capacity(size);
    out.extend((size as u32).to_be_bytes());
    out.extend(kind);
    for p in parts {
        out.extend(*p);
    }
    out
}

fn u16s(values: &[u16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}

fn u32s(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}

/// The unit matrix of `mvhd` and `tkhd`.
fn matrix() -> Vec<u8> {
    u32s(&[0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000])
}

/// `hdlr`: `component` is `mhlr` or `dhlr`.
fn handler(component: &[u8; 4], kind: &[u8; 4]) -> Vec<u8> {
    boxed(b"hdlr", &[&[0; 4], component, kind, &[0; 12], &[0]])
}

/// `dinf` with a `dref` that says the data is in this file.
fn data_info() -> Vec<u8> {
    let url = boxed(b"url ", &[&[0, 0, 0, 1]]);
    let dref = boxed(b"dref", &[&[0; 4], &1u32.to_be_bytes(), &url]);
    boxed(b"dinf", &[&dref])
}

fn track(id: u32, duration: u64, volume: u16, size: (u32, u32), media: Vec<u8>) -> Vec<u8> {
    let tkhd = boxed(
        b"tkhd",
        &[
            &[0, 0, 0, 3], // enabled, in the movie
            &u32s(&[0, 0, id, 0, duration as u32, 0, 0]),
            &u16s(&[0, 0, volume, 0]),
            &matrix(),
            &u32s(&[size.0 << 16, size.1 << 16]),
        ],
    );
    boxed(b"trak", &[&tkhd, &media])
}

fn mdhd(duration: u64) -> Vec<u8> {
    boxed(
        b"mdhd",
        &[
            &u32s(&[0, 0, 0, TIMESCALE, duration as u32]),
            &u16s(&[0, 0]),
        ],
    )
}

/// `stts` from durations: runs of equal ones.
fn stts(durations: &[u32]) -> Vec<u8> {
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for &d in durations {
        match runs.last_mut() {
            Some((count, last)) if *last == d => *count += 1,
            _ => runs.push((1, d)),
        }
    }
    let mut body = u32s(&[0, runs.len() as u32]);
    for (count, d) in runs {
        body.extend(u32s(&[count, d]));
    }
    boxed(b"stts", &[&body])
}

/// The `moov` box: a video track of `frames` (each one's size and duration, in the order they
/// are in `mdat` from [`HEADER_SIZE`]), then — `samples` > 0 — a sound track of that many
/// 16-bit mono samples right after them.
pub fn moov(width: u32, height: u32, frames: &[(u32, u32)], samples: u64) -> Vec<u8> {
    let video_duration: u64 = frames.iter().map(|f| f.1 as u64).sum();
    let duration = video_duration.max(samples);
    let mut tracks = Vec::new();
    let mut next_id = 1;
    let mut offset = HEADER_SIZE;
    if !frames.is_empty() {
        let mut name = [0u8; 32];
        name[0] = 12;
        name[1..13].copy_from_slice(b"Photo - JPEG");
        let entry = boxed(
            b"jpeg",
            &[
                &[0; 6],
                &u16s(&[1, 0, 0]),
                b"KZA ",
                &u32s(&[0x200, 0x200]),
                &u16s(&[width as u16, height as u16]),
                &u32s(&[72 << 16, 72 << 16, 0]),
                &u16s(&[1]),
                &name,
                &u16s(&[24, 0xffff]),
            ],
        );
        let stsd = boxed(b"stsd", &[&[0; 4], &1u32.to_be_bytes(), &entry]);
        let durations: Vec<u32> = frames.iter().map(|f| f.1).collect();
        let stsc = boxed(b"stsc", &[&u32s(&[0, 1, 1, 1, 1])]);
        let mut sizes = u32s(&[0, 0, frames.len() as u32]);
        sizes.extend(u32s(&frames.iter().map(|f| f.0).collect::<Vec<_>>()));
        let stsz = boxed(b"stsz", &[&sizes]);
        let mut offsets = u32s(&[0, frames.len() as u32]);
        for f in frames {
            offsets.extend(offset.to_be_bytes());
            offset += f.0 as u64;
        }
        let co64 = boxed(b"co64", &[&offsets]);
        let stbl = boxed(b"stbl", &[&stsd, &stts(&durations), &stsc, &stsz, &co64]);
        let vmhd = boxed(
            b"vmhd",
            &[&[0, 0, 0, 1], &u16s(&[0x40, 0x8000, 0x8000, 0x8000])],
        );
        let minf = boxed(
            b"minf",
            &[&vmhd, &handler(b"dhlr", b"url "), &data_info(), &stbl],
        );
        let mdia = boxed(
            b"mdia",
            &[&mdhd(video_duration), &handler(b"mhlr", b"vide"), &minf],
        );
        tracks.push(track(next_id, video_duration, 0, (width, height), mdia));
        next_id += 1;
    }
    if samples > 0 {
        let entry = boxed(
            b"sowt",
            &[
                &[0; 6],
                &u16s(&[1, 0, 0]),
                &[0; 4],
                &u16s(&[1, 16, 0, 0]),
                &(TIMESCALE << 16).to_be_bytes(),
            ],
        );
        let stsd = boxed(b"stsd", &[&[0; 4], &1u32.to_be_bytes(), &entry]);
        let stts = boxed(b"stts", &[&u32s(&[0, 1, samples as u32, 1])]);
        let stsc = boxed(b"stsc", &[&u32s(&[0, 1, 1, samples as u32, 1])]);
        let stsz = boxed(b"stsz", &[&u32s(&[0, 2, samples as u32])]);
        let mut chunk = u32s(&[0, 1]);
        chunk.extend(offset.to_be_bytes());
        let co64 = boxed(b"co64", &[&chunk]);
        let stbl = boxed(b"stbl", &[&stsd, &stts, &stsc, &stsz, &co64]);
        let smhd = boxed(b"smhd", &[&[0; 8]]);
        let minf = boxed(
            b"minf",
            &[&smhd, &handler(b"dhlr", b"url "), &data_info(), &stbl],
        );
        let mdia = boxed(
            b"mdia",
            &[&mdhd(samples), &handler(b"mhlr", b"soun"), &minf],
        );
        tracks.push(track(next_id, samples, 0x100, (0, 0), mdia));
        next_id += 1;
    }
    let mvhd = boxed(
        b"mvhd",
        &[
            &u32s(&[0, 0, 0, TIMESCALE, duration as u32, 0x10000]),
            &u16s(&[0x100]),
            &[0; 10],
            &matrix(),
            &[0; 24],
            &next_id.to_be_bytes(),
        ],
    );
    let mut parts: Vec<&[u8]> = vec![&mvhd];
    parts.extend(tracks.iter().map(|t| t.as_slice()));
    boxed(b"moov", &parts)
}

#[cfg(test)]
mod tests {
    #[test]
    fn jpeg_markers_and_sizes() {
        let pixels: Vec<u32> = (0..37 * 23)
            .map(|i: u32| i.wrapping_mul(2_654_435_761) & 0xffffff)
            .collect();
        let jpeg = super::encode_jpeg(37, 23, &pixels);
        assert_eq!(&jpeg[..4], &[0xff, 0xd8, 0xff, 0xdb]);
        assert_eq!(&jpeg[jpeg.len() - 2..], &[0xff, 0xd9]);
        // Inside the entropy-coded data every 0xFF is followed by 0x00.
        let sos = jpeg.windows(2).position(|w| w == [0xff, 0xda]).unwrap();
        let data = &jpeg[sos + 14..jpeg.len() - 2];
        assert!(data.windows(2).all(|w| w[0] != 0xff || w[1] == 0));
        // 37 × 23 in the frame header.
        let sof = jpeg.windows(2).position(|w| w == [0xff, 0xc0]).unwrap();
        assert_eq!(&jpeg[sof + 5..sof + 9], &[0, 23, 0, 37]);
    }

    #[test]
    fn the_dct_of_a_flat_block_is_its_dc() {
        let mut d = [10i32; 64];
        super::fdct(&mut d);
        assert_eq!(d[0], 10 * 64);
        assert!(d[1..].iter().all(|&v| v == 0));
    }

    #[test]
    fn a_movie_has_its_boxes() {
        let moov = super::moov(320, 240, &[(1000, 735), (1200, 735), (900, 1000)], 3000);
        assert_eq!(&moov[4..8], b"moov");
        assert_eq!(
            u32::from_be_bytes(moov[..4].try_into().unwrap()) as usize,
            moov.len()
        );
        for kind in [&b"mvhd"[..], b"trak", b"jpeg", b"sowt", b"co64", b"stts"] {
            assert!(
                moov.windows(4).any(|w| w == kind),
                "{}",
                String::from_utf8_lossy(kind)
            );
        }
        assert_eq!(super::header().len() as u64, super::HEADER_SIZE);
    }
}
