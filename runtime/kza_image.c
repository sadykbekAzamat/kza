/* PNG pictures: the same as src/ui/image.rs (a decoder with its own inflate, and drawing
 * scaled with integer bilinear filtering), so a picture is the same pixel for pixel in
 * kzrunb run and here. Comes after kza_render.c, in programs that draw. */

typedef struct {
    int64_t width, height;
    uint32_t *pixels; /* 0xAARRGGBB, alpha not premultiplied */
} kza_image;

enum { KZA_IMG_OK, KZA_IMG_NOT_PNG, KZA_IMG_BROKEN, KZA_IMG_TOO_BIG };

/* ------------------------------------------------------------ inflate (as zlib's puff.c) */

typedef struct {
    const unsigned char *data;
    size_t len, pos;
    uint32_t buf, count;
} kza_bits;

static int kza_bits_get(kza_bits *s, unsigned n, uint32_t *out) {
    while (s->count < n) {
        if (s->pos >= s->len) return 0;
        s->buf |= (uint32_t)s->data[s->pos++] << s->count;
        s->count += 8;
    }
    *out = s->buf & ((1u << n) - 1);
    s->buf >>= n;
    s->count -= n;
    return 1;
}

typedef struct {
    uint16_t count[16];
    uint16_t symbol[320];
} kza_huffman;

/* From code lengths: 0 when more codes are given than there is room for; *left: how many
 * codes are unused (0: complete). */
static int kza_huffman_init(kza_huffman *h, const unsigned char *lengths, int n, int *left) {
    uint16_t offset[16];
    int i, len;
    memset(h->count, 0, sizeof h->count);
    for (i = 0; i < n; i++) h->count[lengths[i]]++;
    *left = 0;
    if (h->count[0] == n) return 1;
    *left = 1;
    for (len = 1; len < 16; len++) {
        *left = (*left << 1) - h->count[len];
        if (*left < 0) return 0;
    }
    offset[1] = 0;
    for (len = 1; len < 15; len++) offset[len + 1] = (uint16_t)(offset[len] + h->count[len]);
    for (i = 0; i < n; i++)
        if (lengths[i] != 0) h->symbol[offset[lengths[i]]++] = (uint16_t)i;
    return 1;
}

static int kza_huffman_decode(const kza_huffman *h, kza_bits *s) {
    int code = 0, first = 0, index = 0, len;
    for (len = 1; len < 16; len++) {
        uint32_t bit;
        int count;
        if (!kza_bits_get(s, 1, &bit)) return -1;
        code |= (int)bit;
        count = h->count[len];
        if (code - count < first) return h->symbol[index + (code - first)];
        index += count;
        first = (first + count) << 1;
        code <<= 1;
    }
    return -1;
}

static const uint16_t kza_lbase[29] = {3,  4,  5,  6,  7,  8,  9,  10, 11,  13,  15,  17,  19,  23, 27,
                                       31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258};
static const unsigned char kza_lext[29] = {0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2,
                                           2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0};
static const uint16_t kza_dbase[30] = {1,   2,   3,   4,   5,   7,    9,    13,   17,   25,   33,   49,   65,    97,    129,
                                       193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577};
static const unsigned char kza_dext[30] = {0, 0, 0, 0, 1, 1, 2, 2,  3,  3,  4,  4,  5,  5,  6,
                                           6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13};

static int kza_inflate_codes(kza_bits *s, const kza_huffman *lens, const kza_huffman *dists, unsigned char *out,
                             size_t *out_len, size_t limit) {
    for (;;) {
        int sym = kza_huffman_decode(lens, s), dsym;
        uint32_t extra;
        size_t len, dist, k;
        if (sym < 0) return 0;
        if (sym < 256) {
            if (*out_len >= limit) return 0;
            out[(*out_len)++] = (unsigned char)sym;
            continue;
        }
        if (sym == 256) return 1;
        sym -= 257;
        if (sym >= 29) return 0;
        if (!kza_bits_get(s, kza_lext[sym], &extra)) return 0;
        len = kza_lbase[sym] + extra;
        dsym = kza_huffman_decode(dists, s);
        if (dsym < 0 || dsym >= 30) return 0;
        if (!kza_bits_get(s, kza_dext[dsym], &extra)) return 0;
        dist = kza_dbase[dsym] + extra;
        if (dist > *out_len || *out_len + len > limit) return 0;
        for (k = 0; k < len; k++) {
            out[*out_len] = out[*out_len - dist];
            (*out_len)++;
        }
    }
}

