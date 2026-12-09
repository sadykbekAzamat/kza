/* The clipboard (0.9), the same as src/clipboard.rs. */
/* `буферден_оқы()`, `буферге_жаз(мәтін)` */
/* The text on the system's clipboard ("" when it holds none), or text put there. Text only.
 * - KZA_UI_HEADLESS: the program's own clipboard, in memory, so tests never touch the user's;
 *   a script's clipboard event puts text there (kza_clip_put, from kza_ui.c);
 * - KZA_UI_TRACE: each write is printed (KZA_WORD_CLIP, then the text with \n, \\ and \#);
 * - macOS: NSPasteboard through the Objective-C runtime (dlopen, nothing linked);
 *   KZA_CLIPBOARD_NAME=<name>: the pasteboard of that name (tests leave the user's alone);
 * - Windows: OpenClipboard(NULL), so no owner window gets messages, with the functions found
 *   by GetProcAddress (console programs link nothing new);
 * - Linux and other Unix systems (macOS with KZA_UI_X11=1): X11, see below.
 * Lines end in \n: \r\n and \r read from the clipboard become \n, and Windows gets \r\n. A NUL
 * is left out. Comes after kza_runtime.c (and kza_ui.c). */

/* The program's own clipboard: malloc'd, not the collector's (a static is not a root). */
static char *kza_clip_memory;
static size_t kza_clip_memory_len;

static int kza_clip_in_memory(void) {
    const char *v = getenv("KZA_UI_HEADLESS");
    return v && v[0];
}

/* Keeps a copy of the text as the program's own clipboard, without NUL; `lines`: \r\n and \r
 * become \n; `escaped`: a script's \n is a line break and \\ a backslash. */
static void kza_clip_keep(const char *text, int64_t len, int lines, int escaped) {
    char *copy = (char *)malloc((size_t)len + 1);
    size_t n = 0;
    int64_t i;
    if (!copy) kza_out_of_memory();
    for (i = 0; i < len; i++) {
        char c = text[i];
        if (c == '\0') continue;
        if (escaped && c == '\\' && i + 1 < len && (text[i + 1] == 'n' || text[i + 1] == '\\' || text[i + 1] == '#')) {
            copy[n++] = text[i + 1] == 'n' ? '\n' : text[i + 1];
            i++;
            continue;
        }
        if (lines && c == '\r') {
            copy[n++] = '\n';
            if (i + 1 < len && text[i + 1] == '\n') i++;
            continue;
        }
        copy[n++] = c;
    }
    copy[n] = '\0';
    free(kza_clip_memory);
    kza_clip_memory = copy;
    kza_clip_memory_len = n;
}

/* A script's clipboard event (clipboard::put): text another program copied. */
static void kza_clip_put(const char *text, int64_t len) {
    kza_clip_keep(text, len, 1, 1);
}

/* The text with \r\n and \r as \n (clipboard::lines), in the collector's memory. */
static kza_str kza_clip_lines(const char *text, size_t len) {
    kza_buf b;
    size_t i;
    kza_buf_init(&b);
    for (i = 0; i < len; i++) {
        if (text[i] == '\r') {
            kza_buf_add_bytes(&b, "\n", 1);
            if (i + 1 < len && text[i + 1] == '\n') i++;
        } else {
            kza_buf_add_bytes(&b, text + i, 1);
        }
    }
    return kza_buf_finish(&b);
}

/* The text without NUL characters. */
static kza_str kza_clip_no_nul(kza_str text) {
    kza_buf b;
    int64_t i, start = 0;
    if (!memchr(text.ptr, 0, (size_t)text.len)) return text;
    kza_buf_init(&b);
    for (i = 0; i <= text.len; i++) {
        if (i == text.len || text.ptr[i] == '\0') {
            kza_buf_add_bytes(&b, text.ptr + start, (size_t)(i - start));
            start = i + 1;
        }
    }
    return kza_buf_finish(&b);
}

/* ---------------------------------------------------------------- X11 */

#ifndef _WIN32
/* ui::x11_clip: the CLIPBOARD selection on a connection of its own (not the window's), with a
 * hidden window, served by a thread of its own while the program runs. The thread touches
 * only malloc'd memory, never the collector's. Reading: what the program owns comes back at
 * once; otherwise ConvertSelection to UTF8_STRING (then STRING, Latin-1) and the answer's
 * property, also in INCR pieces; no answer within a second gives "". Writing:
 * SetSelectionOwner, then answers to TARGETS, UTF8_STRING, TEXT, text/plain;charset=utf-8
 * and STRING until another program takes the clipboard; a text longer than one request is an
 * error (never sent in pieces). */
#include <pthread.h>

typedef struct {
    int fd, lost, owns;
    unsigned char *in, *events; /* bytes from the server not yet taken; events kept (32 each) */
    size_t in_len, in_cap, events_len, events_cap, events_at;
    unsigned short seq;
    size_t max_request;
    uint32_t window, clipboard, utf8, targets, text, plain, incr, property;
    char *owned; /* what this program has on the clipboard, while it does */
    size_t owned_len;
} kza_xc;

enum { KZA_XC_NONE, KZA_XC_READ, KZA_XC_WRITE };
enum { KZA_XC_OK, KZA_XC_NOT_WRITTEN, KZA_XC_TOO_LONG, KZA_XC_LOST };

