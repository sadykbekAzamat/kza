/* Windows and drawing for native programs: the same rules as src/ui/session.rs, whose error
 * messages the generator puts before this file (KZA_MSG_UI_*). It comes after kza_runtime.c,
 * kza_font.c and kza_render.c, and only in programs that draw.
 *
 * Where frames go: KZA_UI_HEADLESS=<file> is an invisible window whose input is a script
 * (see Script in session.rs); KZA_UI_TRACE, KZA_UI_DUMP, KZA_UI_FRAMES and KZA_UI_SCALE as
 * there. Real windows come with the macOS and Windows parts. */

enum {
    KZA_KEY_LEFT = 256,
    KZA_KEY_RIGHT,
    KZA_KEY_UP,
    KZA_KEY_DOWN,
    KZA_KEY_SPACE,
    KZA_KEY_ENTER,
    KZA_KEY_ESCAPE,
    KZA_KEY_BACKSPACE,
    KZA_KEY_DELETE,
    KZA_KEY_TAB,
    KZA_KEY_SHIFT,
    KZA_KEY_CTRL,
    KZA_KEY_COUNT
};

static const struct {
    const char *name;
    int len;
    int key;
} kza_key_names[] = {
    {"\321\201\320\276\320\273", 6, 256}, /* сол */
    {"left", 4, 256},
    {"\320\276\322\243", 4, 257}, /* оң */
    {"right", 5, 257},
    {"\320\266\320\276\322\223\320\260\321\200\321\213", 12, 258}, /* жоғары */
    {"up", 2, 258},
    {"\321\202\323\251\320\274\320\265\320\275", 10, 259}, /* төмен */
    {"down", 4, 259},
    {"\320\261\320\276\321\201\040\320\276\321\200\321\213\320\275", 15, 260}, /* бос орын */
    {"space", 5, 260},
    {"\320\265\320\275\320\263\321\226\320\267\321\203", 12, 261}, /* енгізу */
    {"enter", 5, 261},
    {"\321\210\321\213\322\223\321\203", 8, 262}, /* шығу */
    {"escape", 6, 262},
    {"\323\251\321\210\321\226\321\200\321\203", 10, 263}, /* өшіру */
    {"backspace", 9, 263},
    {"\320\266\320\276\321\216", 6, 264}, /* жою */
    {"delete", 6, 264},
    {"tab", 3, 265},
    {"shift", 5, 266},
    {"ctrl", 4, 267},
};

/* A key's name in Kazakh or English; -1 for none. */
static int kza_key(const char *name, int64_t len) {
    size_t i;
    for (i = 0; i < sizeof kza_key_names / sizeof kza_key_names[0]; i++)
        if (kza_key_names[i].len == len && memcmp(kza_key_names[i].name, name, (size_t)len) == 0)
            return kza_key_names[i].key;
    if (len == 1 && ((name[0] >= 'a' && name[0] <= 'z') || (name[0] >= '0' && name[0] <= '9')))
        return name[0];
    return -1;
}

enum {
    KZA_EV_MOUSE,
    KZA_EV_PRESS,
    KZA_EV_RELEASE,
    KZA_EV_SCROLL,
    KZA_EV_TEXT,
    KZA_EV_TAP,
    KZA_EV_KEY_DOWN,
    KZA_EV_KEY_UP,
    KZA_EV_CLOSE
};

typedef struct {
    uint64_t frame;
    int kind, key;
    double x, y;
    const char *text;
    int64_t text_len;
} kza_ui_event;

static struct {
    int exists, open;
    double width, height;
    uint64_t frame;
    kza_canvas canvas;
    /* the input of the last frame */
    double mouse_x, mouse_y, scroll;
    int mouse_down, mouse_pressed, mouse_released;
    unsigned char keys_down[KZA_KEY_COUNT], keys_pressed[KZA_KEY_COUNT], keys_tapped[KZA_KEY_COUNT];
    char *typed;
    int64_t typed_len, typed_cap;
    /* the headless window's script */
    kza_ui_event *events;
    size_t event_count;
    uint64_t last_frame;
    int trace;
    const char *dump;
    int has_limit;
    uint64_t frame_limit;
} kza_ui;

