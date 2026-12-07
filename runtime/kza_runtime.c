/*
 * KZA runtime: built into every program that `kzrunb build` compiles.
 *
 * The code generator writes these definitions before this file:
 *   KZA_FILE, KZA_SOURCE, KZA_SOURCE_LEN   the program's file name and text (for errors)
 *   KZA_MAX_DEPTH, KZA_MAX_RANGE           the call-depth and range-as-list limits
 *   KZA_TITLE_RUNTIME, KZA_TITLE_TYPE      error titles
 *   KZA_MSG_DIV_ZERO, KZA_MSG_OVERFLOW, KZA_MSG_DEPTH, KZA_MSG_INDEX, KZA_MSG_RANGE,
 *   KZA_MSG_FLOAT_TO_INT, KZA_MSG_STR_TO_INT, KZA_MSG_STR_TO_FLOAT
 *   KZA_WORD_TRUE, KZA_WORD_FALSE, KZA_WORD_NULL
 * and, after it, `kza_mark_globals` (see "memory" below).
 * The Kazakh texts arrive as escaped UTF-8, so this file stays ASCII and every C compiler
 * reads it the same way.
 *
 * Behaviour must match the interpreter (src/interpreter.rs) exactly: the same output and the
 * same error messages. tests/native.rs checks this.
 */

#ifndef KZA_GENERATED
/* Placeholders so that editors can check this file on its own. `kzrunb build` defines
 * KZA_GENERATED and the real values before this file. */
static const char KZA_FILE[] = "program.kza";
static const unsigned char KZA_SOURCE[] = {0};
#define KZA_SOURCE_LEN 0
#define KZA_MAX_DEPTH 3000
#define KZA_MAX_RANGE 10000000
static const char KZA_TITLE_RUNTIME[] = "runtime error";
static const char KZA_TITLE_TYPE[] = "type error";
static const char KZA_MSG_DIV_ZERO[] = "division by zero";
static const char KZA_MSG_OVERFLOW[] = "integer overflow";
static const char KZA_MSG_DEPTH[] = "calls nested too deep";
static const char KZA_MSG_INDEX[] = " index out of range (length ";
static const char KZA_MSG_RANGE[] = "range too large";
static const char KZA_MSG_FLOAT_TO_INT[] = " cannot become an integer";
static const char KZA_MSG_STR_TO_INT[] = "\" cannot become an integer";
static const char KZA_MSG_STR_TO_FLOAT[] = "\" cannot become a float";
static const char KZA_WORD_TRUE[] = "true";
static const char KZA_WORD_FALSE[] = "false";
static const char KZA_WORD_NULL[] = "null";
static void kza_mark_globals(void) {}
#endif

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
#include <setjmp.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(__GNUC__) || defined(__clang__)
#define KZA_NORETURN __attribute__((noreturn))
#define KZA_NOINLINE __attribute__((noinline))
/* The collector reads every word of the stack, including what AddressSanitizer guards. */
#define KZA_NO_ASAN __attribute__((no_sanitize_address))
typedef uintptr_t __attribute__((may_alias)) kza_word;
#elif defined(_MSC_VER)
#define KZA_NORETURN __declspec(noreturn)
#define KZA_NOINLINE __declspec(noinline)
#define KZA_NO_ASAN
typedef uintptr_t kza_word;
#else
#define KZA_NORETURN
#define KZA_NOINLINE
#define KZA_NO_ASAN
typedef uintptr_t kza_word;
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

/* ------------------------------------------------------------------ memory */

