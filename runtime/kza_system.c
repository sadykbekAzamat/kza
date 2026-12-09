/* The system (0.9), the same as src/system.rs. */
/* `батарея_деңгейі()`, `қуатқа_қосулы_ма()`, `желі_бар_ма()`, `жүйе_нұсқасы()`, `жүйе_тілі()`, */
/* `компьютер_аты()`, `пайдаланушы_аты()`, `экран_ені()`, `экран_биіктігі()`, `процессор_саны()`, */
/* `жад_көлемі()`, `бос_орын(жол)` */
/* KZA_SYSTEM=<file>: lines "<name> = <value>" answer instead of the system (tests): read once,
 * kept in malloc'd memory, the last line of a name counts.
 * - power: macOS `pmset -g batt`; Windows GetSystemPowerStatus; Linux /sys/class/power_supply
 *   (the first battery by its folder's name);
 * - network: getifaddrs (Windows GetAdaptersAddresses, found with GetProcAddress): an
 *   interface up and running, not loopback, with an IPv4 or a global IPv6 address;
 * - version: kern.osproductversion; RtlGetVersion; /etc/os-release;
 * - language: the preferred languages (CoreFoundation, dlopen); GetUserDefaultLocaleName;
 *   LC_ALL, LC_MESSAGES, LANG;
 * - names: gethostname (without ".local"), getpwuid; GetComputerNameExW, GetUserNameW;
 * - the screen in points: CGDisplayBounds (CoreGraphics, dlopen); GetSystemMetrics over
 *   GetDpiForSystem; the X11 root window over Xft.dpi (Linux, and macOS with KZA_UI_X11=1);
 * - processors, memory, free space: sysconf, hw.memsize, statfs / statvfs;
 *   GetActiveProcessorCount, GlobalMemoryStatusEx, GetDiskFreeSpaceExW.
 * Comes after kza_runtime.c; the generator puts the names (kza_sys_facts) and messages before. */

#ifndef _WIN32
#include <dirent.h>
#include <fcntl.h>
#include <ifaddrs.h>
#include <net/if.h>
#include <netinet/in.h>
#include <pwd.h>
#include <sys/socket.h>
#include <sys/wait.h>
#endif
#ifdef __APPLE__
#include <dlfcn.h>
#include <sys/mount.h>
#include <sys/sysctl.h>
#elif !defined(_WIN32)
#include <sys/statvfs.h>
#endif

static struct {
    int loaded;
    char *text; /* the file, its lines cut at their ends */
    size_t len;
} kza_sys_fakes;

static int kza_sys_space(char c) {
    return c == ' ' || c == '\t' || c == '\r' || c == '\n' || c == '\v' || c == '\f';
}

/* A piece of text without the spaces around it. */
static void kza_sys_trim(const char **s, size_t *n) {
    while (*n > 0 && kza_sys_space((*s)[0])) (*s)++, (*n)--;
    while (*n > 0 && kza_sys_space((*s)[*n - 1])) (*n)--;
}

/* One line: its name and value (trimmed); 0 for an empty one, -1 for a bad one. */
static int kza_sys_fake_line(const char *s, size_t n, const char **name, size_t *name_len,
                             const char **value, size_t *value_len) {
    const char *hash = (const char *)memchr(s, '#', n), *eq;
    size_t i, known = 0;
    if (hash) n = (size_t)(hash - s);
    kza_sys_trim(&s, &n);
    if (n == 0) return 0;
    eq = (const char *)memchr(s, '=', n);
    if (!eq) return -1;
    *name = s;
    *name_len = (size_t)(eq - s);
    kza_sys_trim(name, name_len);
    *value = eq + 1;
    *value_len = n - (size_t)(eq - s) - 1;
    kza_sys_trim(value, value_len);
    for (i = 0; i < sizeof kza_sys_facts / sizeof kza_sys_facts[0]; i++)
        if (strlen(kza_sys_facts[i]) == *name_len && memcmp(kza_sys_facts[i], *name, *name_len) == 0) known = 1;
    return known ? 1 : -1;
}

/* What KZA_SYSTEM says `name` answers: 1 and the value, or 0. A file that cannot be read, or a
 * bad line, is an error. */
static int kza_sys_fake(const char *name, kza_str *out, int line, int col) {
    const char *path = getenv("KZA_SYSTEM");
    size_t at = 0, number = 0, wanted = strlen(name);
    int found = 0;
    if (!path || !path[0]) return 0;
    if (!kza_sys_fakes.loaded) {
        FILE *f = fopen(path, "rb");
        size_t cap = 0, n;
        if (!f) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_SYS_NO_FAKES, line, col);
        do {
            if (kza_sys_fakes.len == cap) {
                cap = cap ? cap * 2 : 4096;
                kza_sys_fakes.text = (char *)realloc(kza_sys_fakes.text, cap);
                if (!kza_sys_fakes.text) kza_out_of_memory();
            }
            n = fread(kza_sys_fakes.text + kza_sys_fakes.len, 1, cap - kza_sys_fakes.len, f);
            kza_sys_fakes.len += n;
        } while (n > 0);
        fclose(f);
        kza_sys_fakes.loaded = 1;
    }
    while (at < kza_sys_fakes.len || (at == 0 && kza_sys_fakes.len == 0)) {
        const char *s = kza_sys_fakes.text + at, *end, *n_ptr, *v_ptr;
        size_t len, n_len, v_len;
        int kind;
        if (kza_sys_fakes.len == 0) break;
        end = (const char *)memchr(s, '\n', kza_sys_fakes.len - at);
        len = end ? (size_t)(end - s) : kza_sys_fakes.len - at;
        number++;
        kind = kza_sys_fake_line(s, len, &n_ptr, &n_len, &v_ptr, &v_len);
        if (kind < 0) {
            char message[256];
            snprintf(message, sizeof message, "KZA_SYSTEM %lu: %s", (unsigned long)number, KZA_MSG_SYS_BAD_FAKE);
            kza_fail(KZA_TITLE_RUNTIME, message, line, col);
        }
        if (kind > 0 && n_len == wanted && memcmp(n_ptr, name, wanted) == 0) {
            *out = kza_str_copy(v_ptr, v_len);
            found = 1;
        }
        at += len + 1;
    }
    return found;
}

