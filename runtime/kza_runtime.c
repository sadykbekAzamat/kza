/*
 * KZA runtime: built into every program that `kzrunb build` compiles.
 *
 * The code generator writes these definitions before this file:
 *   KZA_FILES, KZA_SOURCES, KZA_SOURCE_LENS  the names and texts of the program's files
 *                                            (for errors; positions carry the file number
 *                                            in the bits of the line from 24 up)
 *   KZA_MAX_DEPTH, KZA_MAX_RANGE           the call-depth and range-as-list limits
 *   KZA_TITLE_RUNTIME, KZA_TITLE_TYPE      error titles
 *   KZA_MSG_DIV_ZERO, KZA_MSG_OVERFLOW, KZA_MSG_DEPTH, KZA_MSG_INDEX, KZA_MSG_RANGE,
 *   KZA_MSG_FLOAT_TO_INT, KZA_MSG_STR_TO_INT, KZA_MSG_STR_TO_FLOAT
 *   KZA_WORD_TRUE, KZA_WORD_FALSE, KZA_WORD_NULL, KZA_MSG_PRESS_ENTER,
 *   KZA_MSG_RANGE_BOUNDS, KZA_MSG_RANDOM, KZA_NAME_RANDOM, KZA_MSG_NEG_EXP,
 *   KZA_MSG_FILE_READ, KZA_MSG_FILE_UTF8, KZA_MSG_FILE_WRITE, KZA_MSG_DICT_NO_KEY,
 *   KZA_WORD_OBJECT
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
static const char *const KZA_FILES[] = {"program.kza"};
static const unsigned char KZA_SOURCE_0[] = {0};
static const unsigned char *const KZA_SOURCES[] = {KZA_SOURCE_0};
static const unsigned long KZA_SOURCE_LENS[] = {0};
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
static const char KZA_MSG_PRESS_ENTER[] = "Program finished. Press Enter to close this window.";
static const char KZA_MSG_RANGE_BOUNDS[] = " range out of bounds (length ";
static const char KZA_MSG_RANDOM[] = "): the first number is larger";
static const char KZA_NAME_RANDOM[] = "random";
static const char KZA_MSG_NEG_EXP[] = "negative exponent";
static const char KZA_MSG_FILE_READ[] = "\" cannot be read";
static const char KZA_MSG_FILE_UTF8[] = "\" is not UTF-8 text";
static const char KZA_MSG_FILE_WRITE[] = "\" cannot be written";
static const char KZA_MSG_FILE_NOT_FOUND[] = "\" not found";
static const char KZA_MSG_FILE_NO_PERMISSION[] = "\" - no permission";
static const char KZA_MSG_FILE_NO_FOLDER[] = "\" - its folder does not exist";
static const char KZA_MSG_FILE_NOT_A_FOLDER[] = "\" is not a folder";
static const char KZA_MSG_FILE_NOT_A_FILE[] = "\" is not a file";
static const char KZA_MSG_FILE_NOT_EMPTY[] = "\" folder is not empty";
static const char KZA_MSG_FILE_CANNOT_CREATE[] = "\" folder cannot be made";
static const char KZA_MSG_FILE_CANNOT_LIST[] = "\" folder cannot be read";
static const char KZA_MSG_FILE_CANNOT_DELETE[] = "\" cannot be deleted";
static const char KZA_MSG_FILE_CANNOT_RENAME[] = "\" cannot be renamed";
static const char KZA_MSG_FILE_BAD_NAME[] = "\" is not a program's name";
static const char KZA_MSG_FILE_NO_HOME[] = "no data folder: HOME is not set";
static const char KZA_MSG_DICT_NO_KEY[] = " key not found";
static const char KZA_WORD_OBJECT[] = " object>";
static void kza_mark_globals(void) {}
#endif

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#ifndef _WIN32_WINNT
#define _WIN32_WINNT 0x0A00 /* Windows 10: GetSystemTimePreciseAsFileTime */
#endif
#include <fcntl.h>
#include <io.h>
#include <windows.h>
#define kza_isatty(f) _isatty(_fileno(f))
#else
#include <dirent.h>
#include <unistd.h>
#define kza_isatty(f) isatty(fileno(f))
#ifdef __APPLE__
#include <mach-o/dyld.h> /* _NSGetExecutablePath */
#endif
#endif

#include <errno.h>
#include <float.h>
#include <inttypes.h>
#include <math.h>
#include <setjmp.h>
#include <sys/stat.h>
#include <time.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* Something running in the background (HTTP requests): a window's oqigha_kut() then does
 * not sleep until input comes. Set by the parts that start such work. */
static int (*kza_busy_hook)(void) = NULL;

/* Built with AddressSanitizer (KZA_CFLAGS): the collector looks for pointers on the real stack,
 * so ASan's fake stack frames (detect_stack_use_after_return, on by default with newer Clang
 * on Linux) would hide live objects from it. The program asks ASan not to make them; an
 * ASAN_OPTIONS that says otherwise still wins. */
#if defined(__has_feature)
#if __has_feature(address_sanitizer)
#define KZA_ASAN 1
#endif
#endif
#if defined(__SANITIZE_ADDRESS__)
#define KZA_ASAN 1
#endif
#ifdef KZA_ASAN
const char *__asan_default_options(void);
const char *__asan_default_options(void) {
    return "detect_stack_use_after_return=0";
}
#endif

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
/* The innermost `байқа` running (a kza_try, below), or NULL. */
static void *kza_tries;
KZA_NORETURN static void kza_jump(const char *message);

