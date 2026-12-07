/*
 * KZA runtime: built into every program that `kzrunb build` compiles.
 *
 * The code generator writes these definitions before this file:
 *   KZA_FILE, KZA_SOURCE, KZA_SOURCE_LEN   the program's file name and text (for errors)
 *   KZA_MAX_DEPTH                          the call-depth limit
 *   KZA_TITLE_RUNTIME, KZA_TITLE_TYPE      error titles
 *   KZA_MSG_DIV_ZERO, KZA_MSG_OVERFLOW, KZA_MSG_DEPTH
 *   KZA_WORD_TRUE, KZA_WORD_FALSE, KZA_WORD_NULL
 * The Kazakh texts arrive as escaped UTF-8, so this file stays ASCII and every C compiler
 * reads it the same way.
 *
 * Behaviour must match the interpreter (src/interpreter.rs) exactly: the same output and the
 * same error messages. tests/native.rs checks this.
 */

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <fcntl.h>
#include <io.h>
#include <windows.h>
#define kza_isatty(f) _isatty(_fileno(f))
#else
#include <unistd.h>
#define kza_isatty(f) isatty(fileno(f))
#endif

#include <float.h>
#include <inttypes.h>
#include <math.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(__GNUC__) || defined(__clang__)
#define KZA_NORETURN __attribute__((noreturn))
#elif defined(_MSC_VER)
#define KZA_NORETURN __declspec(noreturn)
#else
#define KZA_NORETURN
#endif

/* ------------------------------------------------------------------ errors */

static int kza_color_stderr;
static int kza_stdout_tty;

/* Finds line `line` (1-based) of the source, without its line ending. */
static int kza_find_line(int line, const char **text, size_t *len) {
    const char *src = (const char *)KZA_SOURCE;
    size_t n = KZA_SOURCE_LEN, start = 0, i;
    int current = 1;
    for (i = 0; i < n; i++) {
        if (src[i] == '\n') {
            if (current == line) {
                size_t end = i;
                if (end > start && src[end - 1] == '\r') end--;
                *text = src + start;
                *len = end - start;
                return 1;
            }
            current++;
            start = i + 1;
        }
    }
    if (current == line && start < n) {
        *text = src + start;
        *len = n - start;
        return 1;
    }
    return 0;
}

/* Prints an error the way `KzaError::render` does, then exits with code 1. */
KZA_NORETURN static void kza_fail(const char *title, const char *message, int line, int col) {
    const char *red = kza_color_stderr ? "\033[1;31m" : "";
    const char *blue = kza_color_stderr ? "\033[1;34m" : "";
    const char *bold = kza_color_stderr ? "\033[1m" : "";
    const char *reset = kza_color_stderr ? "\033[0m" : "";
    char gutter[24];
    int width = snprintf(gutter, sizeof gutter, "%d", line);
    const char *text = NULL;
    size_t text_len = 0;

    fflush(stdout);
    memset(gutter, ' ', (size_t)width);
    gutter[width] = '\0';
    fprintf(stderr, "%s%s%s%s: %s%s\n%s%s-->%s %s:%d:%d\n", red, title, reset, bold, message,
            reset, gutter, blue, reset, KZA_FILE, line, col);
    if (kza_find_line(line, &text, &text_len)) {
        size_t i = 0;
        int chars = 0;
        fprintf(stderr, "%s %s|%s\n", gutter, blue, reset);
        fprintf(stderr, "%s%d |%s ", blue, line, reset);
        fwrite(text, 1, text_len, stderr);
        fputc('\n', stderr);
        fprintf(stderr, "%s %s|%s ", gutter, blue, reset);
        /* One space (or tab) per character before the column; characters are UTF-8. */
        while (i < text_len && chars < col - 1) {
            fputc(text[i] == '\t' ? '\t' : ' ', stderr);
            i++;
            while (i < text_len && ((unsigned char)text[i] & 0xC0) == 0x80) i++;
            chars++;
        }
        fprintf(stderr, "%s^%s\n", red, reset);
    }
    fflush(stderr);
    exit(1);
}

