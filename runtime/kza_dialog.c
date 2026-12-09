/* File dialogs, the same as src/dialogs.rs: the chosen path, or "" when the user cancels. */
/* `файл_ашу_терезесі(сүзгі)`, `файл_сақтау_терезесі(атауы)`, `бума_таңдау_терезесі()` */
/* KZA_DIALOG_ANSWERS=<file>: no dialog opens, each line of the file answers the next one (an
 * empty line: cancelled); with KZA_UI_TRACE each dialog is printed. macOS: NSOpenPanel /
 * NSSavePanel (KZA_DIALOG_CLOSE_AFTER=<ms> closes it by itself, for tests); Windows:
 * GetOpenFileNameW / GetSaveFileNameW / SHBrowseForFolderW; other systems: zenity, else
 * kdialog (KZA_DIALOG_PROGRAM picks one, on macOS too). Comes after kza_runtime.c. */

enum { KZA_DIALOG_OPEN, KZA_DIALOG_SAVE, KZA_DIALOG_FOLDER };

#define KZA_DIALOG_EXT(list, i) (((kza_str *)(list)->data)[i])

/* Dialog::open: the extensions of a filter ("*.txt; md, .png" gives txt, md, png). */
static kza_list *kza_dialog_extensions(kza_str filter) {
    kza_list *l = kza_list_new(sizeof(kza_str), 4);
    int64_t i = 0;
    while (i <= filter.len) {
        int64_t start = i, a, b;
        while (i < filter.len && filter.ptr[i] != ' ' && filter.ptr[i] != ',' && filter.ptr[i] != ';') i++;
        a = start;
        b = i;
        while (a < b && filter.ptr[a] == '*') a++;
        while (a < b && filter.ptr[a] == '.') a++;
        if (a < b && !(b - a == 1 && filter.ptr[a] == '*')) KZA_PUSH(l, kza_str, kza_str_lit(filter.ptr + a, b - a));
        i++;
    }
    return l;
}

/* The extensions apart by `sep`, each as `before` + extension. */
static kza_str kza_dialog_join(kza_list *ext, const char *before, const char *sep) {
    kza_buf b;
    int64_t i;
    kza_buf_init(&b);
    for (i = 0; i < ext->len; i++) {
        if (i > 0) kza_buf_add_cstr(&b, sep);
        kza_buf_add_cstr(&b, before);
        kza_buf_add(&b, KZA_DIALOG_EXT(ext, i));
    }
    return kza_buf_finish(&b);
}

/* ---------------------------------------------------------------- answers for tests */

/* The answers' text: malloc'd and kept, not the collector's (a static is not a root). */
static struct {
    int loaded;
    kza_str text;
    int64_t at;
} kza_dialog_answers;

/* The next answer from KZA_DIALOG_ANSWERS: 1 and the answer, or 0 when it is not set. */
static int kza_dialog_answer(kza_str *out, int line, int col) {
    const char *path = getenv("KZA_DIALOG_ANSWERS");
    int64_t start, end;
    if (!path || !path[0]) return 0;
    if (!kza_dialog_answers.loaded) {
        FILE *f = fopen(path, "rb");
        char *data = NULL;
        size_t len = 0, cap = 0, n;
        if (!f) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_DIALOG_NO_ANSWERS, line, col);
        do {
            if (len == cap) {
                cap = cap ? cap * 2 : 4096;
                data = (char *)realloc(data, cap);
                if (!data) kza_out_of_memory();
            }
            n = fread(data + len, 1, cap - len, f);
            len += n;
        } while (n > 0);
        fclose(f);
        kza_dialog_answers.text = kza_str_lit(data, (int64_t)len);
        kza_dialog_answers.loaded = 1;
    }
    start = kza_dialog_answers.at;
    if (start >= kza_dialog_answers.text.len) {
        *out = kza_str_lit("", 0);
        return 1;
    }
    end = start;
    while (end < kza_dialog_answers.text.len && kza_dialog_answers.text.ptr[end] != '\n') end++;
    kza_dialog_answers.at = end + 1;
    if (end > start && kza_dialog_answers.text.ptr[end - 1] == '\r') end--;
    *out = kza_str_lit(kza_dialog_answers.text.ptr + start, end - start);
    return 1;
}

/* ---------------------------------------------------------------- zenity, kdialog */

#if !defined(_WIN32)
#include <fcntl.h>
#include <sys/wait.h>