/* What the program asks of the thread, and the answer (malloc'd text). */
static struct {
    int started, dead, ask, answered, result;
    char *text;
    size_t len;
    pthread_mutex_t lock;
    pthread_cond_t asked, done;
} kza_xclip = {0, 0, 0, 0, 0, NULL, 0, PTHREAD_MUTEX_INITIALIZER, PTHREAD_COND_INITIALIZER,
               PTHREAD_COND_INITIALIZER};

static void kza_xc_send(kza_xc *c, const unsigned char *bytes, size_t n) {
    while (n > 0 && !c->lost) {
        ssize_t w = send(c->fd, bytes, n, KZA_X11_SEND);
        if (w < 0 && errno == EINTR) continue;
        if (w <= 0) {
            c->lost = 1;
            return;
        }
        bytes += w;
        n -= (size_t)w;
    }
}

/* Sends a request: its opcode, its one-byte field, then the rest. */
static void kza_xc_request(kza_xc *c, int opcode, int byte, const unsigned char *body, size_t n) {
    static const unsigned char zeros[4] = {0, 0, 0, 0};
    unsigned char head[4];
    size_t pad = kza_x11_pad(n);
    head[0] = (unsigned char)opcode;
    head[1] = (unsigned char)byte;
    kza_x11_w16(head, 2, (unsigned)((4 + n + pad) / 4));
    c->seq++;
    kza_xc_send(c, head, 4);
    kza_xc_send(c, body, n);
    kza_xc_send(c, zeros, pad);
}

static int kza_xc_left(double end) {
    double left = end - kza_x11_now();
    return left > 0 ? (int)(left * 1000) + 1 : 0;
}

/* Reads what the server sends, waiting up to `ms` (0: not at all); whether anything came. */
static int kza_xc_fill(kza_xc *c, int ms) {
    struct pollfd p;
    ssize_t r;
    if (c->lost) return 0;
    p.fd = c->fd;
    p.events = POLLIN;
    p.revents = 0;
    for (;;) {
        int ready = poll(&p, 1, ms);
        if (ready < 0 && errno == EINTR) continue;
        if (ready <= 0) return 0;
        break;
    }
    kza_x11_grow(&c->in, &c->in_cap, c->in_len + 65536);
    for (;;) {
        r = recv(c->fd, c->in + c->in_len, 65536, 0);
        if (r < 0 && errno == EINTR) continue;
        if (r <= 0) {
            c->lost = 1;
            return 0;
        }
        c->in_len += (size_t)r;
        return 1;
    }
}

/* The size of the next whole message (an error, a reply or an event), or 0. */
static size_t kza_xc_ready(kza_xc *c) {
    size_t size;
    if (c->in_len < 32) return 0;
    size = c->in[0] == 1 ? 32 + (size_t)kza_x11_u32(c->in + 4) * 4 : 32;
    return c->in_len >= size ? size : 0;
}

static void kza_xc_drop(kza_xc *c, size_t n) {
    memmove(c->in, c->in + n, c->in_len - n);
    c->in_len -= n;
}

static void kza_xc_keep(kza_xc *c, const unsigned char *ev) {
    kza_x11_grow(&c->events, &c->events_cap, c->events_len + 32);
    memcpy(c->events + c->events_len, ev, 32);
    c->events_len += 32;
}

/* The reply to the last request (malloc'd), or NULL; events that come first are kept. */
static unsigned char *kza_xc_reply(kza_xc *c) {
    double end = kza_x11_now() + 5;
    for (;;) {
        size_t n;
        while ((n = kza_xc_ready(c)) > 0) {
            unsigned char *m = c->in;
            if (m[0] <= 1 && kza_x11_u16(m + 2) == c->seq) {
                unsigned char *r = NULL;
                if (m[0] == 1) {
                    r = (unsigned char *)malloc(n);
                    if (!r) abort();
                    memcpy(r, m, n);
                }
                kza_xc_drop(c, n);
                return r;
            }
            if (m[0] > 1) kza_xc_keep(c, m);
            kza_xc_drop(c, n);
        }
        if (!kza_xc_fill(c, kza_xc_left(end))) return NULL;
    }
}

/* The next event, waiting up to `ms`; 0 when none came. */
static int kza_xc_next(kza_xc *c, int ms, unsigned char *ev) {
    double end = kza_x11_now() + ms / 1000.0;
    if (c->events_at < c->events_len) {
        memcpy(ev, c->events + c->events_at, 32);
        c->events_at += 32;
        if (c->events_at == c->events_len) c->events_at = c->events_len = 0;
        return 1;
    }
    for (;;) {
        size_t n;
        while ((n = kza_xc_ready(c)) > 0) {
            int event = c->in[0] > 1;
            if (event) memcpy(ev, c->in, 32);
            kza_xc_drop(c, n);
            if (event) return 1;
        }
        if (!kza_xc_fill(c, kza_xc_left(end))) return 0;
    }
}