/* Finds line `line` (1-based) of source file `file`, without its line ending. */
static int kza_find_line(int file, int line, const char **text, size_t *len) {
    const char *src = (const char *)KZA_SOURCES[file];
    size_t n = (size_t)KZA_SOURCE_LENS[file], start = 0, i;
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
    int width, file = line >> 24;
    const char *text = NULL;
    size_t text_len = 0;

    if (kza_tries) kza_jump(message); /* inside `байқа`: caught */
    line &= 0xFFFFFF;
    width = snprintf(gutter, sizeof gutter, "%d", line);
    fflush(stdout);
    memset(gutter, ' ', (size_t)width);
    gutter[width] = '\0';
    fprintf(stderr, "%s%s%s%s: %s%s\n%s%s-->%s %s:%d:%d\n", red, title, reset, bold, message,
            reset, gutter, blue, reset, KZA_FILES[file], line, col);
    if (kza_find_line(file, line, &text, &text_len)) {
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

/* `жүйе()`: the system the program runs on (ui::system_name). */
static kza_str kza_system_name(void) {
#if defined(__APPLE__)
    return kza_str_lit("macos", 5);
#elif defined(_WIN32)
    return kza_str_lit("windows", 7);
#elif defined(__linux__)
    return kza_str_lit("linux", 5);
#else
    return kza_str_lit("unix", 4);
#endif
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
 * `buf` holds x in p digits ("%.*e", printf's rounding: a tie goes to the even digit). When x
 * lies exactly halfway between two p-digit numbers that both read back as x (say
 * 1614809532616517.25, between ...517.2 and ...517.3), Rust's shortest digits take the one
 * further from zero, so the same is done here: `buf` becomes it.
 */
static void kza_float_tie_up(double x, int p, char *buf, size_t size) {
    /* The exact value: a double has at most 767 significant digits. */
    char exact[800], up[40];
    const char *e = exact, *m;
    int i, carry;

    snprintf(up, sizeof up, "%.*e", p, x); /* p + 1 digits: a tie ends with a 5 */
    m = strchr(up, 'e');
    if (!m || m[-1] != '5') return;
    snprintf(exact, sizeof exact, "%.*e", 780, x);
    if (*e == '-') e++;
    /* exact: d.ddd…e±x — digit i of the mantissa is e[i] for i = 0, e[i + 1] after the point */
    for (i = p + 1; e[i + 1] != 'e'; i++) {
        if (e[i + 1] != '0') return; /* past the 5 there is more: not a tie */
    }
    /* printf already went up when its digits differ from the exact ones. */
    m = buf + (*buf == '-');
    for (i = 0; i < p; i++) {
        char want = i == 0 ? e[0] : e[i + 1];
        char have = i == 0 ? m[0] : m[i + 1];
        if (want != have) return;
    }
    /* Round the exact p digits up. */
    memcpy(up, exact, sizeof up - 1);
    up[sizeof up - 1] = '\0';
    {
        char *u = up + (*up == '-');
        int exp10 = atoi(strchr(e, 'e') + 1);
        carry = 1;
        for (i = p - 1; i >= 0 && carry; i--) {
            char *d = i == 0 ? &u[0] : &u[i + 1];
            if (*d == '9') {
                *d = '0';
            } else {
                (*d)++;
                carry = 0;
            }
        }
        if (carry) {
            u[0] = '1';
            exp10++;
        }
        snprintf(u + (p > 1 ? p + 1 : 1), sizeof up - (size_t)(u - up) - (p > 1 ? p + 1 : 1),
                 "e%+03d", exp10);
    }
    if (strtod(up, NULL) == x && strlen(up) < size) memcpy(buf, up, strlen(up) + 1);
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
    kza_float_tie_up(x, p, buf, sizeof buf);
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

/* Every object starts with its class (the generated code sets it): which methods run for
 * it, and its name. */
typedef struct {
    int64_t id;
    const char *name;
} kza_class_info;

#define KZA_CLASS(object) (*(const kza_class_info **)(object))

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

/* An object as text: `<Адам нысаны>` with the name of its class, or `бос`. */
static kza_str kza_object_text(void *object) {
    kza_buf b;
    if (!object) return kza_null_to_str();
    kza_buf_init(&b);
    kza_buf_add_cstr(&b, "<");
    kza_buf_add_cstr(&b, KZA_CLASS(object)->name);
    kza_buf_add_cstr(&b, KZA_WORD_OBJECT);
    return kza_buf_finish(&b);
}

/* `түрі` of an object: its class's name, or `бос`. */
static kza_str kza_object_type(void *object) {
    return object ? kza_cstr(KZA_CLASS(object)->name) : kza_null_to_str();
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

/* A string in quotes, as lists show their elements (`quote` in src/stdlib.rs): quotes,
 * backslashes and the control characters U+0000-U+001F and U+007F-U+009F are escaped. */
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
            } else if (c == 0xC2 && i + 1 < s.len && (unsigned char)s.ptr[i + 1] >= 0x80 &&
                       (unsigned char)s.ptr[i + 1] <= 0x9F) {
                /* U+0080-U+009F, two bytes in UTF-8 */
                snprintf(escape, sizeof escape, "\\u{%x}", (unsigned char)s.ptr[i + 1]);
                kza_buf_add_cstr(&b, escape);
                i++;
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

/* Like Rust's `s.trim().parse::<i64>()`: 1 and the value in `*out`, or 0. */
static int kza_parse_int(kza_str s, int64_t *out) {
    kza_str t = kza_str_trim(s);
    int64_t i = 0, value = 0;
    int negative = 0;
    if (t.len > 0 && (t.ptr[0] == '+' || t.ptr[0] == '-')) {
        negative = t.ptr[0] == '-';
        i = 1;
    }
    if (i == t.len) return 0;
    for (; i < t.len; i++) {
        int digit = t.ptr[i] - '0';
        if (digit < 0 || digit > 9) return 0;
        /* Accumulate as a negative number so that INT64_MIN fits. */
        if (value < (INT64_MIN + digit) / 10) return 0;
        value = value * 10 - digit;
    }
    if (!negative) {
        if (value == INT64_MIN) return 0;
        value = -value;
    }
    *out = value;
    return 1;
}

/* `бүтінге` of a string. */
static int64_t kza_str_to_int(kza_str s, int line, int col) {
    int64_t value = 0;
    if (!kza_parse_int(s, &value)) kza_parse_error(s, KZA_MSG_STR_TO_INT, line, col);
    return value;
}

/* `бүтін_бе` */
static bool kza_is_int_text(kza_str s) {
    int64_t value;
    return kza_parse_int(s, &value) != 0;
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

/* Like Rust's `s.trim().parse::<f64>()`: an optional sign, then "inf", "infinity", "nan"
 * (any case) or digits with an optional '.' and exponent. 1 and the value, or 0. */
static int kza_parse_float(kza_str s, double *out) {
    kza_str t = kza_str_trim(s);
    const char *p = t.ptr;
    int64_t n = t.len, i = 0, digits = 0;
    if (i < n && (p[i] == '+' || p[i] == '-')) i++;
    if (kza_ieq(p + i, n - i, "inf") || kza_ieq(p + i, n - i, "infinity") ||
        kza_ieq(p + i, n - i, "nan")) {
        double v = kza_ieq(p + i, n - i, "nan") ? NAN : INFINITY;
        *out = p[0] == '-' ? -v : v;
        return 1;
    }
    while (i < n && p[i] >= '0' && p[i] <= '9') i++, digits++;
    if (i < n && p[i] == '.') {
        i++;
        while (i < n && p[i] >= '0' && p[i] <= '9') i++, digits++;
    }
    if (digits == 0) return 0;
    if (i < n && (p[i] == 'e' || p[i] == 'E')) {
        int64_t exp_digits = 0;
        i++;
        if (i < n && (p[i] == '+' || p[i] == '-')) i++;
        while (i < n && p[i] >= '0' && p[i] <= '9') i++, exp_digits++;
        if (exp_digits == 0) return 0;
    }
    if (i != n) return 0;
    *out = strtod(kza_str_c(t), NULL);
    return 1;
}

/* `бөлшекке` of a string. */
static double kza_str_to_float(kza_str s, int line, int col) {
    double value = 0;
    if (!kza_parse_float(s, &value)) kza_parse_error(s, KZA_MSG_STR_TO_FLOAT, line, col);
    return value;
}

/* `бөлшек_пе` */
static bool kza_is_float_text(kza_str s) {
    double value;
    return kza_parse_float(s, &value) != 0;
}

/* ------------------------------------------------------------ dictionaries */

/* A dictionary (`сөздік`).
 * Its entries in the order their keys were first added (keys and values in two arrays),
 * and a hash table of entry numbers for finding a key. Keys are integers, strings or
 * booleans. Removing an entry moves the later ones up, as in the interpreter (value.rs). */
#define KZA_KEY_INT 0
#define KZA_KEY_STR 1
#define KZA_KEY_BOOL 2

typedef struct {
    int64_t len, cap; /* entries */
    int kind;         /* KZA_KEY_... */
    size_t ksize, vsize;
    char *keys, *values;
    int64_t *slots; /* an entry number, or -1 for an empty slot */
    int64_t nslots; /* a power of two, at least twice the capacity */
} kza_dict;

static uint64_t kza_key_hash(const kza_dict *d, const void *key) {
    uint64_t h;
    if (d->kind == KZA_KEY_STR) {
        const kza_str *s = (const kza_str *)key;
        int64_t i;
        h = UINT64_C(1469598103934665603);
        for (i = 0; i < s->len; i++) h = (h ^ (unsigned char)s->ptr[i]) * UINT64_C(1099511628211);
        return h;
    }
    h = d->kind == KZA_KEY_BOOL ? (uint64_t)*(const bool *)key : (uint64_t)*(const int64_t *)key;
    h = (h ^ (h >> 30)) * UINT64_C(0xBF58476D1CE4E5B9);
    h = (h ^ (h >> 27)) * UINT64_C(0x94D049BB133111EB);
    return h ^ (h >> 31);
}

static bool kza_key_eq(const kza_dict *d, const void *a, const void *b) {
    if (d->kind == KZA_KEY_STR) return kza_str_eq(*(const kza_str *)a, *(const kza_str *)b);
    if (d->kind == KZA_KEY_BOOL) return *(const bool *)a == *(const bool *)b;
    return *(const int64_t *)a == *(const int64_t *)b;
}

/* Puts entry `e` into the hash table. */
static void kza_dict_slot(kza_dict *d, int64_t e) {
    uint64_t mask = (uint64_t)d->nslots - 1;
    uint64_t at = kza_key_hash(d, d->keys + d->ksize * (size_t)e) & mask;
    while (d->slots[at] >= 0) at = (at + 1) & mask;
    d->slots[at] = e;
}

static void kza_dict_rehash(kza_dict *d) {
    int64_t i;
    d->nslots = 8;
    while (d->nslots < d->cap * 2) d->nslots *= 2;
    d->slots = (int64_t *)(void *)kza_alloc_text(sizeof(int64_t) * (size_t)d->nslots);
    for (i = 0; i < d->nslots; i++) d->slots[i] = -1;
    for (i = 0; i < d->len; i++) kza_dict_slot(d, i);
}

/* The entry number of `key`, or -1. */
static int64_t kza_dict_find(const kza_dict *d, const void *key) {
    uint64_t mask = (uint64_t)d->nslots - 1, at = kza_key_hash(d, key) & mask;
    for (;;) {
        int64_t e = d->slots[at];
        if (e < 0) return -1;
        if (kza_key_eq(d, d->keys + d->ksize * (size_t)e, key)) return e;
        at = (at + 1) & mask;
    }
}

static kza_dict *kza_dict_new(int kind, size_t ksize, size_t vsize) {
    kza_dict *d = (kza_dict *)kza_alloc(sizeof *d);
    d->kind = kind;
    d->ksize = ksize;
    d->vsize = vsize;
    d->len = 0;
    d->cap = 4;
    d->keys = (char *)kza_alloc(ksize * (size_t)d->cap);
    d->values = (char *)kza_alloc(vsize * (size_t)d->cap);
    kza_dict_rehash(d);
    return d;
}

/* Adds the entry, or changes the value of an existing key (which keeps its place). */
static void kza_dict_set(kza_dict *d, const void *key, const void *value) {
    int64_t e = kza_dict_find(d, key);
    if (e >= 0) {
        memcpy(d->values + d->vsize * (size_t)e, value, d->vsize);
        return;
    }
    if (d->len == d->cap) {
        char *keys = (char *)kza_alloc(d->ksize * (size_t)d->cap * 2);
        char *values = (char *)kza_alloc(d->vsize * (size_t)d->cap * 2);
        memcpy(keys, d->keys, d->ksize * (size_t)d->len);
        memcpy(values, d->values, d->vsize * (size_t)d->len);
        d->keys = keys;
        d->values = values;
        d->cap *= 2;
        kza_dict_rehash(d);
    }
    memcpy(d->keys + d->ksize * (size_t)d->len, key, d->ksize);
    memcpy(d->values + d->vsize * (size_t)d->len, value, d->vsize);
    kza_dict_slot(d, d->len);
    d->len++;
}

/* `KZA_DICT_SET(d, K, key, V, value)`: the key and value need not be lvalues. */
#define KZA_DICT_SET(d, K, key, V, value)                                                     \
    do {                                                                                      \
        K kza_key_ = (key);                                                                   \
        V kza_value_ = (value);                                                               \
        kza_dict_set((d), &kza_key_, &kza_value_);                                            \
    } while (0)

static KZA_NORETURN void kza_dict_missing(const kza_dict *d, const void *key, int line, int col) {
    kza_buf b;
    kza_buf_init(&b);
    if (d->kind == KZA_KEY_STR)
        kza_buf_add(&b, kza_str_debug(*(const kza_str *)key));
    else if (d->kind == KZA_KEY_BOOL)
        kza_buf_add(&b, kza_bool_to_str(*(const bool *)key));
    else
        kza_buf_add(&b, kza_int_to_str(*(const int64_t *)key));
    kza_buf_add_cstr(&b, KZA_MSG_DICT_NO_KEY);
    kza_fail(KZA_TITLE_RUNTIME, kza_buf_finish(&b).ptr, line, col);
}

/* `с[кілт]`: where the value is; an error if the key is not there. */
static void *kza_dict_get(kza_dict *d, const void *key, int line, int col) {
    int64_t e = kza_dict_find(d, key);
    if (e < 0) kza_dict_missing(d, key, line, col);
    return d->values + d->vsize * (size_t)e;
}

/* `с.алу(кілт, әдепкі)` */
static void *kza_dict_get_or(kza_dict *d, const void *key, void *fallback) {
    int64_t e = kza_dict_find(d, key);
    return e < 0 ? fallback : d->values + d->vsize * (size_t)e;
}

/* `с.жой(кілт)`: takes the value out into `out`. */
static void kza_dict_remove(kza_dict *d, const void *key, void *out, int line, int col) {
    int64_t e = kza_dict_find(d, key);
    if (e < 0) kza_dict_missing(d, key, line, col);
    memcpy(out, d->values + d->vsize * (size_t)e, d->vsize);
    memmove(d->keys + d->ksize * (size_t)e, d->keys + d->ksize * (size_t)(e + 1),
            d->ksize * (size_t)(d->len - e - 1));
    memmove(d->values + d->vsize * (size_t)e, d->values + d->vsize * (size_t)(e + 1),
            d->vsize * (size_t)(d->len - e - 1));
    d->len--;
    kza_dict_rehash(d);
}

/* `с.кілттер()` (values = 0) and `с.мәндер()` (values = 1): new lists, in order. */
static kza_list *kza_dict_list(kza_dict *d, int values) {
    size_t size = values ? d->vsize : d->ksize;
    kza_list *l = kza_list_new(size, d->len);
    memcpy(l->data, values ? d->values : d->keys, size * (size_t)d->len);
    l->len = d->len;
    return l;
}

/* -------------------------------------------------------- standard library */

/* Each function follows the rule in src/stdlib.rs or src/interpreter.rs. */

static KZA_NORETURN void kza_range_error(int64_t start, int64_t end, int64_t len, int line,
                                         int col) {
    char message[256];
    snprintf(message, sizeof message, "%" PRId64 "..%" PRId64 "%s%" PRId64 ")", start, end,
             KZA_MSG_RANGE_BOUNDS, len);
    kza_fail(KZA_TITLE_RUNTIME, message, line, col);
}

/* Numbers */

static int64_t kza_pow_int(int64_t base, int64_t exponent, int line, int col) {
    int64_t result = 1;
    if (exponent < 0) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_NEG_EXP, line, col);
    if (base == 0) return exponent == 0 ? 1 : 0;
    if (base == 1) return 1;
    if (base == -1) return exponent % 2 == 0 ? 1 : -1;
    /* |base| >= 2 overflows within 64 steps, so the loop is short. */
    while (exponent-- > 0) result = kza_mul_int(result, base, line, col);
    return result;
}

static int64_t kza_abs_int(int64_t a, int line, int col) {
    return a < 0 ? kza_neg_int(a, line, col) : a;
}

static double kza_min_float(double a, double b) {
    return (b < a || a != a) ? b : a;
}

static double kza_max_float(double a, double b) {
    return (b > a || a != a) ? b : a;
}

/* `дөңгелекте`: halves away from zero. Where the result does not fit it equals the
 * argument (large floats have no fraction), so the error reads as for a float to integer
 * conversion. */
static int64_t kza_round(double x, int line, int col) {
    return kza_float_to_int(round(x), line, col);
}

/* Random numbers: SplitMix64, as in src/stdlib.rs. */

static uint64_t kza_rng_state;

static uint64_t kza_rng_next(void) {
    uint64_t z;
    kza_rng_state += UINT64_C(0x9E3779B97F4A7C15);
    z = kza_rng_state;
    z = (z ^ (z >> 30)) * UINT64_C(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)) * UINT64_C(0x94D049BB133111EB);
    return z ^ (z >> 31);
}

static int64_t kza_random(int64_t a, int64_t b, int line, int col) {
    uint64_t span, r;
    if (a > b) {
        char message[256];
        snprintf(message, sizeof message, "%s(%" PRId64 ", %" PRId64 "%s", KZA_NAME_RANDOM, a, b,
                 KZA_MSG_RANDOM);
        kza_fail(KZA_TITLE_RUNTIME, message, line, col);
    }
    span = (uint64_t)b - (uint64_t)a + 1; /* 0: every 64-bit number */
    r = kza_rng_next();
    return (int64_t)((uint64_t)a + (span ? r % span : r));
}

/* Time */

/* `уақыт()`: milliseconds since 1970-01-01 UTC. */
static int64_t kza_time_ms(void) {
#ifdef _WIN32
    FILETIME ft;
    ULARGE_INTEGER t;
    /* Precise: GetSystemTimeAsFileTime moves in steps of about 15.6 ms. */
    GetSystemTimePreciseAsFileTime(&ft);
    t.LowPart = ft.dwLowDateTime;
    t.HighPart = ft.dwHighDateTime;
    return (int64_t)((t.QuadPart - UINT64_C(116444736000000000)) / 10000);
#else
    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    return (int64_t)ts.tv_sec * 1000 + (int64_t)ts.tv_nsec / 1000000;
#endif
}

/* KZA_SEED=<digits> repeats the same numbers; otherwise the time and the stack's address. */
static void kza_rng_seed(void) {
    const char *seed = getenv("KZA_SEED"), *p;
    uint64_t value = 0;
    int ok = seed != NULL && *seed != '\0';
    for (p = seed; ok && *p; p++) {
        uint64_t digit = (uint64_t)(*p - '0');
        if (*p < '0' || *p > '9' || value > (UINT64_MAX - digit) / 10)
            ok = 0;
        else
            value = value * 10 + digit;
    }
    if (!ok) value = (uint64_t)kza_time_ms() * UINT64_C(1000003) ^ (uint64_t)(uintptr_t)&value;
    kza_rng_state = value;
}

/* Milliseconds spent in `күт`: the stand-in microphone's clock (0.10, media::sound::slept). */
static uint64_t kza_slept_ms;

/* `күт(мс)` */
static void kza_sleep_ms(int64_t ms) {
    fflush(stdout);
    if (ms <= 0) return;
    kza_slept_ms += (uint64_t)ms;
#ifdef _WIN32
    {
        /* Sleep wakes on the system tick, sometimes before the time is up: sleep again
         * until the clock that `uaqyt` reads has moved on by `ms`. */
        int64_t now = kza_time_ms();
        int64_t end = ms > INT64_MAX - now ? INT64_MAX : now + ms;
        while (now < end) {
            int64_t left = end - now;
            Sleep(left > 0x7FFFFFFF ? 0x7FFFFFFF : (DWORD)left);
            now = kza_time_ms();
        }
    }
#else
    {
        struct timespec ts;
        ts.tv_sec = (time_t)(ms / 1000);
        ts.tv_nsec = (long)(ms % 1000) * 1000000L;
        while (nanosleep(&ts, &ts) != 0) {
        }
    }
#endif
}

/* Files: names are UTF-8 on every system. */

#ifdef _WIN32
static wchar_t *kza_wide_path(kza_str path) {
    int n = MultiByteToWideChar(CP_UTF8, 0, path.ptr, (int)path.len, NULL, 0);
    wchar_t *wide = (wchar_t *)malloc(((size_t)n + 1) * sizeof(wchar_t));
    if (!wide) kza_out_of_memory();
    MultiByteToWideChar(CP_UTF8, 0, path.ptr, (int)path.len, wide, n);
    wide[n] = 0;
    return wide;
}
#endif

/* NULL when the file cannot be opened. An empty name, or one with a NUL byte in it, never
 * opens (as in Rust). */
static FILE *kza_fopen(kza_str path, const char *mode) {
    FILE *f;
    if (path.len == 0 || memchr(path.ptr, 0, (size_t)path.len)) {
        errno = path.len == 0 ? ENOENT : EINVAL; /* as Rust's errors: not found, other */
        return NULL;
    }
#ifdef _WIN32
    {
        wchar_t *wide = kza_wide_path(path), wide_mode[4];
        size_t i;
        for (i = 0; mode[i] && i < 3; i++) wide_mode[i] = (wchar_t)mode[i];
        wide_mode[i] = 0;
        f = _wfopen(wide, wide_mode);
        free(wide);
    }
#else
    f = fopen(kza_str_c(path), mode);
#endif
    return f;
}

/* Whether the bytes are valid UTF-8 (as Rust's `String::from_utf8` checks). */
static int kza_valid_utf8(const unsigned char *s, size_t n) {
    size_t i = 0;
    while (i < n) {
        unsigned char c = s[i];
        size_t len, k;
        uint32_t cp, min;
        if (c < 0x80) {
            i++;
            continue;
        }
        if (c >= 0xC2 && c <= 0xDF) {
            len = 2, cp = c & 0x1F, min = 0x80;
        } else if (c >= 0xE0 && c <= 0xEF) {
            len = 3, cp = c & 0x0F, min = 0x800;
        } else if (c >= 0xF0 && c <= 0xF4) {
            len = 4, cp = c & 0x07, min = 0x10000;
        } else {
            return 0;
        }
        if (i + len > n) return 0;
        for (k = 1; k < len; k++) {
            if ((s[i + k] & 0xC0) != 0x80) return 0;
            cp = (cp << 6) | (s[i + k] & 0x3F);
        }
        if (cp < min || cp > 0x10FFFF || (cp >= 0xD800 && cp <= 0xDFFF)) return 0;
        i += len;
    }
    return 1;
}

/* ------------------------------------------------------------ files and folders (src/files.rs) */

enum { KZA_FILE_NOT_FOUND = 1, KZA_FILE_NO_PERMISSION, KZA_FILE_OTHER };

/* files::Fail from errno (Rust's ErrorKind: NotFound, PermissionDenied, the rest). */
static int kza_file_fail(int e) {
    if (e == ENOENT) return KZA_FILE_NOT_FOUND;
    if (e == EACCES || e == EPERM) return KZA_FILE_NO_PERMISSION;
    return KZA_FILE_OTHER;
}

#ifdef _WIN32
static int kza_file_fail_win(DWORD e) {
    if (e == ERROR_FILE_NOT_FOUND || e == ERROR_PATH_NOT_FOUND) return KZA_FILE_NOT_FOUND;
    if (e == ERROR_ACCESS_DENIED) return KZA_FILE_NO_PERMISSION;
    return KZA_FILE_OTHER;
}
#endif

/* files::explain */
static KZA_NORETURN void kza_file_error(kza_str path, int fail, const char *not_found, const char *otherwise,
                                        int line, int col) {
    kza_parse_error(path,
                    fail == KZA_FILE_NOT_FOUND       ? not_found
                    : fail == KZA_FILE_NO_PERMISSION ? KZA_MSG_FILE_NO_PERMISSION
                                                     : otherwise,
                    line, col);
}

/* `файл_оқы` */
static kza_str kza_read_file(kza_str path, int line, int col) {
    FILE *f = kza_fopen(path, "rb");
    kza_buf b;
    char chunk[4096];
    size_t n;
    int failed;
    if (!f) kza_file_error(path, kza_file_fail(errno), KZA_MSG_FILE_NOT_FOUND, KZA_MSG_FILE_READ, line, col);
    kza_buf_init(&b);
    while ((n = fread(chunk, 1, sizeof chunk, f)) > 0) kza_buf_add_bytes(&b, chunk, n);
    failed = ferror(f); /* a directory, for one */
    fclose(f);
    if (failed) kza_parse_error(path, KZA_MSG_FILE_READ, line, col);
    if (!kza_valid_utf8((const unsigned char *)b.data, b.len))
        kza_parse_error(path, KZA_MSG_FILE_UTF8, line, col);
    return kza_buf_finish(&b);
}

/* `файл_жаз` (replaces the file) and `файл_қос` (adds to its end). */
static void kza_write_file(kza_str path, kza_str text, int append, int line, int col) {
    FILE *f = kza_fopen(path, append ? "ab" : "wb");
    int ok = f != NULL;
    if (!f) kza_file_error(path, kza_file_fail(errno), KZA_MSG_FILE_NO_FOLDER, KZA_MSG_FILE_WRITE, line, col);
    if (ok && text.len > 0) ok = fwrite(text.ptr, 1, (size_t)text.len, f) == (size_t)text.len;
    if (f && fclose(f) != 0) ok = 0;
    if (!ok) kza_parse_error(path, KZA_MSG_FILE_WRITE, line, col);
}

/* `файл_бар_ма`: a file or directory of that name exists. */
static bool kza_file_exists(kza_str path) {
    if (path.len == 0 || memchr(path.ptr, 0, (size_t)path.len)) return false;
#ifdef _WIN32
    {
        struct _stat64 st;
        wchar_t *wide = kza_wide_path(path);
        int r = _wstat64(wide, &st);
        free(wide);
        return r == 0;
    }
#else
    {
        struct stat st;
        return stat(kza_str_c(path), &st) == 0;
    }
#endif
}

/* A path the system takes: NULL for an empty one or one with a NUL byte (which Rust refuses
 * too). Free it. */
#ifdef _WIN32
static wchar_t *kza_sys_path(kza_str path) {
    if (path.len == 0 || memchr(path.ptr, 0, (size_t)path.len)) return NULL;
    return kza_wide_path(path);
}
#else
static char *kza_sys_path(kza_str path) {
    char *c;
    if (path.len == 0 || memchr(path.ptr, 0, (size_t)path.len)) return NULL;
    c = (char *)malloc((size_t)path.len + 1);
    if (!c) kza_out_of_memory();
    memcpy(c, path.ptr, (size_t)path.len);
    c[path.len] = '\0';
    return c;
}
#endif

/* `бума_ма` (`here`: the name itself, a link not followed). */
static bool kza_dir_check(kza_str path, int here) {
#ifdef _WIN32
    wchar_t *p = kza_sys_path(path);
    DWORD a;
    (void)here;
    if (!p) return false;
    a = GetFileAttributesW(p);
    free(p);
    return a != INVALID_FILE_ATTRIBUTES && (a & FILE_ATTRIBUTE_DIRECTORY);
#else
    char *p = kza_sys_path(path);
    struct stat st;
    int r;
    if (!p) return false;
    r = here ? lstat(p, &st) : stat(p, &st);
    free(p);
    return r == 0 && S_ISDIR(st.st_mode);
#endif
}

static bool kza_is_dir(kza_str path) {
    return kza_dir_check(path, 0);
}

/* The name itself exists (a link too). */
static bool kza_exists_here(kza_str path) {
#ifdef _WIN32
    wchar_t *p = kza_sys_path(path);
    DWORD a;
    if (!p) return false;
    a = GetFileAttributesW(p);
    free(p);
    return a != INVALID_FILE_ATTRIBUTES;
#else
    char *p = kza_sys_path(path);
    struct stat st;
    int r;
    if (!p) return false;
    r = lstat(p, &st);
    free(p);
    return r == 0;
#endif
}

/* One folder; 0, or why not. */
static int kza_mkdir_one(kza_str path) {
#ifdef _WIN32
    wchar_t *p = kza_sys_path(path);
    int fail = 0;
    if (!p) return KZA_FILE_OTHER;
    if (!CreateDirectoryW(p, NULL)) fail = kza_file_fail_win(GetLastError());
    free(p);
    return fail;
#else
    char *p = kza_sys_path(path);
    int fail = 0;
    if (!p) return KZA_FILE_OTHER;
    if (mkdir(p, 0777) != 0) fail = kza_file_fail(errno);
    free(p);
    return fail;
#endif
}

static int kza_is_separator(char c) {
#ifdef _WIN32
    return c == '/' || c == '\\';
#else
    return c == '/';
#endif
}

/* `бума_жаса`: the folder and those above it (as Rust's create_dir_all). */
static void kza_make_dir(kza_str path, int line, int col) {
    int64_t i;
    if (path.len == 0) return;
    if (memchr(path.ptr, 0, (size_t)path.len)) kza_parse_error(path, KZA_MSG_FILE_CANNOT_CREATE, line, col);
    for (i = 1; i <= path.len; i++) {
        kza_str prefix;
        int fail;
        if (i < path.len && !kza_is_separator(path.ptr[i])) continue;
        prefix = kza_str_lit(path.ptr, i);
        if (kza_is_dir(prefix)) continue;
        fail = kza_mkdir_one(prefix);
        if (fail && !kza_is_dir(prefix))
            kza_file_error(path, fail, KZA_MSG_FILE_CANNOT_CREATE, KZA_MSG_FILE_CANNOT_CREATE, line, col);
    }
}

static int kza_names_order(const void *a, const void *b) {
    return kza_str_cmp(*(const kza_str *)a, *(const kza_str *)b);
}

/* The names in a folder (UTF-8 ones; not `.` and `..`) into `l`: 0, or why not. */
static int kza_read_names(kza_str path, kza_list *l) {
#ifdef _WIN32
    kza_buf b;
    wchar_t *pattern;
    WIN32_FIND_DATAW found;
    HANDLE h;
    if (path.len == 0 || memchr(path.ptr, 0, (size_t)path.len)) return path.len == 0 ? KZA_FILE_NOT_FOUND : KZA_FILE_OTHER;
    kza_buf_init(&b);
    kza_buf_add(&b, path);
    if (!kza_is_separator(path.ptr[path.len - 1])) kza_buf_add_cstr(&b, "\\");
    kza_buf_add_cstr(&b, "*");
    pattern = kza_wide_path(kza_buf_finish(&b));
    h = FindFirstFileW(pattern, &found);
    free(pattern);
    if (h == INVALID_HANDLE_VALUE) return kza_file_fail_win(GetLastError());
    do {
        int n;
        char *name;
        if (wcscmp(found.cFileName, L".") == 0 || wcscmp(found.cFileName, L"..") == 0) continue;
        n = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, found.cFileName, -1, NULL, 0, NULL, NULL);
        if (n <= 0) continue; /* not Unicode: left out, as in Rust */
        name = kza_alloc_text((size_t)n);
        WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, found.cFileName, -1, name, n, NULL, NULL);
        KZA_PUSH(l, kza_str, kza_str_lit(name, (int64_t)n - 1));
    } while (FindNextFileW(h, &found));
    FindClose(h);
    return 0;
#else
    char *p = kza_sys_path(path);
    DIR *d;
    struct dirent *e;
    if (!p) return path.len == 0 ? KZA_FILE_NOT_FOUND : KZA_FILE_OTHER;
    d = opendir(p);
    free(p);
    if (!d) return kza_file_fail(errno);
    while ((e = readdir(d)) != NULL) {
        size_t n = strlen(e->d_name);
        char *name;
        if (strcmp(e->d_name, ".") == 0 || strcmp(e->d_name, "..") == 0) continue;
        if (!kza_valid_utf8((const unsigned char *)e->d_name, n)) continue;
        name = kza_alloc_text(n + 1);
        memcpy(name, e->d_name, n + 1);
        KZA_PUSH(l, kza_str, kza_str_lit(name, (int64_t)n));
    }
    closedir(d);
    return 0;
#endif
}

/* `бума_тізімі`: in order (by code point). */
static kza_list *kza_list_dir(kza_str path, int line, int col) {
    kza_list *l;
    int fail;
    if (kza_file_exists(path) && !kza_is_dir(path)) kza_parse_error(path, KZA_MSG_FILE_NOT_A_FOLDER, line, col);
    l = kza_list_new(sizeof(kza_str), 8);
    fail = kza_read_names(path, l);
    if (fail) kza_file_error(path, fail, KZA_MSG_FILE_NOT_FOUND, KZA_MSG_FILE_CANNOT_LIST, line, col);
    if (l->len > 1) qsort(l->data, (size_t)l->len, l->size, kza_names_order);
    return l;
}

/* `файл_жой`: a file, or an empty folder. */
static void kza_remove_file(kza_str path, int line, int col) {
    int fail = 0;
    if (!kza_exists_here(path)) kza_parse_error(path, KZA_MSG_FILE_NOT_FOUND, line, col);
    if (kza_dir_check(path, 1)) {
        kza_list *names = kza_list_new(sizeof(kza_str), 8);
        fail = kza_read_names(path, names);
        if (fail) kza_file_error(path, fail, KZA_MSG_FILE_NOT_FOUND, KZA_MSG_FILE_CANNOT_DELETE, line, col);
        if (names->len > 0) kza_parse_error(path, KZA_MSG_FILE_NOT_EMPTY, line, col);
#ifdef _WIN32
        {
            wchar_t *p = kza_sys_path(path);
            if (!RemoveDirectoryW(p)) fail = kza_file_fail_win(GetLastError());
            free(p);
        }
#else
        {
            char *p = kza_sys_path(path);
            if (rmdir(p) != 0) fail = kza_file_fail(errno);
            free(p);
        }
#endif
    } else {
#ifdef _WIN32
        wchar_t *p = kza_sys_path(path);
        if (!DeleteFileW(p)) fail = kza_file_fail_win(GetLastError());
        free(p);
#else
        char *p = kza_sys_path(path);
        if (unlink(p) != 0) fail = kza_file_fail(errno);
        free(p);
#endif
    }
    if (fail) kza_file_error(path, fail, KZA_MSG_FILE_NOT_FOUND, KZA_MSG_FILE_CANNOT_DELETE, line, col);
}

/* `файл_атын_өзгерт`: a file there is replaced (as Rust's fs::rename). */
static void kza_rename_file(kza_str from, kza_str to, int line, int col) {
    int fail = 0;
    if (!kza_exists_here(from)) kza_parse_error(from, KZA_MSG_FILE_NOT_FOUND, line, col);
#ifdef _WIN32
    {
        wchar_t *a = kza_sys_path(from), *b = kza_sys_path(to);
        if (!b) fail = to.len == 0 ? KZA_FILE_NOT_FOUND : KZA_FILE_OTHER;
        else if (!MoveFileExW(a, b, MOVEFILE_REPLACE_EXISTING)) fail = kza_file_fail_win(GetLastError());
        free(a);
        free(b);
    }
#else
    {
        char *a = kza_sys_path(from), *b = kza_sys_path(to);
        if (!b) fail = to.len == 0 ? KZA_FILE_NOT_FOUND : KZA_FILE_OTHER;
        else if (rename(a, b) != 0) fail = kza_file_fail(errno);
        free(a);
        free(b);
    }
#endif
    if (fail == KZA_FILE_NOT_FOUND) kza_parse_error(to, KZA_MSG_FILE_NO_FOLDER, line, col);
    if (fail) kza_file_error(from, fail, KZA_MSG_FILE_NOT_FOUND, KZA_MSG_FILE_CANNOT_RENAME, line, col);
}

/* `файл_өлшемі`: in bytes. */
static int64_t kza_file_size(kza_str path, int line, int col) {
    int fail = 0;
    int64_t size = 0;
    if (kza_is_dir(path)) kza_parse_error(path, KZA_MSG_FILE_NOT_A_FILE, line, col);
#ifdef _WIN32
    {
        wchar_t *p = kza_sys_path(path);
        WIN32_FILE_ATTRIBUTE_DATA data;
        if (!p) fail = path.len == 0 ? KZA_FILE_NOT_FOUND : KZA_FILE_OTHER;
        else if (!GetFileAttributesExW(p, GetFileExInfoStandard, &data)) fail = kza_file_fail_win(GetLastError());
        else size = (int64_t)(((uint64_t)data.nFileSizeHigh << 32) | data.nFileSizeLow);
        free(p);
    }
#else
    {
        char *p = kza_sys_path(path);
        struct stat st;
        if (!p) fail = path.len == 0 ? KZA_FILE_NOT_FOUND : KZA_FILE_OTHER;
        else if (stat(p, &st) != 0) fail = kza_file_fail(errno);
        else size = (int64_t)st.st_size;
        free(p);
    }
#endif
    if (fail) kza_file_error(path, fail, KZA_MSG_FILE_NOT_FOUND, KZA_MSG_FILE_NOT_FOUND, line, col);
    return size;
}

/* `жол_біріктір(а, б)`: files::join */
static kza_str kza_join_path(kza_str a, kza_str b) {
    kza_buf r;
    if (a.len == 0) return b;
    kza_buf_init(&r);
    kza_buf_add(&r, a);
#ifdef _WIN32
    if (!kza_is_separator(a.ptr[a.len - 1])) kza_buf_add_cstr(&r, "\\");
#else
    if (a.ptr[a.len - 1] != '/') kza_buf_add_cstr(&r, "/");
#endif
    kza_buf_add(&r, b);
    return kza_buf_finish(&r);
}

/* An environment variable as UTF-8 text, or NULL when unset or empty. */
static const char *kza_env_text(const char *name) {
#ifdef _WIN32
    wchar_t wide_name[64], *value;
    int i, n;
    char *text;
    for (i = 0; name[i] && i < 63; i++) wide_name[i] = (wchar_t)(unsigned char)name[i];
    wide_name[i] = 0;
    value = _wgetenv(wide_name);
    if (!value || !value[0]) return NULL;
    n = WideCharToMultiByte(CP_UTF8, 0, value, -1, NULL, 0, NULL, NULL);
    text = kza_alloc_text((size_t)n);
    WideCharToMultiByte(CP_UTF8, 0, value, -1, text, n, NULL, NULL);
    return text;
#else
    const char *value = getenv(name);
    return value && value[0] ? value : NULL;
#endif
}

/* `деректер_бумасы(атауы)`: files::data_dir */
static kza_str kza_data_dir(kza_str name, int line, int col) {
    const char *home;
    kza_str base, path;
    int64_t i;
    int bad = name.len == 0 || (name.len == 1 && name.ptr[0] == '.') ||
              (name.len == 2 && name.ptr[0] == '.' && name.ptr[1] == '.');
    for (i = 0; i < name.len; i++)
        if (name.ptr[i] == '/' || name.ptr[i] == '\\' || name.ptr[i] == ':' || name.ptr[i] == 0) bad = 1;
    if (bad) kza_parse_error(name, KZA_MSG_FILE_BAD_NAME, line, col);
    if ((home = kza_env_text("KZA_DATA_HOME")) != NULL) {
        base = kza_str_lit(home, (int64_t)strlen(home));
    } else {
#if defined(_WIN32)
        home = kza_env_text("APPDATA");
        if (!home) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_FILE_NO_HOME, line, col);
        base = kza_str_lit(home, (int64_t)strlen(home));
#elif defined(__APPLE__)
        home = kza_env_text("HOME");
        if (!home) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_FILE_NO_HOME, line, col);
        base = kza_join_path(kza_str_lit(home, (int64_t)strlen(home)), kza_str_lit("Library/Application Support", 27));
#else
        home = kza_env_text("XDG_DATA_HOME");
        if (home && home[0] == '/') {
            base = kza_str_lit(home, (int64_t)strlen(home));
        } else {
            home = kza_env_text("HOME");
            if (!home) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_FILE_NO_HOME, line, col);
            base = kza_join_path(kza_str_lit(home, (int64_t)strlen(home)), kza_str_lit(".local/share", 12));
        }
#endif
    }
    path = kza_join_path(base, name);
    kza_make_dir(path, line, col);
    return path;
}

