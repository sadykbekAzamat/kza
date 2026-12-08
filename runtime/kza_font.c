/* KZA's font for native programs: reads kza_font_data, the bytes of runtime/kza_font.bin
 * (Noto Sans Regular and Bold, SIL Open Font License 1.1; the format is described in
 * tools/fontgen/src/main.rs). The generator puts kza_font_data before this file, and only in
 * programs that draw. It must give the same numbers as src/ui/font.rs: the tests compare. */

typedef struct {
    int units_per_em, ascender, descender, line_gap;
    const unsigned char *chars; /* (u32 code point, u16 glyph), sorted */
    int char_count;
    const unsigned char *advances;
    int glyph_count;
    const unsigned char *offsets;
    const unsigned char *outlines;
} kza_face;

typedef struct {
    int32_t x, y;
    int on; /* on the curve; otherwise the control point of a quadratic curve */
} kza_glyph_point;

static kza_face kza_faces[2]; /* Regular, Bold */
static const char *kza_font_notice;
static int64_t kza_font_notice_len;
static int kza_font_ready;

static unsigned kza_font_u16(const unsigned char *p) {
    return (unsigned)p[0] | (unsigned)p[1] << 8;
}

static uint32_t kza_font_u32(const unsigned char *p) {
    return (uint32_t)p[0] | (uint32_t)p[1] << 8 | (uint32_t)p[2] << 16 | (uint32_t)p[3] << 24;
}

static int kza_font_i16(const unsigned char *p) {
    unsigned v = kza_font_u16(p);
    return v >= 0x8000 ? (int)v - 0x10000 : (int)v;
}

static void kza_font_init(void) {
    const unsigned char *d = kza_font_data;
    size_t at;
    int i;
    if (kza_font_ready) return;
    kza_font_notice_len = (int64_t)kza_font_u32(d + 8);
    kza_font_notice = (const char *)d + 12;
    at = 12 + (size_t)kza_font_notice_len;
    for (i = 0; i < 2; i++) {
        kza_face *f = &kza_faces[i];
        f->units_per_em = (int)kza_font_u16(d + at);
        f->ascender = kza_font_i16(d + at + 2);
        f->descender = kza_font_i16(d + at + 4);
        f->line_gap = kza_font_i16(d + at + 6);
        f->char_count = (int)kza_font_u16(d + at + 8);
        f->chars = d + at + 10;
        at += 10 + 6 * (size_t)f->char_count;
        f->glyph_count = (int)kza_font_u16(d + at);
        f->advances = d + at + 2;
        f->offsets = d + at + 2 + 2 * (size_t)f->glyph_count;
        at += 6 + 6 * (size_t)f->glyph_count;
        f->outlines = d + at;
        at += kza_font_u32(f->offsets + 4 * (size_t)f->glyph_count);
    }
    kza_font_ready = 1;
}

static const kza_face *kza_font_face(int bold) {
    kza_font_init();
    return &kza_faces[bold ? 1 : 0];
}

/* The glyph for a code point; 0 (a box) when the font does not have it. */
static int kza_font_glyph(const kza_face *f, uint32_t c) {
    int lo = 0, hi = f->char_count;
    while (lo < hi) {
        int mid = lo + (hi - lo) / 2;
        uint32_t code = kza_font_u32(f->chars + 6 * (size_t)mid);
        if (code == c) return (int)kza_font_u16(f->chars + 6 * (size_t)mid + 4);
        if (code < c)
            lo = mid + 1;
        else
            hi = mid;
    }
    return 0;
}

static int kza_font_advance(const kza_face *f, int glyph) {
    return (int)kza_font_u16(f->advances + 2 * (size_t)glyph);
}

/* How many contours and points the glyph has. */
static void kza_font_outline_size(const kza_face *f, int glyph, int *contours, int *points) {
    const unsigned char *d = f->outlines + kza_font_u32(f->offsets + 4 * (size_t)glyph);
    int n = (int)kza_font_u16(d);
    *contours = n;
    *points = n ? (int)kza_font_u16(d + 2 * (size_t)n) + 1 : 0;
}

/* Reads the glyph's outline into `points` and `ends` (the last point of each contour), sized
 * by kza_font_outline_size. */
static void kza_font_outline(const kza_face *f, int glyph, kza_glyph_point *points, int *ends) {
    const unsigned char *d = f->outlines + kza_font_u32(f->offsets + 4 * (size_t)glyph);
    int contours = (int)kza_font_u16(d), total, i;
    int32_t x = 0, y = 0;
    for (i = 0; i < contours; i++) ends[i] = (int)kza_font_u16(d + 2 + 2 * (size_t)i);
    total = contours ? ends[contours - 1] + 1 : 0;
    d += 2 + 2 * (size_t)contours;
    for (i = 0; i < total; i++) {
        unsigned flags = *d++;
        if (flags & 8) {
        } else if (flags & 2) {
            x += (int32_t)(signed char)*d++;
        } else {
            x += kza_font_i16(d);
            d += 2;
        }
        if (flags & 16) {
        } else if (flags & 4) {
            y += (int32_t)(signed char)*d++;
        } else {
            y += kza_font_i16(d);
            d += 2;
        }
        points[i].x = x;
        points[i].y = y;
        points[i].on = (int)(flags & 1);
    }
}

/* The next code point of UTF-8 text (KZA strings are always valid UTF-8). */
static uint32_t kza_font_next(const unsigned char **p) {
    const unsigned char *s = *p;
    uint32_t c = s[0];
    if (c < 0x80) {
        *p = s + 1;
    } else if (c < 0xE0) {
        c = (c & 0x1F) << 6 | (s[1] & 0x3F);
        *p = s + 2;
    } else if (c < 0xF0) {
        c = (c & 0x0F) << 12 | (uint32_t)(s[1] & 0x3F) << 6 | (s[2] & 0x3F);
        *p = s + 3;
    } else {
        c = (c & 0x07) << 18 | (uint32_t)(s[1] & 0x3F) << 12 | (uint32_t)(s[2] & 0x3F) << 6 |
            (s[3] & 0x3F);
        *p = s + 4;
    }
    return c;
}

/* The widest line of the text in font units. A tab is four spaces; other control characters
 * take no room (a character the font lacks is a box and does). */
static uint64_t kza_font_text_units(const kza_face *f, const char *text, int64_t len) {
    const unsigned char *p = (const unsigned char *)text, *end = p + len;
    uint64_t widest = 0, line = 0;
    uint64_t space = (uint64_t)kza_font_advance(f, kza_font_glyph(f, ' '));
    while (p < end) {
        uint32_t c = kza_font_next(&p);
        if (c == '\n') {
            if (line > widest) widest = line;
            line = 0;
        } else if (c == '\t') {
            line += 4 * space;
        } else if (c >= 0x20) {
            line += (uint64_t)kza_font_advance(f, kza_font_glyph(f, c));
        }
    }
    return line > widest ? line : widest;
}

/* Font units -> points, for text `size` points high. */
static double kza_font_scale(const kza_face *f, uint64_t units, double size) {
    return (double)units * size / (double)f->units_per_em;
}

static double kza_font_line_height(const kza_face *f, double size) {
    int64_t units = (int64_t)f->ascender - f->descender + f->line_gap;
    return (double)units * size / (double)f->units_per_em;
}

/* `matin_eni(matin, olshem)` */
static double kza_text_width(const char *text, int64_t len, double size, int bold) {
    const kza_face *f = kza_font_face(bold);
    return kza_font_scale(f, kza_font_text_units(f, text, len), size);
}