static uint32_t kza_xc_atom(kza_xc *c, const char *name) {
    unsigned char body[64], *r;
    size_t n = strlen(name);
    uint32_t atom = 0;
    memset(body, 0, sizeof body);
    kza_x11_w16(body, 0, (unsigned)n);
    memcpy(body + 4, name, n);
    kza_xc_request(c, 16, 0, body, 4 + n);
    r = kza_xc_reply(c);
    if (r) atom = kza_x11_u32(r + 8);
    free(r);
    return atom;
}

/* A connection, its hidden window (InputOnly, never mapped, told about its properties) and
 * the atoms; NULL when no X server takes it. */
static kza_xc *kza_xc_open(void) {
    const char *display = getenv("DISPLAY");
    char number[32];
    unsigned char *s = NULL, body[40];
    int screen = 0, fd;
    size_t size = 0;
    unsigned width, height;
    uint32_t root = 0, id_base, id_mask;
    kza_xc *c;
    if (!display || !display[0]) return NULL;
    fd = kza_x11_connect(display, number, sizeof number, &screen);
    if (fd < 0) return NULL;
#ifdef SO_NOSIGPIPE
    {
        int one = 1;
        setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof one);
    }
#endif
    c = (kza_xc *)calloc(1, sizeof *c);
    if (!c) abort();
    c->fd = fd;
    s = kza_x11_hello(fd, number, &size);
    if (!s) goto fail;
    id_base = kza_x11_u32(s + 4);
    id_mask = kza_x11_u32(s + 8);
    c->max_request = (size_t)kza_x11_u16(s + 18) * 4;
    if (!kza_x11_screen(s, size, screen, &root, &width, &height)) goto fail;
    free(s);
    s = NULL;
    c->window = id_base | ((id_mask & (0u - id_mask)) & id_mask);
    memset(body, 0, sizeof body);
    kza_x11_w32(body, 0, c->window);
    kza_x11_w32(body, 4, root);
    kza_x11_w16(body, 12, 1);
    kza_x11_w16(body, 14, 1);
    kza_x11_w16(body, 18, 2);           /* InputOnly */
    kza_x11_w32(body, 24, 0x800);       /* an event mask: */
    kza_x11_w32(body, 28, 1u << 22);    /* PropertyChange */
    kza_xc_request(c, 1, 0, body, 32);
    c->clipboard = kza_xc_atom(c, "CLIPBOARD");
    c->utf8 = kza_xc_atom(c, "UTF8_STRING");
    c->targets = kza_xc_atom(c, "TARGETS");
    c->text = kza_xc_atom(c, "TEXT");
    c->plain = kza_xc_atom(c, "text/plain;charset=utf-8");
    c->incr = kza_xc_atom(c, "INCR");
    c->property = kza_xc_atom(c, "KZA_CLIPBOARD");
    if (c->lost || !c->clipboard || !c->utf8 || !c->targets || !c->text || !c->plain || !c->incr ||
        !c->property)
        goto fail;
    return c;
fail:
    free(s);
    close(fd);
    free(c->in);
    free(c->events);
    free(c);
    return NULL;
}

/* STRING: Latin-1, `?` for what it does not have (the text is UTF-8). */
static unsigned char *kza_xc_latin1(const char *text, size_t len, size_t *n) {
    unsigned char *out = (unsigned char *)malloc(len + 1);
    size_t i = 0;
    if (!out) abort();
    *n = 0;
    while (i < len) {
        unsigned char b = (unsigned char)text[i];
        size_t size = (size_t)kza_utf8_len(b), k;
        uint32_t code = size == 1 ? b : size == 2 ? b & 0x1Fu : size == 3 ? b & 0x0Fu : b & 0x07u;
        for (k = 1; k < size && i + k < len; k++) code = code << 6 | ((unsigned char)text[i + k] & 0x3Fu);
        out[(*n)++] = code < 256 ? (unsigned char)code : '?';
        i += size;
    }
    return out;
}

static void kza_xc_answer(kza_xc *c, const unsigned char *e);

static void kza_xc_event(kza_xc *c, const unsigned char *e) {
    int kind = e[0] & 0x7f;
    if (kind == 29 && kza_x11_u32(e + 12) == c->clipboard) {
        c->owns = 0;
        free(c->owned);
        c->owned = NULL;
        c->owned_len = 0;
    } else if (kind == 30) {
        kza_xc_answer(c, e);
    }
}

/* SelectionRequest: the text (or what it can be) into the asker's property, then
 * SelectionNotify to it (no property: refused). */