static int kza_ui_space(char c) {
    return c == ' ' || c == '\t' || c == '\r' || c == '\n' || c == '\v' || c == '\f';
}

/* Like Rust's `s.trim().parse::<f64>()` for finite numbers: [+-] digits [. digits] [e [+-]
 * digits], or [+-] . digits ... */
static int kza_ui_number(const char *s, int64_t len, double *out) {
    char buf[64];
    int64_t i = 0, j, digits = 0;
    while (len > 0 && kza_ui_space(s[0])) s++, len--;
    while (len > 0 && kza_ui_space(s[len - 1])) len--;
    if (len == 0 || len >= (int64_t)sizeof buf) return 0;
    if (s[i] == '+' || s[i] == '-') i++;
    while (i < len && s[i] >= '0' && s[i] <= '9') i++, digits++;
    if (i < len && s[i] == '.') {
        i++;
        while (i < len && s[i] >= '0' && s[i] <= '9') i++, digits++;
    }
    if (digits == 0) return 0;
    if (i < len && (s[i] == 'e' || s[i] == 'E')) {
        int64_t exp_digits = 0;
        i++;
        if (i < len && (s[i] == '+' || s[i] == '-')) i++;
        while (i < len && s[i] >= '0' && s[i] <= '9') i++, exp_digits++;
        if (exp_digits == 0) return 0;
    }
    if (i != len) return 0;
    for (j = 0; j < len; j++) buf[j] = s[j];
    buf[len] = '\0';
    *out = strtod(buf, NULL);
    return *out == *out && *out - *out == 0.0; /* finite */
}

/* Like Rust's `s.parse::<u64>()`. */
static int kza_ui_count(const char *s, int64_t len, uint64_t *out) {
    uint64_t v = 0;
    int64_t i = 0;
    if (len > 0 && s[0] == '+') i++;
    if (i == len) return 0;
    for (; i < len; i++) {
        unsigned d = (unsigned)(s[i] - '0');
        if (d > 9 || v > (UINT64_MAX - d) / 10) return 0;
        v = v * 10 + d;
    }
    *out = v;
    return 1;
}

static int kza_ui_word(const char *s, int64_t len, const char *word) {
    return (int64_t)strlen(word) == len && memcmp(s, word, (size_t)len) == 0;
}