/* `KZA_SYSTEM: <name> — <what>`. */
static KZA_NORETURN void kza_sys_bad_value(const char *name, const char *what, int line, int col) {
    char message[512];
    snprintf(message, sizeof message, "KZA_SYSTEM: %s \342\200\224 %s", name, what); /* — */
    kza_fail(KZA_TITLE_RUNTIME, message, line, col);
}

static int kza_sys_fake_int(const char *name, int64_t *out, int line, int col) {
    kza_str v;
    char *text, *end;
    long long n;
    if (!kza_sys_fake(name, &v, line, col)) return 0;
    text = kza_str_c(v);
    errno = 0;
    n = strtoll(text, &end, 10);
    if (v.len == 0 || *end || errno || kza_sys_space(text[0])) kza_sys_bad_value(name, KZA_MSG_SYS_NOT_INT, line, col);
    *out = (int64_t)n;
    return 1;
}

static int kza_sys_fake_bool(const char *name, bool *out, int line, int col) {
    kza_str v;
    if (!kza_sys_fake(name, &v, line, col)) return 0;
    if (v.len == (int64_t)strlen(KZA_WORD_TRUE) && memcmp(v.ptr, KZA_WORD_TRUE, (size_t)v.len) == 0) *out = true;
    else if (v.len == (int64_t)strlen(KZA_WORD_FALSE) && memcmp(v.ptr, KZA_WORD_FALSE, (size_t)v.len) == 0) *out = false;
    else kza_sys_bad_value(name, KZA_MSG_SYS_NOT_BOOL, line, col);
    return 1;
}

/* system::language_tag: "kk_KZ.UTF-8" gives "kk-KZ"; C, POSIX and nothing give "". */
static kza_str kza_sys_language_tag(const char *locale) {
    const char *s = locale;
    size_t n = strcspn(locale, ".@"), i;
    char *tag;
    kza_sys_trim(&s, &n);
    if (n == 0 || (n == 1 && s[0] == 'C') || (n == 5 && memcmp(s, "POSIX", 5) == 0)) return kza_str_lit("", 0);
    tag = kza_alloc_text(n + 1);
    for (i = 0; i < n; i++) tag[i] = s[i] == '_' ? '-' : s[i];
    return kza_str_lit(tag, (int64_t)n);
}

/* system::host_name: without the spaces around it and mDNS's ".local". */
static kza_str kza_sys_host_name(const char *name, size_t n) {
    kza_sys_trim(&name, &n);
    if (n >= 6 && memcmp(name + n - 6, ".local", 6) == 0) n -= 6;
    return kza_str_copy(name, n);
}

#ifdef _WIN32
/* Wide text as UTF-8, in the collector's memory. */
static kza_str kza_sys_utf8(const wchar_t *wide) {
    int n = WideCharToMultiByte(CP_UTF8, 0, wide, -1, NULL, 0, NULL, NULL);
    char *text;
    if (n <= 1) return kza_str_lit("", 0);
    text = kza_alloc_text((size_t)n);
    WideCharToMultiByte(CP_UTF8, 0, wide, -1, text, n, NULL, NULL);
    return kza_str_lit(text, (int64_t)n - 1);
}
#else

/* ui::x11::screen_size: the X11 screen in points (its pixels over Xft.dpi's scale), asked on a
 * connection of its own that ends at once; 0 x 0 without a server. */
static void kza_sys_x11_screen(int64_t *w, int64_t *h) {
    const char *display = getenv("DISPLAY");
    char number[32];
    unsigned char *s, request[24], m[32];
    int screen = 0, fd;
    size_t size = 0, sent = 0;
    uint32_t root = 0;
    unsigned width = 0, height = 0;
    double scale = 1.0;
    *w = *h = 0;
    if (!display || !display[0]) return;
    fd = kza_x11_connect(display, number, sizeof number, &screen);
    if (fd < 0) return;
#ifdef SO_NOSIGPIPE
    {
        int one = 1;
        setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof one);
    }
#endif
    s = kza_x11_hello(fd, number, &size);
    if (!s || !kza_x11_screen(s, size, screen, &root, &width, &height)) {
        free(s);
        close(fd);
        return;
    }
    free(s);
    /* GetProperty(root, RESOURCE_MANAGER, STRING): the resources, with Xft.dpi. */
    memset(request, 0, sizeof request);
    request[0] = 20;
    kza_x11_w16(request, 2, 6);
    kza_x11_w32(request, 4, root);
    kza_x11_w32(request, 8, 23);
    kza_x11_w32(request, 12, 31);
    kza_x11_w32(request, 20, 100000);
    while (sent < sizeof request) {
        ssize_t r = send(fd, request + sent, sizeof request - sent, KZA_X11_SEND);
        if (r < 0 && errno == EINTR) continue;
        if (r <= 0) break;
        sent += (size_t)r;
    }
    while (sent == sizeof request && kza_x11_read_exact(fd, m, 32)) {
        if (m[0] == 0) break; /* an error: no resources */
        if (m[0] == 1) {
            size_t extra = (size_t)kza_x11_u32(m + 4) * 4, len = kza_x11_u32(m + 16);
            unsigned char *rest = (unsigned char *)malloc(extra + 1);
            if (!rest) abort();
            if (kza_x11_read_exact(fd, rest, extra)) scale = kza_x11_dpi_scale((const char *)rest, len < extra ? len : extra);
            free(rest);
            break;
        }
        /* an event */
    }
    close(fd);
    *w = (int64_t)round(width / scale);
    *h = (int64_t)round(height / scale);
}