static void kza_xc_answer(kza_xc *c, const unsigned char *e) {
    uint32_t time = kza_x11_u32(e + 4), requestor = kza_x11_u32(e + 12);
    uint32_t selection = kza_x11_u32(e + 16), target = kza_x11_u32(e + 20), property = kza_x11_u32(e + 24);
    uint32_t kind = 0;
    unsigned char *data = NULL, notify[40];
    size_t n = 0;
    int format = 8, given = 0;
    if (!property) property = target; /* old programs ask for no property */
    if (c->owns && selection == c->clipboard) {
        if (target == c->targets) {
            uint32_t atoms[5];
            int i;
            atoms[0] = c->targets;
            atoms[1] = c->utf8;
            atoms[2] = c->text;
            atoms[3] = c->plain;
            atoms[4] = 31; /* STRING */
            data = (unsigned char *)malloc(20);
            if (!data) abort();
            for (i = 0; i < 5; i++) kza_x11_w32(data, (size_t)i * 4, atoms[i]);
            n = 20;
            kind = 4; /* ATOM */
            format = 32;
            given = 1;
        } else if (target == c->utf8 || target == c->text || target == c->plain) {
            data = (unsigned char *)malloc(c->owned_len + 1);
            if (!data) abort();
            memcpy(data, c->owned, c->owned_len);
            n = c->owned_len;
            kind = target == c->plain ? c->plain : c->utf8;
            given = 1;
        } else if (target == 31) {
            data = kza_xc_latin1(c->owned, c->owned_len, &n);
            kind = 31;
            given = 1;
        }
    }
    if (given) {
        unsigned char *body = (unsigned char *)malloc(20 + n);
        if (!body) abort();
        memset(body, 0, 20);
        kza_x11_w32(body, 0, requestor);
        kza_x11_w32(body, 4, property);
        kza_x11_w32(body, 8, kind);
        body[12] = (unsigned char)format;
        kza_x11_w32(body, 16, (uint32_t)(n * 8 / (size_t)format));
        if (n) memcpy(body + 20, data, n);
        kza_xc_request(c, 18, 0, body, 20 + n);
        free(body);
    }
    free(data);
    memset(notify, 0, sizeof notify);
    kza_x11_w32(notify, 0, requestor); /* SendEvent: to the window's owner, no event mask */
    notify[8] = 31;
    kza_x11_w32(notify, 8 + 4, time);
    kza_x11_w32(notify, 8 + 8, requestor);
    kza_x11_w32(notify, 8 + 12, selection);
    kza_x11_w32(notify, 8 + 16, target);
    kza_x11_w32(notify, 8 + 20, given ? property : 0);
    kza_xc_request(c, 25, 0, notify, 40);
}

static int kza_xc_is_notify(const unsigned char *e, const kza_xc *c) {
    return (e[0] & 0x7f) == 31 && kza_x11_u32(e + 8) == c->window;
}

static int kza_xc_is_piece(const unsigned char *e, const kza_xc *c) {
    return (e[0] & 0x7f) == 28 && kza_x11_u32(e + 4) == c->window && kza_x11_u32(e + 8) == c->property &&
           e[16] == 0;
}

/* Waits up to a second for the event `wanted` picks; others are handled meanwhile. */
static int kza_xc_wait(kza_xc *c, int (*wanted)(const unsigned char *, const kza_xc *), unsigned char *ev) {
    double end = kza_x11_now() + 1.0;
    for (;;) {
        int left = kza_xc_left(end);
        if (!kza_xc_next(c, left, ev)) return 0;
        if (wanted(ev, c)) return 1;
        kza_xc_event(c, ev);
        if (left == 0) return 0;
    }
}

/* GetProperty with delete: the property's type and bytes (malloc'd). */
static int kza_xc_get_property(kza_xc *c, uint32_t *kind, unsigned char **bytes, size_t *n) {
    unsigned char body[20], *r;
    size_t len, total;
    memset(body, 0, sizeof body);
    kza_x11_w32(body, 0, c->window);
    kza_x11_w32(body, 4, c->property);
    kza_x11_w32(body, 16, 0x04000000u);
    kza_xc_request(c, 20, 1, body, 20);
    r = kza_xc_reply(c);
    if (!r) return 0;
    total = 32 + (size_t)kza_x11_u32(r + 4) * 4;
    len = (size_t)kza_x11_u32(r + 16) * r[1] / 8;
    if (len > total - 32) len = total - 32;
    *kind = kza_x11_u32(r + 8);
    *bytes = (unsigned char *)malloc(len + 1);
    if (!*bytes) abort();
    if (len) memcpy(*bytes, r + 32, len);
    *n = len;
    free(r);
    return 1;
}

/* The answer's property; INCR: the pieces that follow, up to an empty one. */
static int kza_xc_take_property(kza_xc *c, uint32_t *kind, unsigned char **bytes, size_t *n) {
    unsigned char ev[32], *piece;
    size_t piece_len;
    uint32_t piece_kind;
    if (!kza_xc_get_property(c, kind, bytes, n)) return 0;
    if (*kind != c->incr) return 1;
    /* Deleting the INCR property asked for the first piece. */
    *n = 0;
    *kind = c->utf8;
    for (;;) {
        if (!kza_xc_wait(c, kza_xc_is_piece, ev) || !kza_xc_get_property(c, &piece_kind, &piece, &piece_len)) {
            free(*bytes);
            return 0;
        }
        if (piece_len == 0) {
            free(piece);
            return 1;
        }
        *kind = piece_kind;
        *bytes = (unsigned char *)realloc(*bytes, *n + piece_len + 1);
        if (!*bytes) abort();
        memcpy(*bytes + *n, piece, piece_len);
        *n += piece_len;
        free(piece);
    }
}