/* One line of the script (without its end); 0 when it does not understand it. */
static int kza_ui_script_line(const char *s, int64_t len, kza_ui_event *ev) {
    const char *hash = (const char *)memchr(s, '#', (size_t)len);
    const char *rest, *word, *arg;
    int64_t i, rest_len, word_len, arg_len;
    double x, y;
    if (hash) len = hash - s;
    while (len > 0 && kza_ui_space(s[0])) s++, len--;
    while (len > 0 && kza_ui_space(s[len - 1])) len--;
    ev->text = NULL;
    ev->text_len = 0;
    if (len == 0) return 2; /* nothing on it */
    for (i = 0; i < len && s[i] != ' '; i++) {
    }
    if (i == len || !kza_ui_count(s, i, &ev->frame)) return 0;
    rest = s + i + 1;
    rest_len = len - i - 1;
    while (rest_len > 0 && kza_ui_space(rest[0])) rest++, rest_len--;
    for (i = 0; i < rest_len && rest[i] != ' '; i++) {
    }
    word = rest;
    word_len = i;
    arg = i < rest_len ? rest + i + 1 : rest + rest_len;
    arg_len = i < rest_len ? rest_len - i - 1 : 0;
    if (kza_ui_word(word, word_len, "\321\202\321\226\320\275\321\202\321\203\321\226\321\200")) { /* тінтуір */
        const char *p = arg, *end = arg + arg_len, *a, *b;
        int64_t al, bl;
        while (p < end && kza_ui_space(*p)) p++;
        a = p;
        while (p < end && !kza_ui_space(*p)) p++;
        al = p - a;
        while (p < end && kza_ui_space(*p)) p++;
        b = p;
        while (p < end && !kza_ui_space(*p)) p++;
        bl = p - b;
        while (p < end && kza_ui_space(*p)) p++;
        if (p != end || !kza_ui_number(a, al, &x) || !kza_ui_number(b, bl, &y)) return 0;
        ev->kind = KZA_EV_MOUSE;
        ev->x = x;
        ev->y = y;
        return 1;
    }
    if (kza_ui_word(word, word_len, "\320\261\320\260\321\201\321\203") && arg_len == 0) { /* басу */
        ev->kind = KZA_EV_PRESS;
        return 1;
    }
    if (kza_ui_word(word, word_len, "\320\266\321\226\320\261\320\265\321\200\321\203") && arg_len == 0) { /* жіберу */
        ev->kind = KZA_EV_RELEASE;
        return 1;
    }
    if (kza_ui_word(word, word_len, "\320\266\320\260\320\261\321\203") && arg_len == 0) { /* жабу */
        ev->kind = KZA_EV_CLOSE;
        return 1;
    }
    if (kza_ui_word(word, word_len, "\320\260\320\271\320\275\320\260\320\273\320\264\321\213\321\200\321\203")) { /* айналдыру */
        if (!kza_ui_number(arg, arg_len, &x)) return 0;
        ev->kind = KZA_EV_SCROLL;
        ev->x = x;
        return 1;
    }
    if (kza_ui_word(word, word_len, "\320\274\323\231\321\202\321\226\320\275")) { /* мәтін */
        ev->kind = KZA_EV_TEXT;
        ev->text = arg;
        ev->text_len = arg_len;
        return 1;
    }
    {
        int kind = -1;
        if (kza_ui_word(word, word_len, "\320\277\320\265\321\200\320\275\320\265")) kind = KZA_EV_TAP; /* перне */
        if (kza_ui_word(word, word_len, "\320\277\320\265\321\200\320\275\320\265\137\320\261\320\260\321\201\321\203")) kind = KZA_EV_KEY_DOWN; /* перне_басу */
        if (kza_ui_word(word, word_len, "\320\277\320\265\321\200\320\275\320\265\137\320\266\321\226\320\261\320\265\321\200\321\203")) kind = KZA_EV_KEY_UP; /* перне_жіберу */
        if (kind >= 0) {
            while (arg_len > 0 && kza_ui_space(arg[0])) arg++, arg_len--;
            while (arg_len > 0 && kza_ui_space(arg[arg_len - 1])) arg_len--;
            ev->key = kza_key(arg, arg_len);
            if (ev->key < 0) return 0;
            ev->kind = kind;
            return 1;
        }
    }
    return 0;
}

static const char *kza_ui_env(const char *name) {
    const char *v = getenv(name);
    return v && *v ? v : NULL;
}