/*
 * Garbage collection: a conservative mark-and-sweep collector.
 *
 * Every string, list, object, frame and function value comes from `kza_alloc`. When enough
 * has been allocated since the last collection, `kza_gc` marks every object the program can
 * still reach and frees the rest. The roots are the machine stack (from the current function
 * up to `main`), the registers and the program's global variables (`kza_mark_globals`, which
 * the code generator writes). "Conservative": any word that looks like an address inside an
 * object keeps it alive, so the generated code needs no bookkeeping. A number that happens to
 * look like an address may keep some garbage, but an object in use is never freed.
 *
 * Small objects live in 64 KB pages of equal-sized slots; a free slot is on its size class's
 * free list. A larger object gets a "page" of its own. Pages are few, so finding the object
 * an address points into is a binary search over pages and a division.
 *
 * Environment variables, for testing: KZA_GC_STRESS=1 collects before every allocation and
 * spoils freed objects; KZA_GC_STATS=1 prints, at the end, how much was allocated and the
 * largest the heap grew.
 */

#define KZA_PAGE_BYTES ((size_t)64 << 10)
#define KZA_MIN_THRESHOLD ((size_t)8 << 20)
#define KZA_USED 1
#define KZA_MARKED 2

/* Slot sizes; anything larger gets its own page. Multiples of 16, so every slot is aligned
 * for any C type. */
static const size_t kza_class_size[] = {16,  32,  48,  64,  80,  96,   128,  160,  192,
                                        256, 320, 384, 512, 768, 1024, 1536, 2048};
#define KZA_CLASSES (sizeof kza_class_size / sizeof kza_class_size[0])

typedef struct {
    char *start;
    size_t slot;  /* bytes per slot */
    size_t count; /* slots: 1 for a large object */
    size_t span;  /* bytes of memory: count * slot */
    int cls;      /* size class, -1 for a large object */
    char atomic;  /* holds no pointers (text), so marking does not look inside */
    unsigned char flags[];  /* per slot: KZA_USED, KZA_MARKED */
} kza_page;

typedef struct kza_free_slot {
    struct kza_free_slot *next;
    kza_page *page;
} kza_free_slot;

typedef struct {
    char *start;
    size_t size;
} kza_span;

static kza_page **kza_pages;
static size_t kza_page_count, kza_page_cap;
static kza_free_slot *kza_free[2][KZA_CLASSES]; /* [atomic][class] */
static size_t kza_heap_bytes;   /* memory in pages now */
static size_t kza_since_gc;     /* allocated since the last collection */
static size_t kza_gc_threshold = KZA_MIN_THRESHOLD;
static size_t kza_gc_count, kza_peak_bytes;
static uint64_t kza_total_bytes;
static int kza_gc_stress;
static char *kza_stack_bottom;  /* an address in `main`, above every KZA stack frame */
static uintptr_t kza_heap_lo, kza_heap_hi;
static kza_span *kza_mark_stack;
static size_t kza_mark_len, kza_mark_cap;

static void kza_mark_globals(void); /* generated: marks the program's global variables */

KZA_NORETURN static void kza_out_of_memory(void) {
    fflush(stdout);
    fputs("kza: out of memory\n", stderr);
    exit(1);
}

static void *kza_malloc(size_t size) {
    void *p = malloc(size);
    if (!p) kza_out_of_memory();
    return p;
}

static void kza_push_free(kza_page *page, size_t index) {
    kza_free_slot *slot = (kza_free_slot *)(page->start + index * page->slot);
    slot->next = kza_free[(int)page->atomic][page->cls];
    slot->page = page;
    kza_free[(int)page->atomic][page->cls] = slot;
}

static kza_page *kza_new_page(int cls, size_t slot, char atomic) {
    size_t count = cls < 0 ? 1 : KZA_PAGE_BYTES / slot, i;
    kza_page *page = (kza_page *)kza_malloc(sizeof(kza_page) + count);
    page->start = (char *)kza_malloc(count * slot);
    page->slot = slot;
    page->count = count;
    page->span = count * slot;
    page->cls = cls;
    page->atomic = atomic;
    memset(page->flags, 0, count);
    if (kza_page_count == kza_page_cap) {
        kza_page_cap = kza_page_cap ? kza_page_cap * 2 : 64;
        kza_pages = (kza_page **)realloc(kza_pages, kza_page_cap * sizeof(kza_page *));
        if (!kza_pages) kza_out_of_memory();
    }
    kza_pages[kza_page_count++] = page;
    kza_heap_bytes += page->span;
    if (kza_heap_bytes > kza_peak_bytes) kza_peak_bytes = kza_heap_bytes;
    if (cls >= 0) {
        for (i = count; i-- > 0;) kza_push_free(page, i);
    }
    return page;
}