static int kza_xc_write(kza_xc *c, const char *text, size_t len) {
    unsigned char body[12], *r;
    int ok;
    if (len + 32 > c->max_request) return KZA_XC_TOO_LONG;
    kza_x11_w32(body, 0, c->window);
    kza_x11_w32(body, 4, c->clipboard);
    kza_x11_w32(body, 8, 0); /* CurrentTime */
    kza_xc_request(c, 22, 0, body, 12);
    kza_x11_w32(body, 0, c->clipboard);
    kza_xc_request(c, 23, 0, body, 4);
    r = kza_xc_reply(c);
    ok = r && kza_x11_u32(r + 8) == c->window;
    free(r);
    if (!ok) return KZA_XC_NOT_WRITTEN;
    free(c->owned);
    c->owned = (char *)malloc(len + 1);
    if (!c->owned) abort();
    memcpy(c->owned, text, len);
    c->owned_len = len;
    c->owns = 1;
    return KZA_XC_OK;
}

/* The clipboard's bytes (malloc'd; STRING already made UTF-8), "" when none answers. */
static void kza_xc_read(kza_xc *c, char **out, size_t *len) {
    uint32_t targets[2];
    int i;
    *out = NULL;
    *len = 0;
    if (c->owns) {
        *out = (char *)malloc(c->owned_len + 1);
        if (!*out) abort();
        memcpy(*out, c->owned, c->owned_len);
        *len = c->owned_len;
        return;
    }
    targets[0] = c->utf8;
    targets[1] = 31; /* STRING */
    for (i = 0; i < 2; i++) {
        unsigned char body[20], ev[32], *bytes;
        uint32_t kind;
        size_t n, k;
        kza_x11_w32(body, 0, c->window);
        kza_x11_w32(body, 4, c->clipboard);
        kza_x11_w32(body, 8, targets[i]);
        kza_x11_w32(body, 12, c->property);
        kza_x11_w32(body, 16, 0);
        kza_xc_request(c, 24, 0, body, 20);
        if (!kza_xc_wait(c, kza_xc_is_notify, ev)) return;
        if (kza_x11_u32(ev + 20) == 0) continue; /* refused: the next target */
        if (!kza_xc_take_property(c, &kind, &bytes, &n)) return;
        if (kind == 31) { /* Latin-1 */
            char *utf8 = (char *)malloc(n * 2 + 1);
            size_t m = 0;
            if (!utf8) abort();
            for (k = 0; k < n; k++) {
                if (bytes[k] < 0x80) {
                    utf8[m++] = (char)bytes[k];
                } else {
                    utf8[m++] = (char)(0xC0 | bytes[k] >> 6);
                    utf8[m++] = (char)(0x80 | (bytes[k] & 0x3F));
                }
            }
            free(bytes);
            *out = utf8;
            *len = m;
        } else {
            *out = (char *)bytes;
            *len = n;
        }
        return;
    }
}

static void *kza_xc_thread(void *arg) {
    kza_xc *c = (kza_xc *)arg;
    for (;;) {
        unsigned char ev[32];
        int ask;
        char *text;
        size_t len;
        pthread_mutex_lock(&kza_xclip.lock);
        if (kza_xclip.ask == KZA_XC_NONE) { /* wait 20 ms for the program, then other programs' events */
            struct timespec t;
            clock_gettime(CLOCK_REALTIME, &t);
            t.tv_nsec += 20000000L;
            if (t.tv_nsec >= 1000000000L) {
                t.tv_sec += 1;
                t.tv_nsec -= 1000000000L;
            }
            pthread_cond_timedwait(&kza_xclip.asked, &kza_xclip.lock, &t);
        }
        ask = kza_xclip.ask;
        text = kza_xclip.text;
        len = kza_xclip.len;
        kza_xclip.ask = KZA_XC_NONE;
        kza_xclip.text = NULL;
        pthread_mutex_unlock(&kza_xclip.lock);
        if (ask != KZA_XC_NONE) {
            int result = KZA_XC_OK;
            char *out = NULL;
            size_t out_len = 0;
            if (ask == KZA_XC_READ) kza_xc_read(c, &out, &out_len);
            else result = kza_xc_write(c, text, len);
            free(text);
            pthread_mutex_lock(&kza_xclip.lock);
            kza_xclip.text = out;
            kza_xclip.len = out_len;
            kza_xclip.result = result;
            kza_xclip.answered = 1;
            pthread_cond_broadcast(&kza_xclip.done);
            pthread_mutex_unlock(&kza_xclip.lock);
        }
        while (kza_xc_next(c, 0, ev)) kza_xc_event(c, ev); /* other programs' requests */
        if (c->lost) {
            pthread_mutex_lock(&kza_xclip.lock);
            kza_xclip.dead = 1;
            pthread_cond_broadcast(&kza_xclip.done);
            pthread_mutex_unlock(&kza_xclip.lock);
            close(c->fd);
            free(c->in);
            free(c->events);
            free(c->owned);
            free(c);
            return NULL;
        }
    }
}