/* `бағдарлама_бумасы()`: the executable's folder. */
static kza_str kza_program_dir(void) {
    char *path = NULL;
    int64_t i;
#if defined(_WIN32)
    wchar_t wide[32768];
    DWORD n = GetModuleFileNameW(NULL, wide, 32768);
    if (n > 0 && n < 32768) {
        int len = WideCharToMultiByte(CP_UTF8, 0, wide, (int)n, NULL, 0, NULL, NULL);
        path = kza_alloc_text((size_t)len + 1);
        WideCharToMultiByte(CP_UTF8, 0, wide, (int)n, path, len, NULL, NULL);
        path[len] = '\0';
    }
#elif defined(__APPLE__)
    uint32_t size = 0;
    _NSGetExecutablePath(NULL, &size);
    path = kza_alloc_text((size_t)size + 1);
    if (_NSGetExecutablePath(path, &size) != 0) path = NULL;
#elif defined(__linux__)
    char buf[4096];
    ssize_t n = readlink("/proc/self/exe", buf, sizeof buf - 1);
    if (n > 0) {
        path = kza_alloc_text((size_t)n + 1);
        memcpy(path, buf, (size_t)n);
        path[n] = '\0';
    }
#endif
    if (!path) return kza_str_lit(".", 1);
    for (i = (int64_t)strlen(path) - 1; i >= 0; i--)
        if (kza_is_separator(path[i])) return kza_str_lit(path, i > 0 ? i : 1);
    return kza_str_lit(".", 1);
}