/* sysconf(_SC_NPROCESSORS_ONLN) */
static int64_t kza_sys_cpus(void) {
    return (int64_t)sysconf(_SC_NPROCESSORS_ONLN);
}

/* getpwuid(getuid())'s name, else USER, LOGNAME. */
static kza_str kza_sys_user(void) {
    struct passwd *entry = getpwuid(getuid());
    const char *v;
    if (entry && entry->pw_name && entry->pw_name[0]) return kza_str_copy(entry->pw_name, strlen(entry->pw_name));
    v = getenv("USER");
    if (!v || !v[0]) v = getenv("LOGNAME");
    return v && v[0] ? kza_str_copy(v, strlen(v)) : kza_str_lit("", 0);
}

static kza_str kza_sys_computer(void) {
    char name[256];
    memset(name, 0, sizeof name);
    if (gethostname(name, sizeof name - 1) != 0) return kza_str_lit("", 0);
    return kza_str_copy(name, strlen(name));
}
#endif

/* ---------------------------------------------------------------- macOS */

#if defined(__APPLE__)
/* `pmset -g batt`: its output (malloc'd), or NULL. */
static char *kza_sys_pmset(void) {
    int fds[2], status = 0;
    pid_t pid;
    char *out = NULL;
    size_t len = 0, cap = 0;
    ssize_t n;
    if (pipe(fds) != 0) return NULL;
    fflush(stdout);
    pid = fork();
    if (pid < 0) {
        close(fds[0]);
        close(fds[1]);
        return NULL;
    }
    if (pid == 0) {
        int null_fd = open("/dev/null", O_RDWR);
        dup2(fds[1], 1);
        if (null_fd >= 0) {
            dup2(null_fd, 0);
            dup2(null_fd, 2);
        }
        close(fds[0]);
        close(fds[1]);
        execl("/usr/bin/pmset", "pmset", "-g", "batt", (char *)NULL);
        _exit(127);
    }
    close(fds[1]);
    for (;;) {
        if (len + 1024 > cap) {
            cap = cap ? cap * 2 : 4096;
            out = (char *)realloc(out, cap);
            if (!out) kza_out_of_memory();
        }
        n = read(fds[0], out + len, cap - len - 1);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) break;
        len += (size_t)n;
    }
    close(fds[0]);
    while (waitpid(pid, &status, 0) < 0 && errno == EINTR) {
    }
    if (out) out[len] = 0;
    return out;
}

/* system::pmset_battery */
static void kza_sys_power(int64_t *level, bool *mains) {
    char *out = kza_sys_pmset(), *line;
    *level = -1;
    *mains = true;
    if (!out) return;
    *mains = strstr(out, "'Battery Power'") == NULL;
    line = strstr(out, "InternalBattery");
    if (line) {
        char *percent = strchr(line, '%'), *eol = strchr(line, '\n');
        if (percent && (!eol || percent < eol)) {
            char *d = percent;
            while (d > line && d[-1] >= '0' && d[-1] <= '9') d--;
            if (d < percent) *level = strtoll(d, NULL, 10);
        }
    }
    free(out);
}

static kza_str kza_sys_os_version(void) {
    char version[64];
    size_t len = sizeof version;
    kza_buf b;
    kza_buf_init(&b);
    kza_buf_add_cstr(&b, "macOS");
    if (sysctlbyname("kern.osproductversion", version, &len, NULL, 0) == 0 && len > 0 && version[0]) {
        version[sizeof version - 1] = 0;
        kza_buf_add_cstr(&b, " ");
        kza_buf_add_cstr(&b, version);
    }
    return kza_buf_finish(&b);
}

/* The first of the user's preferred languages (CoreFoundation). */
static kza_str kza_sys_language(void) {
    void *cf = dlopen("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation", RTLD_NOW);
    const void *(*copy)(void);
    long (*count)(const void *);
    const void *(*at)(const void *, long);
    unsigned char (*to_c)(const void *, char *, long, unsigned);
    void (*release)(const void *);
    const void *languages;
    char tag[64];
    kza_str out = kza_str_lit("", 0);
    if (!cf) return out;
    copy = (const void *(*)(void))dlsym(cf, "CFLocaleCopyPreferredLanguages");
    count = (long (*)(const void *))dlsym(cf, "CFArrayGetCount");
    at = (const void *(*)(const void *, long))dlsym(cf, "CFArrayGetValueAtIndex");
    to_c = (unsigned char (*)(const void *, char *, long, unsigned))dlsym(cf, "CFStringGetCString");
    release = (void (*)(const void *))dlsym(cf, "CFRelease");
    if (!copy || !count || !at || !to_c || !release) return out;
    languages = copy();
    if (!languages) return out;
    if (count(languages) > 0 && to_c(at(languages, 0), tag, sizeof tag, 0x08000100u)) out = kza_sys_language_tag(tag);
    release(languages);
    return out;
}

/* The main display's bounds in points (CoreGraphics); over X11 with KZA_UI_X11=1. */
static void kza_sys_screen(int64_t *w, int64_t *h) {
    typedef struct {
        double x, y, width, height;
    } kza_cg_rect;
    void *cg;
    unsigned (*main_display)(void);
    kza_cg_rect (*bounds)(unsigned);
    kza_cg_rect r;
    if (kza_x11_wanted()) {
        kza_sys_x11_screen(w, h);
        return;
    }
    *w = *h = 0;
    cg = dlopen("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics", RTLD_NOW);
    if (!cg) return;
    main_display = (unsigned (*)(void))dlsym(cg, "CGMainDisplayID");
    bounds = (kza_cg_rect(*)(unsigned))dlsym(cg, "CGDisplayBounds");
    if (!main_display || !bounds) return;
    r = bounds(main_display());
    *w = (int64_t)round(r.width);
    *h = (int64_t)round(r.height);
}

