/* The renderer for native programs: shapes and text into a picture, pixel for pixel the same
 * as src/ui/render.rs (the rules are written at the top of that file; the tests compare the
 * two). It comes after kza_font.c, and only in programs that draw. */

typedef uint32_t kza_color; /* 0xAARRGGBB */

#define KZA_SUB 16
#define KZA_LIMIT ((int64_t)1 << 26)

/* floor(a / b) for b > 0 */
static int64_t kza_fdiv(int64_t a, int64_t b) {
    int64_t q = a / b, r = a % b;
    return r < 0 ? q - 1 : q;
}

static uint64_t kza_isqrt(uint64_t n) {
    uint64_t x = n, r = 0, bit = (uint64_t)1 << 62;
    while (bit > n) bit >>= 2;
    while (bit != 0) {
        if (x >= r + bit) {
            x -= r + bit;
            r = (r >> 1) + bit;
        } else {
            r >>= 1;
        }
        bit >>= 2;
    }
    return r;
}

/* Points -> 1/256 pixel. */
static int64_t kza_fixed(double v, double scale) {
    double t = v * scale * 256.0 + 0.5;
    if (t != t) return 0;
    if (t >= (double)KZA_LIMIT) return KZA_LIMIT;
    if (t <= -(double)KZA_LIMIT) return -KZA_LIMIT;
    return (int64_t)floor(t);
}

static const struct {
    const char *name;
    int len;
    kza_color color;
} kza_color_names[] = {
    {"\322\233\320\260\321\200\320\260", 8, 0xFF000000u}, /* қара */
    {"\320\260\322\233", 4, 0xFFFFFFFFu}, /* ақ */
    {"\321\201\322\261\321\200", 6, 0xFF9E9E9Eu}, /* сұр */
    {"\322\233\321\213\320\267\321\213\320\273", 10, 0xFFE53935u}, /* қызыл */
    {"\322\233\321\213\320\267\322\223\321\213\320\273\321\202\040\321\201\320\260\321\200\321\213", 23, 0xFFFB8C00u}, /* қызғылт сары */
    {"\321\201\320\260\321\200\321\213", 8, 0xFFFDD835u}, /* сары */
    {"\320\266\320\260\321\201\321\213\320\273", 10, 0xFF43A047u}, /* жасыл */
    {"\320\272\323\251\320\263\321\226\320\273\320\264\321\226\321\200", 16, 0xFF29B6F6u}, /* көгілдір */
    {"\320\272\323\251\320\272", 6, 0xFF1E88E5u}, /* көк */
    {"\320\272\322\257\320\273\320\263\321\226\320\275", 12, 0xFF8E24AAu}, /* күлгін */
    {"\322\233\321\213\320\267\322\223\321\213\320\273\321\202", 14, 0xFFEC407Au}, /* қызғылт */
    {"\322\233\320\276\322\243\321\213\321\200", 10, 0xFF6D4C41u}, /* қоңыр */
    {"\320\274\323\251\320\273\320\264\321\226\321\200", 12, 0x00000000u}, /* мөлдір */
};