/* A zlib stream's data, which must be exactly `size` bytes; NULL when it is not one. */
static unsigned char *kza_inflate(const unsigned char *data, size_t len, size_t size) {
    static const int order[19] = {16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15};
    kza_bits s;
    unsigned char *out;
    size_t out_len = 0;
    uint32_t cmf, flg, last, type;
    if (len < 2) return NULL;
    cmf = data[0];
    flg = data[1];
    if ((cmf & 15) != 8 || (cmf >> 4) > 7 || ((cmf << 8) | flg) % 31 != 0 || (flg & 0x20) != 0) return NULL;
    s.data = data + 2;
    s.len = len - 2;
    s.pos = 0;
    s.buf = 0;
    s.count = 0;
    out = (unsigned char *)malloc(size ? size : 1);
    if (!out) abort();
    do {
        if (!kza_bits_get(&s, 1, &last) || !kza_bits_get(&s, 2, &type)) goto broken;
        if (type == 0) {
            unsigned n, nn;
            s.buf = 0;
            s.count = 0;
            if (s.pos + 4 > s.len) goto broken;
            n = (unsigned)s.data[s.pos] | (unsigned)s.data[s.pos + 1] << 8;
            nn = (unsigned)s.data[s.pos + 2] | (unsigned)s.data[s.pos + 3] << 8;
            if (n != (~nn & 0xFFFFu)) goto broken;
            s.pos += 4;
            if (s.pos + n > s.len || out_len + n > size) goto broken;
            memcpy(out + out_len, s.data + s.pos, n);
            out_len += n;
            s.pos += n;
        } else if (type == 1) {
            static kza_huffman lens, dists;
            unsigned char lengths[288], five[30];
            int i, left;
            for (i = 0; i < 288; i++) lengths[i] = (unsigned char)(i < 144 ? 8 : i < 256 ? 9 : i < 280 ? 7 : 8);
            for (i = 0; i < 30; i++) five[i] = 5;
            if (!kza_huffman_init(&lens, lengths, 288, &left) || !kza_huffman_init(&dists, five, 30, &left))
                goto broken;
            if (!kza_inflate_codes(&s, &lens, &dists, out, &out_len, size)) goto broken;
        } else if (type == 2) {
            static kza_huffman code, lens, dists;
            unsigned char lengths[320];
            uint32_t nlen, ndist, ncode, v;
            int i, index = 0, left;
            if (!kza_bits_get(&s, 5, &nlen) || !kza_bits_get(&s, 5, &ndist) || !kza_bits_get(&s, 4, &ncode))
                goto broken;
            nlen += 257;
            ndist += 1;
            ncode += 4;
            if (nlen > 286 || ndist > 30) goto broken;
            memset(lengths, 0, sizeof lengths);
            for (i = 0; i < (int)ncode; i++) {
                if (!kza_bits_get(&s, 3, &v)) goto broken;
                lengths[order[i]] = (unsigned char)v;
            }
            if (!kza_huffman_init(&code, lengths, 19, &left) || left != 0) goto broken;
            while (index < (int)(nlen + ndist)) {
                int sym = kza_huffman_decode(&code, &s), times;
                unsigned char value = 0;
                if (sym < 0) goto broken;
                if (sym < 16) {
                    lengths[index++] = (unsigned char)sym;
                    continue;
                }
                if (sym == 16) {
                    if (index == 0 || !kza_bits_get(&s, 2, &v)) goto broken;
                    value = lengths[index - 1];
                    times = 3 + (int)v;
                } else if (sym == 17) {
                    if (!kza_bits_get(&s, 3, &v)) goto broken;
                    times = 3 + (int)v;
                } else {
                    if (!kza_bits_get(&s, 7, &v)) goto broken;
                    times = 11 + (int)v;
                }
                if (index + times > (int)(nlen + ndist)) goto broken;
                while (times--) lengths[index++] = value;
            }
            if (lengths[256] == 0) goto broken;
            /* an incomplete code is allowed only for a single code of length 1 */
            if (!kza_huffman_init(&lens, lengths, (int)nlen, &left)) goto broken;
            if (left != 0 && (int)nlen != lens.count[0] + lens.count[1]) goto broken;
            if (!kza_huffman_init(&dists, lengths + nlen, (int)ndist, &left)) goto broken;
            if (left != 0 && (int)ndist != dists.count[0] + dists.count[1]) goto broken;
            if (!kza_inflate_codes(&s, &lens, &dists, out, &out_len, size)) goto broken;
        } else {
            goto broken;
        }
    } while (!last);
    if (out_len != size) goto broken;
    return out;
broken:
    free(out);
    return NULL;
}