static int kza_sys_memory(uint64_t *bytes) {
    size_t len = sizeof *bytes;
    *bytes = 0;
    return sysctlbyname("hw.memsize", bytes, &len, NULL, 0) == 0 && *bytes > 0;
}

/* statfs: the blocks free for the user, and their size. */
static int kza_sys_free(kza_str path, uint64_t *bytes) {
    struct statfs st;
    char *p = kza_sys_path(path);
    int ok = p && statfs(p, &st) == 0;
    free(p);
    if (ok) *bytes = (uint64_t)st.f_bavail * (uint64_t)st.f_bsize;
    return ok;
}

/* ---------------------------------------------------------------- Windows */

#elif defined(_WIN32)

/* A function of a system library, found at run time (a console program links nothing new). */
static FARPROC kza_sys_function(const wchar_t *library, const char *name) {
    HMODULE lib = LoadLibraryW(library);
    return lib ? GetProcAddress(lib, name) : NULL;
}

/* The computer's DNS host name. */
static kza_str kza_sys_computer(void) {
    WCHAR name[256];
    DWORD n = 256;
    if (!GetComputerNameExW(ComputerNameDnsHostname, name, &n)) return kza_str_lit("", 0);
    name[n < 256 ? n : 255] = 0;
    return kza_sys_utf8(name);
}

/* GetUserNameW (advapi32), else USERNAME. */
static kza_str kza_sys_user(void) {
    BOOL(WINAPI * get)(LPWSTR, LPDWORD) = (BOOL(WINAPI *)(LPWSTR, LPDWORD))(void *)kza_sys_function(L"advapi32.dll", "GetUserNameW");
    WCHAR name[257];
    DWORD n = 257;
    const wchar_t *v;
    if (get && get(name, &n) && n > 1) {
        name[256] = 0;
        return kza_sys_utf8(name);
    }
    v = _wgetenv(L"USERNAME");
    return v ? kza_sys_utf8(v) : kza_str_lit("", 0);
}

/* GetSystemMetrics (user32) in points: its pixels over the system's scale (GetDpiForSystem; 96
 * for a program unaware of it, which gets points already). */
static void kza_sys_screen(int64_t *w, int64_t *h) {
    int(WINAPI * metrics)(int) = (int(WINAPI *)(int))(void *)kza_sys_function(L"user32.dll", "GetSystemMetrics");
    UINT(WINAPI * get_dpi)(void) = (UINT(WINAPI *)(void))(void *)kza_sys_function(L"user32.dll", "GetDpiForSystem");
    UINT dpi = get_dpi ? get_dpi() : 96;
    double scale = dpi ? dpi / 96.0 : 1.0;
    int cx, cy;
    *w = *h = 0;
    if (!metrics) return;
    cx = metrics(0);
    cy = metrics(1);
    *w = (int64_t)round((cx > 0 ? cx : 0) / scale);
    *h = (int64_t)round((cy > 0 ? cy : 0) / scale);
}

static int64_t kza_sys_cpus(void) {
    return (int64_t)GetActiveProcessorCount(0xFFFF); /* ALL_PROCESSOR_GROUPS */
}

static int kza_sys_memory(uint64_t *bytes) {
    MEMORYSTATUSEX status;
    memset(&status, 0, sizeof status);
    status.dwLength = sizeof status;
    *bytes = GlobalMemoryStatusEx(&status) ? (uint64_t)status.ullTotalPhys : 0;
    return *bytes > 0;
}

/* The volume of the path (a file's too), then GetDiskFreeSpaceExW's space for the user. */
static int kza_sys_free(kza_str path, uint64_t *bytes) {
    wchar_t *p = kza_sys_path(path), volume[1024];
    ULARGE_INTEGER free_bytes;
    int ok = p && GetVolumePathNameW(p, volume, 1024) && GetDiskFreeSpaceExW(volume, &free_bytes, NULL, NULL);
    free(p);
    if (ok) *bytes = (uint64_t)free_bytes.QuadPart;
    return ok;
}

static void kza_sys_power(int64_t *level, bool *mains) {
    SYSTEM_POWER_STATUS s;
    int no_battery;
    *level = -1;
    *mains = true;
    if (!GetSystemPowerStatus(&s)) return;
    no_battery = s.BatteryFlag == 255 || (s.BatteryFlag & 128) || s.BatteryLifePercent == 255;
    *level = no_battery ? -1 : (s.BatteryLifePercent > 100 ? 100 : s.BatteryLifePercent);
    *mains = s.ACLineStatus == 1 || (s.ACLineStatus == 255 && no_battery);
}

static kza_str kza_sys_os_version(void) {
    struct {
        DWORD size, major, minor, build, platform;
        WCHAR service_pack[128];
    } info;
    HMODULE ntdll = GetModuleHandleW(L"ntdll.dll");
    LONG(WINAPI * get)(void *) = ntdll ? (LONG(WINAPI *)(void *))(void *)GetProcAddress(ntdll, "RtlGetVersion") : NULL;
    char text[64];
    const char *name;
    char other[32];
    memset(&info, 0, sizeof info);
    info.size = sizeof info;
    if (!get || get(&info) != 0) return kza_cstr("Windows");
    if (info.major == 10 && info.minor == 0) name = info.build >= 22000 ? "11" : "10";
    else if (info.major == 6 && info.minor == 3) name = "8.1";
    else if (info.major == 6 && info.minor == 2) name = "8";
    else if (info.major == 6 && info.minor == 1) name = "7";
    else {
        snprintf(other, sizeof other, "%lu.%lu", (unsigned long)info.major, (unsigned long)info.minor);
        name = other;
    }
    snprintf(text, sizeof text, "Windows %s (%lu)", name, (unsigned long)info.build);
    return kza_str_copy(text, strlen(text));
}

