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
    KZA_EV_CLOSE,
    KZA_EV_RESIZE /* a real window: x, y are the new width and height in points */
};

typedef struct {
    uint64_t frame;
    int kind, key;
    double x, y;
    const char *text;
    int64_t text_len;
} kza_ui_event;

static struct {
    int exists, open, real; /* real: a window on the screen, not a script */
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

/* ---------------------------------------------------------------- macOS window */

#ifdef __APPLE__
/* Cocoa through the Objective-C runtime: AppKit and CoreGraphics are opened with dlopen, so
 * the program links only libSystem and zig cc can build it on any system. Mirrors
 * src/ui/macos.rs. */
#include <dlfcn.h>

typedef void *kza_id;
typedef void *kza_sel;
typedef struct {
    double x, y;
} kza_cgpoint;
typedef struct {
    double x, y, w, h;
} kza_cgrect;

typedef kza_id (*kza_msg_id)(kza_id, kza_sel);
typedef kza_id (*kza_msg_id_str)(kza_id, kza_sel, const char *);
typedef kza_id (*kza_msg_id_d)(kza_id, kza_sel, double);
typedef void (*kza_msg_v)(kza_id, kza_sel);
typedef void (*kza_msg_v_b)(kza_id, kza_sel, signed char);
typedef void (*kza_msg_v_d)(kza_id, kza_sel, double);
typedef void (*kza_msg_v_l)(kza_id, kza_sel, long);
typedef void (*kza_msg_v_id)(kza_id, kza_sel, kza_id);
typedef signed char (*kza_msg_b)(kza_id, kza_sel);
typedef double (*kza_msg_d)(kza_id, kza_sel);
typedef unsigned long (*kza_msg_ul)(kza_id, kza_sel);
typedef unsigned short (*kza_msg_us)(kza_id, kza_sel);
typedef const char *(*kza_msg_s)(kza_id, kza_sel);
typedef kza_cgpoint (*kza_msg_pt)(kza_id, kza_sel);
typedef kza_cgrect (*kza_msg_rect)(kza_id, kza_sel);
typedef void (*kza_msg_rect_stret)(kza_cgrect *, kza_id, kza_sel);
typedef kza_id (*kza_msg_init_win)(kza_id, kza_sel, kza_cgrect, unsigned long, unsigned long, signed char);
typedef kza_id (*kza_msg_next)(kza_id, kza_sel, unsigned long long, kza_id, kza_id, signed char);

static struct {
    kza_id (*cls)(const char *);
    kza_sel (*sel)(const char *);
    void *msg, *msg_stret;
    void *(*pool_push)(void);
    void (*pool_pop)(void *);
    void *(*ctx_create)(void *, size_t, size_t, size_t, size_t, void *, uint32_t);
    void *(*img_create)(void *);
    void (*img_release)(void *);
    void (*ctx_release)(void *);
    kza_id app, win, view, layer, mode;
    void *colorspace;
    double width, height, scale; /* the content's size in points, pixels per point */
} kza_mac;

#define KZA_OBJC(type) ((type)kza_mac.msg)
#define KZA_SEL(name) kza_mac.sel(name)
#define KZA_CLS(name) kza_mac.cls(name)

static void *kza_mac_sym(void *lib, const char *name) {
    return lib ? dlsym(lib, name) : NULL;
}

static kza_cgrect kza_mac_rect(kza_id object, const char *selector) {
#if defined(__x86_64__)
    kza_cgrect r;
    ((kza_msg_rect_stret)kza_mac.msg_stret)(&r, object, KZA_SEL(selector));
    return r;
#else
    return KZA_OBJC(kza_msg_rect)(object, KZA_SEL(selector));
#endif
}

static double kza_mac_now(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (double)ts.tv_sec + (double)ts.tv_nsec / 1e9;
}

/* Where the window's content is now, in points and pixels per point. */
static void kza_mac_measure(double *width, double *height, double *scale) {
    kza_cgrect r = kza_mac_rect(kza_mac.view, "bounds");
    *width = r.w;
    *height = r.h;
    *scale = KZA_OBJC(kza_msg_d)(kza_mac.win, KZA_SEL("backingScaleFactor"));
}

/* Opens the window; 0 when Cocoa cannot be reached. `focus`: take the keyboard (not for
 * test windows). */
static int kza_mac_open(double width, double height, kza_str title, int focus, double *scale) {
    void *objc = dlopen("/usr/lib/libobjc.A.dylib", RTLD_NOW | RTLD_GLOBAL);
    void *appkit = dlopen("/System/Library/Frameworks/AppKit.framework/AppKit", RTLD_NOW | RTLD_GLOBAL);
    void *cg = dlopen("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics", RTLD_NOW | RTLD_GLOBAL);
    void **mode, **srgb;
    void *(*space_named)(void *);
    char *name;
    kza_cgrect rect;
    kza_id s;
    kza_mac.cls = (kza_id(*)(const char *))kza_mac_sym(objc, "objc_getClass");
    kza_mac.sel = (kza_sel(*)(const char *))kza_mac_sym(objc, "sel_registerName");
    kza_mac.msg = kza_mac_sym(objc, "objc_msgSend");
    kza_mac.msg_stret = kza_mac_sym(objc, "objc_msgSend_stret");
    kza_mac.pool_push = (void *(*)(void))kza_mac_sym(objc, "objc_autoreleasePoolPush");
    kza_mac.pool_pop = (void (*)(void *))kza_mac_sym(objc, "objc_autoreleasePoolPop");
    kza_mac.ctx_create = (void *(*)(void *, size_t, size_t, size_t, size_t, void *, uint32_t))kza_mac_sym(
        cg, "CGBitmapContextCreate");
    kza_mac.img_create = (void *(*)(void *))kza_mac_sym(cg, "CGBitmapContextCreateImage");
    kza_mac.img_release = (void (*)(void *))kza_mac_sym(cg, "CGImageRelease");
    kza_mac.ctx_release = (void (*)(void *))kza_mac_sym(cg, "CGContextRelease");
    space_named = (void *(*)(void *))kza_mac_sym(cg, "CGColorSpaceCreateWithName");
    srgb = (void **)kza_mac_sym(cg, "kCGColorSpaceSRGB");
    mode = (void **)kza_mac_sym(appkit, "NSDefaultRunLoopMode");
    if (!kza_mac.cls || !kza_mac.sel || !kza_mac.msg || !kza_mac.pool_push || !kza_mac.ctx_create ||
        !kza_mac.img_create || !space_named || !srgb || !mode)
        return 0;
#if defined(__x86_64__)
    if (!kza_mac.msg_stret) return 0;
#endif
    kza_mac.mode = *mode;
    kza_mac.colorspace = space_named(*srgb);
    kza_mac.app = KZA_OBJC(kza_msg_id)(KZA_CLS("NSApplication"), KZA_SEL("sharedApplication"));
    if (!kza_mac.app) return 0;
    KZA_OBJC(kza_msg_v_l)(kza_mac.app, KZA_SEL("setActivationPolicy:"), 0); /* regular app */
    rect.x = 0;
    rect.y = 0;
    rect.w = width;
    rect.h = height;
    kza_mac.win = KZA_OBJC(kza_msg_id)(KZA_CLS("NSWindow"), KZA_SEL("alloc"));
    /* titled | closable | miniaturizable | resizable, buffered */
    kza_mac.win = KZA_OBJC(kza_msg_init_win)(kza_mac.win, KZA_SEL("initWithContentRect:styleMask:backing:defer:"),
                                             rect, 1 | 2 | 4 | 8, 2, 0);
    if (!kza_mac.win) return 0;
    KZA_OBJC(kza_msg_v_b)(kza_mac.win, KZA_SEL("setReleasedWhenClosed:"), 0);
    KZA_OBJC(kza_msg_v_b)(kza_mac.win, KZA_SEL("setAcceptsMouseMovedEvents:"), 1);
    name = (char *)malloc((size_t)title.len + 1);
    if (!name) abort();
    memcpy(name, title.ptr, (size_t)title.len);
    name[title.len] = '\0';
    s = KZA_OBJC(kza_msg_id_str)(KZA_CLS("NSString"), KZA_SEL("stringWithUTF8String:"), name);
    free(name);
    if (s) KZA_OBJC(kza_msg_v_id)(kza_mac.win, KZA_SEL("setTitle:"), s);
    KZA_OBJC(kza_msg_v)(kza_mac.win, KZA_SEL("center"));
    if (focus) {
        KZA_OBJC(kza_msg_v_id)(kza_mac.win, KZA_SEL("makeKeyAndOrderFront:"), NULL);
        KZA_OBJC(kza_msg_v_b)(kza_mac.app, KZA_SEL("activateIgnoringOtherApps:"), 1);
    } else {
        KZA_OBJC(kza_msg_v)(kza_mac.win, KZA_SEL("orderFrontRegardless"));
    }
    KZA_OBJC(kza_msg_v)(kza_mac.app, KZA_SEL("finishLaunching"));
    kza_mac.view = KZA_OBJC(kza_msg_id)(kza_mac.win, KZA_SEL("contentView"));
    KZA_OBJC(kza_msg_v_b)(kza_mac.view, KZA_SEL("setWantsLayer:"), 1);
    kza_mac.layer = KZA_OBJC(kza_msg_id)(kza_mac.view, KZA_SEL("layer"));
    kza_mac_measure(&kza_mac.width, &kza_mac.height, &kza_mac.scale);
    KZA_OBJC(kza_msg_v_d)(kza_mac.layer, KZA_SEL("setContentsScale:"), kza_mac.scale);
    *scale = kza_mac.scale;
    return 1;
}

/* Puts the picture on the screen. */
static void kza_mac_present(const kza_canvas *c) {
    void *pool = kza_mac.pool_push();
    void *ctx = kza_mac.ctx_create(c->pixels, (size_t)c->width, (size_t)c->height, 8, (size_t)c->width * 4,
                                   kza_mac.colorspace, 6u | (2u << 12)); /* xRGB, 32-bit little */
    if (ctx) {
        void *image = kza_mac.img_create(ctx);
        KZA_OBJC(kza_msg_v_id)(kza_mac.layer, KZA_SEL("setContents:"), (kza_id)image);
        KZA_OBJC(kza_msg_v)(KZA_CLS("CATransaction"), KZA_SEL("flush"));
        if (image) kza_mac.img_release(image);
        kza_mac.ctx_release(ctx);
    }
    kza_mac.pool_pop(pool);
}

/* A key by its place on the keyboard (virtual key code); -1 for others. */
static int kza_mac_key(unsigned code) {
    static const char letters[] = "asdfhgzxcv\0bqweryt123465\0" "97\0" "80\0ou\0ip\0lj\0k";
    if (code < sizeof letters - 1 && letters[code]) return letters[code];
    switch (code) {
    case 45: return 'n';
    case 46: return 'm';
    case 36: case 76: return KZA_KEY_ENTER;
    case 48: return KZA_KEY_TAB;
    case 49: return KZA_KEY_SPACE;
    case 51: return KZA_KEY_BACKSPACE;
    case 53: return KZA_KEY_ESCAPE;
    case 117: return KZA_KEY_DELETE;
    case 123: return KZA_KEY_LEFT;
    case 124: return KZA_KEY_RIGHT;
    case 125: return KZA_KEY_DOWN;
    case 126: return KZA_KEY_UP;
    case 56: case 60: return KZA_KEY_SHIFT;
    case 59: case 62: return KZA_KEY_CTRL;
    }
    return -1;
}

static void kza_ui_apply(const kza_ui_event *ev);

static void kza_mac_emit(int kind, double x, double y, int key, const char *text, int64_t len) {
    kza_ui_event ev;
    ev.frame = 0;
    ev.kind = kind;
    ev.x = x;
    ev.y = y;
    ev.key = key;
    ev.text = text;
    ev.text_len = len;
    kza_ui_apply(&ev);
}

/* One event from the system: 1 when it is input for the program. */
static int kza_mac_event(kza_id ev) {
    unsigned long type = KZA_OBJC(kza_msg_ul)(ev, KZA_SEL("type"));
    unsigned long flags = KZA_OBJC(kza_msg_ul)(ev, KZA_SEL("modifierFlags"));
    int command = (flags & (1ul << 20)) != 0, control = (flags & (1ul << 18)) != 0;
    switch (type) {
    case 1: case 2: case 5: case 6: { /* left down, left up, moved, left dragged */
        kza_cgpoint p = KZA_OBJC(kza_msg_pt)(ev, KZA_SEL("locationInWindow"));
        kza_mac_emit(KZA_EV_MOUSE, p.x, kza_mac.height - p.y, 0, NULL, 0);
        if (type == 1) kza_mac_emit(KZA_EV_PRESS, 0, 0, 0, NULL, 0);
        if (type == 2) kza_mac_emit(KZA_EV_RELEASE, 0, 0, 0, NULL, 0);
        KZA_OBJC(kza_msg_v_id)(kza_mac.app, KZA_SEL("sendEvent:"), ev); /* the title bar, resizing */
        return 1;
    }
    case 22: /* scroll wheel: up is positive */
        kza_mac_emit(KZA_EV_SCROLL, KZA_OBJC(kza_msg_d)(ev, KZA_SEL("deltaY")), 0, 0, NULL, 0);
        return 1;
    case 10: case 11: { /* key down, key up */
        unsigned code = KZA_OBJC(kza_msg_us)(ev, KZA_SEL("keyCode"));
        int key = kza_mac_key(code);
        if (type == 10 && command && (code == 12 || code == 13)) { /* Cmd+Q, Cmd+W */
            kza_mac_emit(KZA_EV_CLOSE, 0, 0, 0, NULL, 0);
            return 1;
        }
        if (key >= 0) kza_mac_emit(type == 10 ? KZA_EV_KEY_DOWN : KZA_EV_KEY_UP, 0, 0, key, NULL, 0);
        if (type == 10 && !command && !control) {
            kza_id chars = KZA_OBJC(kza_msg_id)(ev, KZA_SEL("characters"));
            const char *text = chars ? KZA_OBJC(kza_msg_s)(chars, KZA_SEL("UTF8String")) : NULL;
            const unsigned char *p = (const unsigned char *)text;
            while (p && *p) {
                const unsigned char *start = p;
                uint32_t c = kza_font_next(&p);
                /* not control characters, not the private-use codes of arrows and F-keys */
                if (c >= 0x20 && c != 0x7F && !(c >= 0xF700 && c <= 0xF8FF))
                    kza_mac_emit(KZA_EV_TEXT, 0, 0, 0, (const char *)start, (int64_t)(p - start));
            }
        }
        return 1; /* not sent on: an unhandled key would beep */
    }
    case 12: { /* modifier keys */
        int shift = (flags & (1ul << 17)) != 0;
        if (shift != (kza_ui.keys_down[KZA_KEY_SHIFT] != 0))
            kza_mac_emit(shift ? KZA_EV_KEY_DOWN : KZA_EV_KEY_UP, 0, 0, KZA_KEY_SHIFT, NULL, 0);
        if (control != (kza_ui.keys_down[KZA_KEY_CTRL] != 0))
            kza_mac_emit(control ? KZA_EV_KEY_DOWN : KZA_EV_KEY_UP, 0, 0, KZA_KEY_CTRL, NULL, 0);
        return 1;
    }
    }
    KZA_OBJC(kza_msg_v_id)(kza_mac.app, KZA_SEL("sendEvent:"), ev);
    return 0;
}

/* Handles the system's events: for `seconds`, or (wait) until some input has come. The input
 * goes to kza_ui_apply; a closed or resized window too. */
static void kza_mac_pump(int wait, double seconds) {
    void *pool = kza_mac.pool_push();
    double end = kza_mac_now() + seconds, w, h, scale;
    int got = 0;
    for (;;) {
        kza_id until, ev;
        if (wait && !got) {
            until = KZA_OBJC(kza_msg_id)(KZA_CLS("NSDate"), KZA_SEL("distantFuture"));
        } else {
            double left = end - kza_mac_now();
            until = !wait && left > 0
                        ? KZA_OBJC(kza_msg_id_d)(KZA_CLS("NSDate"), KZA_SEL("dateWithTimeIntervalSinceNow:"), left)
                        : KZA_OBJC(kza_msg_id)(KZA_CLS("NSDate"), KZA_SEL("distantPast"));
        }
        ev = KZA_OBJC(kza_msg_next)(kza_mac.app, KZA_SEL("nextEventMatchingMask:untilDate:inMode:dequeue:"),
                                    ~0ull, until, kza_mac.mode, 1);
        if (!ev) break;
        if (kza_mac_event(ev)) got = 1;
        if (!KZA_OBJC(kza_msg_b)(kza_mac.win, KZA_SEL("isVisible"))) {
            kza_mac_emit(KZA_EV_CLOSE, 0, 0, 0, NULL, 0);
            break;
        }
        kza_mac_measure(&w, &h, &scale);
        if (w != kza_mac.width || h != kza_mac.height || scale != kza_mac.scale) {
            kza_mac.width = w;
            kza_mac.height = h;
            kza_mac.scale = scale;
            KZA_OBJC(kza_msg_v_d)(kza_mac.layer, KZA_SEL("setContentsScale:"), scale);
            kza_mac_emit(KZA_EV_RESIZE, w, h, 0, NULL, 0);
            got = 1;
        }
        if (!kza_ui.open) break;
    }
    kza_mac.pool_pop(pool);
}
#endif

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
    if (kza_ui.exists) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_UI_TWICE, line, col);
    if (!(width >= 1.0 && width <= 8192.0) || !(height >= 1.0 && height <= 8192.0))
        kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_UI_BAD_SIZE, line, col);
    limit = kza_ui_env("KZA_UI_FRAMES");
    if (limit) kza_ui.has_limit = kza_ui_count(limit, (int64_t)strlen(limit), &kza_ui.frame_limit);
    path = kza_ui_env("KZA_UI_HEADLESS");
    if (path) {
        kza_ui_read_script(path, line, col);
        scale_text = kza_ui_env("KZA_UI_SCALE");
        if (scale_text) {
            double s;
            if (kza_ui_number(scale_text, (int64_t)strlen(scale_text), &s) && s >= 0.5 && s <= 4.0)
                scale = s;
        }
    } else {
#ifdef __APPLE__
        /* A test window (KZA_UI_FRAMES) does not take the keyboard from the user. */
        if (!kza_mac_open(width, height, title, !kza_ui.has_limit, &scale))
            kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_UI_NO_BACKEND, line, col);
        kza_ui.real = 1;
        width = kza_mac.width;
        height = kza_mac.height;