static int kza_page_order(const void *a, const void *b) {
    uintptr_t x = (uintptr_t)(*(kza_page *const *)a)->start;
    uintptr_t y = (uintptr_t)(*(kza_page *const *)b)->start;
    return x < y ? -1 : x > y;
}

/* Marks the object that `addr` points into, if any. */
static void kza_mark_address(uintptr_t addr) {
    size_t lo = 0, hi = kza_page_count;
    if (addr < kza_heap_lo || addr >= kza_heap_hi) return;
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2;
        kza_page *page = kza_pages[mid];
        uintptr_t start = (uintptr_t)page->start;
        if (addr < start) {
            hi = mid;
        } else if (addr >= start + page->span) {
            lo = mid + 1;
        } else {
            size_t index = (size_t)(addr - start) / page->slot;
            if (page->flags[index] != KZA_USED) return; /* free, or marked already */
            page->flags[index] = KZA_USED | KZA_MARKED;
            if (page->atomic) return;
            if (kza_mark_len == kza_mark_cap) {
                kza_mark_cap = kza_mark_cap ? kza_mark_cap * 2 : 1024;
                kza_mark_stack =
                    (kza_span *)realloc(kza_mark_stack, kza_mark_cap * sizeof(kza_span));
                if (!kza_mark_stack) kza_out_of_memory();
            }
            kza_mark_stack[kza_mark_len].start = page->start + index * page->slot;
            kza_mark_stack[kza_mark_len].size = page->slot;
            kza_mark_len++;
            return;
        }
    }
}

/* Marks every object that a word in [from, from + size) points into. */
KZA_NO_ASAN static void kza_mark_range(const void *from, size_t size) {
    const char *p = (const char *)from, *end = p + size;
    uintptr_t misalign = (uintptr_t)p % sizeof(kza_word);
    if (misalign) p += sizeof(kza_word) - misalign;
    for (; p + sizeof(kza_word) <= end; p += sizeof(kza_word)) {
        kza_mark_address(*(const kza_word *)p);
    }
}

/* Marks what the marked objects point to, and so on. */
static void kza_mark_children(void) {
    while (kza_mark_len > 0) {
        kza_span s = kza_mark_stack[--kza_mark_len];
        kza_mark_range(s.start, s.size);
    }
}

KZA_NOINLINE static void kza_gc_scan(void) {
    volatile char top = 0;
    char *here = (char *)&top;
    /* The stack grows down on every supported system; this works either way. */
    if (here < kza_stack_bottom)
        kza_mark_range(here, (size_t)(kza_stack_bottom - here));
    else
        kza_mark_range(kza_stack_bottom, (size_t)(here - kza_stack_bottom));
    kza_mark_children();
    kza_mark_globals();
    kza_mark_children();
}

