/* Windows and drawing for native programs: the same rules as src/ui/session.rs, whose error
 * messages the generator puts before this file (KZA_MSG_UI_*). It comes after kza_runtime.c,
 * kza_font.c and kza_render.c, and only in programs that draw.
 *
 * Where frames go: KZA_UI_HEADLESS=<file> is an invisible window whose input is a script
 * (see Script in session.rs); KZA_UI_TRACE, KZA_UI_DUMP, KZA_UI_FRAMES and KZA_UI_SCALE as
 * there. Real windows come with the macOS, Windows and X11 parts. */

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
    KZA_KEY_HOME,
    KZA_KEY_END,
    KZA_KEY_PAGE_UP,
    KZA_KEY_PAGE_DOWN,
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
    {"\320\261\320\260\321\201\321\213", 8, 268}, /* басы */
    {"home", 4, 268},
    {"\321\201\320\276\322\243\321\213", 8, 269}, /* соңы */
    {"end", 3, 269},
    {"\320\261\320\265\321\202\040\320\266\320\276\322\223\320\260\321\200\321\213", 19, 270}, /* бет жоғары */
    {"pageup", 6, 270},
    {"\320\261\320\265\321\202\040\321\202\323\251\320\274\320\265\320\275", 17, 271}, /* бет төмен */
    {"pagedown", 8, 271},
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
    KZA_EV_RIGHT_PRESS,
    KZA_EV_SCROLL,
    KZA_EV_TEXT,
    KZA_EV_TAP,
    KZA_EV_KEY_DOWN,
    KZA_EV_KEY_UP,
    KZA_EV_CLOSE,
    KZA_EV_RESIZE /* a real window: x, y are the new width and height in points */
};

/* What a program asks of its window besides pictures (session::Action). */
enum { KZA_ACT_TITLE, KZA_ACT_MINIMIZE, KZA_ACT_MAXIMIZE, KZA_ACT_DRAG, KZA_ACT_DARK, KZA_ACT_LIGHT };

typedef struct {
    uint64_t frame;
    int kind, key;
    double x, y;
    const char *text;
    int64_t text_len;
} kza_ui_event;