#else
        kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_UI_NO_BACKEND, line, col);
#endif
    }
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

static double kza_ui_real_scale(void) {
#ifdef __APPLE__
    return kza_mac.scale;
#else
    return 1.0;
#endif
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
    case KZA_EV_RESIZE:
        kza_ui.width = ev->x;
        kza_ui.height = ev->y;
        free(kza_ui.canvas.pixels);
        kza_canvas_init(&kza_ui.canvas, ev->x, ev->y, kza_ui.real ? kza_ui_real_scale() : kza_ui.canvas.scale);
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
    if (kza_ui.real) {
#ifdef __APPLE__
        kza_mac_present(&kza_ui.canvas);
        /* A test window (KZA_UI_FRAMES) gets no input to wait for. */
        kza_mac_pump(wait && !kza_ui.has_limit, 1.0 / 60);
#endif
    } else {
        for (i = 0; i < kza_ui.event_count; i++)
            if (kza_ui.events[i].frame == n) kza_ui_apply(&kza_ui.events[i]);
        if (n > kza_ui.last_frame) kza_ui.open = 0;
    }
    if (kza_ui.has_limit && n >= kza_ui.frame_limit) kza_ui.open = 0;
}

/* After the program: a real window stays, showing the last picture, until the user closes
 * it (a test window, KZA_UI_FRAMES, does not wait). */
static void kza_ui_finish(void) {
    if (!kza_ui.real || !kza_ui.open || kza_ui.has_limit) return;
#ifdef __APPLE__
    kza_mac_present(&kza_ui.canvas);
    while (kza_ui.open) {
        kza_mac_pump(1, 0);
        if (kza_ui.open) kza_mac_present(&kza_ui.canvas);
    }
#endif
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
