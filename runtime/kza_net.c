/* HTTP requests for native programs, through the system's curl: the same as src/net.rs, whose
 * messages the generator puts before this file (KZA_MSG_NET_*, kza_net_failure_text). curl
 * gets everything in a config file (curl -q -K <file>) and answers in files, so nothing is
 * quoted for a shell or for CreateProcess. Only in programs that make requests. */

#ifndef _WIN32
#include <errno.h>
#include <fcntl.h>
#include <spawn.h>
#include <sys/wait.h>
#include <unistd.h>
extern char **environ;
#endif

/* The method in capitals into `out` (at least 7 bytes); 0 when it is not one of the six. */
static int kza_net_method(kza_str m, char *out) {
    static const char *const methods[] = {"GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"};
    int64_t k;
    size_t i;
    if (m.len < 3 || m.len > 6) return 0;
    for (k = 0; k < m.len; k++) {
        char c = m.ptr[k];
        out[k] = (char)(c >= 'a' && c <= 'z' ? c - 32 : c);
    }
    out[m.len] = 0;
    for (i = 0; i < sizeof methods / sizeof methods[0]; i++)
        if (strcmp(out, methods[i]) == 0) return 1;
    return 0;
}

/* `http://` or `https://` (any case), and no space or control character (as Rust's
 * char::is_control: U+0000-U+001F, U+007F-U+009F). */
static int kza_net_url_ok(kza_str url) {
    static const char *const schemes[] = {"http://", "https://"};
    int64_t i;
    int scheme = 0;
    size_t s, k;
    for (s = 0; s < 2; s++) {
        size_t n = strlen(schemes[s]);
        if ((size_t)url.len < n) continue;
        for (k = 0; k < n; k++) {
            char c = url.ptr[k];
            if ((c >= 'A' && c <= 'Z' ? c + 32 : c) != schemes[s][k]) break;
        }
        if (k == n) scheme = 1;
    }
    if (!scheme) return 0;
    for (i = 0; i < url.len; i++) {
        unsigned char c = (unsigned char)url.ptr[i];
        if (c <= 0x20 || c == 0x7F) return 0;
        if (c == 0xC2 && i + 1 < url.len && (unsigned char)url.ptr[i + 1] >= 0x80 &&
            (unsigned char)url.ptr[i + 1] <= 0x9F)
            return 0;
    }
    return 1;
}

static int kza_net_token(kza_str name) {
    int64_t i;
    if (name.len == 0) return 0;
    for (i = 0; i < name.len; i++) {
        char c = name.ptr[i];
        int alnum = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9');
        if (!alnum && !strchr("!#$%&'*+-.^_`|~", c)) return 0;
    }
    return 1;
}

static void kza_net_quote(kza_buf *b, const char *s, size_t n) {
    size_t i;
    kza_buf_add_cstr(b, "\"");
    for (i = 0; i < n; i++) {
        if (s[i] == '\\')
            kza_buf_add_cstr(b, "\\\\");
        else if (s[i] == '"')
            kza_buf_add_cstr(b, "\\\"");
        else if (s[i] == '\t')
            kza_buf_add_cstr(b, "\\t");
        else
            kza_buf_add_bytes(b, s + i, 1);
    }
    kza_buf_add_cstr(b, "\"");
}

static void kza_net_line(kza_buf *b, const char *key, const char *quoted, size_t n) {
    kza_buf_add_cstr(b, key);
    kza_buf_add_cstr(b, " = ");
    kza_net_quote(b, quoted, n);
    kza_buf_add_cstr(b, "\n");
}

static int kza_net_ieq(kza_str a, const char *b) {
    int64_t i;
    if ((size_t)a.len != strlen(b)) return 0;
    for (i = 0; i < a.len; i++) {
        char c = a.ptr[i];
        if ((c >= 'A' && c <= 'Z' ? c + 32 : c) != b[i]) return 0;
    }
    return 1;
}