/* ------------------------------------------------------------ PNG */

static size_t kza_be32(const unsigned char *b) {
    return (size_t)b[0] << 24 | (size_t)b[1] << 16 | (size_t)b[2] << 8 | (size_t)b[3];
}

static int kza_unfilter(unsigned char *data, size_t rows, size_t row, size_t bpp) {
    size_t y, i;
    for (y = 0; y < rows; y++) {
        size_t start = y * (row + 1);
        int filter = data[start];
        for (i = 0; i < row; i++) {
            size_t at = start + 1 + i;
            int a = i >= bpp ? data[at - bpp] : 0, b = y > 0 ? data[at - row - 1] : 0,
                c = y > 0 && i >= bpp ? data[at - row - 1 - bpp] : 0, add;
            switch (filter) {
            case 0: add = 0; break;
            case 1: add = a; break;
            case 2: add = b; break;
            case 3: add = (a + b) >> 1; break;
            case 4: {
                int p = a + b - c, pa = abs(p - a), pb = abs(p - b), pc = abs(p - c);
                add = pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
                break;
            }
            default: return 0;
            }
            data[at] = (unsigned char)(data[at] + add);
        }
    }
    return 1;
}

static int kza_png_decode(const unsigned char *png, size_t n, kza_image *img) {
    static const size_t passes[7][4] = {{0, 0, 8, 8}, {4, 0, 8, 8}, {0, 4, 4, 8}, {2, 0, 4, 4},
                                        {0, 2, 2, 4}, {1, 0, 2, 2}, {0, 1, 1, 2}};
    size_t pos = 8, w = 0, h = 0, plen = 0, tlen = 0, ilen = 0, icap = 0, channels, bits, bpp, size = 0, start,
           entries, p, count;
    const unsigned char *palette = NULL, *trns = NULL;
    unsigned char *idat = NULL, *raw;
    int depth = 0, color = 0, interlace = 0, has_header = 0, has_key = 0;
    uint32_t key[3] = {0, 0, 0};
    size_t pass[7][6];
    if (n < 8 || memcmp(png, "\x89PNG\r\n\x1a\n", 8) != 0) return KZA_IMG_NOT_PNG;
    for (;;) {
        size_t len;
        const unsigned char *kind, *data;
        if (pos + 8 > n) goto broken;
        len = kza_be32(png + pos);
        kind = png + pos + 4;
        if (len > n || pos + 12 + len > n) goto broken;
        data = png + pos + 8;
        pos += 12 + len;
        if (!has_header && memcmp(kind, "IHDR", 4) != 0) goto broken;
        if (memcmp(kind, "IHDR", 4) == 0) {
            if (len != 13 || has_header) goto broken;
            w = kza_be32(data);
            h = kza_be32(data + 4);
            depth = data[8];
            color = data[9];
            if (data[10] != 0 || data[11] != 0 || data[12] > 1 || w == 0 || h == 0) goto broken;
            if (!((color == 0 && (depth == 1 || depth == 2 || depth == 4 || depth == 8 || depth == 16)) ||
                  (color == 2 && (depth == 8 || depth == 16)) ||
                  (color == 3 && (depth == 1 || depth == 2 || depth == 4 || depth == 8)) ||
                  (color == 4 && (depth == 8 || depth == 16)) || (color == 6 && (depth == 8 || depth == 16))))
                goto broken;
            if (w > 8192 || h > 8192 || w * h > ((size_t)1 << 24)) {
                free(idat);
                return KZA_IMG_TOO_BIG;
            }
            interlace = data[12];
            has_header = 1;
        } else if (memcmp(kind, "PLTE", 4) == 0) {
            if (len % 3 != 0 || len == 0 || len > 768) goto broken;
            palette = data;
            plen = len;
        } else if (memcmp(kind, "tRNS", 4) == 0) {
            trns = data;
            tlen = len;
        } else if (memcmp(kind, "IDAT", 4) == 0) {
            if (ilen + len > icap) {
                icap = (ilen + len) * 2 + 1024;
                idat = (unsigned char *)realloc(idat, icap);
                if (!idat) abort();
            }
            memcpy(idat + ilen, data, len);
            ilen += len;
        } else if (memcmp(kind, "IEND", 4) == 0) {
            break;
        }
    }
    if (!has_header || (color == 3 && !palette)) goto broken;
    channels = color == 0 || color == 3 ? 1 : color == 2 ? 3 : color == 4 ? 2 : 4;
    bits = channels * (size_t)depth;
    bpp = (bits + 7) / 8;
    if (bpp < 1) bpp = 1;
    count = 0;
    for (p = 0; p < (interlace ? 7u : 1u); p++) {
        size_t x0 = interlace ? passes[p][0] : 0, y0 = interlace ? passes[p][1] : 0, dx = interlace ? passes[p][2] : 1,
               dy = interlace ? passes[p][3] : 1;
        size_t pw = w > x0 ? (w - x0 + dx - 1) / dx : 0, ph = h > y0 ? (h - y0 + dy - 1) / dy : 0;
        if (pw == 0 || ph == 0) continue;
        pass[count][0] = x0;
        pass[count][1] = y0;
        pass[count][2] = dx;
        pass[count][3] = dy;
        pass[count][4] = pw;
        pass[count][5] = ph;
        size += ph * (1 + (pw * bits + 7) / 8);
        count++;
    }
    raw = kza_inflate(idat ? idat : (const unsigned char *)"", ilen, size);
    free(idat);
    idat = NULL;
    if (!raw) return KZA_IMG_BROKEN;
    if (color == 0 && tlen == 2) {
        key[0] = key[1] = key[2] = (uint32_t)trns[0] << 8 | trns[1];
        has_key = 1;
    } else if (color == 2 && tlen == 6) {
        key[0] = (uint32_t)trns[0] << 8 | trns[1];
        key[1] = (uint32_t)trns[2] << 8 | trns[3];
        key[2] = (uint32_t)trns[4] << 8 | trns[5];
        has_key = 1;
    }
    entries = plen / 3;
    if (!(color == 3 && tlen <= entries)) tlen = 0;
    img->width = (int64_t)w;
    img->height = (int64_t)h;
    img->pixels = (uint32_t *)calloc(w * h, sizeof(uint32_t));
    if (!img->pixels) abort();
    start = 0;
    for (p = 0; p < count; p++) {
        size_t x0 = pass[p][0], y0 = pass[p][1], dx = pass[p][2], dy = pass[p][3], pw = pass[p][4], ph = pass[p][5];
        size_t row = (pw * bits + 7) / 8, j, i;
        unsigned char *part = raw + start;
        if (!kza_unfilter(part, ph, row, bpp)) goto bad_pixels;
        for (j = 0; j < ph; j++) {
            const unsigned char *line = part + j * (row + 1) + 1;
            for (i = 0; i < pw; i++) {
                size_t s = i * channels, c;
                uint32_t v[4], pixel;
                for (c = 0; c < channels; c++) {
                    size_t k = s + c;
                    if (depth == 16)
                        v[c] = (uint32_t)line[2 * k] << 8 | line[2 * k + 1];
                    else if (depth == 8)
                        v[c] = line[k];
                    else
                        v[c] = (uint32_t)(line[k * (size_t)depth / 8] >> (8 - depth - (int)(k * (size_t)depth % 8))) &
                               ((1u << depth) - 1);
                }
#define KZA_HI(x) (depth == 16 ? (x) >> 8 : (x))
                if (color == 0) {
                    uint32_t g = depth < 8 ? v[0] * 255 / ((1u << depth) - 1) : KZA_HI(v[0]);
                    uint32_t a = has_key && key[0] == v[0] ? 0 : 255;
                    pixel = a << 24 | g << 16 | g << 8 | g;
                } else if (color == 2) {
                    uint32_t a = has_key && key[0] == v[0] && key[1] == v[1] && key[2] == v[2] ? 0 : 255;
                    pixel = a << 24 | KZA_HI(v[0]) << 16 | KZA_HI(v[1]) << 8 | KZA_HI(v[2]);
                } else if (color == 3) {
                    const unsigned char *rgb;
                    uint32_t a;
                    if (v[0] >= entries) goto bad_pixels;
                    rgb = palette + v[0] * 3;
                    a = v[0] < tlen ? trns[v[0]] : 255;
                    pixel = a << 24 | (uint32_t)rgb[0] << 16 | (uint32_t)rgb[1] << 8 | rgb[2];
                } else if (color == 4) {
                    uint32_t g = KZA_HI(v[0]);
                    pixel = KZA_HI(v[1]) << 24 | g << 16 | g << 8 | g;
                } else {
                    pixel = KZA_HI(v[3]) << 24 | KZA_HI(v[0]) << 16 | KZA_HI(v[1]) << 8 | KZA_HI(v[2]);
                }
#undef KZA_HI
                img->pixels[(y0 + j * dy) * w + x0 + i * dx] = pixel;
            }
        }
        start += ph * (row + 1);
    }
    free(raw);
    return KZA_IMG_OK;
bad_pixels:
    free(raw);
    free(img->pixels);
    img->pixels = NULL;
    return KZA_IMG_BROKEN;
broken:
    free(idat);
    return KZA_IMG_BROKEN;
}