static int kza_hex_digit(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

/* "#rrggbb", "#rrggbbaa" or a colour's Kazakh name -> 0xAARRGGBB; 0 when it is none. */
static int kza_parse_color(const char *text, int64_t len, kza_color *out) {
    size_t i;
    uint32_t v = 0;
    int64_t k;
    for (i = 0; i < sizeof kza_color_names / sizeof kza_color_names[0]; i++) {
        if (kza_color_names[i].len == len && memcmp(kza_color_names[i].name, text, (size_t)len) == 0) {
            *out = kza_color_names[i].color;
            return 1;
        }
    }
    if ((len != 7 && len != 9) || text[0] != '#') return 0;
    for (k = 1; k < len; k++) {
        int d = kza_hex_digit(text[k]);
        if (d < 0) return 0;
        v = v << 4 | (uint32_t)d;
    }
    *out = len == 7 ? 0xFF000000u | v : (v >> 8 | v << 24);
    return 1;
}

/* One pixel row being covered (see Row in render.rs). */
typedef struct {
    int64_t *diff, *extra;
    int64_t lo, hi, width;
} kza_row;

static void kza_row_init(kza_row *r, int64_t width) {
    r->diff = (int64_t *)calloc((size_t)width + 1, sizeof(int64_t));
    r->extra = (int64_t *)calloc((size_t)width + 1, sizeof(int64_t));
    if (!r->diff || !r->extra) abort();
    r->lo = INT64_MAX;
    r->hi = 0;
    r->width = width;
}

static void kza_row_free(kza_row *r) {
    free(r->diff);
    free(r->extra);
}

static void kza_row_span(kza_row *r, int64_t xa, int64_t xb) {
    int64_t pa, pb;
    if (xa < 0) xa = 0;
    if (xb > r->width * 256) xb = r->width * 256;
    if (xa >= xb) return;
    pa = xa >> 8;
    pb = (xb - 1) >> 8;
    if (pa < r->lo) r->lo = pa;
    if (pb + 1 > r->hi) r->hi = pb + 1;
    if (pa == pb) {
        r->extra[pa] += xb - xa;
        return;
    }
    r->extra[pa] += 256 - (xa & 255);
    r->extra[pb] += ((xb - 1) & 255) + 1;
    if (pa + 1 < pb) {
        r->diff[pa + 1] += 256;
        r->diff[pb] -= 256;
    }
}

/* The coverage (0..255) of the touched pixels into out; returns the first one's index and
 * sets *count. The row is clear again afterwards. */
static int64_t kza_row_take(kza_row *r, unsigned char *out, int64_t *count) {
    int64_t lo = r->lo, hi = r->hi, i, run = 0;
    *count = 0;
    if (lo >= hi) return 0;
    for (i = lo; i < hi; i++) {
        int64_t sum;
        run += r->diff[i];
        sum = run + r->extra[i];
        if (sum < 0) sum = 0;
        if (sum > 4096) sum = 4096;
        out[i - lo] = (unsigned char)((sum * 255 + 2048) / 4096);
        r->diff[i] = 0;
        r->extra[i] = 0;
    }
    r->lo = INT64_MAX;
    r->hi = 0;
    *count = hi - lo;
    return lo;
}

/* Shapes, as intervals of x at the sample height sy. */
enum { KZA_SHAPE_RECT, KZA_SHAPE_FRAME, KZA_SHAPE_CIRCLE, KZA_SHAPE_LINE };

typedef struct {
    int kind;
    int64_t a[6];
} kza_shape;

static void kza_round_rect_span(int64_t x0, int64_t y0, int64_t x1, int64_t y1, int64_t r,
                                int64_t sy, int64_t *a, int64_t *b) {
    int64_t d, inset, rr;
    *a = 0;
    *b = 0;
    if (sy < y0 || sy >= y1 || x0 >= x1) return;
    if (r > (x1 - x0) / 2) r = (x1 - x0) / 2;
    if (r > (y1 - y0) / 2) r = (y1 - y0) / 2;
    if (r < 0) r = 0;
    if (sy < y0 + r)
        d = y0 + r - sy;
    else if (sy >= y1 - r)
        d = sy - (y1 - r);
    else
        d = 0;
    if (d == 0) {
        *a = x0;
        *b = x1;
        return;
    }
    rr = r * r - d * d;
    inset = r - (int64_t)kza_isqrt((uint64_t)(rr > 0 ? rr : 0));
    *a = x0 + inset;
    *b = x1 - inset;
}

static void kza_circle_span(int64_t cx, int64_t cy, int64_t r, int64_t sy, int64_t *a, int64_t *b) {
    int64_t d = sy - cy, half;
    *a = 0;
    *b = 0;
    if (r <= 0 || (d < 0 ? -d : d) > r) return;
    half = (int64_t)kza_isqrt((uint64_t)(r * r - d * d));
    *a = cx - half;
    *b = cx + half;
}

/* num_lo <= den * u <= num_hi, narrowing [*a, *b]; den == 0 checks 0 against the bounds. */
static void kza_bound(int64_t num_lo, int64_t num_hi, int64_t den, int64_t *a, int64_t *b, int *within) {
    int64_t l, h;
    if (den == 0) {
        if (num_lo > 0 || num_hi < 0) *within = 0;
        return;
    }
    if (den > 0) {
        l = -kza_fdiv(-num_lo, den);
        h = kza_fdiv(num_hi, den);
    } else {
        l = -kza_fdiv(num_hi, -den);
        h = kza_fdiv(-num_lo, -den);
    }
    if (l > *a) *a = l;
    if (h < *b) *b = h;
}

static void kza_capsule_span(int64_t x0, int64_t y0, int64_t x1, int64_t y1, int64_t hw, int64_t sy,
                             int64_t *a, int64_t *b) {
    int64_t lo = INT64_MAX, hi = INT64_MIN, pa, pb, dx = x1 - x0, dy = y1 - y0, len2;
    kza_circle_span(x0, y0, hw, sy, &pa, &pb);
    if (pa < pb) {
        if (pa < lo) lo = pa;
        if (pb > hi) hi = pb;
    }
    kza_circle_span(x1, y1, hw, sy, &pa, &pb);
    if (pa < pb) {
        if (pa < lo) lo = pa;
        if (pb > hi) hi = pb;
    }
    len2 = dx * dx + dy * dy;
    if (len2 > 0 && hw > 0) {
        int64_t len = (int64_t)kza_isqrt((uint64_t)len2), ty = sy - y0;
        int64_t ua = INT64_MIN, ub = INT64_MAX;
        int within = 1;
        kza_bound(dx * ty - hw * len, dx * ty + hw * len, dy, &ua, &ub, &within);
        kza_bound(-dy * ty, len2 - dy * ty, dx, &ua, &ub, &within);
        if (within && ua <= ub) {
            pa = x0 + ua;
            pb = x0 + ub + 1;
            if (pa < pb) {
                if (pa < lo) lo = pa;
                if (pb > hi) hi = pb;
            }
        }
    }
    if (lo < hi) {
        *a = lo;
        *b = hi;
    } else {
        *a = 0;
        *b = 0;
    }
}

/* Up to two intervals; returns how many slots it filled (an empty one has a >= b). */
static int kza_shape_spans(const kza_shape *s, int64_t sy, int64_t *out) {
    const int64_t *v = s->a;
    switch (s->kind) {
    case KZA_SHAPE_RECT:
        kza_round_rect_span(v[0], v[1], v[2], v[3], v[4], sy, &out[0], &out[1]);
        return 1;
    case KZA_SHAPE_FRAME: {
        int64_t a, b, c, d, t = v[4], r = v[5];
        kza_round_rect_span(v[0], v[1], v[2], v[3], r, sy, &a, &b);
        if (a >= b) return 0;
        kza_round_rect_span(v[0] + t, v[1] + t, v[2] - t, v[3] - t, r - t > 0 ? r - t : 0, sy, &c, &d);
        if (c >= d) {
            out[0] = a;
            out[1] = b;
            return 1;
        }
        out[0] = a;
        out[1] = c < b ? c : b;
        out[2] = d > a ? d : a;
        out[3] = b;
        return 2;
    }
    case KZA_SHAPE_CIRCLE:
        kza_circle_span(v[0], v[1], v[2], sy, &out[0], &out[1]);
        return 1;
    default:
        kza_capsule_span(v[0], v[1], v[2], v[3], v[4], sy, &out[0], &out[1]);
        return 1;
    }
}

typedef struct {
    int64_t width, height;
    double scale; /* pixels per point */
    kza_color *pixels;
    /* Where drawing goes (qiyu): left, top, right, bottom in pixels; the clips it is inside. */
    int64_t clip[4];
    int64_t (*clips)[4];
    size_t clip_count, clip_cap;
} kza_canvas;

static void kza_canvas_init(kza_canvas *c, double width, double height, double scale) {
    int64_t w = kza_fixed(width, scale) / 256, h = kza_fixed(height, scale) / 256, i;
    if (w < 1) w = 1;
    if (w > 16384) w = 16384;
    if (h < 1) h = 1;
    if (h > 16384) h = 16384;
    c->width = w;
    c->height = h;
    c->scale = scale;
    c->pixels = (kza_color *)malloc((size_t)(w * h) * sizeof(kza_color));
    if (!c->pixels) abort();
    for (i = 0; i < w * h; i++) c->pixels[i] = 0xFFFFFFFFu;
    c->clip[0] = c->clip[1] = 0;
    c->clip[2] = w;
    c->clip[3] = h;
    c->clips = NULL;
    c->clip_count = c->clip_cap = 0;
}

static int64_t kza_clamp64(int64_t v, int64_t lo, int64_t hi) {
    return v < lo ? lo : v > hi ? hi : v;
}

/* Canvas::clip: qiyu(x, y, eni, biiktigi), inside the clip before it. */
static void kza_canvas_clip(kza_canvas *c, double x, double y, double w, double h) {
    int64_t l = c->clip[0], t = c->clip[1], r = c->clip[2], b = c->clip[3], left, top;
    if (c->clip_count == c->clip_cap) {
        c->clip_cap = c->clip_cap ? c->clip_cap * 2 : 8;
        c->clips = (int64_t(*)[4])realloc(c->clips, c->clip_cap * sizeof *c->clips);
        if (!c->clips) abort();
    }
    memcpy(c->clips[c->clip_count++], c->clip, sizeof c->clip);
    left = kza_clamp64(kza_fdiv(kza_fixed(x, c->scale) + 128, 256), l, r);
    top = kza_clamp64(kza_fdiv(kza_fixed(y, c->scale) + 128, 256), t, b);
    c->clip[2] = kza_clamp64(kza_fdiv(kza_fixed(x + w, c->scale) + 128, 256), left, r);
    c->clip[3] = kza_clamp64(kza_fdiv(kza_fixed(y + h, c->scale) + 128, 256), top, b);
    c->clip[0] = left;
    c->clip[1] = top;
}

/* Canvas::unclip */
static void kza_canvas_unclip(kza_canvas *c) {
    if (c->clip_count > 0) memcpy(c->clip, c->clips[--c->clip_count], sizeof c->clip);
}

/* Canvas::reset_clip: a new frame starts without a clip. */
static void kza_canvas_reset_clip(kza_canvas *c) {
    c->clip_count = 0;
    c->clip[0] = c->clip[1] = 0;
    c->clip[2] = c->width;
    c->clip[3] = c->height;
}

static kza_color kza_blend(kza_color dst, kza_color color, unsigned coverage) {
    uint32_t a = ((color >> 24) * coverage + 127) / 255, out = 0xFF000000u;
    int shift;
    if (a == 0) return dst;
    for (shift = 16; shift >= 0; shift -= 8) {
        uint32_t s = (color >> shift) & 255, d = (dst >> shift) & 255;
        out |= ((s * a + d * (255 - a) + 127) / 255) << shift;
    }
    return out;
}

static void kza_canvas_fill(kza_canvas *c, int64_t top, int64_t bottom, int64_t left, int64_t right,
                            kza_color color, const kza_shape *shape) {
    int64_t row_from, row_to, y, k, spans[4];
    kza_row row;
    unsigned char *out;
    if ((color >> 24) == 0 || top >= bottom || left >= right) return;
    row_from = kza_fdiv(top, 256);
    if (row_from < c->clip[1]) row_from = c->clip[1];
    row_to = kza_fdiv(bottom - 1, 256) + 1;
    if (row_to > c->clip[3]) row_to = c->clip[3];
    if (row_from >= row_to || right <= c->clip[0] * 256 || left >= c->clip[2] * 256) return;
    kza_row_init(&row, c->width);
    out = (unsigned char *)malloc((size_t)c->width);
    if (!out) abort();
    for (y = row_from; y < row_to; y++) {
        int64_t from, count, i;
        for (k = 0; k < KZA_SUB; k++) {
            int64_t sy = y * 256 + 8 + 16 * k;
            int n = kza_shape_spans(shape, sy, spans), j;
            for (j = 0; j < n; j++)
                if (spans[2 * j] < spans[2 * j + 1]) kza_row_span(&row, spans[2 * j], spans[2 * j + 1]);
        }
        from = kza_row_take(&row, out, &count);
        for (i = from < c->clip[0] ? c->clip[0] - from : 0; i < count && from + i < c->clip[2]; i++) {
            kza_color *p = &c->pixels[y * c->width + from + i];
            if (out[i]) *p = kza_blend(*p, color, out[i]);
        }
    }
    free(out);
    kza_row_free(&row);
}

/* fon(tus) */
static void kza_canvas_clear(kza_canvas *c, kza_color color) {
    if ((color >> 24) == 255) {
        int64_t x, y;
        for (y = c->clip[1]; y < c->clip[3]; y++)
            for (x = c->clip[0]; x < c->clip[2]; x++) c->pixels[y * c->width + x] = color;
    } else {
        kza_shape s;
        s.kind = KZA_SHAPE_RECT;
        s.a[0] = 0;
        s.a[1] = 0;
        s.a[2] = c->width * 256;
        s.a[3] = c->height * 256;
        s.a[4] = 0;
        kza_canvas_fill(c, 0, c->height * 256, 0, c->width * 256, color, &s);
    }
}

static void kza_canvas_rect(kza_canvas *c, double x, double y, double w, double h, double radius,
                            kza_color color) {
    kza_shape s;
    s.kind = KZA_SHAPE_RECT;
    s.a[0] = kza_fixed(x, c->scale);
    s.a[1] = kza_fixed(y, c->scale);
    s.a[2] = kza_fixed(x + w, c->scale);
    s.a[3] = kza_fixed(y + h, c->scale);
    s.a[4] = kza_fixed(radius, c->scale);
    kza_canvas_fill(c, s.a[1], s.a[3], s.a[0], s.a[2], color, &s);
}

static void kza_canvas_frame(kza_canvas *c, double x, double y, double w, double h, double thickness,
                             double radius, kza_color color) {
    kza_shape s;
    s.kind = KZA_SHAPE_FRAME;
    s.a[0] = kza_fixed(x, c->scale);
    s.a[1] = kza_fixed(y, c->scale);
    s.a[2] = kza_fixed(x + w, c->scale);
    s.a[3] = kza_fixed(y + h, c->scale);
    s.a[4] = kza_fixed(thickness, c->scale);
    if (s.a[4] < 0) s.a[4] = 0;
    s.a[5] = kza_fixed(radius, c->scale);
    if (s.a[5] < 0) s.a[5] = 0;
    kza_canvas_fill(c, s.a[1], s.a[3], s.a[0], s.a[2], color, &s);
}

static void kza_canvas_circle(kza_canvas *c, double x, double y, double radius, kza_color color) {
    kza_shape s;
    int64_t cx = kza_fixed(x, c->scale), cy = kza_fixed(y, c->scale), r = kza_fixed(radius, c->scale);
    s.kind = KZA_SHAPE_CIRCLE;
    s.a[0] = cx;
    s.a[1] = cy;
    s.a[2] = r;
    kza_canvas_fill(c, cy - r, cy + r + 1, cx - r, cx + r + 1, color, &s);
}

static void kza_canvas_line(kza_canvas *c, double x1, double y1, double x2, double y2,
                            double thickness, kza_color color) {
    kza_shape s;
    int64_t ax = kza_fixed(x1, c->scale), ay = kza_fixed(y1, c->scale);
    int64_t bx = kza_fixed(x2, c->scale), by = kza_fixed(y2, c->scale);
    int64_t hw = kza_fixed(thickness, c->scale);
    hw = (hw > 0 ? hw : 0) / 2;
    s.kind = KZA_SHAPE_LINE;
    s.a[0] = ax;
    s.a[1] = ay;
    s.a[2] = bx;
    s.a[3] = by;
    s.a[4] = hw;
    kza_canvas_fill(c, (ay < by ? ay : by) - hw, (ay > by ? ay : by) + hw + 1, (ax < bx ? ax : bx) - hw,
                    (ax > bx ? ax : bx) + hw + 1, color, &s);
}

/* Text: glyph outlines cut into line segments, filled by the non-zero rule into a mask per
 * (face, glyph, size). */

typedef struct {
    int64_t x0, y0, x1, y1;
} kza_edge;

typedef struct {
    kza_edge *items;
    size_t len, cap;
} kza_edges;

static void kza_edges_push(kza_edges *e, int64_t x0, int64_t y0, int64_t x1, int64_t y1) {
    if (e->len == e->cap) {
        e->cap = e->cap ? e->cap * 2 : 64;
        e->items = (kza_edge *)realloc(e->items, e->cap * sizeof(kza_edge));
        if (!e->items) abort();
    }
    e->items[e->len].x0 = x0;
    e->items[e->len].y0 = y0;
    e->items[e->len].x1 = x1;
    e->items[e->len].y1 = y1;
    e->len++;
}

static void kza_quad(kza_edges *e, int64_t p0x, int64_t p0y, int64_t cx, int64_t cy, int64_t p1x,
                     int64_t p1y) {
    int64_t dx = p0x - 2 * cx + p1x, dy = p0y - 2 * cy + p1y, dev, n, i, px = p0x, py = p0y;
    dev = (dx < 0 ? -dx : dx) + (dy < 0 ? -dy : dy);
    n = 1 + (int64_t)kza_isqrt((uint64_t)(dev / 100));
    if (n > 64) n = 64;
    for (i = 1; i <= n; i++) {
        int64_t a = (n - i) * (n - i), b = 2 * i * (n - i), t = i * i, nn = n * n;
        int64_t qx = kza_fdiv(a * p0x + b * cx + t * p1x, nn);
        int64_t qy = kza_fdiv(a * p0y + b * cy + t * p1y, nn);
        kza_edges_push(e, px, py, qx, qy);
        px = qx;
        py = qy;
    }
}

static void kza_glyph_edges(const kza_face *f, int glyph, int64_t size64, kza_edges *e) {
    int contours, points, i, start_index = 0;
    int64_t upm = f->units_per_em;
    kza_glyph_point *pts;
    int *ends;
    int64_t *xs, *ys;
    kza_font_outline_size(f, glyph, &contours, &points);
    if (points == 0) return;
    pts = (kza_glyph_point *)malloc(sizeof *pts * (size_t)points);
    ends = (int *)malloc(sizeof *ends * (size_t)contours);
    xs = (int64_t *)malloc(sizeof *xs * (size_t)points);
    ys = (int64_t *)malloc(sizeof *ys * (size_t)points);
    if (!pts || !ends || !xs || !ys) abort();
    kza_font_outline(f, glyph, pts, ends);
    for (i = 0; i < points; i++) {
        xs[i] = kza_fdiv((int64_t)pts[i].x * size64 * 4, upm);
        ys[i] = kza_fdiv((int64_t)(-pts[i].y) * size64 * 4, upm);
    }
    for (i = 0; i < contours; i++) {
        int n = ends[i] - start_index + 1, start = 0, k, count, has_control = 0;
        int64_t *X = xs + start_index, *Y = ys + start_index;
        const kza_glyph_point *P = pts + start_index;
        int64_t fx, fy, penx, peny, ctlx = 0, ctly = 0;
        start_index = ends[i] + 1;
        if (n < 2) continue;
        while (start < n && !P[start].on) start++;
        if (start == n) start = 0;
        if (P[start].on) {
            fx = X[start];
            fy = Y[start];
            count = n;
        } else {
            fx = kza_fdiv(X[n - 1] + X[0], 2);
            fy = kza_fdiv(Y[n - 1] + Y[0], 2);
            ctlx = X[0];
            ctly = Y[0];
            has_control = 1;
            count = n - 1;
        }
        penx = fx;
        peny = fy;
        for (k = 1; k <= count; k++) {
            int j = (start + k) % n;
            if (P[j].on) {
                if (has_control)
                    kza_quad(e, penx, peny, ctlx, ctly, X[j], Y[j]);
                else
                    kza_edges_push(e, penx, peny, X[j], Y[j]);
                penx = X[j];
                peny = Y[j];
                has_control = 0;
            } else if (!has_control) {
                ctlx = X[j];
                ctly = Y[j];
                has_control = 1;
            } else {
                int64_t mx = kza_fdiv(ctlx + X[j], 2), my = kza_fdiv(ctly + Y[j], 2);
                kza_quad(e, penx, peny, ctlx, ctly, mx, my);
                penx = mx;
                peny = my;
                ctlx = X[j];
                ctly = Y[j];
            }
        }
        if (has_control)
            kza_quad(e, penx, peny, ctlx, ctly, fx, fy);
        else if (penx != fx || peny != fy)
            kza_edges_push(e, penx, peny, fx, fy);
    }
    free(pts);
    free(ends);
    free(xs);
    free(ys);
}

typedef struct {
    int64_t x, dir;
} kza_crossing;

static int kza_crossing_order(const void *pa, const void *pb) {
    const kza_crossing *a = (const kza_crossing *)pa, *b = (const kza_crossing *)pb;
    if (a->x != b->x) return a->x < b->x ? -1 : 1;
    return (a->dir > b->dir) - (a->dir < b->dir);
}

typedef struct {
    int bold, glyph;
    int64_t size64;
    int64_t left, top, width, height;
    unsigned char *alpha;
} kza_mask;

static void kza_render_mask(const kza_edges *e, kza_mask *m) {
    int64_t min_x, max_x, min_y, max_y, y, k;
    size_t i;
    kza_row row;
    kza_crossing *cross;
    unsigned char *out;
    m->left = m->top = m->width = m->height = 0;
    m->alpha = NULL;
    if (e->len == 0) return;
    min_x = max_x = e->items[0].x0;
    min_y = max_y = e->items[0].y0;
    for (i = 0; i < e->len; i++) {
        const kza_edge *g = &e->items[i];
        if (g->x0 < min_x) min_x = g->x0;
        if (g->x1 < min_x) min_x = g->x1;
        if (g->x0 > max_x) max_x = g->x0;
        if (g->x1 > max_x) max_x = g->x1;
        if (g->y0 < min_y) min_y = g->y0;
        if (g->y1 < min_y) min_y = g->y1;
        if (g->y0 > max_y) max_y = g->y0;
        if (g->y1 > max_y) max_y = g->y1;
    }
    m->left = kza_fdiv(min_x, 256);
    m->top = kza_fdiv(min_y, 256);
    m->width = kza_fdiv(max_x + 255, 256) - m->left;
    m->height = kza_fdiv(max_y + 255, 256) - m->top;
    if (m->width < 0) m->width = 0;
    if (m->height < 0) m->height = 0;
    m->alpha = (unsigned char *)calloc((size_t)(m->width * m->height) + 1, 1);
    cross = (kza_crossing *)malloc(sizeof *cross * (e->len + 1));
    out = (unsigned char *)malloc((size_t)m->width + 1);
    if (!m->alpha || !cross || !out) abort();
    kza_row_init(&row, m->width);
    for (y = 0; y < m->height; y++) {
        int64_t from, count, j;
        for (k = 0; k < KZA_SUB; k++) {
            int64_t sy = (m->top + y) * 256 + 8 + 16 * k, winding = 0, start = 0;
            size_t n = 0;
            for (i = 0; i < e->len; i++) {
                const kza_edge *g = &e->items[i];
                int64_t dir, xa, ya, xb, yb;
                if (g->y0 == g->y1) continue;
                if (g->y0 < g->y1) {
                    dir = 1;
                    xa = g->x0;
                    ya = g->y0;
                    xb = g->x1;
                    yb = g->y1;
                } else {
                    dir = -1;
                    xa = g->x1;
                    ya = g->y1;
                    xb = g->x0;
                    yb = g->y0;
                }
                if (sy < ya || sy >= yb) continue;
                cross[n].x = xa + kza_fdiv((sy - ya) * (xb - xa), yb - ya) - m->left * 256;
                cross[n].dir = dir;
                n++;
            }
            qsort(cross, n, sizeof *cross, kza_crossing_order);
            for (i = 0; i < n; i++) {
                if (winding == 0) start = cross[i].x;
                winding += cross[i].dir;
                if (winding == 0) kza_row_span(&row, start, cross[i].x);
            }
        }
        from = kza_row_take(&row, out, &count);
        for (j = 0; j < count; j++) m->alpha[y * m->width + from + j] = out[j];
    }
    kza_row_free(&row);
    free(cross);
    free(out);
}

/* Masks already drawn, by (face, glyph, size): open addressing, emptied when full. */
#define KZA_MASKS 8192
static kza_mask *kza_masks[KZA_MASKS];
static int kza_mask_count;

static const kza_mask *kza_glyph_mask(const kza_face *f, int bold, int glyph, int64_t size64) {
    uint64_t h = ((uint64_t)glyph * 2654435761u) ^ ((uint64_t)size64 * 40503u) ^ (uint64_t)bold;
    size_t i = (size_t)(h % KZA_MASKS);
    kza_edges e = {NULL, 0, 0};
    kza_mask *m;
    while (kza_masks[i]) {
        m = kza_masks[i];
        if (m->bold == bold && m->glyph == glyph && m->size64 == size64) return m;
        i = (i + 1) % KZA_MASKS;
    }
    if (kza_mask_count >= KZA_MASKS / 2) {
        size_t j;
        for (j = 0; j < KZA_MASKS; j++) {
            if (kza_masks[j]) {
                free(kza_masks[j]->alpha);
                free(kza_masks[j]);
                kza_masks[j] = NULL;
            }
        }
        kza_mask_count = 0;
        i = (size_t)(h % KZA_MASKS);
    }
    m = (kza_mask *)malloc(sizeof *m);
    if (!m) abort();
    kza_glyph_edges(f, glyph, size64, &e);
    kza_render_mask(&e, m);
    free(e.items);
    m->bold = bold;
    m->glyph = glyph;
    m->size64 = size64;
    kza_masks[i] = m;
    kza_mask_count++;
    return m;
}

static void kza_blend_mask(kza_canvas *c, const kza_mask *m, int64_t ox, int64_t oy, kza_color color) {
    int64_t my, mx;
    for (my = 0; my < m->height; my++) {
        int64_t y = oy + m->top + my;
        if (y < c->clip[1] || y >= c->clip[3]) continue;
        for (mx = 0; mx < m->width; mx++) {
            int64_t x = ox + m->left + mx;
            unsigned a = m->alpha[my * m->width + mx];
            if (a != 0 && x >= c->clip[0] && x < c->clip[2]) {
                kza_color *p = &c->pixels[y * c->width + x];
                *p = kza_blend(*p, color, a);
            }
        }
    }
}

/* matin_sal(matin, x, y, olshem, tus, qalyn): (x, y) is the top left of the first line. */
static void kza_canvas_text(kza_canvas *c, const char *text, int64_t len, double x, double y,
                            double size, kza_color color, int bold) {
    const kza_face *f = kza_font_face(bold);
    int64_t size64 = kza_fdiv(kza_fixed(size, c->scale), 4), upm, line, start_x, pen_x, baseline, space;
    const unsigned char *p = (const unsigned char *)text, *end = p + len;
    if (size64 > 64 * 1024) size64 = 64 * 1024;
    if (size64 <= 0 || (color >> 24) == 0) return;
    upm = f->units_per_em;
    line = kza_fdiv(((int64_t)f->ascender - f->descender + f->line_gap) * size64 * 4, upm);
    start_x = kza_fixed(x, c->scale);
    pen_x = start_x;
    baseline = kza_fixed(y, c->scale) + kza_fdiv((int64_t)f->ascender * size64 * 4, upm);
    space = kza_font_advance(f, kza_font_glyph(f, ' '));
    while (p < end) {
        uint32_t ch = kza_font_next(&p);
        int glyph;
        if (ch == '\n') {
            pen_x = start_x;
            baseline += line;
            continue;
        }
        if (ch == '\t') {
            pen_x += kza_fdiv(4 * space * size64 * 4, upm);
            continue;
        }
        if (ch < 0x20) continue;
        glyph = kza_font_glyph(f, ch);
        kza_blend_mask(c, kza_glyph_mask(f, bold, glyph, size64), kza_fdiv(pen_x + 128, 256),
                       kza_fdiv(baseline + 128, 256), color);
        pen_x += kza_fdiv((int64_t)kza_font_advance(f, glyph) * size64 * 4, upm);
    }
}

/* FNV-1a of the pixels: the frame hash the tests compare. */
static uint64_t kza_canvas_hash(const kza_canvas *c) {
    uint64_t h = UINT64_C(0xcbf29ce484222325);
    int64_t i;
    for (i = 0; i < c->width * c->height; i++) h = (h ^ c->pixels[i]) * UINT64_C(0x100000001b3);
    return h;
}