/* Strings */

/* The byte offset of the first `part` in `s` at or after `from`, or -1. */
static int64_t kza_find_bytes(kza_str s, kza_str part, int64_t from) {
    int64_t i;
    if (part.len == 0) return from;
    for (i = from; i + part.len <= s.len; i++) {
        if (s.ptr[i] == part.ptr[0] && memcmp(s.ptr + i, part.ptr, (size_t)part.len) == 0)
            return i;
    }
    return -1;
}

static bool kza_str_contains(kza_str s, kza_str part) {
    return kza_find_bytes(s, part, 0) >= 0;
}

static bool kza_str_starts(kza_str s, kza_str part) {
    return part.len <= s.len && (part.len == 0 || memcmp(s.ptr, part.ptr, (size_t)part.len) == 0);
}

static bool kza_str_ends(kza_str s, kza_str part) {
    return part.len <= s.len &&
           (part.len == 0 || memcmp(s.ptr + s.len - part.len, part.ptr, (size_t)part.len) == 0);
}

/* `м.орны(бөлік)`: in characters, or -1. */
static int64_t kza_str_find(kza_str s, kza_str part) {
    int64_t byte = kza_find_bytes(s, part, 0);
    return byte < 0 ? -1 : kza_str_char_count(kza_str_lit(s.ptr, byte));
}