static struct {
    int exists, open, real; /* real: a window on the screen, not a script */
    int frameless;          /* терезе_жақтаусыз(): no title bar of the system's */
    int release_after_drag; /* терезе_сүйре(): the system's move took the button's release */
    double width, height;
    uint64_t frame;
    kza_canvas canvas;
    /* the input of the last frame */
    double mouse_x, mouse_y, scroll;
    int mouse_down, mouse_pressed, mouse_released, right_pressed;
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

/* A character as UTF-8, in memory that lasts (the script's events point into it). */
static const char *kza_ui_utf8(uint32_t c, int64_t *len) {
    char *p = (char *)malloc(4);
    if (!p) abort();
    if (c < 0x80) {
        p[0] = (char)c;
        *len = 1;
    } else if (c < 0x800) {
        p[0] = (char)(0xC0 | (c >> 6));
        p[1] = (char)(0x80 | (c & 0x3F));
        *len = 2;
    } else if (c < 0x10000) {
        p[0] = (char)(0xE0 | (c >> 12));
        p[1] = (char)(0x80 | ((c >> 6) & 0x3F));
        p[2] = (char)(0x80 | (c & 0x3F));
        *len = 3;
    } else {
        p[0] = (char)(0xF0 | (c >> 18));
        p[1] = (char)(0x80 | ((c >> 12) & 0x3F));
        p[2] = (char)(0x80 | ((c >> 6) & 0x3F));
        p[3] = (char)(0x80 | (c & 0x3F));
        *len = 4;
    }
    return p;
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
    if (kza_ui_word(word, word_len, "\320\276\322\243\137\320\261\320\260\321\201\321\203") && arg_len == 0) { /* оң_басу */
        ev->kind = KZA_EV_RIGHT_PRESS;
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
    if (kza_ui_word(word, word_len, "\321\202\320\260\322\243\320\261\320\260")) { /* таңба: a character by its code */
        uint64_t code;
        int64_t i0 = 0, n0 = arg_len;
        while (n0 > 0 && kza_ui_space(arg[i0])) i0++, n0--;
        while (n0 > 0 && kza_ui_space(arg[i0 + n0 - 1])) n0--;
        if (!kza_ui_count(arg + i0, n0, &code) || code < 0x20 || code == 0x7F || code > 0x10FFFF ||
            (code >= 0xD800 && code < 0xE000))
            return 0;
        ev->kind = KZA_EV_TEXT;
        ev->text = kza_ui_utf8((uint32_t)code, &ev->text_len);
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

static void kza_ui_apply(const kza_ui_event *ev);

/* Input from a real window, as the script's events are. */
static void kza_ui_emit(int kind, double x, double y, int key, const char *text, int64_t len) {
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
    kza_id last_down; /* the last left-button press (retained): терезе_сүйре() moves with it */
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

/* An NSString of the text (NUL characters left out). */
static kza_id kza_mac_string(const char *ptr, int64_t len) {
    char *name = (char *)malloc((size_t)len + 1);
    int64_t i, n = 0;
    kza_id s;
    if (!name) abort();
    for (i = 0; i < len; i++)
        if (ptr[i]) name[n++] = ptr[i];
    name[n] = '\0';
    s = KZA_OBJC(kza_msg_id_str)(KZA_CLS("NSString"), KZA_SEL("stringWithUTF8String:"), name);
    free(name);
    return s;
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
    { /* the icon in the Dock: the program's (kza_icon_png, from the generator) */
        typedef kza_id (*kza_msg_data)(kza_id, kza_sel, const void *, unsigned long);
        kza_id data = KZA_OBJC(kza_msg_data)(KZA_CLS("NSData"), KZA_SEL("dataWithBytes:length:"), kza_icon_png,
                                             (unsigned long)sizeof kza_icon_png);
        kza_id image = KZA_OBJC(kza_msg_id)(KZA_CLS("NSImage"), KZA_SEL("alloc"));
        image = ((kza_id(*)(kza_id, kza_sel, kza_id))kza_mac.msg)(image, KZA_SEL("initWithData:"), data);
        if (image) KZA_OBJC(kza_msg_v_id)(kza_mac.app, KZA_SEL("setApplicationIconImage:"), image);
    }
    rect.x = 0;
    rect.y = 0;
    rect.w = width;
    rect.h = height;
    kza_mac.win = KZA_OBJC(kza_msg_id)(KZA_CLS("NSWindow"), KZA_SEL("alloc"));
    /* titled | closable | miniaturizable | resizable (frameless: a full-size content view),
     * buffered */
    kza_mac.win = KZA_OBJC(kza_msg_init_win)(kza_mac.win, KZA_SEL("initWithContentRect:styleMask:backing:defer:"),
                                             rect, 1 | 2 | 4 | 8 | (kza_ui.frameless ? 1ul << 15 : 0), 2, 0);
    if (!kza_mac.win) return 0;
    if (kza_ui.frameless) { /* the content goes under a transparent title bar; the traffic lights stay */
        KZA_OBJC(kza_msg_v_b)(kza_mac.win, KZA_SEL("setTitlebarAppearsTransparent:"), 1);
        KZA_OBJC(kza_msg_v_l)(kza_mac.win, KZA_SEL("setTitleVisibility:"), 1); /* hidden */
    }
    KZA_OBJC(kza_msg_v_b)(kza_mac.win, KZA_SEL("setReleasedWhenClosed:"), 0);
    KZA_OBJC(kza_msg_v_b)(kza_mac.win, KZA_SEL("setAcceptsMouseMovedEvents:"), 1);
    s = kza_mac_string(title.ptr, title.len);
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
    case 115: return KZA_KEY_HOME;
    case 119: return KZA_KEY_END;
    case 116: return KZA_KEY_PAGE_UP;
    case 121: return KZA_KEY_PAGE_DOWN;
    case 123: return KZA_KEY_LEFT;
    case 124: return KZA_KEY_RIGHT;
    case 125: return KZA_KEY_DOWN;
    case 126: return KZA_KEY_UP;
    case 56: case 60: return KZA_KEY_SHIFT;
    case 59: case 62: return KZA_KEY_CTRL;
    }
    return -1;
}

/* One event from the system: 1 when it is input for the program. */
static int kza_mac_event(kza_id ev) {
    unsigned long type = KZA_OBJC(kza_msg_ul)(ev, KZA_SEL("type"));
    unsigned long flags = KZA_OBJC(kza_msg_ul)(ev, KZA_SEL("modifierFlags"));
    int command = (flags & (1ul << 20)) != 0, control = (flags & (1ul << 18)) != 0;
    switch (type) {
    case 1: case 2: case 5: case 6: { /* left down, left up, moved, left dragged */
        kza_cgpoint p = KZA_OBJC(kza_msg_pt)(ev, KZA_SEL("locationInWindow"));
        kza_ui_emit(KZA_EV_MOUSE, p.x, kza_mac.height - p.y, 0, NULL, 0);
        if (type == 1) {
            kza_ui_emit(KZA_EV_PRESS, 0, 0, 0, NULL, 0);
            KZA_OBJC(kza_msg_id)(ev, KZA_SEL("retain"));
            if (kza_mac.last_down) KZA_OBJC(kza_msg_v)(kza_mac.last_down, KZA_SEL("release"));
            kza_mac.last_down = ev;
        }
        if (type == 2) kza_ui_emit(KZA_EV_RELEASE, 0, 0, 0, NULL, 0);
        KZA_OBJC(kza_msg_v_id)(kza_mac.app, KZA_SEL("sendEvent:"), ev); /* the title bar, resizing */
        /* The title bar moves the window in a loop of its own that takes the button's
         * release: the program gets it here. */
        if (type == 1 && !(KZA_OBJC(kza_msg_ul)(KZA_CLS("NSEvent"), KZA_SEL("pressedMouseButtons")) & 1))
            kza_ui_emit(KZA_EV_RELEASE, 0, 0, 0, NULL, 0);
        return 1;
    }
    case 3: { /* right down: a context menu */
        kza_cgpoint p = KZA_OBJC(kza_msg_pt)(ev, KZA_SEL("locationInWindow"));
        kza_ui_emit(KZA_EV_MOUSE, p.x, kza_mac.height - p.y, 0, NULL, 0);
        kza_ui_emit(KZA_EV_RIGHT_PRESS, 0, 0, 0, NULL, 0);
        KZA_OBJC(kza_msg_v_id)(kza_mac.app, KZA_SEL("sendEvent:"), ev);
        return 1;
    }
    case 22: /* scroll wheel: up is positive */
        kza_ui_emit(KZA_EV_SCROLL, KZA_OBJC(kza_msg_d)(ev, KZA_SEL("deltaY")), 0, 0, NULL, 0);
        return 1;
    case 10: case 11: { /* key down, key up */
        unsigned code = KZA_OBJC(kza_msg_us)(ev, KZA_SEL("keyCode"));
        int key = kza_mac_key(code);
        if (type == 10 && command && (code == 12 || code == 13)) { /* Cmd+Q, Cmd+W */
            kza_ui_emit(KZA_EV_CLOSE, 0, 0, 0, NULL, 0);
            return 1;
        }
        if (key >= 0) kza_ui_emit(type == 10 ? KZA_EV_KEY_DOWN : KZA_EV_KEY_UP, 0, 0, key, NULL, 0);
        if (type == 10 && !command && !control) {
            kza_id chars = KZA_OBJC(kza_msg_id)(ev, KZA_SEL("characters"));
            const char *text = chars ? KZA_OBJC(kza_msg_s)(chars, KZA_SEL("UTF8String")) : NULL;
            const unsigned char *p = (const unsigned char *)text;
            while (p && *p) {
                const unsigned char *start = p;
                uint32_t c = kza_font_next(&p);
                /* not control characters, not the private-use codes of arrows and F-keys */
                if (c >= 0x20 && c != 0x7F && !(c >= 0xF700 && c <= 0xF8FF))
                    kza_ui_emit(KZA_EV_TEXT, 0, 0, 0, (const char *)start, (int64_t)(p - start));
            }
        }
        return 1; /* not sent on: an unhandled key would beep */
    }
    case 12: { /* modifier keys */
        int shift = (flags & (1ul << 17)) != 0;
        if (shift != (kza_ui.keys_down[KZA_KEY_SHIFT] != 0))
            kza_ui_emit(shift ? KZA_EV_KEY_DOWN : KZA_EV_KEY_UP, 0, 0, KZA_KEY_SHIFT, NULL, 0);
        if (control != (kza_ui.keys_down[KZA_KEY_CTRL] != 0))
            kza_ui_emit(control ? KZA_EV_KEY_DOWN : KZA_EV_KEY_UP, 0, 0, KZA_KEY_CTRL, NULL, 0);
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
        /* closed; a minimized window is still open */
        if (!KZA_OBJC(kza_msg_b)(kza_mac.win, KZA_SEL("isVisible")) &&
            !KZA_OBJC(kza_msg_b)(kza_mac.win, KZA_SEL("isMiniaturized"))) {
            kza_ui_emit(KZA_EV_CLOSE, 0, 0, 0, NULL, 0);
            break;
        }
        kza_mac_measure(&w, &h, &scale);
        if (w != kza_mac.width || h != kza_mac.height || scale != kza_mac.scale) {
            kza_mac.width = w;
            kza_mac.height = h;
            kza_mac.scale = scale;
            KZA_OBJC(kza_msg_v_d)(kza_mac.layer, KZA_SEL("setContentsScale:"), scale);
            kza_ui_emit(KZA_EV_RESIZE, w, h, 0, NULL, 0);
            got = 1;
        }
        if (!kza_ui.open) break;
    }
    kza_mac.pool_pop(pool);
}
#endif

#if defined(__APPLE__)
/* Window::act on macOS. */
static void kza_mac_act(int kind, kza_str title) {
    void *pool = kza_mac.pool_push();
    switch (kind) {
    case KZA_ACT_TITLE: {
        kza_id s = kza_mac_string(title.ptr, title.len);
        if (s) KZA_OBJC(kza_msg_v_id)(kza_mac.win, KZA_SEL("setTitle:"), s);
        break;
    }
    case KZA_ACT_MINIMIZE: KZA_OBJC(kza_msg_v_id)(kza_mac.win, KZA_SEL("miniaturize:"), NULL); break;
    case KZA_ACT_MAXIMIZE: KZA_OBJC(kza_msg_v_id)(kza_mac.win, KZA_SEL("zoom:"), NULL); break;
    case KZA_ACT_DRAG:
        if (kza_mac.last_down)
            KZA_OBJC(kza_msg_v_id)(kza_mac.win, KZA_SEL("performWindowDragWithEvent:"), kza_mac.last_down);
        break;
    default: { /* dark, light */
        const char *name = kind == KZA_ACT_DARK ? "NSAppearanceNameDarkAqua" : "NSAppearanceNameAqua";
        kza_id look = ((kza_id(*)(kza_id, kza_sel, kza_id))kza_mac.msg)(
            KZA_CLS("NSAppearance"), KZA_SEL("appearanceNamed:"), kza_mac_string(name, (int64_t)strlen(name)));
        KZA_OBJC(kza_msg_v_id)(kza_mac.win, KZA_SEL("setAppearance:"), look);
    }
    }
    kza_mac.pool_pop(pool);
}
#endif

/* ---------------------------------------------------------------- Windows window */

#ifdef _WIN32
/* Win32 and GDI, their functions found with GetProcAddress: no libraries to link, and a
 * program still starts on a Windows without some of them (the DPI ones are newer). Mirrors
 * src/ui/windows.rs. */

typedef ATOM(WINAPI *kza_w_RegisterClassExW)(const WNDCLASSEXW *);
typedef HWND(WINAPI *kza_w_CreateWindowExW)(DWORD, LPCWSTR, LPCWSTR, DWORD, int, int, int, int, HWND, HMENU,
                                            HINSTANCE, LPVOID);
typedef LRESULT(WINAPI *kza_w_DefWindowProcW)(HWND, UINT, WPARAM, LPARAM);
typedef BOOL(WINAPI *kza_w_PeekMessageW)(LPMSG, HWND, UINT, UINT, UINT);
typedef BOOL(WINAPI *kza_w_TranslateMessage)(const MSG *);
typedef LRESULT(WINAPI *kza_w_DispatchMessageW)(const MSG *);
typedef DWORD(WINAPI *kza_w_MsgWaitForMultipleObjects)(DWORD, const HANDLE *, BOOL, DWORD, DWORD);
typedef HDC(WINAPI *kza_w_GetDC)(HWND);
typedef int(WINAPI *kza_w_ReleaseDC)(HWND, HDC);
typedef HDC(WINAPI *kza_w_BeginPaint)(HWND, LPPAINTSTRUCT);
typedef BOOL(WINAPI *kza_w_EndPaint)(HWND, const PAINTSTRUCT *);
typedef BOOL(WINAPI *kza_w_ShowWindow)(HWND, int);
typedef BOOL(WINAPI *kza_w_SetForegroundWindow)(HWND);
typedef HCURSOR(WINAPI *kza_w_LoadCursorW)(HINSTANCE, LPCWSTR);
typedef HICON(WINAPI *kza_w_LoadIconW)(HINSTANCE, LPCWSTR);
typedef BOOL(WINAPI *kza_w_GetClientRect)(HWND, LPRECT);
typedef BOOL(WINAPI *kza_w_AdjustWindowRectEx)(LPRECT, DWORD, BOOL, DWORD);
typedef BOOL(WINAPI *kza_w_SetWindowPos)(HWND, HWND, int, int, int, int, UINT);
typedef HWND(WINAPI *kza_w_SetCapture)(HWND);
typedef BOOL(WINAPI *kza_w_ReleaseCapture)(void);
typedef BOOL(WINAPI *kza_w_SetProcessDpiAwarenessContext)(HANDLE);
typedef UINT(WINAPI *kza_w_GetDpiForWindow)(HWND);
typedef BOOL(WINAPI *kza_w_IsZoomed)(HWND);
typedef BOOL(WINAPI *kza_w_SetWindowTextW)(HWND, LPCWSTR);
typedef BOOL(WINAPI *kza_w_GetCursorPos)(LPPOINT);
typedef BOOL(WINAPI *kza_w_GetWindowRect)(HWND, LPRECT);
typedef LRESULT(WINAPI *kza_w_SendMessageW)(HWND, UINT, WPARAM, LPARAM);
typedef HMONITOR(WINAPI *kza_w_MonitorFromWindow)(HWND, DWORD);
typedef BOOL(WINAPI *kza_w_GetMonitorInfoW)(HMONITOR, LPMONITORINFO);
typedef HRESULT(WINAPI *kza_w_DwmSetWindowAttribute)(HWND, DWORD, LPCVOID, DWORD);
typedef struct {
    int left, right, top, bottom;
} kza_w_margins;
typedef HRESULT(WINAPI *kza_w_DwmExtendFrameIntoClientArea)(HWND, const kza_w_margins *);
typedef int(WINAPI *kza_w_StretchDIBits)(HDC, int, int, int, int, int, int, int, int, const void *,
                                        const BITMAPINFO *, UINT, DWORD);

static struct {
    kza_w_RegisterClassExW RegisterClassExW;
    kza_w_CreateWindowExW CreateWindowExW;
    kza_w_DefWindowProcW DefWindowProcW;
    kza_w_PeekMessageW PeekMessageW;
    kza_w_TranslateMessage TranslateMessage;
    kza_w_DispatchMessageW DispatchMessageW;
    kza_w_MsgWaitForMultipleObjects MsgWaitForMultipleObjects;
    kza_w_GetDC GetDC;
    kza_w_ReleaseDC ReleaseDC;
    kza_w_BeginPaint BeginPaint;
    kza_w_EndPaint EndPaint;
    kza_w_ShowWindow ShowWindow;
    kza_w_SetForegroundWindow SetForegroundWindow;
    kza_w_LoadCursorW LoadCursorW;
    kza_w_LoadIconW LoadIconW;
    kza_w_GetClientRect GetClientRect;
    kza_w_AdjustWindowRectEx AdjustWindowRectEx;
    kza_w_SetWindowPos SetWindowPos;
    kza_w_SetCapture SetCapture;
    kza_w_ReleaseCapture ReleaseCapture;
    kza_w_SetProcessDpiAwarenessContext SetProcessDpiAwarenessContext;
    kza_w_GetDpiForWindow GetDpiForWindow;
    kza_w_StretchDIBits StretchDIBits;
    kza_w_IsZoomed IsZoomed;
    kza_w_SetWindowTextW SetWindowTextW;
    kza_w_GetCursorPos GetCursorPos;
    kza_w_GetWindowRect GetWindowRect;
    kza_w_SendMessageW SendMessageW;
    kza_w_MonitorFromWindow MonitorFromWindow;
    kza_w_GetMonitorInfoW GetMonitorInfoW;
    kza_w_DwmSetWindowAttribute DwmSetWindowAttribute;
    kza_w_DwmExtendFrameIntoClientArea DwmExtendFrameIntoClientArea;
    HWND hwnd;
    int ready, input;
    double width, height, scale; /* the client area in points, pixels per point */
    double frequency;
    WCHAR high; /* the first half of a character from WM_CHAR */
    const kza_canvas *shown;
    BITMAPINFO bmi;
} kza_win;

static double kza_win_now(void) {
    LARGE_INTEGER t;
    QueryPerformanceCounter(&t);
    return (double)t.QuadPart / kza_win.frequency;
}

/* A key by its virtual-key code (the letter keys keep theirs in Kazakh and Russian
 * layouts); -1 for others. */
static int kza_win_key(WPARAM vk) {
    if (vk >= 'A' && vk <= 'Z') return (int)(vk - 'A' + 'a');
    if (vk >= '0' && vk <= '9') return (int)vk;
    switch (vk) {
    case VK_LEFT: return KZA_KEY_LEFT;
    case VK_RIGHT: return KZA_KEY_RIGHT;
    case VK_UP: return KZA_KEY_UP;
    case VK_DOWN: return KZA_KEY_DOWN;
    case VK_SPACE: return KZA_KEY_SPACE;
    case VK_RETURN: return KZA_KEY_ENTER;
    case VK_ESCAPE: return KZA_KEY_ESCAPE;
    case VK_BACK: return KZA_KEY_BACKSPACE;
    case VK_DELETE: return KZA_KEY_DELETE;
    case VK_HOME: return KZA_KEY_HOME;
    case VK_END: return KZA_KEY_END;
    case VK_PRIOR: return KZA_KEY_PAGE_UP;
    case VK_NEXT: return KZA_KEY_PAGE_DOWN;
    case VK_TAB: return KZA_KEY_TAB;
    case VK_SHIFT: return KZA_KEY_SHIFT;
    case VK_CONTROL: return KZA_KEY_CTRL;
    }
    return -1;
}

/* The client area changed (size or scale): a new picture of the new size. */
static void kza_win_measure(void) {
    RECT r;
    double w, h;
    kza_win.GetClientRect(kza_win.hwnd, &r);
    if (r.right <= 0 || r.bottom <= 0) return; /* minimized */
    w = (double)r.right / kza_win.scale;
    h = (double)r.bottom / kza_win.scale;
    if (w != kza_win.width || h != kza_win.height) {
        kza_win.width = w;
        kza_win.height = h;
        if (kza_win.ready) {
            kza_ui_emit(KZA_EV_RESIZE, w, h, 0, NULL, 0);
            kza_win.input = 1;
        }
    }
}

static void kza_win_blit(HDC dc) {
    const kza_canvas *c = kza_win.shown;
    RECT r;
    if (!c) return;
    kza_win.GetClientRect(kza_win.hwnd, &r);
    kza_win.bmi.bmiHeader.biWidth = (LONG)c->width;
    kza_win.bmi.bmiHeader.biHeight = -(LONG)c->height; /* top row first */
    kza_win.StretchDIBits(dc, 0, 0, r.right, r.bottom, 0, 0, (int)c->width, (int)c->height, c->pixels,
                          &kza_win.bmi, DIB_RGB_COLORS, SRCCOPY);
}

/* windows::frameless_message: a frameless window (терезе_жақтаусыз()) is all client area, the
 * system still resizes it by its edges, and maximized it fills the monitor's work area.
 * -1: not handled here. */
static LRESULT kza_win_frameless(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_NCCALCSIZE && wp) {
        if (kza_win.IsZoomed(hwnd)) {
            MONITORINFO info;
            memset(&info, 0, sizeof info);
            info.cbSize = sizeof info;
            if (kza_win.GetMonitorInfoW(kza_win.MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &info))
                ((NCCALCSIZE_PARAMS *)lp)->rgrc[0] = info.rcWork;
        }
        return 0;
    }
    if (msg == WM_NCHITTEST) {
        int x = (short)LOWORD(lp), y = (short)HIWORD(lp), border = (int)(6.0 * kza_win.scale), left, right, top, bottom;
        RECT r;
        if (border < 1) border = 1;
        if (kza_win.IsZoomed(hwnd)) return HTCLIENT;
        kza_win.GetWindowRect(hwnd, &r);
        left = x < r.left + border;
        right = x >= r.right - border;
        top = y < r.top + border;
        bottom = y >= r.bottom - border;
        if (top && left) return HTTOPLEFT;
        if (top && right) return HTTOPRIGHT;
        if (bottom && right) return HTBOTTOMRIGHT;
        if (bottom && left) return HTBOTTOMLEFT;
        if (top) return HTTOP;
        if (bottom) return HTBOTTOM;
        if (left) return HTLEFT;
        if (right) return HTRIGHT;
        return HTCLIENT;
    }
    return -1;
}

/* DwmSetWindowAttribute(hwnd, attribute, &value, 4): whether it worked. */
static int kza_win_dwm(DWORD attribute, int value) {
    return kza_win.DwmSetWindowAttribute &&
           kza_win.DwmSetWindowAttribute(kza_win.hwnd, attribute, &value, sizeof value) == S_OK;
}

static LRESULT CALLBACK kza_win_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    if (kza_ui.frameless && (msg == WM_NCCALCSIZE || msg == WM_NCHITTEST)) {
        LRESULT result = kza_win_frameless(hwnd, msg, wp, lp);
        if (result != -1) return result;
    }
    if (!kza_win.ready) return kza_win.DefWindowProcW(hwnd, msg, wp, lp);
    switch (msg) {
    case WM_CLOSE:
        kza_win.ShowWindow(hwnd, SW_HIDE);
        kza_ui_emit(KZA_EV_CLOSE, 0, 0, 0, NULL, 0);
        kza_win.input = 1;
        return 0;
    case WM_RBUTTONDOWN:
        kza_ui_emit(KZA_EV_MOUSE, (double)(short)LOWORD(lp) / kza_win.scale,
                    (double)(short)HIWORD(lp) / kza_win.scale, 0, NULL, 0);
        kza_ui_emit(KZA_EV_RIGHT_PRESS, 0, 0, 0, NULL, 0);
        kza_win.input = 1;
        return 0;
    case WM_MOUSEMOVE:
    case WM_LBUTTONDOWN:
    case WM_LBUTTONUP:
        kza_ui_emit(KZA_EV_MOUSE, (double)(short)LOWORD(lp) / kza_win.scale,
                    (double)(short)HIWORD(lp) / kza_win.scale, 0, NULL, 0);
        if (msg == WM_LBUTTONDOWN) {
            kza_win.SetCapture(hwnd);
            kza_ui_emit(KZA_EV_PRESS, 0, 0, 0, NULL, 0);
        }
        if (msg == WM_LBUTTONUP) {
            kza_win.ReleaseCapture();
            kza_ui_emit(KZA_EV_RELEASE, 0, 0, 0, NULL, 0);
        }
        kza_win.input = 1;
        return 0;
    case WM_MOUSEWHEEL: /* up is positive */
        kza_ui_emit(KZA_EV_SCROLL, (double)(short)HIWORD(wp) / 120.0, 0, 0, NULL, 0);
        kza_win.input = 1;
        return 0;
    case WM_KEYDOWN:
    case WM_SYSKEYDOWN:
    case WM_KEYUP:
    case WM_SYSKEYUP: {
        int key = kza_win_key(wp);
        int down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        if (key >= 0) {
            kza_ui_emit(down ? KZA_EV_KEY_DOWN : KZA_EV_KEY_UP, 0, 0, key, NULL, 0);
            kza_win.input = 1;
        }
        if (msg == WM_SYSKEYDOWN || msg == WM_SYSKEYUP) break; /* Alt+F4 */
        return 0;
    }
    case WM_CHAR: {
        uint32_t c = (uint32_t)wp;
        char utf8[4];
        int n;
        if (c >= 0xD800 && c < 0xDC00) {
            kza_win.high = (WCHAR)c;
            return 0;
        }
        if (c >= 0xDC00 && c < 0xE000) {
            if (!kza_win.high) return 0;
            c = 0x10000 + (((uint32_t)kza_win.high - 0xD800) << 10) + (c - 0xDC00);
        }
        kza_win.high = 0;
        if (c < 0x20 || c == 0x7F) return 0; /* Enter, Backspace, Ctrl+letters */
        if (c < 0x80) {
            utf8[0] = (char)c;
            n = 1;
        } else if (c < 0x800) {
            utf8[0] = (char)(0xC0 | (c >> 6));
            utf8[1] = (char)(0x80 | (c & 0x3F));
            n = 2;
        } else if (c < 0x10000) {
            utf8[0] = (char)(0xE0 | (c >> 12));
            utf8[1] = (char)(0x80 | ((c >> 6) & 0x3F));
            utf8[2] = (char)(0x80 | (c & 0x3F));
            n = 3;
        } else {
            utf8[0] = (char)(0xF0 | (c >> 18));
            utf8[1] = (char)(0x80 | ((c >> 12) & 0x3F));
            utf8[2] = (char)(0x80 | ((c >> 6) & 0x3F));
            utf8[3] = (char)(0x80 | (c & 0x3F));
            n = 4;
        }
        kza_ui_emit(KZA_EV_TEXT, 0, 0, 0, utf8, n);
        kza_win.input = 1;
        return 0;
    }
    case WM_SIZE:
        kza_win_measure();
        return 0;
    case 0x02E0: { /* WM_DPICHANGED: the suggested rectangle for the new scale */
        const RECT *r = (const RECT *)lp;
        kza_win.scale = (double)HIWORD(wp) / 96.0;
        kza_win.width = 0; /* report the size again, at the new scale */
        kza_win.SetWindowPos(hwnd, NULL, r->left, r->top, r->right - r->left, r->bottom - r->top,
                             SWP_NOZORDER | SWP_NOACTIVATE);
        kza_win_measure();
        return 0;
    }
    case WM_PAINT: {
        PAINTSTRUCT ps;
        HDC dc = kza_win.BeginPaint(hwnd, &ps);
        kza_win_blit(dc);
        kza_win.EndPaint(hwnd, &ps);
        return 0;
    }
    case WM_ERASEBKGND:
        return 1;
    }
    return kza_win.DefWindowProcW(hwnd, msg, wp, lp);
}

/* Opens the window; 0 when it cannot. `focus`: come to the front (not test windows). */
static int kza_win_open(double width, double height, kza_str title, int focus, double *scale) {
    HMODULE user = LoadLibraryW(L"user32.dll"), gdi = LoadLibraryW(L"gdi32.dll"), dwm = LoadLibraryW(L"dwmapi.dll");
    DWORD style = kza_ui.frameless ? WS_OVERLAPPEDWINDOW | WS_POPUP : WS_OVERLAPPEDWINDOW;
    WNDCLASSEXW wc;
    WCHAR *wide;
    int n;
    RECT r;
    LARGE_INTEGER f;
    if (!user || !gdi) return 0;
#define KZA_LOAD(lib, name) (kza_win.name = (kza_w_##name)(void *)GetProcAddress(lib, #name))
    if (!KZA_LOAD(user, RegisterClassExW) || !KZA_LOAD(user, CreateWindowExW) || !KZA_LOAD(user, DefWindowProcW) ||
        !KZA_LOAD(user, PeekMessageW) || !KZA_LOAD(user, TranslateMessage) || !KZA_LOAD(user, DispatchMessageW) ||
        !KZA_LOAD(user, MsgWaitForMultipleObjects) || !KZA_LOAD(user, GetDC) || !KZA_LOAD(user, ReleaseDC) ||
        !KZA_LOAD(user, BeginPaint) || !KZA_LOAD(user, EndPaint) || !KZA_LOAD(user, ShowWindow) ||
        !KZA_LOAD(user, SetForegroundWindow) || !KZA_LOAD(user, LoadCursorW) || !KZA_LOAD(user, LoadIconW) || !KZA_LOAD(user, GetClientRect) ||
        !KZA_LOAD(user, AdjustWindowRectEx) || !KZA_LOAD(user, SetWindowPos) || !KZA_LOAD(user, SetCapture) ||
        !KZA_LOAD(user, ReleaseCapture) || !KZA_LOAD(gdi, StretchDIBits) || !KZA_LOAD(user, IsZoomed) ||
        !KZA_LOAD(user, SetWindowTextW) || !KZA_LOAD(user, GetCursorPos) || !KZA_LOAD(user, GetWindowRect) ||
        !KZA_LOAD(user, SendMessageW) || !KZA_LOAD(user, MonitorFromWindow) || !KZA_LOAD(user, GetMonitorInfoW))
        return 0;
    if (dwm) { /* Windows Vista and later */
        KZA_LOAD(dwm, DwmSetWindowAttribute);
        KZA_LOAD(dwm, DwmExtendFrameIntoClientArea);
    }
    KZA_LOAD(user, SetProcessDpiAwarenessContext); /* Windows 10 1703 and later */
    KZA_LOAD(user, GetDpiForWindow);
#undef KZA_LOAD
    if (kza_win.SetProcessDpiAwarenessContext)
        kza_win.SetProcessDpiAwarenessContext((HANDLE)(intptr_t)-4); /* per monitor, v2 */
    memset(&wc, 0, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.style = CS_HREDRAW | CS_VREDRAW;
    wc.lpfnWndProc = kza_win_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.hCursor = kza_win.LoadCursorW(NULL, (LPCWSTR)(uintptr_t)32512); /* IDC_ARROW */
    wc.hIcon = kza_win.LoadIconW(wc.hInstance, (LPCWSTR)(uintptr_t)1); /* the program's own (resource 1) */
    wc.lpszClassName = L"kza-window";
    if (!kza_win.RegisterClassExW(&wc)) return 0;
    n = MultiByteToWideChar(CP_UTF8, 0, title.ptr, (int)title.len, NULL, 0);
    wide = (WCHAR *)calloc((size_t)n + 1, sizeof(WCHAR));
    if (!wide) abort();
    MultiByteToWideChar(CP_UTF8, 0, title.ptr, (int)title.len, wide, n);
    kza_win.hwnd = kza_win.CreateWindowExW(0, L"kza-window", wide, style, CW_USEDEFAULT, CW_USEDEFAULT, 100, 100,
                                           NULL, NULL, wc.hInstance, NULL);
    free(wide);
    if (!kza_win.hwnd) return 0;
    kza_win.scale = kza_win.GetDpiForWindow ? kza_win.GetDpiForWindow(kza_win.hwnd) / 96.0 : 1.0;
    if (kza_win.scale <= 0) kza_win.scale = 1.0;
    r.left = 0;
    r.top = 0;
    r.right = (LONG)(width * kza_win.scale + 0.5);
    r.bottom = (LONG)(height * kza_win.scale + 0.5);
    if (!kza_ui.frameless) kza_win.AdjustWindowRectEx(&r, WS_OVERLAPPEDWINDOW, FALSE, 0);
    if (kza_ui.frameless) { /* the system's shadow and rounded corners (Windows 11), not its frame */
        kza_w_margins m = {1, 1, 1, 1};
        if (kza_win.DwmExtendFrameIntoClientArea) kza_win.DwmExtendFrameIntoClientArea(kza_win.hwnd, &m);
        kza_win_dwm(33, 2); /* DWMWA_WINDOW_CORNER_PREFERENCE: round */
    }
    kza_win.SetWindowPos(kza_win.hwnd, NULL, 0, 0, r.right - r.left, r.bottom - r.top,
                         SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    kza_win_measure();
    QueryPerformanceFrequency(&f);
    kza_win.frequency = (double)f.QuadPart;
    memset(&kza_win.bmi, 0, sizeof kza_win.bmi);
    kza_win.bmi.bmiHeader.biSize = sizeof kza_win.bmi.bmiHeader;
    kza_win.bmi.bmiHeader.biPlanes = 1;
    kza_win.bmi.bmiHeader.biBitCount = 32;
    kza_win.bmi.bmiHeader.biCompression = BI_RGB;
    kza_win.ShowWindow(kza_win.hwnd, focus ? SW_SHOW : SW_SHOWNOACTIVATE);
    if (focus) kza_win.SetForegroundWindow(kza_win.hwnd);
    kza_win.ready = 1;
    *scale = kza_win.scale;
    return 1;
}

static void kza_win_present(const kza_canvas *c) {
    HDC dc = kza_win.GetDC(kza_win.hwnd);
    kza_win.shown = c;
    if (dc) {
        kza_win_blit(dc);
        kza_win.ReleaseDC(kza_win.hwnd, dc);
    }
}

/* Handles the window's messages: for `seconds`, or (wait) until some input has come. */
/* Window::act on Windows. */
static void kza_win_act(int kind, kza_str title) {
    switch (kind) {
    case KZA_ACT_TITLE: {
        int n = MultiByteToWideChar(CP_UTF8, 0, title.ptr, (int)title.len, NULL, 0), i, k = 0;
        WCHAR *wide = (WCHAR *)calloc((size_t)n + 1, sizeof(WCHAR));
        if (!wide) abort();
        MultiByteToWideChar(CP_UTF8, 0, title.ptr, (int)title.len, wide, n);
        for (i = 0; i < n; i++)
            if (wide[i]) wide[k++] = wide[i]; /* NUL characters left out */
        wide[k] = 0;
        kza_win.SetWindowTextW(kza_win.hwnd, wide);
        free(wide);
        break;
    }
    case KZA_ACT_MINIMIZE: kza_win.ShowWindow(kza_win.hwnd, SW_MINIMIZE); break;
    case KZA_ACT_MAXIMIZE:
        kza_win.ShowWindow(kza_win.hwnd, kza_win.IsZoomed(kza_win.hwnd) ? SW_RESTORE : SW_MAXIMIZE);
        break;
    case KZA_ACT_DRAG: { /* the system moves the window as if its title bar were held (Aero Snap too) */
        POINT p;
        kza_win.GetCursorPos(&p);
        kza_win.ReleaseCapture();
        kza_win.SendMessageW(kza_win.hwnd, WM_NCLBUTTONDOWN, HTCAPTION, MAKELPARAM(p.x, p.y));
        break;
    }
    default: /* DWMWA_USE_IMMERSIVE_DARK_MODE: 20, or 19 before Windows 10 20H1 */
        if (!kza_win_dwm(20, kind == KZA_ACT_DARK)) kza_win_dwm(19, kind == KZA_ACT_DARK);
        kza_win.SetWindowPos(kza_win.hwnd, NULL, 0, 0, 0, 0,
                             SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

static void kza_win_pump(int wait, double seconds) {
    double end = kza_win_now() + seconds;
    MSG m;
    kza_win.input = 0;
    for (;;) {
        while (kza_win.PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
            kza_win.TranslateMessage(&m);
            kza_win.DispatchMessageW(&m);
        }
        if (!kza_ui.open) break;
        if (wait) {
            if (kza_win.input) break;
            kza_win.MsgWaitForMultipleObjects(0, NULL, FALSE, INFINITE, QS_ALLINPUT);
        } else {
            double left = end - kza_win_now();
            if (left <= 0) break;
            kza_win.MsgWaitForMultipleObjects(0, NULL, FALSE, (DWORD)(left * 1000.0), QS_ALLINPUT);
        }
    }
}
#endif

/* ---------------------------------------------------------------- X11 window */

#ifndef _WIN32
/* Linux and other Unix systems: the X11 protocol spoken straight over the X server's socket,
 * as in src/ui/x11.rs (no Xlib: nothing to link or install). Wayland desktops show it
 * through XWayland. On macOS only with KZA_UI_X11=1 (XQuartz, the tests' stand-in server). */
#include <errno.h>
#include <netdb.h>
#include <poll.h>
#include <sys/socket.h>
#include <sys/un.h>

#ifdef MSG_NOSIGNAL
#define KZA_X11_SEND MSG_NOSIGNAL /* a closed connection is an error, not a signal */
#else
#define KZA_X11_SEND 0
#endif

static struct {
    int fd, lost, failed, visible, depth, msb_first, min_keycode, max_keycode, per_keycode;
    unsigned char *in, *out, *pending, *image; /* from the server; to it; events kept; the picture */
    size_t in_len, in_cap, out_len, out_cap, pending_len, pending_cap, pending_at, image_cap;
    size_t max_request, keysym_count, image_w, image_h;
    unsigned short seq, pixels_w, pixels_h;
    uint32_t id_base, id_mask, ids, root, window, gc, wm_protocols, wm_delete;
    uint32_t *keysyms;
    double width, height, scale;
    int last_root_x, last_root_y; /* where the left button last went down, on the screen */
    /* atoms for the window manager, asked for when the window opens (not while events are read) */
    uint32_t net_wm_name, utf8, move_resize, change_state, state, maximized_vert, maximized_horz, theme_variant;
} kza_x11;

static int kza_x11_wanted(void) {
#ifdef __APPLE__
    const char *v = getenv("KZA_UI_X11");
    return v && strcmp(v, "1") == 0;
#else
    return 1;
#endif
}

static double kza_x11_now(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (double)ts.tv_sec + (double)ts.tv_nsec / 1e9;
}

static unsigned kza_x11_u16(const unsigned char *b) {
    return (unsigned)b[0] | (unsigned)b[1] << 8;
}

static uint32_t kza_x11_u32(const unsigned char *b) {
    return (uint32_t)b[0] | (uint32_t)b[1] << 8 | (uint32_t)b[2] << 16 | (uint32_t)b[3] << 24;
}

static size_t kza_x11_pad(size_t n) {
    return (4 - n % 4) % 4;
}

static void kza_x11_grow(unsigned char **buf, size_t *cap, size_t need) {
    if (need <= *cap) return;
    *cap = need * 2 + 4096;
    *buf = (unsigned char *)realloc(*buf, *cap);
    if (!*buf) abort();
}

static void kza_x11_put(const void *data, size_t n) {
    kza_x11_grow(&kza_x11.out, &kza_x11.out_cap, kza_x11.out_len + n);
    if (n) memcpy(kza_x11.out + kza_x11.out_len, data, n);
    kza_x11.out_len += n;
}

/* Little-endian numbers into a request's body. */
static size_t kza_x11_w16(unsigned char *b, size_t at, unsigned v) {
    b[at] = (unsigned char)v;
    b[at + 1] = (unsigned char)(v >> 8);
    return at + 2;
}

static size_t kza_x11_w32(unsigned char *b, size_t at, uint32_t v) {
    at = kza_x11_w16(b, at, v & 0xFFFF);
    return kza_x11_w16(b, at, v >> 16);
}

/* Queues a request: its opcode, its one-byte field, then the rest. */
static void kza_x11_request(int opcode, int byte, const unsigned char *body, size_t n) {
    static const unsigned char zeros[4] = {0, 0, 0, 0};
    unsigned char head[4];
    size_t len = (4 + n + kza_x11_pad(n)) / 4;
    head[0] = (unsigned char)opcode;
    head[1] = (unsigned char)byte;
    kza_x11_w16(head, 2, (unsigned)len);
    kza_x11_put(head, 4);
    kza_x11_put(body, n);
    kza_x11_put(zeros, kza_x11_pad(n));
    kza_x11.seq++;
}

/* ChangeProperty: a long value (an icon) in pieces the server takes, the first replacing what
 * was there, the others added to its end. */
static void kza_x11_property(uint32_t window, uint32_t property, uint32_t type, int format,
                             const void *data, size_t n) {
    size_t piece = kza_x11.max_request > 24 ? (kza_x11.max_request - 24) / 4 * 4 : 0, done = 0;
    unsigned char *b;
    if (piece < 4) piece = 4;
    b = (unsigned char *)malloc(20 + (n < piece ? n : piece));
    if (!b) abort();
    do {
        size_t part = n - done < piece ? n - done : piece, at;
        at = kza_x11_w32(b, 0, window);
        at = kza_x11_w32(b, at, property);
        at = kza_x11_w32(b, at, type);
        b[at] = (unsigned char)format;
        b[at + 1] = b[at + 2] = b[at + 3] = 0;
        at = kza_x11_w32(b, at + 4, (uint32_t)(part * 8 / (size_t)format));
        if (part) memcpy(b + at, (const unsigned char *)data + done, part);
        kza_x11_request(18, done == 0 ? 0 : 2, b, at + part);
        done += part;
    } while (done < n);
    free(b);
}

/* Sends what is queued. */
static void kza_x11_flush(void) {
    size_t sent = 0;
    while (sent < kza_x11.out_len && !kza_x11.lost) {
        ssize_t n = send(kza_x11.fd, kza_x11.out + sent, kza_x11.out_len - sent, KZA_X11_SEND);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0)
            kza_x11.lost = 1;
        else
            sent += (size_t)n;
    }
    kza_x11.out_len = 0;
}

/* Reads more from the server, waiting up to `ms` (-1: for as long as it takes). Whether
 * anything came. */
static int kza_x11_fill(int ms) {
    struct pollfd p;
    ssize_t n;
    if (kza_x11.lost) return 0;
    kza_x11_flush();
    p.fd = kza_x11.fd;
    p.events = POLLIN;
    p.revents = 0;
    for (;;) {
        int r = poll(&p, 1, ms);
        if (r < 0 && errno == EINTR) continue;
        if (r <= 0) return 0;
        break;
    }
    kza_x11_grow(&kza_x11.in, &kza_x11.in_cap, kza_x11.in_len + 65536);
    do n = recv(kza_x11.fd, kza_x11.in + kza_x11.in_len, 65536, 0);
    while (n < 0 && errno == EINTR);
    if (n <= 0) {
        kza_x11.lost = 1;
        return 0;
    }
    kza_x11.in_len += (size_t)n;
    return 1;
}

/* Milliseconds left until `end` (rounded up), 0 when it has passed. */
static int kza_x11_left(double end) {
    double left = (end - kza_x11_now()) * 1000.0;
    return left > 0 ? (int)ceil(left) : 0;
}

/* The size of the next whole message (an error, a reply or an event) in what has come; 0
 * when there is none yet. */
static size_t kza_x11_ready(void) {
    size_t size;
    if (kza_x11.in_len < 32) return 0;
    size = kza_x11.in[0] == 1 ? 32 + (size_t)kza_x11_u32(kza_x11.in + 4) * 4 : 32;
    return kza_x11.in_len >= size ? size : 0;
}

static void kza_x11_drop(size_t n) {
    memmove(kza_x11.in, kza_x11.in + n, kza_x11.in_len - n);
    kza_x11.in_len -= n;
}

/* The reply to the last request (to free), or NULL; events that come first wait. */
static unsigned char *kza_x11_reply(void) {
    double end = kza_x11_now() + 5.0;
    for (;;) {
        size_t size = kza_x11_ready();
        unsigned char *m = kza_x11.in;
        if (!size) {
            if (!kza_x11_fill(kza_x11_left(end))) return NULL;
            continue;
        }
        if (m[0] == 0) {
            kza_x11.failed = 1;
            if (kza_x11_u16(m + 2) == kza_x11.seq) {
                kza_x11_drop(size);
                return NULL;
            }
        } else if (m[0] == 1) {
            if (kza_x11_u16(m + 2) == kza_x11.seq) {
                unsigned char *copy = (unsigned char *)malloc(size);
                if (!copy) abort();
                memcpy(copy, m, size);
                kza_x11_drop(size);
                return copy;
            }
        } else {
            kza_x11_grow(&kza_x11.pending, &kza_x11.pending_cap, kza_x11.pending_len + 32);
            memcpy(kza_x11.pending + kza_x11.pending_len, m, 32);
            kza_x11.pending_len += 32;
        }
        kza_x11_drop(size);
    }
}

/* The next message's first 32 bytes, waiting up to `ms` (-1: for as long as it takes). */
static int kza_x11_next(int ms, unsigned char *ev) {
    double end = kza_x11_now() + (ms < 0 ? 0 : ms / 1000.0);
    if (kza_x11.pending_at < kza_x11.pending_len) {
        memcpy(ev, kza_x11.pending + kza_x11.pending_at, 32);
        kza_x11.pending_at += 32;
        if (kza_x11.pending_at == kza_x11.pending_len) kza_x11.pending_at = kza_x11.pending_len = 0;
        return 1;
    }
    for (;;) {
        size_t size = kza_x11_ready();
        if (size) {
            memcpy(ev, kza_x11.in, 32);
            kza_x11_drop(size);
            return 1;
        }
        if (!kza_x11_fill(ms < 0 ? -1 : kza_x11_left(end))) return 0;
    }
}

static uint32_t kza_x11_atom(const char *name) {
    unsigned char b[64], *reply;
    size_t n = strlen(name);
    uint32_t atom;
    kza_x11_w16(b, 0, (unsigned)n);
    kza_x11_w16(b, 2, 0);
    memcpy(b + 4, name, n);
    kza_x11_request(16, 0, b, 4 + n);
    reply = kza_x11_reply();
    if (!reply) return 0;
    atom = kza_x11_u32(reply + 8);
    free(reply);
    return atom;
}

/* The keyboard's keysyms (GetKeyboardMapping). */
static void kza_x11_load_keymap(void) {
    unsigned char b[4], *reply;
    size_t i;
    b[0] = (unsigned char)kza_x11.min_keycode;
    b[1] = (unsigned char)(kza_x11.max_keycode - kza_x11.min_keycode + 1);
    b[2] = b[3] = 0;
    kza_x11_request(101, 0, b, 4);
    reply = kza_x11_reply();
    if (!reply) return;
    kza_x11.per_keycode = reply[1];
    kza_x11.keysym_count = (size_t)kza_x11_u32(reply + 4);
    free(kza_x11.keysyms);
    kza_x11.keysyms = (uint32_t *)malloc(kza_x11.keysym_count * 4 + 4);
    if (!kza_x11.keysyms) abort();
    for (i = 0; i < kza_x11.keysym_count; i++) kza_x11.keysyms[i] = kza_x11_u32(reply + 32 + i * 4);
    free(reply);
}

/* Xft.dpi in the X resources: the screen's scale (1 to 4). */
static double kza_x11_dpi_scale(const char *text, size_t len) {
    size_t i = 0;
    while (i < len) {
        size_t end = i;
        while (end < len && text[end] != '\n') end++;
        if (end - i > 8 && memcmp(text + i, "Xft.dpi:", 8) == 0) {
            char number[32];
            size_t a = i + 8, n = 0;
            char *stop;
            double dpi;
            while (a < end && (text[a] == ' ' || text[a] == '\t')) a++;
            while (a < end && n < sizeof number - 1 && text[a] != ' ' && text[a] != '\t' && text[a] != '\r')
                number[n++] = text[a++];
            number[n] = 0;
            dpi = strtod(number, &stop);
            if (n > 0 && *stop == 0) {
                double s = dpi / 96.0;
                return s < 1.0 ? 1.0 : s > 4.0 ? 4.0 : s;
            }
        }
        i = end + 1;
    }
    return 1.0;
}

static double kza_x11_screen_scale(void) {
    unsigned char b[20], *reply;
    double scale;
    size_t len;
    kza_x11_w32(b, 0, kza_x11.root);
    kza_x11_w32(b, 4, 23);  /* RESOURCE_MANAGER */
    kza_x11_w32(b, 8, 31);  /* STRING */
    kza_x11_w32(b, 12, 0);
    kza_x11_w32(b, 16, 100000);
    kza_x11_request(20, 0, b, 20);
    reply = kza_x11_reply();
    if (!reply) return 1.0;
    len = (size_t)kza_x11_u32(reply + 16);
    if (len > (size_t)kza_x11_u32(reply + 4) * 4) len = (size_t)kza_x11_u32(reply + 4) * 4;
    scale = kza_x11_dpi_scale((const char *)reply + 32, len);
    free(reply);
    return scale;
}

static int kza_x11_unix(const char *path) {
    struct sockaddr_un a;
    int fd;
    if (strlen(path) >= sizeof a.sun_path) return -1;
    fd = socket(AF_UNIX, SOCK_STREAM, 0);
    if (fd < 0) return -1;
    memset(&a, 0, sizeof a);
    a.sun_family = AF_UNIX;
    strcpy(a.sun_path, path);
    if (connect(fd, (struct sockaddr *)&a, sizeof a) < 0) {
        close(fd);
        return -1;
    }
    return fd;
}

static int kza_x11_tcp(const char *host, int port) {
    struct addrinfo hints, *list, *a;
    char service[16];
    int fd = -1;
    memset(&hints, 0, sizeof hints);
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    snprintf(service, sizeof service, "%d", port);
    if (getaddrinfo(host, service, &hints, &list) != 0) return -1;
    for (a = list; a; a = a->ai_next) {
        fd = socket(a->ai_family, a->ai_socktype, a->ai_protocol);
        if (fd < 0) continue;
        if (connect(fd, a->ai_addr, a->ai_addrlen) == 0) break;
        close(fd);
        fd = -1;
    }
    freeaddrinfo(list);
    return fd;
}

/* DISPLAY: ":0", ":0.1", "unix:0", "host:0", or a socket's path ("/.../org.xquartz:0").
 * The socket; the display's number (digits) and the screen. */
static int kza_x11_connect(const char *display, char *number, size_t cap, int *screen) {
    const char *colon = strrchr(display, ':'), *p;
    char host[1024], path[64];
    size_t host_len, n = 0;
    int fd;
    if (!colon) return -1;
    host_len = (size_t)(colon - display);
    if (host_len >= sizeof host) return -1;
    memcpy(host, display, host_len);
    host[host_len] = 0;
    for (p = colon + 1; *p >= '0' && *p <= '9' && n < cap - 1; p++) number[n++] = *p;
    number[n] = 0;
    if (n == 0 || (*p && *p != '.')) return -1;
    *screen = *p == '.' ? atoi(p + 1) : 0;
    if (host[0] == '/') {
        fd = kza_x11_unix(display);
        return fd >= 0 ? fd : kza_x11_unix(host);
    }
    if (host[0] == 0 || strcmp(host, "unix") == 0) {
        snprintf(path, sizeof path, "/tmp/.X11-unix/X%s", number);
        return kza_x11_unix(path);
    }
    return kza_x11_tcp(host, 6000 + atoi(number));
}

/* This display's MIT-MAGIC-COOKIE-1 from XAUTHORITY (or ~/.Xauthority): its length, or -1. */
static int kza_x11_cookie(const char *number, unsigned char *cookie, size_t cap) {
    const char *file = kza_ui_env("XAUTHORITY"), *home = getenv("HOME");
    char path[4096], host[256];
    unsigned char *data = NULL;
    size_t len = 0, data_cap = 0, at = 0;
    int found = -1;
    FILE *f;
    if (file)
        snprintf(path, sizeof path, "%s", file);
    else if (home)
        snprintf(path, sizeof path, "%s/.Xauthority", home);
    else
        return -1;
    f = fopen(path, "rb");
    if (!f) return -1;
    for (;;) {
        size_t got;
        kza_x11_grow(&data, &data_cap, len + 4096);
        got = fread(data + len, 1, 4096, f);
        len += got;
        if (got == 0) break;
    }
    fclose(f);
    memset(host, 0, sizeof host);
    if (gethostname(host, sizeof host - 1) != 0) host[0] = 0;
    while (at + 2 <= len) {
        unsigned family = (unsigned)data[at] << 8 | data[at + 1];
        size_t fields[4][2], i;
        int whole = 1;
        at += 2;
        for (i = 0; i < 4; i++) {
            size_t n;
            if (at + 2 > len) {
                whole = 0;
                break;
            }
            n = (size_t)data[at] << 8 | data[at + 1];
            if (at + 2 + n > len) {
                whole = 0;
                break;
            }
            fields[i][0] = at + 2;
            fields[i][1] = n;
            at += 2 + n;
        }
        if (!whole) break;
        /* FamilyWild, or FamilyLocal with this machine's name */
        if ((family == 0xFFFF ||
             (family == 256 && fields[0][1] == strlen(host) && memcmp(data + fields[0][0], host, fields[0][1]) == 0)) &&
            (fields[1][1] == 0 ||
             (fields[1][1] == strlen(number) && memcmp(data + fields[1][0], number, fields[1][1]) == 0)) &&
            fields[2][1] == 18 && memcmp(data + fields[2][0], "MIT-MAGIC-COOKIE-1", 18) == 0 &&
            fields[3][1] <= cap) {
            memcpy(cookie, data + fields[3][0], fields[3][1]);
            found = (int)fields[3][1];
            break;
        }
    }
    free(data);
    return found;
}

static int kza_x11_read_all(unsigned char *buf, size_t n) {
    size_t got = 0;
    while (got < n) {
        ssize_t r;
        struct pollfd p;
        p.fd = kza_x11.fd;
        p.events = POLLIN;
        p.revents = 0;
        if (poll(&p, 1, 5000) <= 0) return 0;
        r = recv(kza_x11.fd, buf + got, n - got, 0);
        if (r < 0 && errno == EINTR) continue;
        if (r <= 0) return 0;
        got += (size_t)r;
    }
    return 1;
}

/* The connection's first exchange: authorization, then what the server is like. */
static int kza_x11_setup(const char *number, int screen) {
    unsigned char cookie[256], hello[12 + 20 + 256], head[8], *s;
    int secret = kza_x11_cookie(number, cookie, sizeof cookie);
    size_t at = 0, size, formats, screens, i, k;
    unsigned char bpp[256];
    int ok = 0;
    memset(hello, 0, sizeof hello);
    hello[0] = 'l';
    kza_x11_w16(hello, 2, 11);
    if (secret >= 0) {
        kza_x11_w16(hello, 6, 18);
        kza_x11_w16(hello, 8, (unsigned)secret);
        memcpy(hello + 12, "MIT-MAGIC-COOKIE-1", 18);
        memcpy(hello + 32, cookie, (size_t)secret);
        at = 32 + (size_t)secret + kza_x11_pad((size_t)secret);
    } else {
        at = 12;
    }
    kza_x11_put(hello, at);
    kza_x11_flush();
    if (kza_x11.lost || !kza_x11_read_all(head, 8)) return 0;
    size = (size_t)kza_x11_u16(head + 6) * 4;
    s = (unsigned char *)malloc(size + 1);
    if (!s) abort();
    if (!kza_x11_read_all(s, size) || head[0] != 1 || size < 32) {
        free(s);
        return 0;
    }
    kza_x11.id_base = kza_x11_u32(s + 4);
    kza_x11.id_mask = kza_x11_u32(s + 8);
    kza_x11.max_request = (size_t)kza_x11_u16(s + 18) * 4;
    screens = s[20];
    formats = s[21];
    kza_x11.msb_first = s[22] == 1;
    kza_x11.min_keycode = s[26];
    kza_x11.max_keycode = s[27];
    at = 32 + kza_x11_u16(s + 16);
    at += kza_x11_pad(at);
    memset(bpp, 0, sizeof bpp); /* the size of a pixel for each depth */
    for (i = 0; i < formats && at + 8 <= size; i++, at += 8) bpp[s[at]] = s[at + 1];
    if ((size_t)screen >= screens) screen = 0;
    for (i = 0; i < screens && at + 40 <= size; i++) {
        uint32_t root = kza_x11_u32(s + at), visual = kza_x11_u32(s + at + 32);
        int depth = s[at + 38], depths = s[at + 39], fits = 0, d;
        at += 40;
        for (d = 0; d < depths && at + 8 <= size; d++) {
            int this_depth = s[at];
            size_t visuals = kza_x11_u16(s + at + 2);
            at += 8;
            for (k = 0; k < visuals && at + 24 <= size; k++, at += 24) {
                const unsigned char *v = s + at;
                /* TrueColor, 8 bits for each of red, green, blue */
                if (kza_x11_u32(v) == visual && this_depth == depth && v[4] == 4 &&
                    kza_x11_u32(v + 8) == 0xFF0000 && kza_x11_u32(v + 12) == 0xFF00 && kza_x11_u32(v + 16) == 0xFF)
                    fits = 1;
            }
        }
        if ((int)i == screen) {
            ok = fits && bpp[depth] == 32;
            kza_x11.root = root;
            kza_x11.depth = depth;
        }
    }
    free(s);
    return ok;
}

static uint32_t kza_x11_new_id(void) {
    unsigned shift = 0;
    while (shift < 31 && !((kza_x11.id_mask >> shift) & 1)) shift++;
    kza_x11.ids++;
    return kza_x11.id_base | ((kza_x11.ids << shift) & kza_x11.id_mask);
}

/* Opens a window of width x height points; 0 when no X server takes it. A test window
 * (focus 0) asks the window manager not to give it the keyboard. */
static int kza_x11_open(double width, double height, kza_str title, int focus, double *scale) {
    const char *display = kza_ui_env("DISPLAY");
    char number[16];
    int screen;
    unsigned char b[64], *reply;
    uint32_t net_wm_name, utf8, user_time = 0, zero = 0;
    double pw, ph;
    if (!display) return 0;
    kza_x11.fd = kza_x11_connect(display, number, sizeof number, &screen);
    if (kza_x11.fd < 0) return 0;
#ifdef SO_NOSIGPIPE
    {
        int one = 1;
        setsockopt(kza_x11.fd, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof one);
    }
#endif
    if (!kza_x11_setup(number, screen)) {
        close(kza_x11.fd);
        return 0;
    }
    kza_x11.width = width;
    kza_x11.height = height;
    kza_x11_load_keymap();
    kza_x11.scale = kza_x11_screen_scale();
    kza_x11.wm_protocols = kza_x11_atom("WM_PROTOCOLS");
    kza_x11.wm_delete = kza_x11_atom("WM_DELETE_WINDOW");
    net_wm_name = kza_x11_atom("_NET_WM_NAME");
    utf8 = kza_x11_atom("UTF8_STRING");
    if (!focus) user_time = kza_x11_atom("_NET_WM_USER_TIME");
    kza_x11.net_wm_name = net_wm_name;
    kza_x11.utf8 = utf8;
    kza_x11.move_resize = kza_x11_atom("_NET_WM_MOVERESIZE");
    kza_x11.change_state = kza_x11_atom("WM_CHANGE_STATE");
    kza_x11.state = kza_x11_atom("_NET_WM_STATE");
    kza_x11.maximized_vert = kza_x11_atom("_NET_WM_STATE_MAXIMIZED_VERT");
    kza_x11.maximized_horz = kza_x11_atom("_NET_WM_STATE_MAXIMIZED_HORZ");
    kza_x11.theme_variant = kza_x11_atom("_GTK_THEME_VARIANT");
    if (!kza_x11.wm_protocols || !kza_x11.wm_delete || !net_wm_name || !utf8 || (!focus && !user_time) ||
        !kza_x11.move_resize || !kza_x11.change_state || !kza_x11.state || !kza_x11.maximized_vert ||
        !kza_x11.maximized_horz || !kza_x11.theme_variant) {
        close(kza_x11.fd);
        return 0;
    }
    pw = floor(width * kza_x11.scale + 0.5);
    ph = floor(height * kza_x11.scale + 0.5);
    kza_x11.pixels_w = (unsigned short)(pw < 1 ? 1 : pw > 32767 ? 32767 : pw);
    kza_x11.pixels_h = (unsigned short)(ph < 1 ? 1 : ph > 32767 ? 32767 : ph);
    kza_x11.window = kza_x11_new_id();
    kza_x11.gc = kza_x11_new_id();
    /* CreateWindow: no background (the picture covers it), the picture stays at the top left
     * when the window grows; keys, buttons, motion, exposure, structure, focus. */
    kza_x11_w32(b, 0, kza_x11.window);
    kza_x11_w32(b, 4, kza_x11.root);
    kza_x11_w32(b, 8, 0);
    kza_x11_w16(b, 12, kza_x11.pixels_w);
    kza_x11_w16(b, 14, kza_x11.pixels_h);
    kza_x11_w16(b, 16, 0);
    kza_x11_w16(b, 18, 1);
    kza_x11_w32(b, 20, 0);
    kza_x11_w32(b, 24, 0x1 | 0x10 | 0x800);
    kza_x11_w32(b, 28, 0);
    kza_x11_w32(b, 32, 1);
    kza_x11_w32(b, 36, 1 | 2 | 4 | 8 | (1u << 6) | (1u << 15) | (1u << 17) | (1u << 21));
    kza_x11_request(1, 0, b, 40);
    kza_x11_property(kza_x11.window, 39 /* WM_NAME */, utf8, 8, title.ptr, (size_t)title.len);
    kza_x11_property(kza_x11.window, net_wm_name, utf8, 8, title.ptr, (size_t)title.len);
    kza_x11_property(kza_x11.window, 67 /* WM_CLASS */, 31 /* STRING */, 8, "kza\0KZA\0", 8);
    kza_x11_w32(b, 0, kza_x11.wm_delete);
    kza_x11_property(kza_x11.window, kza_x11.wm_protocols, 4 /* ATOM */, 32, b, 4);
    /* EWMH: a window whose user time is 0 is not focused when it appears. */
    if (!focus) kza_x11_property(kza_x11.window, user_time, 6 /* CARDINAL */, 32, &zero, 4);
    if (kza_ui.frameless) { /* Motif hints: decorations (flag 2) none — no title bar from the window manager */
        uint32_t motif = kza_x11_atom("_MOTIF_WM_HINTS");
        unsigned char hints[20];
        int k;
        if (!motif) {
            close(kza_x11.fd);
            return 0;
        }
        for (k = 0; k < 5; k++) kza_x11_w32(hints, (size_t)k * 4, k == 0 ? 2 : 0);
        kza_x11_property(kza_x11.window, motif, motif, 32, hints, 20);
    }
    /* The icon in the window's title and the task bar: the program's own (kzrunb build --icon). */
    {
        size_t len;
        unsigned char *icon = kza_window_icon(kza_icon_png, sizeof kza_icon_png, &len);
        if (icon) {
            uint32_t net_wm_icon = kza_x11_atom("_NET_WM_ICON");
            if (!net_wm_icon) {
                free(icon);
                close(kza_x11.fd);
                return 0;
            }
            kza_x11_property(kza_x11.window, net_wm_icon, 6 /* CARDINAL */, 32, icon, len);
            free(icon);
        }
    }
    kza_x11_w32(b, 0, kza_x11.gc);
    kza_x11_w32(b, 4, kza_x11.window);
    kza_x11_w32(b, 8, 0x10000); /* graphics exposures: off */
    kza_x11_w32(b, 12, 0);
    kza_x11_request(55, 0, b, 16);
    kza_x11_w32(b, 0, kza_x11.window);
    kza_x11_request(8, 0, b, 4); /* MapWindow */
    /* GetInputFocus: once it answers, an error for the requests above would have come. */
    kza_x11_request(43, 0, b, 0);
    reply = kza_x11_reply();
    if (!reply || kza_x11.failed) {
        free(reply);
        close(kza_x11.fd);
        return 0;
    }
    free(reply);
    kza_x11.visible = 1;
    *scale = kza_x11.scale;
    return 1;
}

/* PutImage, in as many requests as the server's limit asks for. */
static void kza_x11_put_image(void) {
    size_t w = kza_x11.image_w, h = kza_x11.image_h, row = w * 4, rows, y = 0;
    if (!w || !h || !kza_x11.visible) return;
    rows = kza_x11.max_request > 24 ? (kza_x11.max_request - 24) / row : 0;
    if (rows < 1) rows = 1;
    while (y < h) {
        size_t n = rows < h - y ? rows : h - y;
        unsigned char head[24];
        head[0] = 72;
        head[1] = 2; /* ZPixmap */
        kza_x11_w16(head, 2, (unsigned)((24 + n * row) / 4));
        kza_x11_w32(head, 4, kza_x11.window);
        kza_x11_w32(head, 8, kza_x11.gc);
        kza_x11_w16(head, 12, (unsigned)w);
        kza_x11_w16(head, 14, (unsigned)n);
        kza_x11_w16(head, 16, 0);
        kza_x11_w16(head, 18, (unsigned)y);
        head[20] = 0;
        head[21] = (unsigned char)kza_x11.depth;
        head[22] = head[23] = 0;
        kza_x11_put(head, 24);
        kza_x11_put(kza_x11.image + y * row, n * row);
        kza_x11.seq++;
        y += n;
    }
}

static void kza_x11_present(const kza_canvas *c) {
    size_t i, n = (size_t)c->width * (size_t)c->height;
    kza_x11_grow(&kza_x11.image, &kza_x11.image_cap, n * 4);
    for (i = 0; i < n; i++) {
        uint32_t p = c->pixels[i] & 0xFFFFFF;
        unsigned char *o = kza_x11.image + i * 4;
        if (kza_x11.msb_first) {
            o[0] = 0;
            o[1] = (unsigned char)(p >> 16);
            o[2] = (unsigned char)(p >> 8);
            o[3] = (unsigned char)p;
        } else {
            o[0] = (unsigned char)p;
            o[1] = (unsigned char)(p >> 8);
            o[2] = (unsigned char)(p >> 16);
            o[3] = 0;
        }
    }
    kza_x11.image_w = (size_t)c->width;
    kza_x11.image_h = (size_t)c->height;
    kza_x11_put_image();
    kza_x11_flush();
}

/* A ClientMessage to the window manager (through the root window), about this window. */
static void kza_x11_tell_wm(uint32_t kind, const uint32_t data[5]) {
    unsigned char b[40];
    int k;
    kza_x11_w32(b, 0, kza_x11.root);
    kza_x11_w32(b, 4, (1u << 20) | (1u << 19)); /* SubstructureRedirect | SubstructureNotify */
    b[8] = 33;                                   /* ClientMessage */
    b[9] = 32;                                   /* format */
    b[10] = b[11] = 0;
    kza_x11_w32(b, 12, kza_x11.window);
    kza_x11_w32(b, 16, kind);
    for (k = 0; k < 5; k++) kza_x11_w32(b, 20 + (size_t)k * 4, data[k]);
    kza_x11_request(25, 0, b, 40); /* SendEvent */
}

/* _NET_WM_MOVERESIZE from where the button went down: 0-7 the edges and corners (from the
 * top left, clockwise), 8 a move. */
static void kza_x11_move_resize(uint32_t direction) {
    uint32_t data[5];
    unsigned char b[4];
    kza_x11_w32(b, 0, 0);
    kza_x11_request(27, 0, b, 4); /* UngrabPointer: the window manager takes it */
    data[0] = (uint32_t)kza_x11.last_root_x;
    data[1] = (uint32_t)kza_x11.last_root_y;
    data[2] = direction;
    data[3] = 1;
    data[4] = 1;
    kza_x11_tell_wm(kza_x11.move_resize, data);
}

/* x11::Window::edge: the edge or corner of a frameless window a point (pixels from its top
 * left) is on, as a _NET_WM_MOVERESIZE direction; -1 inside or with a frame. */
static int kza_x11_edge(int x, int y) {
    int border = (int)(6.0 * kza_x11.scale), left, right, top, bottom;
    if (!kza_ui.frameless) return -1;
    if (border < 1) border = 1;
    left = x < border;
    right = x >= (int)kza_x11.pixels_w - border;
    top = y < border;
    bottom = y >= (int)kza_x11.pixels_h - border;
    if (top && left) return 0;
    if (top && right) return 2;
    if (bottom && right) return 4;
    if (bottom && left) return 6;
    if (top) return 1;
    if (right) return 3;
    if (bottom) return 5;
    if (left) return 7;
    return -1;
}

/* Window::act on X11: requests to the window manager (EWMH, ICCCM). */
static void kza_x11_act(int kind, kza_str title) {
    uint32_t data[5] = {0, 0, 0, 0, 0};
    switch (kind) {
    case KZA_ACT_TITLE:
        kza_x11_property(kza_x11.window, 39 /* WM_NAME */, kza_x11.utf8, 8, title.ptr, (size_t)title.len);
        kza_x11_property(kza_x11.window, kza_x11.net_wm_name, kza_x11.utf8, 8, title.ptr, (size_t)title.len);
        break;
    case KZA_ACT_MINIMIZE:
        data[0] = 3; /* IconicState */
        kza_x11_tell_wm(kza_x11.change_state, data);
        break;
    case KZA_ACT_MAXIMIZE:
        data[0] = 2; /* toggle */
        data[1] = kza_x11.maximized_vert;
        data[2] = kza_x11.maximized_horz;
        data[3] = 1;
        kza_x11_tell_wm(kza_x11.state, data);
        break;
    case KZA_ACT_DRAG: kza_x11_move_resize(8); break;
    default: {
        const char *text = kind == KZA_ACT_DARK ? "dark" : "light";
        kza_x11_property(kza_x11.window, kza_x11.theme_variant, kza_x11.utf8, 8, text, strlen(text));
    }
    }
    kza_x11_flush();
}

static void kza_x11_close(void) {
    unsigned char b[4];
    if (!kza_x11.visible) return;
    kza_x11.visible = 0;
    kza_x11_w32(b, 0, kza_x11.window);
    kza_x11_request(4, 0, b, 4); /* DestroyWindow */
    kza_x11_flush();
}

static uint32_t kza_x11_keysym(int code, int column) {
    size_t i;
    if (code < kza_x11.min_keycode || column >= kza_x11.per_keycode) return 0;
    i = (size_t)(code - kza_x11.min_keycode) * (size_t)kza_x11.per_keycode + (size_t)column;
    return i < kza_x11.keysym_count ? kza_x11.keysyms[i] : 0;
}

/* A key by its keysym without modifiers; letters and digits by their place on the keyboard
 * (X keycodes of Linux) when the first layout is not Latin. -1 for others. */
static int kza_x11_key(uint32_t sym, int code) {
    static const char places[] = "1234567890\0\0\0\0qwertyuiop\0\0\0\0asdfghjkl\0\0\0\0\0zxcvbnm";
    switch (sym) {
    case 0xFF51: return KZA_KEY_LEFT;
    case 0xFF52: return KZA_KEY_UP;
    case 0xFF53: return KZA_KEY_RIGHT;
    case 0xFF54: return KZA_KEY_DOWN;
    case 0x20: return KZA_KEY_SPACE;
    case 0xFF0D: case 0xFF8D: return KZA_KEY_ENTER;
    case 0xFF1B: return KZA_KEY_ESCAPE;
    case 0xFF08: return KZA_KEY_BACKSPACE;
    case 0xFFFF: return KZA_KEY_DELETE;
    case 0xFF50: case 0xFF95: return KZA_KEY_HOME;
    case 0xFF57: case 0xFF9C: return KZA_KEY_END;
    case 0xFF55: case 0xFF9A: return KZA_KEY_PAGE_UP;
    case 0xFF56: case 0xFF9B: return KZA_KEY_PAGE_DOWN;
    case 0xFF09: case 0xFE20: return KZA_KEY_TAB;
    case 0xFFE1: case 0xFFE2: return KZA_KEY_SHIFT;
    case 0xFFE3: case 0xFFE4: return KZA_KEY_CTRL;
    }
    if ((sym >= 0x30 && sym <= 0x39) || (sym >= 0x61 && sym <= 0x7A)) return (int)sym;
    if (sym >= 0x41 && sym <= 0x5A) return (int)sym + 32;
    if (code >= 10 && code - 10 < (int)sizeof places - 1 && places[code - 10]) return places[code - 10];
    return -1;
}

static int kza_x11_letter(uint32_t sym) {
    return (sym >= 0x61 && sym <= 0x7A) || (sym >= 0xE0 && sym <= 0xFE && sym != 0xF7) ||
           (sym >= 0x6A1 && sym <= 0x6AF) || (sym >= 0x6C0 && sym <= 0x6DF) || sym >= 0x1000100;
}

/* The character of a keysym, or -1: Latin-1, Cyrillic (Kazakh letters come as Unicode
 * keysyms), the keypad, and every Unicode keysym. */
static long kza_x11_unicode(uint32_t sym) {
    static const unsigned short extra[31] = {
        0x452, 0x453, 0x451, 0x454, 0x455, 0x456, 0x457, 0x458, 0x459, 0x45A, 0x45B,
        0x45C, 0x491, 0x45E, 0x45F, 0x2116, 0x402, 0x403, 0x401, 0x404, 0x405, 0x406,
        0x407, 0x408, 0x409, 0x40A, 0x40B, 0x40C, 0x490, 0x40E, 0x40F};
    static const unsigned short cyrillic[32] = {
        0x44E, 0x430, 0x431, 0x446, 0x434, 0x435, 0x444, 0x433, 0x445, 0x438, 0x439,
        0x43A, 0x43B, 0x43C, 0x43D, 0x43E, 0x43F, 0x44F, 0x440, 0x441, 0x442, 0x443,
        0x436, 0x432, 0x44C, 0x44B, 0x437, 0x448, 0x44D, 0x449, 0x447, 0x44A};
    if ((sym >= 0x20 && sym <= 0x7E) || (sym >= 0xA0 && sym <= 0xFF)) return (long)sym;
    if (sym >= 0x6A1 && sym <= 0x6BF) return extra[sym - 0x6A1];
    if (sym >= 0x6C0 && sym <= 0x6DF) return cyrillic[sym - 0x6C0];
    if (sym >= 0x6E0 && sym <= 0x6FF) return cyrillic[sym - 0x6E0] - 0x20;
    switch (sym) {
    case 0xFF80: return ' ';
    case 0xFFAA: return '*';
    case 0xFFAB: return '+';
    case 0xFFAD: return '-';
    case 0xFFAE: return '.';
    case 0xFFAF: return '/';
    }
    if (sym >= 0xFFB0 && sym <= 0xFFB9) return '0' + (long)(sym - 0xFFB0);
    if (sym >= 0x1000100 && sym <= 0x110FFFF) {
        long c = (long)(sym - 0x1000000);
        return c >= 0xD800 && c <= 0xDFFF ? -1 : c;
    }
    return -1;
}

/* The character a key press types, by the keyboard's group, Shift, Caps Lock and Num Lock;
 * -1 for none. */
static long kza_x11_char(int code, unsigned state) {
    static const int groups[4] = {0, 2, 8, 12};
    int group = groups[(state >> 13) & 3], base, shift = (state & 1) != 0, lock = (state & 2) != 0;
    uint32_t lower, upper, sym;
    long c;
    base = kza_x11_keysym(code, group) || kza_x11_keysym(code, group + 1) ? group : 0;
    lower = kza_x11_keysym(code, base);
    upper = kza_x11_keysym(code, base + 1);
    if (!upper) upper = lower;
    if ((state & 0x10) && upper >= 0xFF80 && upper <= 0xFFBD)
        sym = shift ? lower : upper;
    else
        sym = (shift ^ (lock && lower != upper && kza_x11_letter(lower))) ? upper : lower;
    c = kza_x11_unicode(sym);
    return c >= 0x20 && c != 0x7F ? c : -1;
}

/* Whether the next message is a press of the same key at the same time (a held key repeats
 * as a release and a press). */
static int kza_x11_repeats(int code, uint32_t time) {
    const unsigned char *n;
    if (kza_x11.pending_at >= kza_x11.pending_len && kza_x11.in_len < 32) kza_x11_fill(0);
    if (kza_x11.pending_at < kza_x11.pending_len)
        n = kza_x11.pending + kza_x11.pending_at;
    else if (kza_x11.in_len >= 32)
        n = kza_x11.in;
    else
        return 0;
    return (n[0] & 0x7F) == 2 && n[1] == code && kza_x11_u32(n + 4) == time;
}

static void kza_x11_mouse(const unsigned char *m) {
    double x = (double)(int16_t)kza_x11_u16(m + 24), y = (double)(int16_t)kza_x11_u16(m + 26);
    kza_ui_emit(KZA_EV_MOUSE, x / kza_x11.scale, y / kza_x11.scale, 0, NULL, 0);
}

/* One message from the server: 1 when it is input for the program. */
static int kza_x11_event(const unsigned char *m) {
    switch (m[0] & 0x7F) {
    case 2: case 3: { /* key press, release */
        int code = m[1], key = kza_x11_key(kza_x11_keysym(m[1], 0), m[1]);
        unsigned state = kza_x11_u16(m + 28);
        if ((m[0] & 0x7F) == 3) {
            if (kza_x11_repeats(code, kza_x11_u32(m + 4))) return 0;
            if (key >= 0) kza_ui_emit(KZA_EV_KEY_UP, 0, 0, key, NULL, 0);
            return 1;
        }
        if (key >= 0) kza_ui_emit(KZA_EV_KEY_DOWN, 0, 0, key, NULL, 0);
        if (!(state & 4)) { /* not with Ctrl */
            long c = kza_x11_char(code, state);
            if (c >= 0) {
                char text[4];
                int64_t len;
                if (c < 0x80) {
                    text[0] = (char)c;
                    len = 1;
                } else if (c < 0x800) {
                    text[0] = (char)(0xC0 | (c >> 6));
                    text[1] = (char)(0x80 | (c & 0x3F));
                    len = 2;
                } else if (c < 0x10000) {
                    text[0] = (char)(0xE0 | (c >> 12));
                    text[1] = (char)(0x80 | ((c >> 6) & 0x3F));
                    text[2] = (char)(0x80 | (c & 0x3F));
                    len = 3;
                } else {
                    text[0] = (char)(0xF0 | (c >> 18));
                    text[1] = (char)(0x80 | ((c >> 12) & 0x3F));
                    text[2] = (char)(0x80 | ((c >> 6) & 0x3F));
                    text[3] = (char)(0x80 | (c & 0x3F));
                    len = 4;
                }
                kza_ui_emit(KZA_EV_TEXT, 0, 0, 0, text, len);
            }
        }
        return 1;
    }
    case 4: case 5: { /* button press, release: 4 and 5 are the wheel */
        int press = (m[0] & 0x7F) == 4, button = m[1];
        if (button == 4 || button == 5) {
            if (press) kza_ui_emit(KZA_EV_SCROLL, button == 4 ? 1.0 : -1.0, 0, 0, NULL, 0);
            return press;
        }
        if (button == 6 || button == 7) return 0;
        if (button == 1 && press) {
            int edge = kza_x11_edge((short)kza_x11_u16(m + 24), (short)kza_x11_u16(m + 26));
            kza_x11.last_root_x = (short)kza_x11_u16(m + 20);
            kza_x11.last_root_y = (short)kza_x11_u16(m + 22);
            if (edge >= 0) { /* a frameless window's edges resize it, as a frame's would */
                kza_x11_move_resize((uint32_t)edge);
                kza_x11_flush();
                return 0;
            }
        }
        kza_x11_mouse(m);
        if (button == 1) kza_ui_emit(press ? KZA_EV_PRESS : KZA_EV_RELEASE, 0, 0, 0, NULL, 0);
        if (button == 3 && press) kza_ui_emit(KZA_EV_RIGHT_PRESS, 0, 0, 0, NULL, 0);
        return 1;
    }
    case 6: /* motion */
        kza_x11_mouse(m);
        return 1;
    case 12: /* expose: the picture again */
        if (kza_x11_u32(m + 4) == kza_x11.window && kza_x11_u16(m + 16) == 0) {
            kza_x11_put_image();
            kza_x11_flush();
        }
        return 0;
    case 22: { /* configure: a new size */
        unsigned short w = (unsigned short)kza_x11_u16(m + 20), h = (unsigned short)kza_x11_u16(m + 22);
        if (kza_x11_u32(m + 8) != kza_x11.window || (w == kza_x11.pixels_w && h == kza_x11.pixels_h)) return 0;
        kza_x11.pixels_w = w;
        kza_x11.pixels_h = h;
        kza_x11.width = w / kza_x11.scale;
        kza_x11.height = h / kza_x11.scale;
        kza_ui_emit(KZA_EV_RESIZE, kza_x11.width, kza_x11.height, 0, NULL, 0);
        return 1;
    }
    case 33: /* client message: the window manager's close button */
        if (kza_x11_u32(m + 8) == kza_x11.wm_protocols && kza_x11_u32(m + 12) == kza_x11.wm_delete) {
            kza_ui_emit(KZA_EV_CLOSE, 0, 0, 0, NULL, 0);
            return 1;
        }
        return 0;
    case 34: /* mapping: another keyboard layout */
        if (m[4] == 1) kza_x11_load_keymap();
        return 0;
    }
    return 0;
}

/* Handles the server's events: for `seconds`, or (wait) until some input has come. The input
 * goes to kza_ui_apply; a closed or resized window too. */
static void kza_x11_pump(int wait, double seconds) {
    double end = kza_x11_now() + (seconds > 0 ? seconds : 0);
    int got = 0;
    unsigned char m[32];
    kza_x11_flush();
    for (;;) {
        int ms = wait && !got ? -1 : !wait ? kza_x11_left(end) : 0;
        if (!kza_x11_next(ms, m)) break;
        if (kza_x11_event(m)) got = 1;
        if (!kza_ui.open) break;
    }
    if (kza_x11.lost && kza_ui.open) kza_ui_emit(KZA_EV_CLOSE, 0, 0, 0, NULL, 0);
    if (!kza_ui.open) kza_x11_close(); /* the close button: the window goes at once */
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

/* ---------------------------------------------------------------- real windows */

enum { KZA_REAL_MAC = 1, KZA_REAL_WIN, KZA_REAL_X11 };

/* Opens a window on the screen (width and height become its size); 0 when there is none
 * here. A test window (KZA_UI_FRAMES) does not take the keyboard from the user. */
static int kza_ui_real_open(double *width, double *height, kza_str title, double *scale) {
    int focus = !kza_ui.has_limit;
#ifndef _WIN32
    if (kza_x11_wanted()) {
        if (!kza_x11_open(*width, *height, title, focus, scale)) return 0;
        kza_ui.real = KZA_REAL_X11;
        *width = kza_x11.width;
        *height = kza_x11.height;
        return 1;
    }
#endif
#if defined(__APPLE__)
    if (!kza_mac_open(*width, *height, title, focus, scale)) return 0;
    kza_ui.real = KZA_REAL_MAC;
    *width = kza_mac.width;
    *height = kza_mac.height;
    return 1;
#elif defined(_WIN32)
    if (!kza_win_open(*width, *height, title, focus, scale)) return 0;
    kza_ui.real = KZA_REAL_WIN;
    *width = kza_win.width;
    *height = kza_win.height;
    return 1;
#else
    return 0;
#endif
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
    } else if (!kza_ui_real_open(&width, &height, title, &scale)) {
        kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_UI_NO_BACKEND, line, col);
    }
    kza_ui.trace = kza_ui_env("KZA_UI_TRACE") != NULL;
    if (kza_ui.trace && kza_ui.frameless) fprintf(stderr, "\321\202\320\265\321\200\320\265\320\267\320\265 \320\266\320\260\322\233\321\202\320\260\321\203\321\201\321\213\320\267\n");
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

/* терезе_жақтаусыз(): before терезе(...). */
static void kza_ui_frameless(int line, int col) {
    if (kza_ui.exists) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_UI_FRAMELESS_LATE, line, col);
    kza_ui.frameless = 1;
}


static void kza_ui_hide(void);

static void kza_ui_close(void) {
    kza_ui_hide();
}

static void kza_ui_need(int line, int col) {
    if (!kza_ui.exists) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_UI_NO_WINDOW, line, col);
}

/* Session::act: nothing once the window is closed. */
static void kza_ui_real_act(int kind, kza_str title) {
    switch (kza_ui.real) {
#if defined(__APPLE__)
    case KZA_REAL_MAC: kza_mac_act(kind, title); break;
#endif
#if defined(_WIN32)
    case KZA_REAL_WIN: kza_win_act(kind, title); break;
#else
    case KZA_REAL_X11: kza_x11_act(kind, title); break;
#endif
    default: (void)kind; (void)title;
    }
}

static void kza_ui_do(int kind, kza_str title, int line, int col) {
    static const char *const words[] = {"\320\260\321\202\320\260\321\203\321\213 ", "\320\272\321\226\321\210\321\226\321\200\320\265\320\271\321\202", "\322\257\320\273\320\272\320\265\320\271\321\202", "\321\201\322\257\320\271\321\200\320\265", "\322\233\320\260\321\200\320\260\322\243\322\223\321\213 \320\260\322\233\320\270\322\233\320\260\321\202",
                                        "\322\233\320\260\321\200\320\260\322\243\322\223\321\213 \320\266\320\260\320\273\322\223\320\260\320\275"};
    kza_ui_need(line, col);
    if (!kza_ui.open) return;
    if (kza_ui.trace) {
        fflush(stdout);
        fprintf(stderr, "\321\202\320\265\321\200\320\265\320\267\320\265 %s", words[kind]);
        if (kind == KZA_ACT_TITLE) fwrite(title.ptr, 1, (size_t)title.len, stderr);
        fputc('\n', stderr);
        fflush(stderr);
    }
    if (kind == KZA_ACT_DRAG) kza_ui.release_after_drag = 1;
    kza_ui_real_act(kind, title);
}

/* терезе_атауы(мәтін) */
static void kza_ui_title(kza_str title, int line, int col) {
    kza_ui_do(KZA_ACT_TITLE, title, line, col);
}

/* терезе_кішірейт(), терезе_үлкейт(), терезе_сүйре(), терезе_қараңғы(...) */
static void kza_ui_act(int kind, int line, int col) {
    kza_ui_do(kind, kza_str_lit("", 0), line, col);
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
    switch (kza_ui.real) {
#if defined(__APPLE__)
    case KZA_REAL_MAC: return kza_mac.scale;
#endif
#if defined(_WIN32)
    case KZA_REAL_WIN: return kza_win.scale;
#else
    case KZA_REAL_X11: return kza_x11.scale;
#endif
    }
    return 1.0;
}

/* The program closed the window (terezе_zhap, KZA_UI_FRAMES): it goes from the screen. */
static void kza_ui_hide(void) {
    if (kza_ui.real && kza_ui.open) {
        switch (kza_ui.real) {
#if defined(__APPLE__)
        case KZA_REAL_MAC: KZA_OBJC(kza_msg_v)(kza_mac.win, KZA_SEL("close")); break;
#endif
#if defined(_WIN32)
        case KZA_REAL_WIN: kza_win.ShowWindow(kza_win.hwnd, SW_HIDE); break;
#else
        case KZA_REAL_X11: kza_x11_close(); break;
#endif
        }
    }
    kza_ui.open = 0;
}

/* Shows the picture in the real window. */
static void kza_ui_real_present(void) {
    switch (kza_ui.real) {
#if defined(__APPLE__)
    case KZA_REAL_MAC: kza_mac_present(&kza_ui.canvas); break;
#endif
#if defined(_WIN32)
    case KZA_REAL_WIN: kza_win_present(&kza_ui.canvas); break;
#else
    case KZA_REAL_X11: kza_x11_present(&kza_ui.canvas); break;
#endif
    }
}

static void kza_ui_real_pump(int wait, double seconds) {
    switch (kza_ui.real) {
#if defined(__APPLE__)
    case KZA_REAL_MAC: kza_mac_pump(wait, seconds); break;
#endif
#if defined(_WIN32)
    case KZA_REAL_WIN: kza_win_pump(wait, seconds); break;
#else
    case KZA_REAL_X11: kza_x11_pump(wait, seconds); break;
#endif
    }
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
    case KZA_EV_RIGHT_PRESS:
        kza_ui.right_pressed = 1;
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
        free(kza_ui.canvas.clips);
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
    kza_canvas_reset_clip(&kza_ui.canvas);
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
    kza_ui.right_pressed = 0;
    kza_ui.scroll = 0.0;
    for (k = 0; k < KZA_KEY_COUNT; k++) {
        kza_ui.keys_pressed[k] = 0;
        if (kza_ui.keys_tapped[k]) kza_ui.keys_down[k] = 0;
        kza_ui.keys_tapped[k] = 0;
    }
    kza_ui.typed_len = 0;
    if (kza_ui.release_after_drag) { /* the system's move took the button's release */
        kza_ui_event release;
        memset(&release, 0, sizeof release);
        release.kind = KZA_EV_RELEASE;
        kza_ui_apply(&release);
        kza_ui.release_after_drag = 0;
    }
    if (kza_ui.real) {
        /* A test window (KZA_UI_FRAMES) gets no input to wait for. */
        kza_ui_real_present();
        kza_ui_real_pump(wait && !kza_ui.has_limit && !(kza_busy_hook && kza_busy_hook()), 1.0 / 60);
    } else {
        for (i = 0; i < kza_ui.event_count; i++)
            if (kza_ui.events[i].frame == n) kza_ui_apply(&kza_ui.events[i]);
        if (n > kza_ui.last_frame) kza_ui.open = 0;
    }
    if (kza_ui.has_limit && n >= kza_ui.frame_limit) kza_ui_hide();
}

/* After the program: a real window stays, showing the last picture, until the user closes
 * it (a test window, KZA_UI_FRAMES, does not wait). */
static void kza_ui_finish(void) {
    if (!kza_ui.real || !kza_ui.open || kza_ui.has_limit) return;
    kza_ui_real_present();
    while (kza_ui.open) {
        kza_ui_real_pump(1, 0);
        if (kza_ui.open) kza_ui_real_present();
    }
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

/* Pictures already read, by path (`сурет_сал` runs every frame): image::load. */
typedef struct kza_ui_picture {
    struct kza_ui_picture *next;
    char *path;
    int64_t len;
    kza_image image;
} kza_ui_picture;

static kza_ui_picture *kza_ui_pictures = NULL;

static const kza_image *kza_ui_load_image(kza_str path, int line, int col) {
    kza_ui_picture *p;
    FILE *f;
    kza_buf b, m;
    char chunk[4096];
    size_t n;
    int failed, status;
    kza_image image;
    for (p = kza_ui_pictures; p; p = p->next)
        if (p->len == path.len && memcmp(p->path, path.ptr, (size_t)path.len) == 0) return &p->image;
    f = kza_fopen(path, "rb");
    failed = !f;
    if (f) {
        kza_buf_init(&b);
        while ((n = fread(chunk, 1, sizeof chunk, f)) > 0) kza_buf_add_bytes(&b, chunk, n);
        failed = ferror(f); /* a directory, for one */
        fclose(f);
    }
    kza_buf_init(&m);
    kza_buf_add_cstr(&m, KZA_MSG_IMG_PREFIX);
    kza_buf_add(&m, path);
    if (failed) {
        kza_buf_add_cstr(&m, KZA_MSG_IMG_CANNOT_READ);
        kza_fail(KZA_TITLE_RUNTIME, kza_buf_finish(&m).ptr, line, col);
    }
    status = kza_png_decode((const unsigned char *)b.data, b.len, &image);
    if (status != KZA_IMG_OK) {
        kza_buf_add_cstr(&m, "' \xe2\x80\x94 ");
        kza_buf_add_cstr(&m, status == KZA_IMG_NOT_PNG ? KZA_MSG_IMG_NOT_PNG
                             : status == KZA_IMG_TOO_BIG ? KZA_MSG_IMG_TOO_BIG
                                                         : KZA_MSG_IMG_BROKEN);
        kza_fail(KZA_TITLE_RUNTIME, kza_buf_finish(&m).ptr, line, col);
    }
    p = (kza_ui_picture *)malloc(sizeof *p);
    if (!p) abort();
    p->path = (char *)malloc((size_t)path.len + 1);
    if (!p->path) abort();
    memcpy(p->path, path.ptr, (size_t)path.len);
    p->len = path.len;
    p->image = image;
    p->next = kza_ui_pictures;
    kza_ui_pictures = p;
    return &p->image;
}

/* `қию(х, у, ені, биіктігі)` / `қиюды_тоқтат()` */
static void kza_ui_clip(double x, double y, double w, double h, int line, int col) {
    kza_ui_need(line, col);
    kza_canvas_clip(&kza_ui.canvas, x, y, w, h);
}

static void kza_ui_unclip(int line, int col) {
    kza_ui_need(line, col);
    kza_canvas_unclip(&kza_ui.canvas);
}

/* `сурет_ені` / `сурет_биіктігі` (no window needed). */
static int64_t kza_ui_image_size(kza_str path, int which, int line, int col) {
    const kza_image *img = kza_ui_load_image(path, line, col);
    return which ? img->height : img->width;
}

/* `сурет_сал(жол, х, у, ені?, биіктігі?)`: a size below 0 is the picture's own (image::size_of),
 * edges rounded to pixels as Canvas::image does. */
static void kza_ui_image(kza_str path, double x, double y, double w, double h, int line, int col) {
    const kza_image *img;
    double iw, ih, s;
    kza_ui_need(line, col);
    img = kza_ui_load_image(path, line, col);
    iw = (double)img->width;
    ih = (double)img->height;
    if (w >= 0 && h >= 0) {
    } else if (w >= 0) {
        h = w * ih / iw;
    } else if (h >= 0) {
        w = h * iw / ih;
    } else {
        w = iw;
        h = ih;
    }
    s = kza_ui.canvas.scale;
    kza_image_draw(&kza_ui.canvas, img, kza_fdiv(kza_fixed(x, s) + 128, 256), kza_fdiv(kza_fixed(y, s) + 128, 256),
                   kza_fdiv(kza_fixed(x + w, s) + 128, 256), kza_fdiv(kza_fixed(y + h, s) + 128, 256));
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
    return which == 0   ? kza_ui.mouse_down
           : which == 1 ? kza_ui.mouse_pressed
           : which == 2 ? kza_ui.mouse_released
                        : kza_ui.right_pressed;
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