static kza_str kza_sys_language(void) {
    WCHAR name[85];
    char text[256];
    int n = GetUserDefaultLocaleName(name, 85), bytes;
    if (n <= 1) return kza_str_lit("", 0);
    bytes = WideCharToMultiByte(CP_UTF8, 0, name, n - 1, text, sizeof text, NULL, NULL);
    return bytes > 0 ? kza_str_copy(text, (size_t)bytes) : kza_str_lit("", 0);
}

/* GetAdaptersAddresses (iphlpapi, found at run time), its records read by their offsets. */
static bool kza_sys_online(void) {
    typedef ULONG(WINAPI * get_t)(ULONG, ULONG, void *, void *, ULONG *);
    HMODULE lib = LoadLibraryW(L"iphlpapi.dll");
    get_t get = lib ? (get_t)(void *)GetProcAddress(lib, "GetAdaptersAddresses") : NULL;
    ULONG size = 16 * 1024, result;
    unsigned char *buf, *adapter;
    bool found = false;
    if (!get) return false;
    buf = (unsigned char *)malloc(size);
    if (!buf) kza_out_of_memory();
    result = get(0, 0x2 | 0x4 | 0x8, NULL, buf, &size);
    if (result == 111) { /* ERROR_BUFFER_OVERFLOW */
        free(buf);
        buf = (unsigned char *)malloc(size);
        if (!buf) kza_out_of_memory();
        result = get(0, 0x2 | 0x4 | 0x8, NULL, buf, &size);
    }
    for (adapter = result == 0 ? buf : NULL; adapter && !found; adapter = *(unsigned char **)(adapter + 8)) {
        unsigned char *unicast;
        if (*(DWORD *)(adapter + 104) != 1 || *(DWORD *)(adapter + 100) == 24) continue; /* up, not loopback */
        for (unicast = *(unsigned char **)(adapter + 24); unicast && !found; unicast = *(unsigned char **)(unicast + 8)) {
            unsigned char *sa = *(unsigned char **)(unicast + 16);
            unsigned short family;
            if (!sa) continue;
            memcpy(&family, sa, 2);
            if (family == 2) found = true;
            if (family == 23 && !(sa[8] == 0xfe && (sa[9] & 0xc0) == 0x80)) found = true;
        }
    }
    free(buf);
    return found;
}

/* ---------------------------------------------------------------- Linux and other Unix */

#else

static char *kza_sys_read(const char *dir, const char *name) {
    char path[1024];
    FILE *f;
    char *text = (char *)calloc(1, 256);
    if (!text) kza_out_of_memory();
    snprintf(path, sizeof path, "%s/%s", dir, name);
    f = fopen(path, "rb");
    if (f) {
        size_t n = fread(text, 1, 255, f);
        text[n] = 0;
        fclose(f);
    }
    return text;
}

static int kza_sys_by_name(const void *a, const void *b) {
    return strcmp(*(char *const *)a, *(char *const *)b);
}

/* system::linux_battery, the supplies in the order of their names. */
static void kza_sys_power(int64_t *level, bool *mains) {
    const char *root = "/sys/class/power_supply";
    DIR *d = opendir(root);
    struct dirent *e;
    char **names = NULL;
    size_t count = 0, cap = 0, i;
    bool mains_online = false, have_battery = false, plugged = false;
    int64_t battery_level = -1;
    *level = -1;
    *mains = true;
    if (!d) return;
    while ((e = readdir(d)) != NULL) {
        char path[1024];
        if (e->d_name[0] == '.') continue;
        if (count == cap) {
            cap = cap ? cap * 2 : 8;
            names = (char **)realloc(names, cap * sizeof *names);
            if (!names) kza_out_of_memory();
        }
        snprintf(path, sizeof path, "%s/%s", root, e->d_name);
        names[count] = (char *)malloc(strlen(path) + 1);
        if (!names[count]) kza_out_of_memory();
        strcpy(names[count++], path);
    }
    closedir(d);
    /* No supplies (a server, CI): names is NULL, which glibc's qsort must not get. */
    if (count > 1) qsort(names, count, sizeof *names, kza_sys_by_name);
    for (i = 0; i < count; i++) {
        char *type = kza_sys_read(names[i], "type"), *capacity = kza_sys_read(names[i], "capacity");
        char *status = kza_sys_read(names[i], "status"), *online = kza_sys_read(names[i], "online");
        const char *t = type, *st = status, *o = online, *c = capacity;
        size_t tn = strlen(type), sn = strlen(status), on = strlen(online), cn = strlen(capacity);
        kza_sys_trim(&t, &tn);
        kza_sys_trim(&st, &sn);
        kza_sys_trim(&o, &on);
        kza_sys_trim(&c, &cn);
        if (tn == 5 && memcmp(t, "Mains", 5) == 0 && on == 1 && o[0] == '1') mains_online = true;
        if (tn == 7 && memcmp(t, "Battery", 7) == 0 && !have_battery) {
            char *end;
            long long v;
            char number[32];
            have_battery = true;
            snprintf(number, sizeof number, "%.*s", (int)(cn < 31 ? cn : 31), c);
            v = strtoll(number, &end, 10);
            battery_level = cn > 0 && !*end ? (v < 0 ? 0 : v > 100 ? 100 : v) : -1;
            plugged = (sn == 8 && memcmp(st, "Charging", 8) == 0) || (sn == 4 && memcmp(st, "Full", 4) == 0) ||
                      (sn == 12 && memcmp(st, "Not charging", 12) == 0);
        }
        free(type);
        free(capacity);
        free(status);
        free(online);
        free(names[i]);
    }
    free(names);
    if (have_battery) {
        *level = battery_level;
        *mains = mains_online || plugged;
    }
}