/* Reads the script file; on an error, fails at (line, col) of `terezе(...)`. */
static void kza_ui_read_script(const char *path, int line, int col) {
    FILE *f = fopen(path, "rb");
    kza_buf b;
    char chunk[4096];
    size_t n, cap = 0;
    const char *p, *end;
    int64_t number = 0;
    if (!f) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_UI_NO_SCRIPT, line, col);
    kza_buf_init(&b);
    while ((n = fread(chunk, 1, sizeof chunk, f)) > 0) kza_buf_add_bytes(&b, chunk, n);
    fclose(f);
    {
        kza_str text = kza_buf_finish(&b);
        char *copy = (char *)malloc((size_t)text.len + 1);
        if (!copy) abort();
        memcpy(copy, text.ptr, (size_t)text.len);
        p = copy;
        end = copy + text.len;
    }
    while (p < end) {
        const char *nl = (const char *)memchr(p, '\n', (size_t)(end - p));
        const char *line_end = nl ? nl : end;
        int64_t len = line_end - p;
        kza_ui_event ev;
        int r;
        number++;
        if (len > 0 && p[len - 1] == '\r') len--;
        r = kza_ui_script_line(p, len, &ev);
        if (r == 0) {
            kza_buf m;
            char num[32];
            kza_buf_init(&m);
            kza_buf_add_cstr(&m, "KZA_UI_HEADLESS ");
            kza_buf_add_cstr(&m, path);
            snprintf(num, sizeof num, ":%lld: ", (long long)number);
            kza_buf_add_cstr(&m, num);
            kza_buf_add_cstr(&m, KZA_MSG_UI_BAD_SCRIPT);
            kza_fail(KZA_TITLE_RUNTIME, kza_buf_finish(&m).ptr, line, col);
        }
        if (r == 1) {
            if (kza_ui.event_count == cap) {
                cap = cap ? cap * 2 : 16;
                kza_ui.events = (kza_ui_event *)realloc(kza_ui.events, cap * sizeof(kza_ui_event));
                if (!kza_ui.events) abort();
            }
            kza_ui.events[kza_ui.event_count++] = ev;
            if (ev.frame > kza_ui.last_frame) kza_ui.last_frame = ev.frame;
        }
        p = nl ? nl + 1 : end;
    }
}

/* terezе(eni, biiktigi, atauy) */
static void kza_ui_open(double width, double height, kza_str title, int line, int col) {
    const char *path, *scale_text, *limit;
    double scale = 1.0;
    (void)title;
    if (kza_ui.exists) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_UI_TWICE, line, col);
    if (!(width >= 1.0 && width <= 8192.0) || !(height >= 1.0 && height <= 8192.0))
        kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_UI_BAD_SIZE, line, col);
    path = kza_ui_env("KZA_UI_HEADLESS");
    if (!path) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_UI_NO_BACKEND, line, col);
    kza_ui_read_script(path, line, col);
    scale_text = kza_ui_env("KZA_UI_SCALE");
    if (scale_text) {
        double s;
        if (kza_ui_number(scale_text, (int64_t)strlen(scale_text), &s) && s >= 0.5 && s <= 4.0)
            scale = s;
    }
    limit = kza_ui_env("KZA_UI_FRAMES");
    if (limit) kza_ui.has_limit = kza_ui_count(limit, (int64_t)strlen(limit), &kza_ui.frame_limit);
    kza_ui.trace = kza_ui_env("KZA_UI_TRACE") != NULL;
    kza_ui.dump = kza_ui_env("KZA_UI_DUMP");
    kza_canvas_init(&kza_ui.canvas, width, height, scale);
    kza_ui.width = width;
    kza_ui.height = height;
    kza_ui.exists = 1;
    kza_ui.open = 1;
}

static bool kza_ui_is_open(void) {
    return kza_ui.exists && kza_ui.open;
}

static void kza_ui_close(void) {
    kza_ui.open = 0;
}

static void kza_ui_need(int line, int col) {
    if (!kza_ui.exists) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_UI_NO_WINDOW, line, col);
}

static int64_t kza_ui_size(int height, int line, int col) {
    double v;
    kza_ui_need(line, col);
    v = height ? kza_ui.height : kza_ui.width;
    return (int64_t)(v < 0 ? -floor(-v + 0.5) : floor(v + 0.5)); /* f64::round */
}

static void kza_ui_type(const char *text, int64_t len) {
    if (kza_ui.typed_len + len > kza_ui.typed_cap) {
        kza_ui.typed_cap = (kza_ui.typed_len + len) * 2 + 16;
        kza_ui.typed = (char *)realloc(kza_ui.typed, (size_t)kza_ui.typed_cap);
        if (!kza_ui.typed) abort();
    }
    memcpy(kza_ui.typed + kza_ui.typed_len, text, (size_t)len);
    kza_ui.typed_len += len;
}