/* The curl config (net::curl_config). `dir` ends with the path separator. */
static kza_str kza_net_config(const char *method, kza_str url, kza_dict *headers, kza_str body, int64_t timeout,
                              const char *dir) {
    kza_buf b;
    char number[64], path[4200];
    int head = strcmp(method, "HEAD") == 0;
    int sends = !head && (strcmp(method, "POST") == 0 || strcmp(method, "PUT") == 0 ||
                          strcmp(method, "PATCH") == 0 || body.len > 0);
    int has_type = 0;
    int64_t i;
    kza_buf_init(&b);
    kza_buf_add_cstr(&b, "silent\nshow-error\nlocation\nmax-redirs = 10\n");
    kza_buf_add_cstr(&b, "proto = \"=http,https\"\nproto-redir = \"=http,https\"\n");
    snprintf(number, sizeof number, "max-time = %lld.%03lld\n", (long long)(timeout / 1000),
             (long long)(timeout % 1000));
    kza_buf_add_cstr(&b, number);
    snprintf(number, sizeof number, "max-filesize = %llu\n", (unsigned long long)KZA_NET_MAX_BODY);
    kza_buf_add_cstr(&b, number);
    kza_net_line(&b, "user-agent", KZA_NET_USER_AGENT, strlen(KZA_NET_USER_AGENT));
    kza_net_line(&b, "url", url.ptr, (size_t)url.len);
    if (head) /* curl's own; the headers it also writes to "output" are not the body */
        kza_buf_add_cstr(&b, "head\n");
    else if (strcmp(method, sends ? "POST" : "GET") != 0)
        kza_net_line(&b, "request", method, strlen(method));
    for (i = 0; i < headers->len; i++) {
        kza_str name = ((kza_str *)headers->keys)[i], value = ((kza_str *)headers->values)[i];
        kza_buf line;
        kza_str text;
        has_type |= kza_net_ieq(name, "content-type");
        kza_buf_init(&line);
        kza_buf_add(&line, name);
        kza_buf_add_cstr(&line, ": ");
        kza_buf_add(&line, value);
        text = kza_buf_finish(&line);
        kza_net_line(&b, "header", text.ptr, (size_t)text.len);
    }
    if (sends) {
        if (!has_type) kza_net_line(&b, "header", "Content-Type: text/plain; charset=utf-8", 39);
        snprintf(path, sizeof path, "@%sbody", dir);
        kza_net_line(&b, "data-binary", path, strlen(path));
    }
    snprintf(path, sizeof path, "%sheaders", dir);
    kza_net_line(&b, "dump-header", path, strlen(path));
    snprintf(path, sizeof path, "%soutput", dir);
    kza_net_line(&b, "output", path, strlen(path));
    snprintf(path, sizeof path, "%serrors", dir);
    kza_net_line(&b, "stderr", path, strlen(path));
    return kza_buf_finish(&b);
}

/* The final response's status and header lines from curl's header dump (net::parse_headers);
 * 0 when there is none. */
static int kza_net_parse_headers(kza_str dump, int64_t *status, kza_str *lines) {
    const char *s = dump.ptr, *end = dump.ptr + dump.len, *p, *line_end;
    int64_t i, start = 0, value = 0;
    int digits = 0, negative = 0;
    kza_buf b;
    for (i = dump.len - 6; i >= 0; i--) {
        if (s[i] == '\n' && memcmp(s + i + 1, "HTTP/", 5) == 0) {
            start = i + 1;
            break;
        }
    }
    if (dump.len - start < 5 || memcmp(s + start, "HTTP/", 5) != 0) return 0;
    /* the status: the second word of the first line */
    p = s + start;
    line_end = memchr(p, '\n', (size_t)(end - p));
    if (!line_end) line_end = end;
    while (line_end > p && line_end[-1] == '\r') line_end--;
    while (p < line_end && *p != ' ') p++;
    if (p == line_end) return 0;
    p++;
    if (p < line_end && (*p == '+' || *p == '-')) negative = *p++ == '-';
    for (; p < line_end && *p != ' '; p++) {
        if (*p < '0' || *p > '9' || value > (INT64_MAX - 9) / 10) return 0;
        value = value * 10 + (*p - '0');
        digits++;
    }
    if (!digits) return 0;
    *status = negative ? -value : value;
    /* the header lines, up to the empty one */
    kza_buf_init(&b);
    p = memchr(s + start, '\n', (size_t)(end - (s + start)));
    p = p ? p + 1 : end;
    while (p < end) {
        const char *e = memchr(p, '\n', (size_t)(end - p)), *stop;
        if (!e) e = end;
        stop = e;
        while (stop > p && stop[-1] == '\r') stop--;
        if (stop == p) break;
        kza_buf_add_bytes(&b, p, (size_t)(stop - p));
        kza_buf_add_cstr(&b, "\n");
        p = e < end ? e + 1 : end;
    }
    *lines = kza_buf_finish(&b);
    return 1;
}