/* system::os_release */
static kza_str kza_sys_os_version(void) {
    FILE *f = fopen("/etc/os-release", "rb");
    char text[8192], *fields[3] = {NULL, NULL, NULL};
    static const char *const keys[3] = {"PRETTY_NAME", "NAME", "VERSION_ID"};
    size_t n, k;
    char *line, *next;
    if (!f) return kza_cstr("Linux");
    n = fread(text, 1, sizeof text - 1, f);
    fclose(f);
    text[n] = 0;
    for (line = text; line && *line; line = next) {
        char *s;
        size_t len;
        next = strchr(line, '\n');
        if (next) *next++ = 0;
        s = line;
        len = strlen(s);
        kza_sys_trim((const char **)&s, &len);
        s[len] = 0;
        for (k = 0; k < 3; k++) {
            size_t kl = strlen(keys[k]);
            if (!fields[k] && strncmp(s, keys[k], kl) == 0 && s[kl] == '=') {
                char *v = s + kl + 1;
                size_t vl = strlen(v);
                kza_sys_trim((const char **)&v, &vl);
                while (vl > 0 && (v[0] == '"' || v[0] == '\'')) v++, vl--;
                while (vl > 0 && (v[vl - 1] == '"' || v[vl - 1] == '\'')) vl--;
                v[vl] = 0;
                if (vl > 0) fields[k] = v;
            }
        }
    }
    if (fields[0]) return kza_str_copy(fields[0], strlen(fields[0]));
    if (fields[1]) {
        kza_buf b;
        kza_buf_init(&b);
        kza_buf_add_cstr(&b, fields[1]);
        if (fields[2]) {
            kza_buf_add_cstr(&b, " ");
            kza_buf_add_cstr(&b, fields[2]);
        }
        return kza_buf_finish(&b);
    }
    return kza_cstr("Linux");
}

static kza_str kza_sys_language(void) {
    static const char *const names[3] = {"LC_ALL", "LC_MESSAGES", "LANG"};
    int i;
    for (i = 0; i < 3; i++) {
        const char *v = getenv(names[i]);
        if (v && v[0]) return kza_sys_language_tag(v);
    }
    return kza_str_lit("", 0);
}

static void kza_sys_screen(int64_t *w, int64_t *h) {
    kza_sys_x11_screen(w, h);
}

/* sysconf(_SC_PHYS_PAGES) pages of sysconf(_SC_PAGESIZE) bytes. */
static int kza_sys_memory(uint64_t *bytes) {
    long pages = sysconf(_SC_PHYS_PAGES), size = sysconf(_SC_PAGESIZE);
    *bytes = pages > 0 && size > 0 ? (uint64_t)pages * (uint64_t)size : 0;
    return *bytes > 0;
}

/* statvfs: f_bavail blocks of f_frsize bytes. */
static int kza_sys_free(kza_str path, uint64_t *bytes) {
    struct statvfs st;
    char *p = kza_sys_path(path);
    int ok = p && statvfs(p, &st) == 0;
    free(p);
    if (ok) *bytes = (uint64_t)st.f_bavail * (uint64_t)st.f_frsize;
    return ok;
}
#endif

#ifndef _WIN32
/* getifaddrs: an interface up and running, not loopback, with an IPv4 or a global IPv6 address. */
static bool kza_sys_online(void) {
    struct ifaddrs *list, *i;
    bool found = false;
    if (getifaddrs(&list) != 0) return false;
    for (i = list; i && !found; i = i->ifa_next) {
        if ((i->ifa_flags & (IFF_UP | IFF_RUNNING)) != (IFF_UP | IFF_RUNNING) || (i->ifa_flags & IFF_LOOPBACK) ||
            !i->ifa_addr)
            continue;
        if (i->ifa_addr->sa_family == AF_INET) found = true;
        if (i->ifa_addr->sa_family == AF_INET6) {
            const unsigned char *a = ((const struct sockaddr_in6 *)(const void *)i->ifa_addr)->sin6_addr.s6_addr;
            if (!(a[0] == 0xfe && (a[1] & 0xc0) == 0x80)) found = true;
        }
    }
    freeifaddrs(list);
    return found;
}
#endif

/* ---------------------------------------------------------------- the built-ins */

static int64_t kza_sys_battery(int line, int col) {
    int64_t level;
    bool mains;
    if (kza_sys_fake_int(kza_sys_facts[0], &level, line, col)) return level;
    kza_sys_power(&level, &mains);
    return level;
}

static bool kza_sys_on_power(int line, int col) {
    int64_t level;
    bool mains;
    if (kza_sys_fake_bool(kza_sys_facts[1], &mains, line, col)) return mains;
    kza_sys_power(&level, &mains);
    return mains;
}

static bool kza_sys_online_now(int line, int col) {
    bool on;
    if (kza_sys_fake_bool(kza_sys_facts[2], &on, line, col)) return on;
    return kza_sys_online();
}

static kza_str kza_sys_version(int line, int col) {
    kza_str v;
    if (kza_sys_fake(kza_sys_facts[3], &v, line, col)) return v;
    return kza_sys_os_version();
}

static kza_str kza_sys_language_now(int line, int col) {
    kza_str v;
    if (kza_sys_fake(kza_sys_facts[6], &v, line, col)) return v;
    return kza_sys_language();
}