/* The arguments: dialogs::zenity_args / kdialog_args. */
static int kza_dialog_args(int kdialog, int kind, kza_list *ext, kza_str name, char **argv) {
    int n = 0;
    kza_str patterns = kza_dialog_join(ext, "*.", " ");
    if (kdialog) {
        if (kind == KZA_DIALOG_OPEN) {
            argv[n++] = "--getopenfilename";
            argv[n++] = ".";
            if (ext->len > 0) argv[n++] = (char *)patterns.ptr;
        } else if (kind == KZA_DIALOG_SAVE) {
            argv[n++] = "--getsavefilename";
            argv[n++] = (char *)kza_str_c(name);
        } else {
            argv[n++] = "--getexistingdirectory";
            argv[n++] = ".";
        }
        return n;
    }
    argv[n++] = "--file-selection";
    if (kind == KZA_DIALOG_OPEN && ext->len > 0) {
        kza_buf b;
        kza_buf_init(&b);
        kza_buf_add_cstr(&b, "--file-filter=");
        kza_buf_add(&b, patterns);
        argv[n++] = (char *)kza_buf_finish(&b).ptr;
    } else if (kind == KZA_DIALOG_SAVE) {
        kza_buf b;
        kza_buf_init(&b);
        kza_buf_add_cstr(&b, "--filename=");
        kza_buf_add(&b, name);
        argv[n++] = "--save";
        argv[n++] = "--confirm-overwrite";
        argv[n++] = (char *)kza_buf_finish(&b).ptr;
    } else if (kind == KZA_DIALOG_FOLDER) {
        argv[n++] = "--directory";
    }
    return n;
}

/* Runs the program: 1 and its output (the answer; "" when it ended with another code than 0),
 * or 0 when it cannot be started. */
static int kza_dialog_run(const char *program, char **argv, kza_str *out) {
    int pipe_fds[2], status = 0;
    pid_t pid;
    kza_buf b;
    char chunk[4096];
    ssize_t n;
    if (pipe(pipe_fds) != 0) return 0;
    fflush(stdout);
    pid = fork();
    if (pid < 0) {
        close(pipe_fds[0]);
        close(pipe_fds[1]);
        return 0;
    }
    if (pid == 0) {
        int null_fd = open("/dev/null", O_RDWR);
        dup2(pipe_fds[1], 1);
        if (null_fd >= 0) {
            dup2(null_fd, 0);
            dup2(null_fd, 2);
        }
        close(pipe_fds[0]);
        close(pipe_fds[1]);
        execvp(program, argv);
        _exit(127);
    }
    close(pipe_fds[1]);
    kza_buf_init(&b);
    while ((n = read(pipe_fds[0], chunk, sizeof chunk)) != 0) {
        if (n < 0) {
            if (errno == EINTR) continue;
            break;
        }
        kza_buf_add_bytes(&b, chunk, (size_t)n);
    }
    close(pipe_fds[0]);
    while (waitpid(pid, &status, 0) < 0 && errno == EINTR) {
    }
    if (WIFEXITED(status) && WEXITSTATUS(status) == 127) return 0; /* not there */
    if (!WIFEXITED(status) || WEXITSTATUS(status) != 0) {
        *out = kza_str_lit("", 0);
        return 1;
    }
    *out = kza_buf_finish(&b);
    while (out->len > 0 && (out->ptr[out->len - 1] == '\n' || out->ptr[out->len - 1] == '\r')) out->len--;
    return 1;
}

static kza_str kza_dialog_unix(int kind, kza_list *ext, kza_str name, int line, int col) {
    const char *chosen = getenv("KZA_DIALOG_PROGRAM");
    const char *programs[2] = {"zenity", "kdialog"};
    int count = 2, k;
    if (chosen && chosen[0]) {
        programs[0] = chosen;
        count = 1;
    }
    for (k = 0; k < count; k++) {
        const char *base = strrchr(programs[k], '/');
        char *argv[8];
        int n;
        kza_str out;
        base = base ? base + 1 : programs[k];
        argv[0] = (char *)programs[k];
        n = kza_dialog_args(strcmp(base, "kdialog") == 0, kind, ext, name, argv + 1);
        argv[n + 1] = NULL;
        if (kza_dialog_run(programs[k], argv, &out)) return out;
    }
    kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_DIALOG_NONE, line, col);
}
#endif

/* ---------------------------------------------------------------- macOS */

#if defined(__APPLE__)
#include <dlfcn.h>