/* Frees what is not marked: empty pages go back to the system, free slots to the lists. */
static void kza_sweep(void) {
    size_t i, kept = 0, live_bytes = 0;
    memset(kza_free, 0, sizeof kza_free);
    kza_heap_bytes = 0;
    for (i = 0; i < kza_page_count; i++) {
        kza_page *page = kza_pages[i];
        size_t live = 0, j;
        for (j = 0; j < page->count; j++) {
            if (page->flags[j] & KZA_MARKED) {
                page->flags[j] = KZA_USED;
                live++;
            } else {
                /* Under stress, spoil freed objects so that a use after free shows. */
                if (kza_gc_stress && page->flags[j])
                    memset(page->start + j * page->slot, 0xAB, page->slot);
                page->flags[j] = 0;
            }
        }
        if (live == 0) {
            free(page->start);
            free(page);
            continue;
        }
        if (page->cls >= 0) {
            for (j = page->count; j-- > 0;) {
                if (!page->flags[j]) kza_push_free(page, j);
            }
        }
        live_bytes += live * page->slot;
        kza_heap_bytes += page->span;
        kza_pages[kept++] = page;
    }
    kza_page_count = kept;
    /* Collect again after allocating as much as is live now (at least 8 MB). */
    kza_gc_threshold = live_bytes > KZA_MIN_THRESHOLD ? live_bytes : KZA_MIN_THRESHOLD;
}

KZA_NOINLINE static void kza_gc(void) {
    jmp_buf registers;
    kza_since_gc = 0;
    if (!kza_stack_bottom || kza_page_count == 0) return;
    qsort(kza_pages, kza_page_count, sizeof(kza_page *), kza_page_order);
    kza_heap_lo = (uintptr_t)kza_pages[0]->start;
    kza_heap_hi = (uintptr_t)kza_pages[kza_page_count - 1]->start;
    kza_heap_hi += kza_pages[kza_page_count - 1]->span;
    /* Puts the registers on the stack, where kza_gc_scan finds them. */
#if defined(__GNUC__) || defined(__clang__)
    __builtin_unwind_init();
#endif
    if (setjmp(registers) == 0) kza_gc_scan();
    kza_sweep();
    kza_gc_count++;
}

static void *kza_alloc_block(size_t size, char atomic) {
    /* One spare byte, so that a pointer just past the end still points into the object. */
    size_t need = size + 1, slot;
    int cls;
    char *p;
    if (size > SIZE_MAX / 2) kza_out_of_memory();
    if (kza_gc_stress || kza_since_gc >= kza_gc_threshold) kza_gc();
    for (cls = 0; cls < (int)KZA_CLASSES && kza_class_size[cls] < need; cls++) {
    }
    if (cls < (int)KZA_CLASSES) {
        kza_free_slot *free_slot = kza_free[(int)atomic][cls];
        size_t index;
        if (!free_slot) {
            kza_new_page(cls, kza_class_size[cls], atomic);
            free_slot = kza_free[(int)atomic][cls];
        }
        kza_free[(int)atomic][cls] = free_slot->next;
        p = (char *)free_slot;
        index = (size_t)(p - free_slot->page->start) / free_slot->page->slot;
        free_slot->page->flags[index] = KZA_USED;
        slot = kza_class_size[cls];
    } else {
        kza_page *page;
        slot = (need + 15) / 16 * 16;
        page = kza_new_page(-1, slot, atomic);
        page->flags[0] = KZA_USED;
        p = page->start;
    }
    memset(p, 0, slot);
    kza_since_gc += slot;
    kza_total_bytes += size;
    return p;
}

/* Zeroed memory that may hold pointers to other objects. */
static void *kza_alloc(size_t size) {
    return kza_alloc_block(size, 0);
}

/* Zeroed memory for text: never holds pointers. */
static char *kza_alloc_text(size_t size) {
    return (char *)kza_alloc_block(size, 1);
}

static void kza_gc_report(void) {
    if (!getenv("KZA_GC_STATS")) return;
    fprintf(stderr, "kza gc: collections %lu, allocated %" PRIu64 " bytes, peak heap %lu bytes\n",
            (unsigned long)kza_gc_count, kza_total_bytes, (unsigned long)kza_peak_bytes);
}

/* ---------------------------------------------------------------- strings */

typedef struct {
    const char *ptr;
    int64_t len; /* bytes of UTF-8 */
} kza_str;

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
    char *p = kza_alloc_text(len + 1);
    memcpy(p, ptr, len);
    p[len] = '\0';
    return kza_str_lit(p, (int64_t)len);
}