/* `м.бөл(бөлгіш)`; an empty separator gives the characters. */
static kza_list *kza_str_split(kza_str s, kza_str separator) {
    kza_list *l = kza_list_new(sizeof(kza_str), 4);
    int64_t start = 0, at;
    if (separator.len == 0) {
        while (start < s.len) {
            int64_t n = kza_utf8_len((unsigned char)s.ptr[start]);
            KZA_PUSH(l, kza_str, kza_str_lit(s.ptr + start, n));
            start += n;
        }
        return l;
    }
    while ((at = kza_find_bytes(s, separator, start)) >= 0) {
        KZA_PUSH(l, kza_str, kza_str_lit(s.ptr + start, at - start));
        start = at + separator.len;
    }
    KZA_PUSH(l, kza_str, kza_str_lit(s.ptr + start, s.len - start));
    return l;
}

/* `м.бөл()`: the words between whitespace. */
static kza_list *kza_str_split_whitespace(kza_str s) {
    kza_list *l = kza_list_new(sizeof(kza_str), 4);
    const unsigned char *p = (const unsigned char *)s.ptr;
    int64_t i = 0, start = -1;
    while (i < s.len) {
        int64_t n = kza_utf8_len(p[i]);
        int space = kza_is_space(kza_decode(p + i, n));
        if (space && start >= 0) {
            KZA_PUSH(l, kza_str, kza_str_lit(s.ptr + start, i - start));
            start = -1;
        } else if (!space && start < 0) {
            start = i;
        }
        i += n;
    }
    if (start >= 0) KZA_PUSH(l, kza_str, kza_str_lit(s.ptr + start, s.len - start));
    return l;
}