/* ------------------------------------------------------------ icons */

/* image::shrunk: size x size, each pixel the average of those it covers (by opacity). */
static void kza_image_shrunk(const kza_image *img, int64_t size, uint32_t *out) {
    int64_t w = img->width, h = img->height, x, y, sx, sy;
    for (y = 0; y < size; y++) {
        int64_t y0 = y * h / size, y1 = (y + 1) * h / size;
        if (y1 < y0 + 1) y1 = y0 + 1;
        for (x = 0; x < size; x++) {
            int64_t x0 = x * w / size, x1 = (x + 1) * w / size;
            uint64_t a = 0, r = 0, g = 0, b = 0, count, alpha;
            if (x1 < x0 + 1) x1 = x0 + 1;
            for (sy = y0; sy < y1; sy++)
                for (sx = x0; sx < x1; sx++) {
                    uint32_t p = img->pixels[sy * w + sx];
                    uint64_t pa = p >> 24;
                    a += pa;
                    r += ((p >> 16) & 255) * pa;
                    g += ((p >> 8) & 255) * pa;
                    b += (p & 255) * pa;
                }
            count = (uint64_t)((y1 - y0) * (x1 - x0));
            alpha = (a + count / 2) / count;
            *out++ = a == 0 ? (uint32_t)(alpha << 24)
                            : (uint32_t)(alpha << 24 | ((r + a / 2) / a) << 16 | ((g + a / 2) / a) << 8 |
                                         (b + a / 2) / a);
        }
    }
}