static kza_str kza_concat(kza_str a, kza_str b) {
    size_t len = (size_t)(a.len + b.len);
    char *p = kza_alloc_text(len + 1);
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

/* ----------------------------------------------------------------- objects */

/* A new object: a struct of its fields, zeroed until the field initializers run. */
static void *kza_new_object(size_t size) {
    return kza_alloc(size);
}

/* ------------------------------------------------------- frames, closures */

/* Every frame of captured variables starts with a pointer to its enclosing frame. */
typedef struct {
    void *parent;
} kza_frame;

static void *kza_up(void *frame, int hops) {
    while (hops-- > 0) frame = ((kza_frame *)frame)->parent;
    return frame;
}

/* A function value. `code` is a trampoline taking the value itself as its first argument. */
typedef struct {
    void (*code)(void);
    void *env;        /* the frame the function was declared in, or NULL */
    void *self;       /* the object of a method taken as a value, or NULL */
    const char *text; /* how it prints: <функция атауы> */
    int64_t id;       /* which function */
} kza_fn;

static kza_fn *kza_fn_new(void (*code)(void), void *env, void *self, const char *text, int64_t id) {
    kza_fn *f = (kza_fn *)kza_alloc(sizeof *f);
    f->code = code;
    f->env = env;
    f->self = self;
    f->text = text;
    f->id = id;
    return f;
}

/* The same function, of the same closure and object (like the interpreter's `==`). */
static bool kza_fn_eq(kza_fn *a, kza_fn *b) {
    if (a == b) return true;
    if (!a || !b) return false;
    return a->id == b->id && a->env == b->env && a->self == b->self;
}

static kza_str kza_fn_to_str(kza_fn *f) {
    return f ? kza_cstr(f->text) : kza_null_to_str();
}

/* ------------------------------------------------------------ text buffer */

typedef struct {
    char *data;
    size_t len, cap;
} kza_buf;

static void kza_buf_init(kza_buf *b) {
    b->cap = 32;
    b->len = 0;
    b->data = kza_alloc_text(b->cap);
}

static void kza_buf_add_bytes(kza_buf *b, const char *bytes, size_t n) {
    if (b->len + n + 1 > b->cap) {
        char *data;
        while (b->len + n + 1 > b->cap) b->cap *= 2;
        data = kza_alloc_text(b->cap);
        memcpy(data, b->data, b->len);
        b->data = data;
    }
    memcpy(b->data + b->len, bytes, n);
    b->len += n;
}

static void kza_buf_add(kza_buf *b, kza_str s) {
    kza_buf_add_bytes(b, s.ptr, (size_t)s.len);
}

static void kza_buf_add_cstr(kza_buf *b, const char *text) {
    kza_buf_add_bytes(b, text, strlen(text));
}

static kza_str kza_buf_finish(kza_buf *b) {
    b->data[b->len] = '\0';
    return kza_str_lit(b->data, (int64_t)b->len);
}

/* A NUL-terminated copy, for C functions and error messages. */
static char *kza_str_c(kza_str s) {
    return (char *)kza_str_copy(s.ptr, (size_t)s.len).ptr;
}

/* ------------------------------------------------------------ UTF-8 text */

/* Bytes in the UTF-8 character that starts with `lead`. */
static int64_t kza_utf8_len(unsigned char lead) {
    return lead < 0x80 ? 1 : lead < 0xE0 ? 2 : lead < 0xF0 ? 3 : 4;
}

static int64_t kza_str_char_count(kza_str s) {
    int64_t i, count = 0;
    for (i = 0; i < s.len; i++) {
        if (((unsigned char)s.ptr[i] & 0xC0) != 0x80) count++;
    }
    return count;
}

static KZA_NORETURN void kza_index_error(int64_t index, int64_t len, int line, int col) {
    char message[256];
    snprintf(message, sizeof message, "%" PRId64 "%s%" PRId64 ")", index, KZA_MSG_INDEX, len);
    kza_fail(KZA_TITLE_RUNTIME, message, line, col);
}

/* The character at `index`, as a string. */
static kza_str kza_str_char_at(kza_str s, int64_t index, int line, int col) {
    int64_t count = kza_str_char_count(s), pos = 0, i;
    if (index < 0 || index >= count) kza_index_error(index, count, line, col);
    for (i = 0; i < index; i++) pos += kza_utf8_len((unsigned char)s.ptr[pos]);
    return kza_str_lit(s.ptr + pos, kza_utf8_len((unsigned char)s.ptr[pos]));
}

/*
 * A string in quotes, as lists show their elements (Rust's `{:?}`): quotes, backslashes
 * and control characters are escaped. (Rust also escapes a few non-printable Unicode
 * characters, such as combining marks; those are written as they are here.)
 */
static kza_str kza_str_debug(kza_str s) {
    kza_buf b;
    int64_t i;
    kza_buf_init(&b);
    kza_buf_add_cstr(&b, "\"");
    for (i = 0; i < s.len; i++) {
        unsigned char c = (unsigned char)s.ptr[i];
        char escape[16];
        switch (c) {
        case '"': kza_buf_add_cstr(&b, "\\\""); break;
        case '\\': kza_buf_add_cstr(&b, "\\\\"); break;
        case '\n': kza_buf_add_cstr(&b, "\\n"); break;
        case '\r': kza_buf_add_cstr(&b, "\\r"); break;
        case '\t': kza_buf_add_cstr(&b, "\\t"); break;
        case '\0': kza_buf_add_cstr(&b, "\\0"); break;
        default:
            if (c < 0x20 || c == 0x7F) {
                snprintf(escape, sizeof escape, "\\u{%x}", c);
                kza_buf_add_cstr(&b, escape);
            } else {
                kza_buf_add_bytes(&b, (const char *)&c, 1);
            }
        }
    }
    kza_buf_add_cstr(&b, "\"");
    return kza_buf_finish(&b);
}

/* ------------------------------------------------------------------- lists */

/* A list of elements of one C type, `size` bytes each. Lists are shared by reference. */
typedef struct {
    int64_t len, cap;
    size_t size;
    char *data;
} kza_list;

static kza_list *kza_list_new(size_t size, int64_t cap) {
    kza_list *l = (kza_list *)kza_alloc(sizeof *l);
    l->len = 0;
    l->cap = cap > 4 ? cap : 4;
    l->size = size;
    l->data = (char *)kza_alloc(size * (size_t)l->cap);
    return l;
}

static void kza_list_push(kza_list *l, const void *elem) {
    if (l->len == l->cap) {
        char *data = (char *)kza_alloc(l->size * (size_t)l->cap * 2);
        memcpy(data, l->data, l->size * (size_t)l->len);
        l->data = data;
        l->cap *= 2;
    }
    memcpy(l->data + l->size * (size_t)l->len, elem, l->size);
    l->len++;
}

/* Appends a value of C type T (the value need not be an lvalue). */
#define KZA_PUSH(list, T, value)                                                              \
    do {                                                                                      \
        T kza_elem_ = (value);                                                                \
        kza_list_push((list), &kza_elem_);                                                    \
    } while (0)

static void *kza_list_at(kza_list *l, int64_t index, int line, int col) {
    if (index < 0 || index >= l->len) kza_index_error(index, l->len, line, col);
    return l->data + l->size * (size_t)index;
}

/* A shallow copy: `үшін` iterates over the list as it was when the loop started. */
static kza_list *kza_list_copy(kza_list *l) {
    kza_list *copy = kza_list_new(l->size, l->len);
    memcpy(copy->data, l->data, l->size * (size_t)l->len);
    copy->len = l->len;
    return copy;
}

static kza_list *kza_list_concat(kza_list *a, kza_list *b) {
    kza_list *l = kza_list_new(a->size, a->len + b->len);
    memcpy(l->data, a->data, a->size * (size_t)a->len);
    memcpy(l->data + a->size * (size_t)a->len, b->data, b->size * (size_t)b->len);
    l->len = a->len + b->len;
    return l;
}

/* `a..b` used as a value: the integers from a to b - 1. */
static kza_list *kza_range(int64_t a, int64_t b, int line, int col) {
    kza_list *l;
    int64_t i;
    if (b > a && ((a < 0 && b > INT64_MAX + a) || b - a > KZA_MAX_RANGE))
        kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_RANGE, line, col);
    l = kza_list_new(sizeof(int64_t), b > a ? b - a : 0);
    for (i = a; i < b; i++) kza_list_push(l, &i);
    return l;
}