static void kza_ui_apply(const kza_ui_event *ev) {
    switch (ev->kind) {
    case KZA_EV_MOUSE:
        kza_ui.mouse_x = ev->x;
        kza_ui.mouse_y = ev->y;
        break;
    case KZA_EV_PRESS:
        if (!kza_ui.mouse_down) kza_ui.mouse_pressed = 1;
        kza_ui.mouse_down = 1;
        break;
    case KZA_EV_RELEASE:
        if (kza_ui.mouse_down) kza_ui.mouse_released = 1;
        kza_ui.mouse_down = 0;
        break;
    case KZA_EV_SCROLL:
        kza_ui.scroll += ev->x;
        break;
    case KZA_EV_TEXT:
        kza_ui_type(ev->text, ev->text_len);
        break;
    case KZA_EV_TAP:
        kza_ui.keys_pressed[ev->key] = 1;
        kza_ui.keys_down[ev->key] = 1;
        kza_ui.keys_tapped[ev->key] = 1;
        break;
    case KZA_EV_KEY_DOWN:
        if (!kza_ui.keys_down[ev->key]) kza_ui.keys_pressed[ev->key] = 1;
        kza_ui.keys_down[ev->key] = 1;
        break;
    case KZA_EV_KEY_UP:
        kza_ui.keys_down[ev->key] = 0;
        break;
    default:
        kza_ui.open = 0;
    }
}

static void kza_ui_dump_frame(uint64_t n) {
    char path[4096];
    FILE *f;
    int64_t i;
    snprintf(path, sizeof path, "%s/frame-%04llu.ppm", kza_ui.dump, (unsigned long long)n);
    f = fopen(path, "wb");
    if (!f) return;
    fprintf(f, "P6\n%lld %lld\n255\n", (long long)kza_ui.canvas.width, (long long)kza_ui.canvas.height);
    for (i = 0; i < kza_ui.canvas.width * kza_ui.canvas.height; i++) {
        kza_color p = kza_ui.canvas.pixels[i];
        unsigned char rgb[3];
        rgb[0] = (unsigned char)(p >> 16);
        rgb[1] = (unsigned char)(p >> 8);
        rgb[2] = (unsigned char)p;
        fwrite(rgb, 1, 3, f);
    }
    fclose(f);
}

/* kadr() and oqiga_kut(): shows the picture, then reads the input of the next frame. */
static void kza_ui_frame(int wait, int line, int col) {
    uint64_t n;
    size_t i;
    int k;
    (void)wait;
    kza_ui_need(line, col);
    if (!kza_ui.open) return;
    fflush(stdout);
    n = ++kza_ui.frame;
    if (kza_ui.trace) {
        fprintf(stderr, "%s %llu %016llx\n", KZA_WORD_UI_FRAME, (unsigned long long)n,
                (unsigned long long)kza_canvas_hash(&kza_ui.canvas));
        fflush(stderr);
    }
    if (kza_ui.dump) kza_ui_dump_frame(n);
    /* what happened "during the last frame" starts over */
    kza_ui.mouse_pressed = 0;
    kza_ui.mouse_released = 0;
    kza_ui.scroll = 0.0;
    for (k = 0; k < KZA_KEY_COUNT; k++) {
        kza_ui.keys_pressed[k] = 0;
        if (kza_ui.keys_tapped[k]) kza_ui.keys_down[k] = 0;
        kza_ui.keys_tapped[k] = 0;
    }
    kza_ui.typed_len = 0;
    for (i = 0; i < kza_ui.event_count; i++)
        if (kza_ui.events[i].frame == n) kza_ui_apply(&kza_ui.events[i]);
    if (n > kza_ui.last_frame) kza_ui.open = 0;
    if (kza_ui.has_limit && n >= kza_ui.frame_limit) kza_ui.open = 0;
}

static kza_color kza_ui_color_of(kza_str text, int line, int col) {
    kza_color c;
    if (!kza_parse_color(text.ptr, text.len, &c)) kza_parse_error(text, KZA_MSG_UI_BAD_COLOR, line, col);
    return c;
}

static int kza_ui_key_of(kza_str name, int line, int col) {
    int k = kza_key(name.ptr, name.len);
    if (k < 0) kza_parse_error(name, KZA_MSG_UI_BAD_KEY, line, col);
    return k;
}