/* Asks the thread (started first if need be); the answer's text (malloc'd) for a read. */
static int kza_xclip_ask(int ask, const char *text, size_t len, char **out, size_t *out_len) {
    int result;
    *out = NULL;
    *out_len = 0;
    pthread_mutex_lock(&kza_xclip.lock);
    if (kza_xclip.started && kza_xclip.dead) kza_xclip.started = 0; /* the connection went: another */
    if (!kza_xclip.started) {
        pthread_t thread;
        kza_xc *c;
        pthread_mutex_unlock(&kza_xclip.lock);
        c = kza_xc_open();
        if (!c) return KZA_XC_LOST;
        if (pthread_create(&thread, NULL, kza_xc_thread, c) != 0) {
            close(c->fd);
            free(c->in);
            free(c->events);
            free(c);
            return KZA_XC_LOST;
        }
        pthread_detach(thread);
        pthread_mutex_lock(&kza_xclip.lock);
        kza_xclip.started = 1;
        kza_xclip.dead = 0;
    }
    if (ask == KZA_XC_WRITE) {
        kza_xclip.text = (char *)malloc(len + 1);
        if (!kza_xclip.text) abort();
        if (len) memcpy(kza_xclip.text, text, len);
        kza_xclip.len = len;
    }
    kza_xclip.ask = ask;
    kza_xclip.answered = 0;
    pthread_cond_signal(&kza_xclip.asked);
    while (!kza_xclip.answered && !kza_xclip.dead) pthread_cond_wait(&kza_xclip.done, &kza_xclip.lock);
    if (!kza_xclip.answered) {
        kza_xclip.started = 0;
        pthread_mutex_unlock(&kza_xclip.lock);
        return KZA_XC_LOST;
    }
    *out = kza_xclip.text;
    *out_len = kza_xclip.len;
    kza_xclip.text = NULL;
    result = kza_xclip.result;
    pthread_mutex_unlock(&kza_xclip.lock);
    return result;
}

/* UTF-8 with each broken piece as U+FFFD, as Rust's from_utf8_lossy (into a malloc'd copy). */
static char *kza_clip_lossy(const unsigned char *b, size_t n, size_t *out_len) {
    char *out = (char *)malloc(n * 3 + 1);
    size_t i = 0, m = 0;
    if (!out) abort();
    while (i < n) {
        unsigned char lead = b[i];
        size_t size = 0, k;
        unsigned char lo = 0x80, hi = 0xBF;
        if (lead < 0x80) {
            out[m++] = (char)lead;
            i++;
            continue;
        }
        if (lead >= 0xC2 && lead <= 0xDF) size = 2;
        else if (lead >= 0xE0 && lead <= 0xEF) size = 3;
        else if (lead >= 0xF0 && lead <= 0xF4) size = 4;
        if (lead == 0xE0) lo = 0xA0;
        if (lead == 0xED) hi = 0x9F;
        if (lead == 0xF0) lo = 0x90;
        if (lead == 0xF4) hi = 0x8F;
        for (k = 1; size && k < size; k++) {
            unsigned char x = i + k < n ? b[i + k] : 0;
            if (i + k >= n || x < (k == 1 ? lo : 0x80) || x > (k == 1 ? hi : 0xBF)) break;
        }
        if (size && k == size) {
            memcpy(out + m, b + i, size);
            m += size;
            i += size;
        } else {
            memcpy(out + m, "\357\277\275", 3); /* U+FFFD */
            m += 3;
            i += size ? k : 1;
        }
    }
    *out_len = m;
    return out;
}

static kza_str kza_clip_x11_read(int line, int col) {
    char *bytes, *text;
    size_t len, text_len;
    kza_str out;
    int result = kza_xclip_ask(KZA_XC_READ, NULL, 0, &bytes, &len);
    if (result == KZA_XC_LOST) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_CLIP_NO_SERVER, line, col);
    if (!bytes) return kza_str_lit("", 0);
    text = kza_clip_lossy((const unsigned char *)bytes, len, &text_len);
    free(bytes);
    out = kza_clip_lines(text, text_len);
    free(text);
    return out;
}

static void kza_clip_x11_write(kza_str text, int line, int col) {
    char *out;
    size_t out_len;
    int result = kza_xclip_ask(KZA_XC_WRITE, text.ptr, (size_t)text.len, &out, &out_len);
    free(out);
    if (result == KZA_XC_LOST) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_CLIP_NO_SERVER, line, col);
    if (result == KZA_XC_TOO_LONG) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_CLIP_TOO_LONG, line, col);
    if (result == KZA_XC_NOT_WRITTEN) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_CLIP_NOT_WRITTEN, line, col);
}
#endif

/* ---------------------------------------------------------------- macOS */

#if defined(__APPLE__)
#include <dlfcn.h>

typedef void *kza_clip_id;

static struct {
    int tried, ok;
    kza_clip_id (*cls)(const char *);
    void *(*sel)(const char *);
    void *msg;
    void *(*push)(void);
    void (*pop)(void *);
} kza_clip_objc;

/* The Objective-C runtime and AppKit; 0 when they cannot be reached. */
static int kza_clip_objc_load(void) {
    void *objc;
    if (kza_clip_objc.tried) return kza_clip_objc.ok;
    kza_clip_objc.tried = 1;
    objc = dlopen("/usr/lib/libobjc.A.dylib", RTLD_NOW | RTLD_GLOBAL);
    dlopen("/System/Library/Frameworks/AppKit.framework/AppKit", RTLD_NOW | RTLD_GLOBAL);
    if (!objc) return 0;
    kza_clip_objc.cls = (kza_clip_id(*)(const char *))dlsym(objc, "objc_getClass");
    kza_clip_objc.sel = (void *(*)(const char *))dlsym(objc, "sel_registerName");
    kza_clip_objc.msg = dlsym(objc, "objc_msgSend");
    kza_clip_objc.push = (void *(*)(void))dlsym(objc, "objc_autoreleasePoolPush");
    kza_clip_objc.pop = (void (*)(void *))dlsym(objc, "objc_autoreleasePoolPop");
    kza_clip_objc.ok = kza_clip_objc.cls && kza_clip_objc.sel && kza_clip_objc.msg &&
                       kza_clip_objc.push && kza_clip_objc.pop;
    return kza_clip_objc.ok;
}

