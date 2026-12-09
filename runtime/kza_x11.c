/* The X11 protocol's basics, shared by windows (kza_ui.c), the clipboard (kza_clip.c) and the */
/* screen's size (kza_system.c): */
/* the connection (DISPLAY: a socket or TCP), its authorization (MIT-MAGIC-COOKIE-1) and
 * numbers in the server's byte order, as in src/ui/x11.rs. Comes after kza_runtime.c. */

#ifndef _WIN32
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
    const char *file = getenv("XAUTHORITY"), *home = getenv("HOME");
    char path[4096], host[256];
    unsigned char *data = NULL;
    size_t len = 0, data_cap = 0, at = 0;
    int found = -1;
    FILE *f;
    if (file && file[0])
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


/* Fills buf from the connection, waiting up to five seconds for each piece; 0 when it ends or
 * fails first. */
static int kza_x11_read_exact(int fd, unsigned char *buf, size_t n) {
    size_t got = 0;
    while (got < n) {
        struct pollfd p;
        ssize_t r;
        p.fd = fd;
        p.events = POLLIN;
        p.revents = 0;
        if (poll(&p, 1, 5000) <= 0) return 0;
        r = recv(fd, buf + got, n - got, 0);
        if (r < 0 && errno == EINTR) continue;
        if (r <= 0) return 0;
        got += (size_t)r;
    }
    return 1;
}

/* The first exchange of a connection of its own (the clipboard's, the screen's): authorization,
 * then the server's setup without the 8 bytes before it (malloc'd, its length in *size), or
 * NULL. */
static unsigned char *kza_x11_hello(int fd, const char *number, size_t *size) {
    unsigned char cookie[256], hello[12 + 20 + 256], head[8], *s;
    size_t hello_len = 12, sent = 0;
    int secret = kza_x11_cookie(number, cookie, sizeof cookie);
    memset(hello, 0, sizeof hello);
    hello[0] = 'l';
    kza_x11_w16(hello, 2, 11);
    if (secret >= 0) {
        kza_x11_w16(hello, 6, 18);
        kza_x11_w16(hello, 8, (unsigned)secret);
        memcpy(hello + 12, "MIT-MAGIC-COOKIE-1", 18);
        memcpy(hello + 12 + 20, cookie, (size_t)secret);
        hello_len = 12 + 20 + (size_t)secret + kza_x11_pad((size_t)secret);
    }
    while (sent < hello_len) {
        ssize_t r = send(fd, hello + sent, hello_len - sent, KZA_X11_SEND);
        if (r < 0 && errno == EINTR) continue;
        if (r <= 0) return NULL;
        sent += (size_t)r;
    }
    if (!kza_x11_read_exact(fd, head, 8) || head[0] != 1) return NULL;
    *size = (size_t)kza_x11_u16(head + 6) * 4;
    if (*size < 32) return NULL;
    s = (unsigned char *)malloc(*size);
    if (!s) abort();
    if (!kza_x11_read_exact(fd, s, *size)) {
        free(s);
        return NULL;
    }
    return s;
}

/* The screen `screen` of a setup (the first when there is no such one): its root window, width
 * and height in pixels; 0 when the setup is cut short. */
static int kza_x11_screen(const unsigned char *s, size_t size, int screen, uint32_t *root, unsigned *width,
                          unsigned *height) {
    size_t at = 32 + kza_x11_u16(s + 16), screens = s[20], formats = s[21], i, k;
    int found = 0;
    at += kza_x11_pad(at) + formats * 8;
    for (i = 0; i < screens; i++) {
        size_t depths;
        if (at + 40 > size) return 0;
        if (i == 0 || (int)i == screen) {
            *root = kza_x11_u32(s + at);
            *width = kza_x11_u16(s + at + 20);
            *height = kza_x11_u16(s + at + 22);
            found = 1;
        }
        depths = s[at + 39];
        at += 40;
        for (k = 0; k < depths; k++) {
            if (at + 8 > size) return 0;
            at += 8 + (size_t)kza_x11_u16(s + at + 2) * 24;
        }
    }
    return found;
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

#endif