/* A file's contents (empty if it cannot be read); `text`: as net::text (in a line that is
 * not UTF-8, bytes above 127 become '?'). */
static kza_str kza_net_read(const char *path, int text) {
    FILE *f = kza_fopen(kza_cstr(path), "rb");
    kza_buf b;
    char chunk[4096];
    size_t n;
    kza_str s;
    int64_t i;
    kza_buf_init(&b);
    if (f) {
        while ((n = fread(chunk, 1, sizeof chunk, f)) > 0) kza_buf_add_bytes(&b, chunk, n);
        fclose(f);
    }
    s = kza_buf_finish(&b);
    if (text && !kza_valid_utf8((const unsigned char *)s.ptr, (size_t)s.len)) {
        char *copy = (char *)kza_alloc_text((size_t)s.len + 1);
        int64_t start = 0;
        memcpy(copy, s.ptr, (size_t)s.len);
        copy[s.len] = 0;
        while (start < s.len) {
            const char *nl = memchr(s.ptr + start, '\n', (size_t)(s.len - start));
            int64_t end = nl ? (int64_t)(nl - s.ptr) + 1 : s.len;
            if (!kza_valid_utf8((const unsigned char *)s.ptr + start, (size_t)(end - start)))
                for (i = start; i < end; i++)
                    if ((unsigned char)copy[i] >= 0x80) copy[i] = '?';
            start = end;
        }
        s.ptr = copy;
    }
    return s;
}

static int kza_net_write(const char *path, kza_str text) {
    FILE *f = kza_fopen(kza_cstr(path), "wb");
    int ok = f != NULL;
    if (ok && text.len > 0) ok = fwrite(text.ptr, 1, (size_t)text.len, f) == (size_t)text.len;
    if (f && fclose(f) != 0) ok = 0;
    return ok;
}

/* The message for curl's exit code (net::failure). */
static const char *kza_net_failure(int code, const char *dir) {
    const char *known = code == 127 ? KZA_MSG_NET_NO_CURL : kza_net_failure_text(code);
    char path[4200], number[32];
    kza_str errors;
    int64_t a = 0, z;
    kza_buf b;
    if (known) return known;
    snprintf(path, sizeof path, "%serrors", dir);
    errors = kza_net_read(path, 1);
    z = errors.len;
    while (a < z && strchr(" \t\n\f\r", errors.ptr[a])) a++;
    while (z > a && strchr(" \t\n\f\r", errors.ptr[z - 1])) z--;
    while (z - a >= 6 && memcmp(errors.ptr + a, "curl: ", 6) == 0) a += 6;
    kza_buf_init(&b);
    kza_buf_add_cstr(&b, KZA_MSG_NET_FAILED);
    snprintf(number, sizeof number, "%d: ", code);
    kza_buf_add_cstr(&b, number);
    kza_buf_add_bytes(&b, errors.ptr + a, (size_t)(z - a));
    kza_buf_add_cstr(&b, ")");
    return kza_buf_finish(&b).ptr;
}

/* ------------------------------------------------------------ the request's directory */

static void kza_net_cleanup(const char *dir) {
    static const char *const names[] = {"config", "body", "headers", "output", "errors"};
    char path[4200];
    size_t i;
    for (i = 0; i < sizeof names / sizeof names[0]; i++) {
        snprintf(path, sizeof path, "%s%s", dir, names[i]);
#ifdef _WIN32
        {
            wchar_t *wide = kza_wide_path(kza_cstr(path));
            DeleteFileW(wide);
            free(wide);
        }
#else
        unlink(path);
#endif
    }
    snprintf(path, sizeof path, "%s", dir);
    path[strlen(path) - 1] = 0; /* without the separator */
#ifdef _WIN32
    {
        wchar_t *wide = kza_wide_path(kza_cstr(path));
        RemoveDirectoryW(wide);
        free(wide);
    }
#else
    rmdir(path);
#endif
}