#define KZA_CM0(type, o, s) ((type(*)(kza_clip_id, void *))kza_clip_objc.msg)(o, kza_clip_objc.sel(s))
#define KZA_CM1(type, atype, o, s, a) \
    ((type(*)(kza_clip_id, void *, atype))kza_clip_objc.msg)(o, kza_clip_objc.sel(s), a)
#define KZA_CLIP_NSSTR(c) KZA_CM1(kza_clip_id, const char *, kza_clip_objc.cls("NSString"), "stringWithUTF8String:", c)
#define KZA_CLIP_TYPE "public.utf8-plain-text" /* NSPasteboardTypeString */

/* The general pasteboard, or the one KZA_CLIPBOARD_NAME names. */
static kza_clip_id kza_clip_board(void) {
    const char *name = getenv("KZA_CLIPBOARD_NAME");
    if (name && name[0])
        return KZA_CM1(kza_clip_id, kza_clip_id, kza_clip_objc.cls("NSPasteboard"), "pasteboardWithName:", KZA_CLIP_NSSTR(name));
    return KZA_CM0(kza_clip_id, kza_clip_objc.cls("NSPasteboard"), "generalPasteboard");
}

/* ui::macos::clipboard_read: the general pasteboard's text, "" when it holds none. */
static kza_str kza_clip_mac_read(int line, int col) {
    kza_clip_id board, string;
    void *pool;
    kza_str out = kza_str_lit("", 0);
    (void)line;
    (void)col;
    if (!kza_clip_objc_load()) return out;
    pool = kza_clip_objc.push();
    board = kza_clip_board();
    if (board) {
        string = KZA_CM1(kza_clip_id, kza_clip_id, board, "stringForType:", KZA_CLIP_NSSTR(KZA_CLIP_TYPE));
        if (string) {
            const char *c = KZA_CM0(const char *, string, "UTF8String");
            if (c) out = kza_clip_lines(c, strlen(c));
        }
    }
    kza_clip_objc.pop(pool);
    return out;
}

/* ui::macos::clipboard_write: the general pasteboard holds the text, and nothing else. */
static void kza_clip_mac_write(kza_str text, int line, int col) {
    kza_clip_id board;
    void *pool;
    int done = 0;
    if (!kza_clip_objc_load()) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_CLIP_NOT_WRITTEN, line, col);
    pool = kza_clip_objc.push();
    board = kza_clip_board();
    if (board) {
        KZA_CM0(long, board, "clearContents");
        done = ((signed char (*)(kza_clip_id, void *, kza_clip_id, kza_clip_id))kza_clip_objc.msg)(
                   board, kza_clip_objc.sel("setString:forType:"), KZA_CLIP_NSSTR(kza_str_c(text)),
                   KZA_CLIP_NSSTR(KZA_CLIP_TYPE)) != 0;
    }
    kza_clip_objc.pop(pool);
    if (!done) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_CLIP_NOT_WRITTEN, line, col);
}

#undef KZA_CM0
#undef KZA_CM1
#undef KZA_CLIP_NSSTR
#undef KZA_CLIP_TYPE

/* ---------------------------------------------------------------- Windows */

#elif defined(_WIN32)

#define KZA_CF_UNICODETEXT 13

static struct {
    int tried, ok;
    BOOL(WINAPI *open)(HWND);
    BOOL(WINAPI *close)(void);
    BOOL(WINAPI *empty)(void);
    HANDLE(WINAPI *get)(UINT);
    HANDLE(WINAPI *set)(UINT, HANDLE);
} kza_clip_win;

/* user32's clipboard functions; 0 when they cannot be found. */
static int kza_clip_win_load(void) {
    HMODULE user;
    if (kza_clip_win.tried) return kza_clip_win.ok;
    kza_clip_win.tried = 1;
    user = LoadLibraryW(L"user32.dll");
    if (!user) return 0;
    kza_clip_win.open = (BOOL(WINAPI *)(HWND))(void *)GetProcAddress(user, "OpenClipboard");
    kza_clip_win.close = (BOOL(WINAPI *)(void))(void *)GetProcAddress(user, "CloseClipboard");
    kza_clip_win.empty = (BOOL(WINAPI *)(void))(void *)GetProcAddress(user, "EmptyClipboard");
    kza_clip_win.get = (HANDLE(WINAPI *)(UINT))(void *)GetProcAddress(user, "GetClipboardData");
    kza_clip_win.set = (HANDLE(WINAPI *)(UINT, HANDLE))(void *)GetProcAddress(user, "SetClipboardData");
    kza_clip_win.ok = kza_clip_win.open && kza_clip_win.close && kza_clip_win.empty &&
                      kza_clip_win.get && kza_clip_win.set;
    return kza_clip_win.ok;
}