/* ------------------------------------------------------------- conversions */

/* `бүтінге` of a float: truncates; NaN, infinity and huge values are a type error. */
static int64_t kza_float_to_int(double x, int line, int col) {
    kza_buf b;
    if (x == x && x > -9.2e18 && x < 9.2e18) return (int64_t)x;
    kza_buf_init(&b);
    kza_buf_add(&b, kza_float_to_str(x));
    kza_buf_add_cstr(&b, KZA_MSG_FLOAT_TO_INT);
    kza_fail(KZA_TITLE_TYPE, kza_buf_finish(&b).ptr, line, col);
}

/* Unicode White_Space, as Rust's `str::trim` uses it. */
static int kza_is_space(uint32_t c) {
    return (c >= 0x09 && c <= 0x0D) || c == 0x20 || c == 0x85 || c == 0xA0 || c == 0x1680 ||
           (c >= 0x2000 && c <= 0x200A) || c == 0x2028 || c == 0x2029 || c == 0x202F ||
           c == 0x205F || c == 0x3000;
}

static uint32_t kza_decode(const unsigned char *p, int64_t n) {
    if (n == 1) return p[0];
    if (n == 2) return ((uint32_t)(p[0] & 0x1F) << 6) | (p[1] & 0x3F);
    if (n == 3) return ((uint32_t)(p[0] & 0x0F) << 12) | ((uint32_t)(p[1] & 0x3F) << 6) | (p[2] & 0x3F);
    return ((uint32_t)(p[0] & 0x07) << 18) | ((uint32_t)(p[1] & 0x3F) << 12) |
           ((uint32_t)(p[2] & 0x3F) << 6) | (p[3] & 0x3F);
}