/* image::window_icon: _NET_WM_ICON (64, 32 and 16 pixels) from a PNG, as little-endian
 * CARDINALs; NULL if the PNG cannot be read. */
static unsigned char *kza_window_icon(const unsigned char *png, size_t n, size_t *len) {
    static const int64_t sizes[3] = {64, 32, 16};
    kza_image img;
    uint32_t *values, *at;
    unsigned char *bytes;
    size_t count = 0, i;
    int k;
    if (kza_png_decode(png, n, &img) != KZA_IMG_OK) return NULL;
    for (k = 0; k < 3; k++) count += 2 + (size_t)(sizes[k] * sizes[k]);
    values = (uint32_t *)malloc(count * 4);
    bytes = (unsigned char *)malloc(count * 4);
    if (!values || !bytes) abort();
    at = values;
    for (k = 0; k < 3; k++) {
        *at++ = (uint32_t)sizes[k];
        *at++ = (uint32_t)sizes[k];
        kza_image_shrunk(&img, sizes[k], at);
        at += sizes[k] * sizes[k];
    }
    for (i = 0; i < count; i++) {
        bytes[4 * i] = (unsigned char)values[i];
        bytes[4 * i + 1] = (unsigned char)(values[i] >> 8);
        bytes[4 * i + 2] = (unsigned char)(values[i] >> 16);
        bytes[4 * i + 3] = (unsigned char)(values[i] >> 24);
    }
    free(values);
    free(img.pixels);
    *len = count * 4;
    return bytes;
}