/* `м.ауыстыр(ескі, жаңа)`; an empty `ескі` changes nothing. */
static kza_str kza_str_replace(kza_str s, kza_str old, kza_str replacement) {
    kza_buf b;
    int64_t start = 0, at;
    if (old.len == 0) return s;
    kza_buf_init(&b);
    while ((at = kza_find_bytes(s, old, start)) >= 0) {
        kza_buf_add_bytes(&b, s.ptr + start, (size_t)(at - start));
        kza_buf_add(&b, replacement);
        start = at + old.len;
    }
    kza_buf_add_bytes(&b, s.ptr + start, (size_t)(s.len - start));
    return kza_buf_finish(&b);
}

/* Letter case, as `upper_char` and `lower_char` in src/stdlib.rs. */
static uint32_t kza_upper_char(uint32_t u) {
    if (u >= 0x61 && u <= 0x7A) return u - 32;
    if (u >= 0xE0 && u <= 0xFE && u != 0xF7) return u - 32;
    if (u == 0xFF) return 0x178;
    if (u == 0x131) return 0x49;
    if (u == 0x17F) return 0x53;
    if (((u >= 0x101 && u <= 0x137) || (u >= 0x14B && u <= 0x177)) && u % 2 == 1) return u - 1;
    if (((u >= 0x13A && u <= 0x148) || (u >= 0x17A && u <= 0x17E)) && u % 2 == 0) return u - 1;
    if (u >= 0x430 && u <= 0x44F) return u - 32;
    if (u >= 0x450 && u <= 0x45F) return u - 80;
    if (((u >= 0x461 && u <= 0x481) || (u >= 0x48B && u <= 0x4BF) || (u >= 0x4D1 && u <= 0x52F)) &&
        u % 2 == 1)
        return u - 1;
    if (u >= 0x4C2 && u <= 0x4CE && u % 2 == 0) return u - 1;
    if (u == 0x4CF) return 0x4C0;
    return u;
}