static kza_str kza_str_trim(kza_str s) {
    const unsigned char *p = (const unsigned char *)s.ptr;
    int64_t start = 0, end = s.len;
    while (start < end) {
        int64_t n = kza_utf8_len(p[start]);
        if (!kza_is_space(kza_decode(p + start, n))) break;
        start += n;
    }
    while (end > start) {
        int64_t lead = end - 1;
        while (lead > start && (p[lead] & 0xC0) == 0x80) lead--;
        if (!kza_is_space(kza_decode(p + lead, end - lead))) break;
        end = lead;
    }
    return kza_str_lit(s.ptr + start, end - start);
}

static KZA_NORETURN void kza_parse_error(kza_str s, const char *suffix, int line, int col) {
    kza_buf b;
    kza_buf_init(&b);
    kza_buf_add_cstr(&b, "\"");
    kza_buf_add(&b, s);
    kza_buf_add_cstr(&b, suffix);
    kza_fail(KZA_TITLE_RUNTIME, kza_buf_finish(&b).ptr, line, col);
}

/* `бүтінге` of a string, like Rust's `s.trim().parse::<i64>()`. */
static int64_t kza_str_to_int(kza_str s, int line, int col) {
    kza_str t = kza_str_trim(s);
    int64_t i = 0, value = 0;
    int negative = 0;
    if (t.len > 0 && (t.ptr[0] == '+' || t.ptr[0] == '-')) {
        negative = t.ptr[0] == '-';
        i = 1;
    }
    if (i == t.len) kza_parse_error(s, KZA_MSG_STR_TO_INT, line, col);
    for (; i < t.len; i++) {
        int digit = t.ptr[i] - '0';
        if (digit < 0 || digit > 9) kza_parse_error(s, KZA_MSG_STR_TO_INT, line, col);
        /* Accumulate as a negative number so that INT64_MIN fits. */
        if (value < (INT64_MIN + digit) / 10) kza_parse_error(s, KZA_MSG_STR_TO_INT, line, col);
        value = value * 10 - digit;
    }
    if (!negative) {
        if (value == INT64_MIN) kza_parse_error(s, KZA_MSG_STR_TO_INT, line, col);
        value = -value;
    }
    return value;
}