static kza_str kza_sys_computer_name(int line, int col) {
    kza_str v;
    if (kza_sys_fake(kza_sys_facts[4], &v, line, col)) return v;
    v = kza_sys_computer();
    return kza_sys_host_name(v.ptr, (size_t)v.len);
}

static kza_str kza_sys_user_name(int line, int col) {
    kza_str v;
    if (kza_sys_fake(kza_sys_facts[5], &v, line, col)) return v;
    return kza_sys_user();
}

/* `экран_ені()` (0) and `экран_биіктігі()` (1). */
static int64_t kza_sys_screen_now(int which, int line, int col) {
    int64_t v, w, h;
    if (kza_sys_fake_int(kza_sys_facts[7 + which], &v, line, col)) return v;
    kza_sys_screen(&w, &h);
    return which ? h : w;
}

static int64_t kza_sys_cpus_now(int line, int col) {
    int64_t v;
    if (kza_sys_fake_int(kza_sys_facts[9], &v, line, col)) return v;
    v = kza_sys_cpus();
    return v < 1 ? 1 : v;
}

/* MB (1 048 576 bytes); -1 when unknown. */
static int64_t kza_sys_memory_now(int line, int col) {
    int64_t v;
    uint64_t bytes;
    if (kza_sys_fake_int(kza_sys_facts[10], &v, line, col)) return v;
    return kza_sys_memory(&bytes) ? (int64_t)(bytes / 1048576u) : -1;
}

/* `бос_орын(жол)`: the path must exist; MB, -1 when unknown. */
static int64_t kza_sys_free_space_now(kza_str path, int line, int col) {
    int64_t v;
    uint64_t bytes;
    if (!kza_file_exists(path)) kza_parse_error(path, KZA_MSG_FILE_NOT_FOUND, line, col);
    if (kza_sys_fake_int(kza_sys_facts[11], &v, line, col)) return v;
    return kza_sys_free(path, &bytes) ? (int64_t)(bytes / 1048576u) : -1;
}

/* ---------------------------------------------------------------- arguments, variables, opening */

/* main's arguments, kept by main() in programs that ask for them. */
static int kza_sys_argc;
static char **kza_sys_argv;

/* `аргументтер()`: on Windows from the wide command line (any letters), else from argv. */
static kza_list *kza_sys_args(void) {
    kza_list *l = kza_list_new(sizeof(kza_str), 4);
    int i;
#ifdef _WIN32
    {
        HMODULE shell = LoadLibraryW(L"shell32.dll");
        LPWSTR *(WINAPI * split)(LPCWSTR, int *) =
            shell ? (LPWSTR * (WINAPI *)(LPCWSTR, int *))(void *)GetProcAddress(shell, "CommandLineToArgvW") : NULL;
        int n = 0;
        LPWSTR *wide = split ? split(GetCommandLineW(), &n) : NULL;
        if (wide) {
            for (i = 1; i < n; i++) KZA_PUSH(l, kza_str, kza_sys_utf8(wide[i]));
            LocalFree(wide);
            return l;
        }
    }
#endif
    for (i = 1; i < kza_sys_argc; i++) KZA_PUSH(l, kza_str, kza_str_copy(kza_sys_argv[i], strlen(kza_sys_argv[i])));
    return l;
}

/* `орта_айнымалысы(атау)`: "" when unset, or when the name cannot be one (empty, '=', NUL). */
static kza_str kza_sys_env(kza_str name) {
    if (name.len == 0 || memchr(name.ptr, '=', (size_t)name.len) || memchr(name.ptr, 0, (size_t)name.len))
        return kza_str_lit("", 0);
#ifdef _WIN32
    {
        wchar_t *wide = kza_wide_path(name), *value = _wgetenv(wide);
        free(wide);
        return value ? kza_sys_utf8(value) : kza_str_lit("", 0);
    }
#else
    {
        const char *value = getenv(kza_str_c(name));
        return value ? kza_str_copy(value, strlen(value)) : kza_str_lit("", 0);
    }
#endif
}

/* `'<target>' <what>` as a run-time error. */
static KZA_NORETURN void kza_sys_open_fail(kza_str target, const char *what, int line, int col) {
    kza_buf b;
    kza_buf_init(&b);
    kza_buf_add_cstr(&b, "'");
    kza_buf_add(&b, target);
    kza_buf_add_cstr(&b, "' ");
    kza_buf_add_cstr(&b, what);
    kza_fail(KZA_TITLE_RUNTIME, kza_buf_finish(&b).ptr, line, col);
}