static uint32_t kza_lower_char(uint32_t u) {
    if (u >= 0x41 && u <= 0x5A) return u + 32;
    if (u >= 0xC0 && u <= 0xDE && u != 0xD7) return u + 32;
    if (u == 0x178) return 0xFF;
    if (u == 0x130) return 0x69;
    if (((u >= 0x100 && u <= 0x136) || (u >= 0x14A && u <= 0x176)) && u % 2 == 0) return u + 1;
    if (((u >= 0x139 && u <= 0x147) || (u >= 0x179 && u <= 0x17D)) && u % 2 == 1) return u + 1;
    if (u >= 0x410 && u <= 0x42F) return u + 32;
    if (u >= 0x400 && u <= 0x40F) return u + 80;
    if (((u >= 0x460 && u <= 0x480) || (u >= 0x48A && u <= 0x4BE) || (u >= 0x4D0 && u <= 0x52E)) &&
        u % 2 == 0)
        return u + 1;
    if (u >= 0x4C1 && u <= 0x4CD && u % 2 == 1) return u + 1;
    if (u == 0x4C0) return 0x4CF;
    return u;
}

static int kza_encode_utf8(uint32_t c, char *out) {
    if (c < 0x80) {
        out[0] = (char)c;
        return 1;
    }
    if (c < 0x800) {
        out[0] = (char)(0xC0 | (c >> 6));
        out[1] = (char)(0x80 | (c & 0x3F));
        return 2;
    }
    if (c < 0x10000) {
        out[0] = (char)(0xE0 | (c >> 12));
        out[1] = (char)(0x80 | ((c >> 6) & 0x3F));
        out[2] = (char)(0x80 | (c & 0x3F));
        return 3;
    }
    out[0] = (char)(0xF0 | (c >> 18));
    out[1] = (char)(0x80 | ((c >> 12) & 0x3F));
    out[2] = (char)(0x80 | ((c >> 6) & 0x3F));
    out[3] = (char)(0x80 | (c & 0x3F));
    return 4;
}

/* `бас_әріп` (upper = 1) and `кіші_әріп` (upper = 0). */
static kza_str kza_str_case(kza_str s, int upper) {
    kza_buf b;
    int64_t i = 0;
    kza_buf_init(&b);
    while (i < s.len) {
        int64_t n = kza_utf8_len((unsigned char)s.ptr[i]);
        uint32_t c, mapped;
        char encoded[4];
        if (i + n > s.len) n = s.len - i;
        c = kza_decode((const unsigned char *)s.ptr + i, n);
        mapped = upper ? kza_upper_char(c) : kza_lower_char(c);
        if (mapped == c)
            kza_buf_add_bytes(&b, s.ptr + i, (size_t)n);
        else
            kza_buf_add_bytes(&b, encoded, (size_t)kza_encode_utf8(mapped, encoded));
        i += n;
    }
    return kza_buf_finish(&b);
}

/* `м.кесінді(басы, соңы)`: characters `басы` up to `соңы` (not included). */
static kza_str kza_str_slice(kza_str s, int64_t start, int64_t end, int line, int col) {
    int64_t count = kza_str_char_count(s), i, from = 0, to;
    if (start < 0 || end < start || end > count) kza_range_error(start, end, count, line, col);
    for (i = 0; i < start; i++) from += kza_utf8_len((unsigned char)s.ptr[from]);
    to = from;
    for (i = start; i < end; i++) to += kza_utf8_len((unsigned char)s.ptr[to]);
    return kza_str_lit(s.ptr + from, to - from);
}

/* Lists */

/* `т.жой(i)`: takes the element out into `out`. */
static void kza_list_remove(kza_list *l, int64_t index, void *out, int line, int col) {
    char *at = (char *)kza_list_at(l, index, line, col);
    memcpy(out, at, l->size);
    memmove(at, at + l->size, l->size * (size_t)(l->len - index - 1));
    l->len--;
}

/* `т.кірістір(i, x)`: 0 <= i <= length. */
static void kza_list_insert(kza_list *l, int64_t index, const void *elem, int line, int col) {
    char *at;
    if (index < 0 || index > l->len) kza_index_error(index, l->len, line, col);
    kza_list_push(l, elem); /* makes room; the elements then move along */
    at = l->data + l->size * (size_t)index;
    memmove(at + l->size, at, l->size * (size_t)(l->len - 1 - index));
    memcpy(at, elem, l->size);
}

static void kza_list_reverse(kza_list *l) {
    int64_t i, j;
    size_t k;
    for (i = 0, j = l->len - 1; i < j; i++, j--) {
        char *a = l->data + l->size * (size_t)i, *b = l->data + l->size * (size_t)j;
        for (k = 0; k < l->size; k++) {
            char t = a[k];
            a[k] = b[k];
            b[k] = t;
        }
    }
}