/* ---------------------------------------------------------------- strings */

typedef struct {
    const char *ptr;
    int64_t len; /* bytes of UTF-8 */
} kza_str;

static void *kza_alloc(size_t size) {
    void *p = malloc(size ? size : 1);
    if (!p) {
        fflush(stdout);
        fputs("kza: out of memory\n", stderr);
        exit(1);
    }
    return p;
}

static kza_str kza_str_lit(const char *ptr, int64_t len) {
    kza_str s;
    s.ptr = ptr;
    s.len = len;
    return s;
}

static kza_str kza_cstr(const char *text) {
    return kza_str_lit(text, (int64_t)strlen(text));
}

static kza_str kza_str_copy(const char *ptr, size_t len) {
    char *p = (char *)kza_alloc(len + 1);
    memcpy(p, ptr, len);
    p[len] = '\0';
    return kza_str_lit(p, (int64_t)len);
}

static kza_str kza_concat(kza_str a, kza_str b) {
    size_t len = (size_t)(a.len + b.len);
    char *p = (char *)kza_alloc(len + 1);
    memcpy(p, a.ptr, (size_t)a.len);
    memcpy(p + a.len, b.ptr, (size_t)b.len);
    p[len] = '\0';
    return kza_str_lit(p, (int64_t)len);
}

/* Byte-wise comparison, like Rust's `str::cmp`. */
static int kza_str_cmp(kza_str a, kza_str b) {
    size_t n = (size_t)(a.len < b.len ? a.len : b.len);
    int c = n ? memcmp(a.ptr, b.ptr, n) : 0;
    if (c != 0) return c < 0 ? -1 : 1;
    return a.len < b.len ? -1 : (a.len > b.len ? 1 : 0);
}

static bool kza_str_eq(kza_str a, kza_str b) {
    return a.len == b.len && (a.len == 0 || memcmp(a.ptr, b.ptr, (size_t)a.len) == 0);
}

/* ------------------------------------------------------------ to text */

static kza_str kza_int_to_str(int64_t v) {
    char buf[32];
    int n = snprintf(buf, sizeof buf, "%" PRId64, v);
    return kza_str_copy(buf, (size_t)n);
}

static kza_str kza_bool_to_str(bool v) {
    return kza_cstr(v ? KZA_WORD_TRUE : KZA_WORD_FALSE);
}

static kza_str kza_null_to_str(void) {
    return kza_cstr(KZA_WORD_NULL);
}

/*
 * Formats a float like the interpreter: Rust's `Display` (the shortest digits that read back
 * as the same number, never in exponent form), plus ".0" when there is no fractional part.
 */
static kza_str kza_float_to_str(double x) {
    char buf[40], digits[24], out[400];
    int nd = 0, exp10 = 0, p, i;
    size_t n = 0;
    const char *s;

    if (x != x) return kza_cstr("NaN");
    if (x > DBL_MAX) return kza_cstr("inf");
    if (x < -DBL_MAX) return kza_cstr("-inf");

    for (p = 1; p <= 17; p++) {
        snprintf(buf, sizeof buf, "%.*e", p - 1, x);
        if (strtod(buf, NULL) == x) break;
    }
    s = buf;
    if (*s == '-') {
        out[n++] = '-';
        s++;
    }
    for (; *s && *s != 'e' && *s != 'E'; s++) {
        if (*s != '.') digits[nd++] = *s;
    }
    if (*s) exp10 = atoi(s + 1);
    while (nd > 1 && digits[nd - 1] == '0') nd--;

    if (exp10 >= 0) {
        for (i = 0; i <= exp10; i++) out[n++] = i < nd ? digits[i] : '0';
        out[n++] = '.';
        if (nd > exp10 + 1) {
            for (i = exp10 + 1; i < nd; i++) out[n++] = digits[i];
        } else {
            out[n++] = '0';
        }
    } else {
        out[n++] = '0';
        out[n++] = '.';
        for (i = 0; i < -exp10 - 1; i++) out[n++] = '0';
        for (i = 0; i < nd; i++) out[n++] = digits[i];
    }
    return kza_str_copy(out, n);
}