/* ui::macos::dialog: a modal panel; NULL when cancelled. */
static const char *kza_dialog_mac(int kind, kza_list *ext, kza_str name) {
    typedef void *kza_oid;
    void *objc = dlopen("/usr/lib/libobjc.A.dylib", RTLD_NOW | RTLD_GLOBAL);
    kza_oid (*cls)(const char *);
    void *(*sel)(const char *);
    void *msg, *(*push)(void), (*pop)(void *), *pool;
    kza_oid app, panel, url, types, modes;
    const char *close_after = getenv("KZA_DIALOG_CLOSE_AFTER"), *path = NULL;
    long response;
    int64_t i;
    dlopen("/System/Library/Frameworks/AppKit.framework/AppKit", RTLD_NOW | RTLD_GLOBAL);
    if (!objc) return NULL;
    cls = (kza_oid(*)(const char *))dlsym(objc, "objc_getClass");
    sel = (void *(*)(const char *))dlsym(objc, "sel_registerName");
    msg = dlsym(objc, "objc_msgSend");
    push = (void *(*)(void))dlsym(objc, "objc_autoreleasePoolPush");
    pop = (void (*)(void *))dlsym(objc, "objc_autoreleasePoolPop");
    if (!cls || !sel || !msg || !push || !pop) return NULL;
#define KZA_M0(type, o, s) ((type(*)(kza_oid, void *))msg)(o, sel(s))
#define KZA_M1(type, atype, o, s, a) ((type(*)(kza_oid, void *, atype))msg)(o, sel(s), a)
#define KZA_NSSTR(c) KZA_M1(kza_oid, const char *, cls("NSString"), "stringWithUTF8String:", c)
    pool = push();
    app = KZA_M0(kza_oid, cls("NSApplication"), "sharedApplication");
    if (kind == KZA_DIALOG_SAVE) {
        panel = KZA_M0(kza_oid, cls("NSSavePanel"), "savePanel");
        KZA_M1(void, kza_oid, panel, "setNameFieldStringValue:", KZA_NSSTR(kza_str_c(name)));
    } else {
        panel = KZA_M0(kza_oid, cls("NSOpenPanel"), "openPanel");
        KZA_M1(void, signed char, panel, "setCanChooseFiles:", kind != KZA_DIALOG_FOLDER);
        KZA_M1(void, signed char, panel, "setCanChooseDirectories:", kind == KZA_DIALOG_FOLDER);
        KZA_M1(void, signed char, panel, "setAllowsMultipleSelection:", 0);
    }
    KZA_M1(void, signed char, panel, "setCanCreateDirectories:", 1);
    if (kind == KZA_DIALOG_OPEN && ext->len > 0) {
        types = KZA_M0(kza_oid, cls("NSMutableArray"), "array");
        for (i = 0; i < ext->len; i++)
            KZA_M1(void, kza_oid, types, "addObject:", KZA_NSSTR(kza_str_c(KZA_DIALOG_EXT(ext, i))));
        KZA_M1(void, kza_oid, panel, "setAllowedFileTypes:", types);
    }
    if (close_after && close_after[0]) { /* tests: abortModal after the delay, no focus taken */
        modes = KZA_M0(kza_oid, cls("NSMutableArray"), "array");
        KZA_M1(void, kza_oid, modes, "addObject:", KZA_NSSTR("kCFRunLoopCommonModes"));
        ((void (*)(kza_oid, void *, void *, kza_oid, double, kza_oid))msg)(
            app, sel("performSelector:withObject:afterDelay:inModes:"), sel("abortModal"), NULL,
            atof(close_after) / 1000.0, modes);
    } else {
        KZA_M1(void, long, app, "setActivationPolicy:", 0);
        KZA_M1(void, signed char, app, "activateIgnoringOtherApps:", 1);
    }
    response = KZA_M0(long, panel, "runModal");
    if (response == 1) {
        url = KZA_M0(kza_oid, panel, "URL");
        if (url) {
            const char *c = KZA_M0(const char *, KZA_M0(kza_oid, url, "path"), "UTF8String");
            if (c) {
                size_t n = strlen(c);
                char *copy = kza_alloc_text(n + 1);
                memcpy(copy, c, n + 1);
                path = copy;
            }
        }
    }
    pop(pool);
#undef KZA_M0
#undef KZA_M1
#undef KZA_NSSTR
    return path;
}
#endif

/* ---------------------------------------------------------------- Windows */