static kza_list *kza_list_slice(kza_list *l, int64_t start, int64_t end, int line, int col) {
    kza_list *r;
    if (start < 0 || end < start || end > l->len) kza_range_error(start, end, l->len, line, col);
    r = kza_list_new(l->size, end - start);
    memcpy(r->data, l->data + l->size * (size_t)start, l->size * (size_t)(end - start));
    r->len = end - start;
    return r;
}

static int kza_cmp_int(const void *a, const void *b) {
    int64_t x = *(const int64_t *)a, y = *(const int64_t *)b;
    return (x > y) - (x < y);
}

/* IEEE 754 total order, like Rust's `f64::total_cmp`, except that every NaN is one value,
 * after all numbers: the sign of a NaN depends on the processor and the C compiler. */
static int64_t kza_float_order_key(double d) {
    uint64_t bits;
    if (d != d) return INT64_MAX;
    memcpy(&bits, &d, sizeof bits);
    if (bits >> 63) bits ^= UINT64_C(0x7FFFFFFFFFFFFFFF);
    return (int64_t)bits;
}

static int kza_cmp_float(const void *a, const void *b) {
    int64_t x = kza_float_order_key(*(const double *)a);
    int64_t y = kza_float_order_key(*(const double *)b);
    return (x > y) - (x < y);
}

static int kza_cmp_str(const void *a, const void *b) {
    return kza_str_cmp(*(const kza_str *)a, *(const kza_str *)b);
}

static void kza_list_sort(kza_list *l, int (*cmp)(const void *, const void *)) {
    if (l->len > 1) qsort(l->data, (size_t)l->len, l->size, cmp);
}

/* `тізім<мәтін>.біріктір(бөлгіш)` */
static kza_str kza_list_join(kza_list *l, kza_str separator) {
    kza_buf b;
    int64_t i;
    kza_buf_init(&b);
    for (i = 0; i < l->len; i++) {
        if (i > 0) kza_buf_add(&b, separator);
        kza_buf_add(&b, ((kza_str *)l->data)[i]);
    }
    return kza_buf_finish(&b);
}

/* ------------------------------------------------------------------- input */

#ifdef _WIN32
static int kza_stdin_console; /* standard input is a console window, not a file or pipe */

/*
 * Reads one line typed in the console. The console gives UTF-16 (any language, whatever the
 * console's code page), which becomes UTF-8 here. Returns 0 at the end of input (Ctrl+Z).
 */
static int kza_console_read_line(kza_buf *b) {
    HANDLE in = GetStdHandle(STD_INPUT_HANDLE);
    wchar_t chunk[256], *line = NULL;
    size_t len = 0, cap = 0;
    int bytes;
    for (;;) {
        DWORD n = 0;
        if (!ReadConsoleW(in, chunk, (DWORD)(sizeof chunk / sizeof chunk[0]), &n, NULL) || n == 0)
            break;
        if (len + n > cap) {
            cap = (len + n) * 2;
            line = (wchar_t *)realloc(line, cap * sizeof(wchar_t));
            if (!line) kza_out_of_memory();
        }
        memcpy(line + len, chunk, n * sizeof(wchar_t));
        len += n;
        if (chunk[n - 1] == L'\n') break;
    }
    if (len == 0 || line[0] == 0x1A /* Ctrl+Z */) {
        free(line);
        return 0;
    }
    while (len > 0 && (line[len - 1] == L'\n' || line[len - 1] == L'\r')) len--;
    bytes = len ? WideCharToMultiByte(CP_UTF8, 0, line, (int)len, NULL, 0, NULL, NULL) : 0;
    if (bytes > 0) {
        char *text = kza_alloc_text((size_t)bytes);
        WideCharToMultiByte(CP_UTF8, 0, line, (int)len, text, bytes, NULL, NULL);
        kza_buf_add_bytes(b, text, (size_t)bytes);
    }
    free(line);
    return 1;
}
#endif

/* `оқы`: one line from standard input without its line ending ("" at end of input). */
static kza_str kza_read_line(void) {
    kza_buf b;
    int c;
    fflush(stdout);
    kza_buf_init(&b);
#ifdef _WIN32
    if (kza_stdin_console) {
        kza_console_read_line(&b);
        return kza_buf_finish(&b);
    }
#endif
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

/* ------------------------------------------------------------- caught errors */

/* `байқа { ... } ұста (қате) { ... }` (try / catch).
 * The generated code puts a kza_try on the stack and calls setjmp. An error (kza_fail)
 * inside then jumps back to it with the message, instead of ending the program; the calls
 * that were running are over, so the depth is restored. */
typedef struct kza_try {
    jmp_buf jump;
    struct kza_try *outer;
    int depth;
} kza_try;

/* The message of the error just caught (read at once by the handler). */
static kza_str kza_caught;

static void kza_try_enter(kza_try *t) {
    t->outer = (kza_try *)kza_tries;
    t->depth = kza_depth;
    kza_tries = t;
}

static void kza_try_leave(kza_try *t) {
    kza_tries = t->outer;
}

KZA_NORETURN static void kza_jump(const char *message) {
    kza_try *t = (kza_try *)kza_tries;
    kza_tries = t->outer;
    kza_depth = t->depth;
    kza_caught = kza_str_copy(message, strlen(message));
    longjmp(t->jump, 1);
}

/* `лақтыр хабар;` */
static KZA_NORETURN void kza_throw(kza_str message, int line, int col) {
    kza_fail(KZA_TITLE_RUNTIME, kza_str_c(message), line, col);
}

/* --------------------------------------------------------------- lifecycle */

#ifdef _WIN32
static UINT kza_console_cp;   /* the console's code page before the program changed it */
static int kza_own_console;   /* the console window is this program's alone */

static int kza_is_console(DWORD which) {
    HANDLE handle = GetStdHandle(which);
    DWORD mode;
    return handle != NULL && handle != INVALID_HANDLE_VALUE && GetConsoleMode(handle, &mode);
}

/*
 * At exit, even after an error. A program started from Explorer (double-click) got a console
 * window of its own, which closes with it: wait for Enter so that its output and errors can
 * be read. Then give the console its code page back.
 */
static void kza_at_exit(void) {
    fflush(stdout);
    fflush(stderr);
    if (kza_own_console) {
        HANDLE in = GetStdHandle(STD_INPUT_HANDLE);
        wchar_t chunk[64];
        DWORD n = 0;
        fputs("\n", stdout);
        fputs(KZA_MSG_PRESS_ENTER, stdout);
        fflush(stdout);
        while (ReadConsoleW(in, chunk, 64, &n, NULL) && n > 0 && chunk[n - 1] != L'\n') {
        }
    }
    if (kza_console_cp) SetConsoleOutputCP(kza_console_cp);
}
#endif

static void kza_init(void) {
    static char buffer[1 << 16];
#ifdef _WIN32
    HANDLE handle;
    DWORD mode, processes[2];
#ifdef KZA_UI
    /* A window program (GUI subsystem) started from a terminal: its output goes there. Output
     * that is redirected (a file, a pipe) already has its handles. */
    if (GetStdHandle(STD_OUTPUT_HANDLE) == NULL && AttachConsole((DWORD)-1 /* ATTACH_PARENT_PROCESS */)) {
        freopen("CONOUT$", "w", stdout);
        freopen("CONOUT$", "w", stderr);
        freopen("CONIN$", "r", stdin);
    }
#endif
    /* Write "\n" as is (like the interpreter) and show UTF-8 text correctly in the console. */
    _setmode(_fileno(stdout), _O_BINARY);
    _setmode(_fileno(stderr), _O_BINARY);
    kza_console_cp = GetConsoleOutputCP();
    SetConsoleOutputCP(CP_UTF8);
    handle = GetStdHandle(STD_ERROR_HANDLE);
    if (handle != INVALID_HANDLE_VALUE && GetConsoleMode(handle, &mode))
        SetConsoleMode(handle, mode | 0x0004 /* ENABLE_VIRTUAL_TERMINAL_PROCESSING */);
    kza_stdin_console = kza_is_console(STD_INPUT_HANDLE);
    /* Started from a terminal, the console also has the shell; started from Explorer, only us. */
    kza_own_console = kza_stdin_console && kza_is_console(STD_OUTPUT_HANDLE) &&
                      GetConsoleProcessList(processes, 2) == 1;
    atexit(kza_at_exit);
#endif
    kza_rng_seed();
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