#ifdef _WIN32
/* A new directory in the temporary directory, as curl is given it (the short, ASCII form:
 * curl.exe reads file names in the system's code page), with a separator at the end. */
static int kza_net_mkdir(char *out, size_t cap) {
    static unsigned counter;
    wchar_t base[MAX_PATH + 1], path[MAX_PATH + 64], shortened[MAX_PATH + 64];
    DWORD n = GetTempPathW(MAX_PATH + 1, base);
    int tries;
    if (n == 0 || n > MAX_PATH) return 0;
    for (tries = 0; tries < 100; tries++) {
        DWORD len;
        _snwprintf(path, MAX_PATH + 64, L"%lskza-net-%lu-%u", base, (unsigned long)GetCurrentProcessId(), counter++);
        path[MAX_PATH + 63] = 0;
        if (!CreateDirectoryW(path, NULL)) continue;
        len = GetShortPathNameW(path, shortened, MAX_PATH + 64);
        if (len == 0 || len >= MAX_PATH + 64) wcscpy(shortened, path);
        if (WideCharToMultiByte(CP_UTF8, 0, shortened, -1, out, (int)cap - 2, NULL, NULL) == 0) return 0;
        strcat(out, "\\");
        return 1;
    }
    return 0;
}

/* Starts curl -q -K <config>; 0 when there is no curl. */
static int kza_net_spawn(const char *config, HANDLE *process) {
    const char *chosen = getenv("KZA_CURL");
    wchar_t command[8192], program[MAX_PATH + 32], root[MAX_PATH + 1];
    wchar_t *wconfig = kza_wide_path(kza_cstr(config));
    int attempt;
    if (chosen && !*chosen) chosen = NULL;
    for (attempt = 0; attempt < 2; attempt++) {
        STARTUPINFOW si;
        PROCESS_INFORMATION pi;
        if (attempt == 0) {
            if (chosen) {
                wchar_t *w = kza_wide_path(kza_cstr(chosen));
                _snwprintf(program, MAX_PATH + 32, L"%ls", w);
                free(w);
            } else {
                wcscpy(program, L"curl.exe");
            }
        } else {
            UINT n;
            if (chosen) break;
            n = GetSystemDirectoryW(root, MAX_PATH + 1);
            if (n == 0 || n > MAX_PATH) break;
            _snwprintf(program, MAX_PATH + 32, L"%ls\\curl.exe", root);
        }
        program[MAX_PATH + 31] = 0;
        _snwprintf(command, 8192, L"\"%ls\" -q -K \"%ls\"", program, wconfig);
        command[8191] = 0;
        memset(&si, 0, sizeof si);
        si.cb = sizeof si;
        if (!CreateProcessW(NULL, command, NULL, NULL, FALSE, CREATE_NO_WINDOW, NULL, NULL, &si, &pi)) continue;
        CloseHandle(pi.hThread);
        *process = pi.hProcess;
        free(wconfig);
        return 1;
    }
    free(wconfig);
    return 0;
}

/* The exit code of a finished curl, or -3 while it runs (wait: until it ends). */
static int kza_net_reap(HANDLE process, int wait) {
    DWORD code = 0;
    if (WaitForSingleObject(process, wait ? INFINITE : 0) != WAIT_OBJECT_0) return -3;
    GetExitCodeProcess(process, &code);
    CloseHandle(process);
    return (int)code;
}
#else
static int kza_net_mkdir(char *out, size_t cap) {
    static unsigned counter;
    const char *base = getenv("TMPDIR");
    int tries;
    if (!base || !*base) base = "/tmp";
    for (tries = 0; tries < 100; tries++) {
        size_t n = strlen(base);
        snprintf(out, cap, "%s%skza-net-%ld-%u", base, n && base[n - 1] == '/' ? "" : "/", (long)getpid(),
                 counter++);
        if (mkdir(out, 0700) == 0) {
            strcat(out, "/");
            return 1;
        }
    }
    return 0;
}