/* ---------------------------------------------------------------- integers */

static int64_t kza_add_int(int64_t a, int64_t b, int line, int col) {
    if ((b > 0 && a > INT64_MAX - b) || (b < 0 && a < INT64_MIN - b))
        kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_OVERFLOW, line, col);
    return a + b;
}

static int64_t kza_sub_int(int64_t a, int64_t b, int line, int col) {
    if ((b < 0 && a > INT64_MAX + b) || (b > 0 && a < INT64_MIN + b))
        kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_OVERFLOW, line, col);
    return a - b;
}

static int64_t kza_mul_int(int64_t a, int64_t b, int line, int col) {
    int overflow;
    if (a > 0) {
        overflow = b > 0 ? a > INT64_MAX / b : b < INT64_MIN / a;
    } else {
        overflow = b > 0 ? a < INT64_MIN / b : (a != 0 && b < INT64_MAX / a);
    }
    if (overflow) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_OVERFLOW, line, col);
    return a * b;
}

static int64_t kza_div_int(int64_t a, int64_t b, int line, int col) {
    if (b == 0) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_DIV_ZERO, line, col);
    if (a == INT64_MIN && b == -1) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_OVERFLOW, line, col);
    return a / b;
}

static int64_t kza_rem_int(int64_t a, int64_t b, int line, int col) {
    if (b == 0) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_DIV_ZERO, line, col);
    if (a == INT64_MIN && b == -1) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_OVERFLOW, line, col);
    return a % b;
}

static int64_t kza_neg_int(int64_t a, int line, int col) {
    if (a == INT64_MIN) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_OVERFLOW, line, col);
    return -a;
}

/* ------------------------------------------------------------------ output */

static void kza_out(kza_str s) {
    fwrite(s.ptr, 1, (size_t)s.len, stdout);
}

static void kza_out_cstr(const char *text) {
    fputs(text, stdout);
}

/* Ends a `жаз` line. Like the interpreter, a terminal sees every line at once. */
static void kza_out_end(void) {
    fputc('\n', stdout);
    if (kza_stdout_tty) fflush(stdout);
}

/* ------------------------------------------------------------------- calls */

static int kza_depth;

static void kza_enter(int line, int col) {
    if (kza_depth >= KZA_MAX_DEPTH) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_DEPTH, line, col);
    kza_depth++;
}

static void kza_leave(void) {
    kza_depth--;
}

/* --------------------------------------------------------------- lifecycle */

static void kza_init(void) {
    static char buffer[1 << 16];
#ifdef _WIN32
    HANDLE handle;
    DWORD mode;
    /* Write "\n" as is (like the interpreter) and show UTF-8 text correctly in the console. */
    _setmode(_fileno(stdout), _O_BINARY);
    _setmode(_fileno(stderr), _O_BINARY);
    SetConsoleOutputCP(CP_UTF8);
    handle = GetStdHandle(STD_ERROR_HANDLE);
    if (handle != INVALID_HANDLE_VALUE && GetConsoleMode(handle, &mode))
        SetConsoleMode(handle, mode | 0x0004 /* ENABLE_VIRTUAL_TERMINAL_PROCESSING */);
#endif
    kza_stdout_tty = kza_isatty(stdout) != 0;
    kza_color_stderr = kza_isatty(stderr) != 0 && getenv("NO_COLOR") == NULL;
    setvbuf(stdout, buffer, _IOFBF, sizeof buffer);
}

static void kza_finish(void) {
    fflush(stdout);
}