/* ------------------------------------------------------------ drawing */

static int64_t kza_sample_at(int64_t i, int64_t n, int64_t size) {
    int64_t s = (2 * i + 1) * size * 65536 / (2 * n) - 32768, most = (size - 1) * 65536;
    return s < 0 ? 0 : s > most ? most : s;
}

static void kza_premultiplied(uint32_t p, uint32_t *out) {
    uint32_t a = p >> 24;
    out[0] = a;
    out[1] = (((p >> 16) & 255) * a + 127) / 255;
    out[2] = (((p >> 8) & 255) * a + 127) / 255;
    out[3] = ((p & 255) * a + 127) / 255;
}

/* image::draw */
static void kza_image_draw(kza_canvas *cv, const kza_image *img, int64_t left, int64_t top, int64_t right,
                           int64_t bottom) {
    int64_t dw = right - left, dh = bottom - top, x, y;
    if (dw <= 0 || dh <= 0) return;
    for (y = top < cv->clip[1] ? cv->clip[1] : top; y < (bottom < cv->clip[3] ? bottom : cv->clip[3]); y++) {
        int64_t sy = kza_sample_at(y - top, dh, img->height), y0 = sy >> 16;
        uint32_t wy = (uint32_t)((sy >> 8) & 255);
        int64_t y1 = y0 + 1 < img->height ? y0 + 1 : img->height - 1;
        for (x = left < cv->clip[0] ? cv->clip[0] : left; x < (right < cv->clip[2] ? right : cv->clip[2]); x++) {
            int64_t sx = kza_sample_at(x - left, dw, img->width), x0 = sx >> 16;
            uint32_t wx = (uint32_t)((sx >> 8) & 255), p00[4], p01[4], p10[4], p11[4], v[4], a, d;
            int64_t x1 = x0 + 1 < img->width ? x0 + 1 : img->width - 1;
            int c;
            kza_premultiplied(img->pixels[y0 * img->width + x0], p00);
            kza_premultiplied(img->pixels[y0 * img->width + x1], p01);
            kza_premultiplied(img->pixels[y1 * img->width + x0], p10);
            kza_premultiplied(img->pixels[y1 * img->width + x1], p11);
            for (c = 0; c < 4; c++) {
                uint32_t top_row = p00[c] * (256 - wx) + p01[c] * wx, bottom_row = p10[c] * (256 - wx) + p11[c] * wx;
                v[c] = (top_row * (256 - wy) + bottom_row * wy + 32768) >> 16;
            }
            a = v[0];
            if (a == 0) continue;
            d = cv->pixels[y * cv->width + x];
            cv->pixels[y * cv->width + x] = 0xFF000000u | ((v[1] * 255 + ((d >> 16) & 255) * (255 - a) + 127) / 255) << 16 |
                                            ((v[2] * 255 + ((d >> 8) & 255) * (255 - a) + 127) / 255) << 8 |
                                            (v[3] * 255 + (d & 255) * (255 - a) + 127) / 255;
        }
    }
}