static int kza_ieq(const char *a, int64_t n, const char *word) {
    int64_t i;
    if ((int64_t)strlen(word) != n) return 0;
    for (i = 0; i < n; i++) {
        char c = a[i];
        if (c >= 'A' && c <= 'Z') c = (char)(c - 'A' + 'a');
        if (c != word[i]) return 0;
    }
    return 1;
}

/* `бөлшекке` of a string, like Rust's `s.trim().parse::<f64>()`: an optional sign, then
 * "inf", "infinity", "nan" (any case) or digits with an optional '.' and exponent. */
static double kza_str_to_float(kza_str s, int line, int col) {
    kza_str t = kza_str_trim(s);
    const char *p = t.ptr;
    int64_t n = t.len, i = 0, digits = 0;
    if (i < n && (p[i] == '+' || p[i] == '-')) i++;
    if (kza_ieq(p + i, n - i, "inf") || kza_ieq(p + i, n - i, "infinity") ||
        kza_ieq(p + i, n - i, "nan")) {
        double v = kza_ieq(p + i, n - i, "nan") ? NAN : INFINITY;
        return p[0] == '-' ? -v : v;
    }
    while (i < n && p[i] >= '0' && p[i] <= '9') i++, digits++;
    if (i < n && p[i] == '.') {
        i++;
        while (i < n && p[i] >= '0' && p[i] <= '9') i++, digits++;
    }
    if (digits == 0) kza_parse_error(s, KZA_MSG_STR_TO_FLOAT, line, col);
    if (i < n && (p[i] == 'e' || p[i] == 'E')) {
        int64_t exp_digits = 0;
        i++;
        if (i < n && (p[i] == '+' || p[i] == '-')) i++;
        while (i < n && p[i] >= '0' && p[i] <= '9') i++, exp_digits++;
        if (exp_digits == 0) kza_parse_error(s, KZA_MSG_STR_TO_FLOAT, line, col);
    }
    if (i != n) kza_parse_error(s, KZA_MSG_STR_TO_FLOAT, line, col);
    return strtod(kza_str_c(t), NULL);
}

/* ------------------------------------------------------------------- input */

/* `оқы`: one line from standard input without its line ending ("" at end of input). */
static kza_str kza_read_line(void) {
    kza_buf b;
    int c;
    fflush(stdout);
    kza_buf_init(&b);
    while ((c = getchar()) != EOF) {
        char byte = (char)c;
        kza_buf_add_bytes(&b, &byte, 1);
        if (c == '\n') break;
    }
    while (b.len > 0 && (b.data[b.len - 1] == '\n' || b.data[b.len - 1] == '\r')) b.len--;
    return kza_buf_finish(&b);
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
    kza_gc_report();
}

/* Runs the program in a frame below `main`'s, where the collector scans the stack. */
KZA_NOINLINE static void kza_run(void (*program)(void)) {
    program();
}

static int kza_main(void (*program)(void)) {
    volatile char bottom = 0;
    kza_stack_bottom = (char *)&bottom;
    kza_gc_stress = getenv("KZA_GC_STRESS") != NULL;
    kza_init();
    kza_run(program);
    kza_finish();
    return 0;
}