static int kza_net_spawn(const char *config, pid_t *pid) {
    const char *chosen = getenv("KZA_CURL");
    char *argv[5];
    posix_spawn_file_actions_t actions;
    int failed;
    if (!chosen || !*chosen) chosen = "curl";
    argv[0] = (char *)chosen;
    argv[1] = (char *)"-q";
    argv[2] = (char *)"-K";
    argv[3] = (char *)config;
    argv[4] = NULL;
    posix_spawn_file_actions_init(&actions);
    posix_spawn_file_actions_addopen(&actions, 0, "/dev/null", O_RDONLY, 0);
    posix_spawn_file_actions_addopen(&actions, 1, "/dev/null", O_WRONLY, 0);
    posix_spawn_file_actions_addopen(&actions, 2, "/dev/null", O_WRONLY, 0);
    failed = posix_spawnp(pid, chosen, &actions, NULL, argv, environ);
    posix_spawn_file_actions_destroy(&actions);
    return !failed;
}

static int kza_net_reap(pid_t pid, int wait) {
    int status;
    pid_t got;
    do got = waitpid(pid, &status, wait ? 0 : WNOHANG);
    while (got < 0 && errno == EINTR);
    if (got == 0) return -3;
    if (got < 0) return -1;
    return WIFEXITED(status) ? WEXITSTATUS(status) : -1;
}
#endif

/* adres_kodta(matin): net::encode */
static kza_str kza_net_encode(kza_str text) {
    static const char hex[] = "0123456789ABCDEF";
    kza_buf b;
    int64_t i;
    kza_buf_init(&b);
    for (i = 0; i < text.len; i++) {
        unsigned char c = (unsigned char)text.ptr[i];
        int keep = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '-' ||
                   c == '.' || c == '_' || c == '~';
        if (keep) {
            kza_buf_add_bytes(&b, (const char *)&c, 1);
        } else {
            char e[3];
            e[0] = '%';
            e[1] = hex[c >> 4];
            e[2] = hex[c & 15];
            kza_buf_add_bytes(&b, e, 3);
        }
    }
    return kza_buf_finish(&b);
}

/* ------------------------------------------------------------ requests in the background */

typedef struct {
    int64_t id;
    int code; /* curl's exit code; -3 while it runs */
    int head; /* a HEAD request: its answer has no body */
#ifdef _WIN32
    HANDLE process;
#else
    pid_t pid;
#endif
    char dir[4096];
} kza_net_pending;

static kza_net_pending *kza_net_list;
static size_t kza_net_count, kza_net_cap;
static int64_t kza_net_next = 1;

/* Whether requests are in the background (or done, not yet collected): then
 * oqigha_kut() does not sleep until input comes (net::busy). */
static int kza_net_busy(void) {
    return kza_net_count > 0;
}

static kza_net_pending *kza_net_find(int64_t id, int line, int col) {
    size_t i;
    char number[32];
    kza_buf b;
    for (i = 0; i < kza_net_count; i++)
        if (kza_net_list[i].id == id) return &kza_net_list[i];
    kza_buf_init(&b);
    kza_buf_add_cstr(&b, KZA_MSG_NET_NO_SUCH_BEFORE);
    snprintf(number, sizeof number, "%lld", (long long)id);
    kza_buf_add_cstr(&b, number);
    kza_buf_add_cstr(&b, KZA_MSG_NET_NO_SUCH_AFTER);
    kza_fail(KZA_TITLE_RUNTIME, kza_buf_finish(&b).ptr, line, col);
}

/* zheli_bastau: checks the request and starts curl; the request's number. */
static int64_t kza_net_start(kza_str method_text, kza_str url, kza_dict *headers, kza_str body, int64_t timeout,
                             int line, int col) {
    char method[8], dir[4096], path[4200];
    const char *problem = NULL;
    kza_net_pending p;
    int64_t i;
    if (!kza_net_method(method_text, method)) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_NET_BAD_METHOD, line, col);
    if (!kza_net_url_ok(url)) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_NET_BAD_URL, line, col);
    for (i = 0; i < headers->len; i++) {
        kza_str v = ((kza_str *)headers->values)[i];
        if (!kza_net_token(((kza_str *)headers->keys)[i]) || memchr(v.ptr, '\r', (size_t)v.len) ||
            memchr(v.ptr, '\n', (size_t)v.len) || memchr(v.ptr, 0, (size_t)v.len))
            kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_NET_BAD_HEADER, line, col);
    }
    if (timeout < 1 || timeout > 600000) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_NET_BAD_TIMEOUT, line, col);
    if (!kza_net_mkdir(dir, sizeof dir)) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_NET_NO_TEMP, line, col);
    snprintf(path, sizeof path, "%sbody", dir);
    if (!kza_net_write(path, body)) problem = KZA_MSG_NET_NO_TEMP;
    snprintf(path, sizeof path, "%sconfig", dir);
    if (!problem && !kza_net_write(path, kza_net_config(method, url, headers, body, timeout, dir)))
        problem = KZA_MSG_NET_NO_TEMP;