/* Opens the clipboard with no owner, waiting up to 200 ms while another program has it. */
static int kza_clip_win_open(void) {
    int i;
    for (i = 0; i < 20; i++) {
        if (kza_clip_win.open(NULL)) return 1;
        Sleep(10);
    }
    return 0;
}

/* ui::windows::clipboard_read */
static kza_str kza_clip_system_read(int line, int col) {
    HANDLE data;
    kza_str out = kza_str_lit("", 0);
    if (!kza_clip_win_load() || !kza_clip_win_open()) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_CLIP_BUSY, line, col);
    data = kza_clip_win.get(KZA_CF_UNICODETEXT);
    if (data) {
        const wchar_t *wide = (const wchar_t *)GlobalLock(data);
        if (wide) {
            size_t units = GlobalSize(data) / sizeof(wchar_t), n = 0;
            int bytes;
            while (n < units && wide[n]) n++;
            bytes = n ? WideCharToMultiByte(CP_UTF8, 0, wide, (int)n, NULL, 0, NULL, NULL) : 0;
            if (bytes > 0) {
                char *text = (char *)malloc((size_t)bytes);
                if (!text) kza_out_of_memory();
                WideCharToMultiByte(CP_UTF8, 0, wide, (int)n, text, bytes, NULL, NULL);
                out = kza_clip_lines(text, (size_t)bytes);
                free(text);
            }
            GlobalUnlock(data);
        }
    }
    kza_clip_win.close();
    return out;
}

/* ui::windows::clipboard_write: the text with \r\n, as UTF-16 in GlobalAlloc memory. */
static void kza_clip_system_write(kza_str text, int line, int col) {
    kza_buf b;
    int64_t i;
    int units;
    HGLOBAL memory;
    wchar_t *wide;
    HANDLE set;
    kza_buf_init(&b);
    for (i = 0; i < text.len; i++) {
        if (text.ptr[i] == '\n') kza_buf_add_bytes(&b, "\r\n", 2);
        else kza_buf_add_bytes(&b, text.ptr + i, 1);
    }
    units = b.len ? MultiByteToWideChar(CP_UTF8, 0, b.data, (int)b.len, NULL, 0) : 0;
    memory = GlobalAlloc(GMEM_MOVEABLE, ((size_t)units + 1) * sizeof(wchar_t));
    if (!memory) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_CLIP_NOT_WRITTEN, line, col);
    wide = (wchar_t *)GlobalLock(memory);
    if (!wide) {
        GlobalFree(memory);
        kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_CLIP_NOT_WRITTEN, line, col);
    }
    if (units > 0) MultiByteToWideChar(CP_UTF8, 0, b.data, (int)b.len, wide, units);
    wide[units] = 0;
    GlobalUnlock(memory);
    if (!kza_clip_win_load() || !kza_clip_win_open()) {
        GlobalFree(memory);
        kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_CLIP_BUSY, line, col);
    }
    kza_clip_win.empty();
    set = kza_clip_win.set(KZA_CF_UNICODETEXT, memory); /* once set, the memory is the system's */
    kza_clip_win.close();
    if (!set) {
        GlobalFree(memory);
        kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_CLIP_NOT_WRITTEN, line, col);
    }
}

#endif

#ifndef _WIN32
/* macOS: NSPasteboard, or X11 with KZA_UI_X11=1 (as windows); other Unix systems: X11. */
static kza_str kza_clip_system_read(int line, int col) {
#ifdef __APPLE__
    if (!kza_x11_wanted()) return kza_clip_mac_read(line, col);
#endif
    return kza_clip_x11_read(line, col);
}

static void kza_clip_system_write(kza_str text, int line, int col) {
#ifdef __APPLE__
    if (!kza_x11_wanted()) {
        kza_clip_mac_write(text, line, col);
        return;
    }
#endif
    kza_clip_x11_write(text, line, col);
}
#endif

/* ---------------------------------------------------------------- the built-ins */

/* `буферден_оқы()` */
static kza_str kza_clip_read(int line, int col) {
    if (kza_clip_in_memory())
        return kza_str_copy(kza_clip_memory ? kza_clip_memory : "", kza_clip_memory_len);
    return kza_clip_system_read(line, col);
}

/* `буферге_жаз(мәтін)` */
static void kza_clip_write(kza_str text, int line, int col) {
    const char *trace = getenv("KZA_UI_TRACE");
    text = kza_clip_no_nul(text);
    if (trace && trace[0]) {
        int64_t i;
        fflush(stdout);
        fputs(KZA_WORD_CLIP, stderr);
        for (i = 0; i < text.len; i++) {
            if (text.ptr[i] == '\\') fputs("\\\\", stderr);
            else if (text.ptr[i] == '\n') fputs("\\n", stderr);
            else if (text.ptr[i] == '#') fputs("\\#", stderr);
            else fputc(text.ptr[i], stderr);
        }
        fputc('\n', stderr);
    }
    if (kza_clip_in_memory()) {
        kza_clip_keep(text.ptr, text.len, 0, 0);
        return;
    }
    kza_clip_system_write(text, line, col);
}