/* system::openable: 1 an address, 0 a file or folder; an error otherwise. */
static int kza_sys_openable(kza_str t, int line, int col) {
    int64_t i, end = t.len, dot = -1;
    int address = 0;
    if (t.len >= 7 && (t.ptr[0] | 32) == 'h' && (t.ptr[1] | 32) == 't' && (t.ptr[2] | 32) == 't' &&
        (t.ptr[3] | 32) == 'p') {
        address = (t.len >= 7 && memcmp(t.ptr + 4, "://", 3) == 0) ||
                  (t.len >= 8 && (t.ptr[4] | 32) == 's' && memcmp(t.ptr + 5, "://", 3) == 0);
    }
    if (address) {
        for (i = 0; i < t.len; i++) {
            unsigned char c = (unsigned char)t.ptr[i];
            if (c < 0x20 || c == 0x7F || (c == 0xC2 && i + 1 < t.len && (unsigned char)t.ptr[i + 1] >= 0x80 &&
                                          (unsigned char)t.ptr[i + 1] <= 0x9F))
                kza_sys_open_fail(t, KZA_MSG_SYS_OPEN_BAD, line, col);
        }
        return 1;
    }
    if (!kza_file_exists(t)) kza_sys_open_fail(t, KZA_MSG_SYS_OPEN_BAD, line, col);
    while (end > 0 && (t.ptr[end - 1] == '/' || t.ptr[end - 1] == '\\')) end--;
    for (i = end - 1; i >= 0; i--) {
        if (t.ptr[i] == '.') {
            dot = i;
            break;
        }
    }
    if (dot > 0 && t.ptr[dot - 1] != '/' && t.ptr[dot - 1] != '\\') {
        size_t n = (size_t)(end - dot - 1), k, j;
        for (k = 0; k < sizeof kza_sys_programs / sizeof kza_sys_programs[0]; k++) {
            const char *p = kza_sys_programs[k];
            int same = strlen(p) == n;
            for (j = 0; same && j < n; j++) {
                char c = t.ptr[dot + 1 + (int64_t)j];
                if (c >= 'A' && c <= 'Z') c = (char)(c + 32);
                same = c == p[j];
            }
            if (same) kza_sys_open_fail(t, KZA_MSG_SYS_OPEN_PROGRAM, line, col);
        }
    }
    return 0;
}

#ifdef _WIN32
/* An argument for a command line, quoted as CommandLineToArgvW reads it back. */
static void kza_sys_quote(kza_buf *b, const wchar_t *arg) {
    /* built as UTF-8 here, converted at the end */
    kza_str text = kza_sys_utf8(arg);
    int64_t i, slashes = 0;
    kza_buf_add_cstr(b, "\"");
    for (i = 0; i < text.len; i++) {
        char c = text.ptr[i];
        if (c == '\\') {
            slashes++;
            continue;
        }
        if (c == '"') slashes = slashes * 2 + 1;
        while (slashes > 0) {
            kza_buf_add_bytes(b, "\\", 1);
            slashes--;
        }
        kza_buf_add_bytes(b, &c, 1);
    }
    slashes *= 2;
    while (slashes-- > 0) kza_buf_add_bytes(b, "\\", 1);
    kza_buf_add_cstr(b, "\"");
}

/* Runs `program target` and waits: whether it ended well. */
static int kza_sys_run_opener(const wchar_t *program, kza_str target) {
    kza_buf b;
    wchar_t *line, *wide_target;
    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    DWORD code = 1;
    kza_buf_init(&b);
    wide_target = kza_wide_path(target);
    kza_sys_quote(&b, program);
    kza_buf_add_cstr(&b, " ");
    kza_sys_quote(&b, wide_target);
    free(wide_target);
    line = kza_wide_path(kza_buf_finish(&b));
    memset(&si, 0, sizeof si);
    si.cb = sizeof si;
    if (!CreateProcessW(NULL, line, NULL, NULL, FALSE, CREATE_NO_WINDOW, NULL, NULL, &si, &pi)) {
        free(line);
        return 0;
    }
    free(line);
    WaitForSingleObject(pi.hProcess, INFINITE);
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    return code == 0;
}
#else
/* Runs `program target` without a shell and waits: whether it ended well. */
static int kza_sys_run_opener(const char *program, kza_str target) {
    pid_t pid;
    int status = 0;
    char *argv[3];
    argv[0] = (char *)program;
    argv[1] = kza_str_c(target);
    argv[2] = NULL;
    fflush(stdout);
    pid = fork();
    if (pid < 0) return 0;
    if (pid == 0) {
        int null_fd = open("/dev/null", O_RDWR);
        if (null_fd >= 0) {
            dup2(null_fd, 0);
            dup2(null_fd, 1);
            dup2(null_fd, 2);
        }
        execvp(program, argv);
        _exit(127);
    }
    while (waitpid(pid, &status, 0) < 0 && errno == EINTR) {
    }
    return WIFEXITED(status) && WEXITSTATUS(status) == 0;
}
#endif

/* `жүйеде_аш(адрес_не_жол)` (system::open). */
static void kza_sys_open(kza_str target, int line, int col) {
    const char *trace = getenv("KZA_UI_TRACE"), *headless = getenv("KZA_UI_HEADLESS");
    int ok;
    kza_sys_openable(target, line, col);
    if (trace && trace[0]) {
        fflush(stdout);
        fputs(KZA_WORD_SYS_OPEN, stderr);
        fwrite(target.ptr, 1, (size_t)target.len, stderr);
        fputc('\n', stderr);
    }
    if (headless && headless[0]) return;
#ifdef _WIN32
    {
        const wchar_t *program = _wgetenv(L"KZA_OPEN_PROGRAM");
        if (program && program[0]) {
            ok = kza_sys_run_opener(program, target);
        } else {
            HMODULE shell = LoadLibraryW(L"shell32.dll");
            HINSTANCE(WINAPI * execute)(HWND, LPCWSTR, LPCWSTR, LPCWSTR, LPCWSTR, INT) =
                shell ? (HINSTANCE(WINAPI *)(HWND, LPCWSTR, LPCWSTR, LPCWSTR, LPCWSTR, INT))(void *)GetProcAddress(shell, "ShellExecuteW")
                      : NULL;
            wchar_t *file = kza_wide_path(target);
            ok = execute && (INT_PTR)execute(NULL, L"open", file, NULL, NULL, 1) > 32;
            free(file);
        }
    }
#else
    {
        const char *program = getenv("KZA_OPEN_PROGRAM");
#ifdef __APPLE__
        const char *opener = "open";
#else
        const char *opener = "xdg-open";
#endif
        ok = kza_sys_run_opener(program && program[0] ? program : opener, target);
    }
#endif
    if (!ok) kza_sys_open_fail(target, KZA_MSG_SYS_OPEN_FAILED, line, col);
}