#ifdef _WIN32
    if (!problem && !kza_net_spawn(path, &p.process)) problem = KZA_MSG_NET_NO_CURL;
#else
    if (!problem && !kza_net_spawn(path, &p.pid)) problem = KZA_MSG_NET_NO_CURL;
#endif
    if (problem) {
        kza_net_cleanup(dir);
        kza_fail(KZA_TITLE_RUNTIME, problem, line, col);
    }
    p.id = kza_net_next++;
    p.code = -3;
    p.head = strcmp(method, "HEAD") == 0;
    memcpy(p.dir, dir, sizeof dir);
    if (kza_net_count == kza_net_cap) {
        kza_net_cap = kza_net_cap ? kza_net_cap * 2 : 4;
        kza_net_list = (kza_net_pending *)realloc(kza_net_list, kza_net_cap * sizeof *kza_net_list);
        if (!kza_net_list) abort();
    }
    kza_net_list[kza_net_count++] = p;
    kza_busy_hook = kza_net_busy;
    return p.id;
}

/* zheli_dayyn_ba */
static bool kza_net_done(int64_t id, int line, int col) {
    kza_net_pending *p = kza_net_find(id, line, col);
#ifdef _WIN32
    if (p->code == -3) p->code = kza_net_reap(p->process, 0);
#else
    if (p->code == -3) p->code = kza_net_reap(p->pid, 0);
#endif
    return p->code != -3;
}

/* zheli_natizhe: the answer (waiting if need be); the number is used up. */
static kza_dict *kza_net_result(int64_t id, int line, int col) {
    kza_net_pending *at = kza_net_find(id, line, col), p = *at;
    const char *problem = NULL;
    char path[4200];
    kza_str dump, lines, out, key, value;
    int64_t status = 0;
    kza_dict *answer;
    memmove(at, at + 1, (size_t)(kza_net_list + kza_net_count - (at + 1)) * sizeof *at);
    kza_net_count--;
#ifdef _WIN32
    if (p.code == -3) p.code = kza_net_reap(p.process, 1);
#else
    if (p.code == -3) p.code = kza_net_reap(p.pid, 1);
#endif
    if (p.code != 0) problem = kza_net_failure(p.code, p.dir);
    if (!problem) {
        snprintf(path, sizeof path, "%sheaders", p.dir);
        dump = kza_net_read(path, 1);
        if (!kza_net_parse_headers(dump, &status, &lines)) problem = KZA_MSG_NET_NO_RESPONSE;
    }
    out = kza_str_lit("", 0);
    if (!problem && !p.head) {
        snprintf(path, sizeof path, "%soutput", p.dir);
        out = kza_net_read(path, 0);
        if (!kza_valid_utf8((const unsigned char *)out.ptr, (size_t)out.len)) problem = KZA_MSG_NET_NOT_TEXT;
    }
    kza_net_cleanup(p.dir);
    if (problem) kza_fail(KZA_TITLE_RUNTIME, problem, line, col);
    answer = kza_dict_new(KZA_KEY_STR, sizeof(kza_str), sizeof(kza_str));
    snprintf(path, sizeof path, "%lld", (long long)status);
    key = kza_cstr(KZA_WORD_NET_STATUS);
    value = kza_str_copy(path, strlen(path));
    kza_dict_set(answer, &key, &value);
    key = kza_cstr(KZA_WORD_NET_HEADERS);
    kza_dict_set(answer, &key, &lines);
    key = kza_cstr(KZA_WORD_NET_BODY);
    kza_dict_set(answer, &key, &out);
    return answer;
}

/* zheli_surau: start, then the result. */
static kza_dict *kza_net_request(kza_str method, kza_str url, kza_dict *headers, kza_str body, int64_t timeout,
                                 int line, int col) {
    return kza_net_result(kza_net_start(method, url, headers, body, timeout, line, col), line, col);
}