static void kza_ui_clear(kza_str color, int line, int col) {
    kza_color c;
    kza_ui_need(line, col);
    c = kza_ui_color_of(color, line, col);
    kza_canvas_clear(&kza_ui.canvas, c);
}

static void kza_ui_rect(double x, double y, double w, double h, kza_str color, double r, int line, int col) {
    kza_color c;
    kza_ui_need(line, col);
    c = kza_ui_color_of(color, line, col);
    kza_canvas_rect(&kza_ui.canvas, x, y, w, h, r, c);
}

static void kza_ui_outline(double x, double y, double w, double h, double t, kza_str color, double r,
                           int line, int col) {
    kza_color c;
    kza_ui_need(line, col);
    c = kza_ui_color_of(color, line, col);
    kza_canvas_frame(&kza_ui.canvas, x, y, w, h, t, r, c);
}

static void kza_ui_circle(double x, double y, double r, kza_str color, int line, int col) {
    kza_color c;
    kza_ui_need(line, col);
    c = kza_ui_color_of(color, line, col);
    kza_canvas_circle(&kza_ui.canvas, x, y, r, c);
}

static void kza_ui_line(double x1, double y1, double x2, double y2, double t, kza_str color, int line,
                        int col) {
    kza_color c;
    kza_ui_need(line, col);
    c = kza_ui_color_of(color, line, col);
    kza_canvas_line(&kza_ui.canvas, x1, y1, x2, y2, t, c);
}

static void kza_ui_text(kza_str text, double x, double y, double size, kza_str color, bool bold, int line,
                        int col) {
    kza_color c;
    kza_ui_need(line, col);
    c = kza_ui_color_of(color, line, col);
    kza_canvas_text(&kza_ui.canvas, text.ptr, text.len, x, y, size, c, bold ? 1 : 0);
}

static double kza_ui_text_width(kza_str text, double size, bool bold) {
    return kza_text_width(text.ptr, text.len, size, bold ? 1 : 0);
}

/* tus(qyzyl, zhasyl, kok[, moldirlik]): 0..255 (others clamped). */
static kza_str kza_ui_color(int64_t r, int64_t g, int64_t b, int64_t a, int has_alpha) {
    char text[16];
#define KZA_CLAMP255(v) ((v) < 0 ? 0 : (v) > 255 ? 255 : (int)(v))
    if (!has_alpha)
        snprintf(text, sizeof text, "#%02x%02x%02x", KZA_CLAMP255(r), KZA_CLAMP255(g), KZA_CLAMP255(b));
    else
        snprintf(text, sizeof text, "#%02x%02x%02x%02x", KZA_CLAMP255(r), KZA_CLAMP255(g), KZA_CLAMP255(b),
                 KZA_CLAMP255(a));
#undef KZA_CLAMP255
    return kza_str_copy(text, strlen(text));
}

static double kza_ui_mouse_x(int line, int col) {
    kza_ui_need(line, col);
    return kza_ui.mouse_x;
}

static double kza_ui_mouse_y(int line, int col) {
    kza_ui_need(line, col);
    return kza_ui.mouse_y;
}

static bool kza_ui_mouse_state(int which, int line, int col) {
    kza_ui_need(line, col);
    return which == 0 ? kza_ui.mouse_down : which == 1 ? kza_ui.mouse_pressed : kza_ui.mouse_released;
}

static double kza_ui_scroll(int line, int col) {
    kza_ui_need(line, col);
    return kza_ui.scroll;
}

static bool kza_ui_key_state(kza_str name, int pressed, int line, int col) {
    int k;
    kza_ui_need(line, col);
    k = kza_ui_key_of(name, line, col);
    return pressed ? kza_ui.keys_pressed[k] != 0 : kza_ui.keys_down[k] != 0;
}

static kza_str kza_ui_typed_text(int line, int col) {
    kza_ui_need(line, col);
    return kza_str_copy(kza_ui.typed ? kza_ui.typed : "", (size_t)kza_ui.typed_len);
}