#if defined(_WIN32)
typedef struct {
    DWORD lStructSize;
    HWND hwndOwner;
    HINSTANCE hInstance;
    LPCWSTR lpstrFilter;
    LPWSTR lpstrCustomFilter;
    DWORD nMaxCustFilter, nFilterIndex;
    LPWSTR lpstrFile;
    DWORD nMaxFile;
    LPWSTR lpstrFileTitle;
    DWORD nMaxFileTitle;
    LPCWSTR lpstrInitialDir, lpstrTitle;
    DWORD Flags;
    WORD nFileOffset, nFileExtension;
    LPCWSTR lpstrDefExt;
    LPARAM lCustData;
    void *lpfnHook;
    LPCWSTR lpTemplateName;
    void *pvReserved;
    DWORD dwReserved, FlagsEx;
} kza_ofn;

typedef struct {
    HWND hwndOwner;
    void *pidlRoot;
    LPWSTR pszDisplayName;
    LPCWSTR lpszTitle;
    UINT ulFlags;
    void *lpfn;
    LPARAM lParam;
    int iImage;
} kza_browse_info;

static void *kza_dialog_function(const wchar_t *dll, const char *name) {
    HMODULE lib = LoadLibraryW(dll);
    return lib ? (void *)GetProcAddress(lib, name) : NULL;
}

/* A path from wide text (UTF-8). */
static const char *kza_dialog_utf8(const wchar_t *wide) {
    int n = WideCharToMultiByte(CP_UTF8, 0, wide, -1, NULL, 0, NULL, NULL);
    char *text = kza_alloc_text((size_t)(n > 0 ? n : 1));
    if (n > 0) WideCharToMultiByte(CP_UTF8, 0, wide, -1, text, n, NULL, NULL);
    else text[0] = '\0';
    return text;
}

/* ui::windows::dialog: NULL when cancelled. */
static const char *kza_dialog_win(int kind, kza_list *ext, kza_str name) {
    /* user32 looked up, as everywhere in the runtime: a program that does not draw links
     * only kernel32 and the C library. */
    HWND(WINAPI * active)(void) = (HWND(WINAPI *)(void))kza_dialog_function(L"user32.dll", "GetActiveWindow");
    HWND owner = active ? active() : NULL;
    if (kind == KZA_DIALOG_FOLDER) {
        void *(WINAPI * browse)(const kza_browse_info *) =
            (void *(WINAPI *)(const kza_browse_info *))kza_dialog_function(L"shell32.dll", "SHBrowseForFolderW");
        BOOL(WINAPI * path_of)(void *, LPWSTR) =
            (BOOL(WINAPI *)(void *, LPWSTR))kza_dialog_function(L"shell32.dll", "SHGetPathFromIDListW");
        HRESULT(WINAPI * init)(void *, DWORD) =
            (HRESULT(WINAPI *)(void *, DWORD))kza_dialog_function(L"ole32.dll", "CoInitializeEx");
        void(WINAPI * task_free)(void *) = (void(WINAPI *)(void *))kza_dialog_function(L"ole32.dll", "CoTaskMemFree");
        kza_browse_info info;
        wchar_t display[260], path[260];
        void *list;
        BOOL ok;
        if (!browse || !path_of || !init || !task_free) return NULL;
        init(NULL, 2); /* COINIT_APARTMENTTHREADED, for the new dialog style */
        memset(&info, 0, sizeof info);
        info.hwndOwner = owner;
        info.pszDisplayName = display;
        info.lpszTitle = L"\x0411\x0443\x043c\x0430\x043d\x044b \x0442\x0430\x04a3\x0434\x0430\x04a3\x044b\x0437"; /* Буманы таңдаңыз */
        info.ulFlags = 0x0001 | 0x0040; /* BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE */
        list = browse(&info);
        if (!list) return NULL;
        ok = path_of(list, path);
        task_free(list);
        return ok ? kza_dialog_utf8(path) : NULL;
    } else {
        BOOL(WINAPI * function)(kza_ofn *) = (BOOL(WINAPI *)(kza_ofn *))kza_dialog_function(
            L"comdlg32.dll", kind == KZA_DIALOG_SAVE ? "GetSaveFileNameW" : "GetOpenFileNameW");
        static wchar_t file[32768];
        kza_buf b;
        kza_str filter;
        wchar_t *wide_filter;
        int n, i;
        kza_ofn ofn;
        if (!function) return NULL;
        memset(file, 0, sizeof file);
        if (kind == KZA_DIALOG_SAVE && name.len > 0) {
            int k = 0;
            n = MultiByteToWideChar(CP_UTF8, 0, name.ptr, (int)name.len, file, 32000);
            for (i = 0; i < n; i++)
                if (file[i]) file[k++] = file[i]; /* NUL characters left out */
            file[k] = 0;
        }
        kza_buf_init(&b);
        if (kind == KZA_DIALOG_OPEN && ext->len > 0) {
            kza_str patterns = kza_dialog_join(ext, "*.", ";");
            kza_buf_add_cstr(&b, "\xd0\xa4\xd0\xb0\xd0\xb9\xd0\xbb\xd0\xb4\xd0\xb0\xd1\x80 ("); /* Файлдар ( */
            kza_buf_add(&b, patterns);
            kza_buf_add_cstr(&b, ")");
            kza_buf_add_bytes(&b, "", 1);
            kza_buf_add(&b, patterns);
            kza_buf_add_bytes(&b, "", 1);
        }
        kza_buf_add_cstr(&b, "\xd0\x91\xd0\xb0\xd1\x80\xd0\xbb\xd1\x8b\xd2\x9b \xd1\x84\xd0\xb0\xd0\xb9\xd0\xbb\xd0\xb4\xd0\xb0\xd1\x80 (*.*)"); /* Барлық файлдар (*.*) */
        kza_buf_add_bytes(&b, "", 1);
        kza_buf_add_cstr(&b, "*.*");
        kza_buf_add_bytes(&b, "\0", 2);
        filter = kza_buf_finish(&b);
        n = MultiByteToWideChar(CP_UTF8, 0, filter.ptr, (int)filter.len, NULL, 0);
        wide_filter = (wchar_t *)calloc((size_t)n + 1, sizeof(wchar_t));
        if (!wide_filter) kza_out_of_memory();
        MultiByteToWideChar(CP_UTF8, 0, filter.ptr, (int)filter.len, wide_filter, n);
        memset(&ofn, 0, sizeof ofn);
        ofn.lStructSize = sizeof ofn;
        ofn.hwndOwner = owner;
        ofn.lpstrFilter = wide_filter;
        ofn.nFilterIndex = 1;
        ofn.lpstrFile = file;
        ofn.nMaxFile = 32768;
        /* OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST, and OFN_OVERWRITEPROMPT (saving)
         * or OFN_FILEMUSTEXIST (opening) */
        ofn.Flags = 0x00080000 | 0x0008 | 0x0800 | (kind == KZA_DIALOG_SAVE ? 0x0002 : 0x1000);
        i = function(&ofn);
        free(wide_filter);
        return i ? kza_dialog_utf8(file) : NULL;
    }
}
#endif

/* dialogs::ask */
static kza_str kza_dialog(int kind, kza_str argument, int line, int col) {
    kza_list *ext = kza_list_new(sizeof(kza_str), 1);
    kza_str answer;
    const char *trace = getenv("KZA_UI_TRACE");
    if (kind == KZA_DIALOG_OPEN) ext = kza_dialog_extensions(argument);
    if (trace && trace[0]) {
        fflush(stdout);
        if (kind == KZA_DIALOG_OPEN) {
            kza_str joined = kza_dialog_join(ext, "", " ");
            fprintf(stderr, "%s%.*s\n", KZA_WORD_DIALOG_OPEN, (int)joined.len, joined.ptr);
        } else if (kind == KZA_DIALOG_SAVE) {
            fprintf(stderr, "%s%.*s\n", KZA_WORD_DIALOG_SAVE, (int)argument.len, argument.ptr);
        } else {
            fprintf(stderr, "%s\n", KZA_WORD_DIALOG_FOLDER);
        }
        fflush(stderr);
    }
    if (kza_dialog_answer(&answer, line, col)) return answer;
#if defined(_WIN32)
    {
        const char *path = kza_dialog_win(kind, ext, argument);
        (void)line;
        (void)col;
        return path ? kza_str_lit(path, (int64_t)strlen(path)) : kza_str_lit("", 0);
    }
#else
#if defined(__APPLE__)
    {
        const char *program = getenv("KZA_DIALOG_PROGRAM");
        if (!program || !program[0]) {
            const char *path = kza_dialog_mac(kind, ext, argument);
            return path ? kza_str_lit(path, (int64_t)strlen(path)) : kza_str_lit("", 0);
        }
    }
#endif
    return kza_dialog_unix(kind, ext, argument, line, col);
#endif
}
