/* Cameras (0.10, docs/MEDIA.md): src/media/ for compiled programs. A system's camera fills
 * its newest frame on its own thread, in malloc'd memory under a mutex (never in the
 * collector's memory); the program's thread copies it into a picture when it draws or saves.
 * KZA_CAMERA_FAKE gives one stand-in camera; without it and without a window
 * (KZA_UI_HEADLESS) there is no camera at all, so tests never turn on a real one. Comes after
 * kza_ui.c (pictures, PNG, the frame counter). */

#ifdef _WIN32
typedef CRITICAL_SECTION kza_cam_mutex;
#define kza_cam_mutex_init(m) InitializeCriticalSection(m)
#define kza_cam_mutex_lock(m) EnterCriticalSection(m)
#define kza_cam_mutex_unlock(m) LeaveCriticalSection(m)
#define kza_cam_mutex_free(m) DeleteCriticalSection(m)
#else
#include <pthread.h>
typedef pthread_mutex_t kza_cam_mutex;
#define kza_cam_mutex_init(m) pthread_mutex_init(m, NULL)
#define kza_cam_mutex_lock(m) pthread_mutex_lock(m)
#define kza_cam_mutex_unlock(m) pthread_mutex_unlock(m)
#define kza_cam_mutex_free(m) pthread_mutex_destroy(m)
#endif

/* At exit: a recording is written, a sound plays to its end, the cameras go off. */
static void kza_media_at_exit(void);

/* media::Frame: what a system's camera gives, filled on its thread. */
typedef struct {
    kza_cam_mutex lock;
    uint32_t *pixels; /* 0xFFRRGGBB, the top row first */
    int64_t width, height;
    uint64_t number; /* frames so far */
} kza_cam_frame;

/* media::bgra_into: BGRA rows `stride` bytes long (below 0: the bottom row first); the caller
 * holds the frame's lock. */
static void kza_cam_bgra_into(kza_cam_frame *f, const unsigned char *bytes, size_t len, int64_t w, int64_t h,
                              int64_t stride) {
    int64_t x, y;
    if (f->width * f->height != w * h || !f->pixels) {
        uint32_t *p = (uint32_t *)realloc(f->pixels, (size_t)(w * h) * sizeof(uint32_t));
        if (!p) return;
        f->pixels = p;
    }
    for (y = 0; y < h; y++) {
        size_t row = stride >= 0 ? (size_t)(y * stride) : (size_t)((h - 1 - y) * -stride);
        for (x = 0; x < w; x++) {
            size_t at = row + (size_t)x * 4;
            if (at + 3 > len) return;
            f->pixels[y * w + x] = 0xff000000u | (uint32_t)bytes[at + 2] << 16 | (uint32_t)bytes[at + 1] << 8 | bytes[at];
        }
    }
    f->width = w;
    f->height = h;
    f->number++;
}

/* media::sound::Recorded: what a system's microphone gives, on its thread. */
typedef struct {
    kza_cam_mutex lock;
    int16_t *samples;
    size_t count, cap;
    volatile int level; /* 0-100: the loudest sample of the last 50 ms */
} kza_recorded;

/* sound::level_of */
static int kza_snd_level_of(const int16_t *s, size_t n) {
    int peak = 0;
    size_t i;
    for (i = 0; i < n; i++) {
        int a = s[i] < 0 ? -(int)s[i] : s[i];
        if (a > peak) peak = a;
    }
    if (peak > 32767) peak = 32767;
    return peak * 100 / 32767;
}

static void kza_recorded_push(kza_recorded *r, const int16_t *data, size_t n) {
    size_t tail = n > 2205 ? n - 2205 : 0;
    kza_cam_mutex_lock(&r->lock);
    if (r->count + n > r->cap) {
        size_t cap = r->cap ? r->cap : 44100;
        int16_t *more;
        while (r->count + n > cap) cap *= 2;
        more = (int16_t *)realloc(r->samples, cap * sizeof(int16_t));
        if (more) r->samples = more, r->cap = cap;
    }
    if (r->count + n <= r->cap) {
        memcpy(r->samples + r->count, data, n * sizeof(int16_t));
        r->count += n;
    }
    kza_cam_mutex_unlock(&r->lock);
    r->level = kza_snd_level_of(data + tail, n - tail);
}

/* ------------------------------------------------------------ macOS: AVFoundation */
#if defined(__APPLE__)
#include <dlfcn.h>

typedef void *kza_cam_id;
typedef void *kza_cam_sel;

static struct {
    int loaded, ok;
    kza_cam_id (*cls)(const char *);
    kza_cam_sel (*sel)(const char *);
    void *send;
    void *(*pool_push)(void);
    void (*pool_pop)(void *);
    void *(*queue_create)(const char *, void *);
    void *(*image_buffer)(void *);
    int32_t (*lock)(void *, uint64_t);
    int32_t (*unlock)(void *, uint64_t);
    unsigned char *(*base)(void *);
    size_t (*row_bytes)(void *);
    size_t (*width)(void *);
    size_t (*height)(void *);
    kza_cam_id video, audio, preset, format_key, delegate_class;
    pthread_mutex_t registry;
    struct {
        kza_cam_id delegate;
        kza_cam_frame *frame;
    } delegates[16];
} kza_av = {0, 0, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL,
            NULL, NULL, NULL, NULL, NULL, PTHREAD_MUTEX_INITIALIZER, {{NULL, NULL}}};

#define KZA_AV0(R, o, s) ((R(*)(kza_cam_id, kza_cam_sel))kza_av.send)((o), kza_av.sel(s))
#define KZA_AV1(R, A, o, s, a) ((R(*)(kza_cam_id, kza_cam_sel, A))kza_av.send)((o), kza_av.sel(s), (a))
#define KZA_AV2(R, A, B, o, s, a, b) ((R(*)(kza_cam_id, kza_cam_sel, A, B))kza_av.send)((o), kza_av.sel(s), (a), (b))

/* The delegate's method: copies the frame (BGRA) into the camera's frame. The registry's lock
 * is held throughout, so a camera turned off (taken out of it) is never written to. */
static void kza_cam_av_frame(kza_cam_id self, kza_cam_sel cmd, kza_cam_id output, void *sample, kza_cam_id connection) {
    void *buffer;
    int i;
    (void)cmd, (void)output, (void)connection;
    pthread_mutex_lock(&kza_av.registry);
    for (i = 0; i < 16; i++)
        if (kza_av.delegates[i].delegate == self && kza_av.delegates[i].frame) break;
    buffer = i < 16 ? kza_av.image_buffer(sample) : NULL;
    if (buffer && kza_av.lock(buffer, 1) == 0) {
        size_t w = kza_av.width(buffer), h = kza_av.height(buffer), row = kza_av.row_bytes(buffer);
        unsigned char *base = kza_av.base(buffer);
        if (base && w > 0 && h > 0 && row >= w * 4) {
            kza_cam_frame *f = kza_av.delegates[i].frame;
            kza_cam_mutex_lock(&f->lock);
            kza_cam_bgra_into(f, base, row * h, (int64_t)w, (int64_t)h, (int64_t)row);
            kza_cam_mutex_unlock(&f->lock);
        }
        kza_av.unlock(buffer, 1);
    }
    pthread_mutex_unlock(&kza_av.registry);
}

static int kza_cam_av_load(void) {
    void *objc, *avf, *cm, *cv, *system;
    kza_cam_id (*allocate)(kza_cam_id, const char *, size_t);
    unsigned char (*add_method)(kza_cam_id, kza_cam_sel, void *, const char *);
    void (*register_class)(kza_cam_id);
    void **p;
    if (kza_av.loaded) return kza_av.ok;
    kza_av.loaded = 1;
    objc = dlopen("/usr/lib/libobjc.A.dylib", RTLD_NOW | RTLD_GLOBAL);
    avf = dlopen("/System/Library/Frameworks/AVFoundation.framework/AVFoundation", RTLD_NOW | RTLD_GLOBAL);
    cm = dlopen("/System/Library/Frameworks/CoreMedia.framework/CoreMedia", RTLD_NOW | RTLD_GLOBAL);
    cv = dlopen("/System/Library/Frameworks/CoreVideo.framework/CoreVideo", RTLD_NOW | RTLD_GLOBAL);
    system = dlopen("/usr/lib/libSystem.B.dylib", RTLD_NOW | RTLD_GLOBAL);
    if (!objc || !avf || !cm || !cv || !system) return 0;
    *(void **)&kza_av.cls = dlsym(objc, "objc_getClass");
    *(void **)&kza_av.sel = dlsym(objc, "sel_registerName");
    kza_av.send = dlsym(objc, "objc_msgSend");
    *(void **)&kza_av.pool_push = dlsym(objc, "objc_autoreleasePoolPush");
    *(void **)&kza_av.pool_pop = dlsym(objc, "objc_autoreleasePoolPop");
    *(void **)&kza_av.queue_create = dlsym(system, "dispatch_queue_create");
    *(void **)&kza_av.image_buffer = dlsym(cm, "CMSampleBufferGetImageBuffer");
    *(void **)&kza_av.lock = dlsym(cv, "CVPixelBufferLockBaseAddress");
    *(void **)&kza_av.unlock = dlsym(cv, "CVPixelBufferUnlockBaseAddress");
    *(void **)&kza_av.base = dlsym(cv, "CVPixelBufferGetBaseAddress");
    *(void **)&kza_av.row_bytes = dlsym(cv, "CVPixelBufferGetBytesPerRow");
    *(void **)&kza_av.width = dlsym(cv, "CVPixelBufferGetWidth");
    *(void **)&kza_av.height = dlsym(cv, "CVPixelBufferGetHeight");
    *(void **)&allocate = dlsym(objc, "objc_allocateClassPair");
    *(void **)&add_method = dlsym(objc, "class_addMethod");
    *(void **)&register_class = dlsym(objc, "objc_registerClassPair");
    if (!kza_av.cls || !kza_av.sel || !kza_av.send || !kza_av.pool_push || !kza_av.pool_pop || !kza_av.queue_create ||
        !kza_av.image_buffer || !kza_av.lock || !kza_av.unlock || !kza_av.base || !kza_av.row_bytes || !kza_av.width ||
        !kza_av.height || !allocate || !add_method || !register_class)
        return 0;
    if (!(p = (void **)dlsym(avf, "AVMediaTypeVideo"))) return 0;
    kza_av.video = *p;
    if (!(p = (void **)dlsym(avf, "AVMediaTypeAudio"))) return 0;
    kza_av.audio = *p;
    if (!(p = (void **)dlsym(avf, "AVCaptureSessionPreset640x480"))) return 0;
    kza_av.preset = *p;
    if (!(p = (void **)dlsym(cv, "kCVPixelBufferPixelFormatTypeKey"))) return 0;
    kza_av.format_key = *p;
    kza_av.delegate_class = kza_av.cls("KzaCameraDelegate");
    if (!kza_av.delegate_class) {
        kza_av.delegate_class = allocate(kza_av.cls("NSObject"), "KzaCameraDelegate", 0);
        if (!kza_av.delegate_class) return 0;
        add_method(kza_av.delegate_class, kza_av.sel("captureOutput:didOutputSampleBuffer:fromConnection:"),
                   (void *)kza_cam_av_frame, "v@:@^v@");
        register_class(kza_av.delegate_class);
    }
    kza_av.ok = 1;
    return 1;
}

static kza_cam_id kza_cam_av_devices(void) {
    return KZA_AV1(kza_cam_id, kza_cam_id, kza_av.cls("AVCaptureDevice"), "devicesWithMediaType:", kza_av.video);
}

static void kza_cam_sys_names(kza_list *names) {
    void *pool;
    kza_cam_id devices;
    size_t count, i;
    if (!kza_cam_av_load()) return;
    pool = kza_av.pool_push();
    devices = kza_cam_av_devices();
    count = devices ? KZA_AV0(size_t, devices, "count") : 0;
    for (i = 0; i < count; i++) {
        kza_cam_id device = KZA_AV1(kza_cam_id, size_t, devices, "objectAtIndex:", i);
        kza_cam_id name = KZA_AV0(kza_cam_id, device, "localizedName");
        const char *text = name ? KZA_AV0(const char *, name, "UTF8String") : NULL;
        KZA_PUSH(names, kza_str, kza_str_copy(text ? text : "", text ? strlen(text) : 0));
    }
    kza_av.pool_pop(pool);
}

typedef struct {
    kza_cam_id session, output, delegate;
} kza_cam_device;

static void kza_cam_av_release(kza_cam_device *d) {
    int i;
    if (d->session) {
        KZA_AV0(void, d->session, "stopRunning");
        KZA_AV0(void, d->session, "release");
    }
    if (d->output) {
        KZA_AV2(void, kza_cam_id, void *, d->output, "setSampleBufferDelegate:queue:", NULL, NULL);
        KZA_AV0(void, d->output, "release");
    }
    pthread_mutex_lock(&kza_av.registry);
    for (i = 0; i < 16; i++)
        if (kza_av.delegates[i].delegate == d->delegate) kza_av.delegates[i].delegate = NULL, kza_av.delegates[i].frame = NULL;
    pthread_mutex_unlock(&kza_av.registry);
    if (d->delegate) KZA_AV0(void, d->delegate, "release");
    free(d);
}

/* NULL, or the error's message. 1 restricted, 2 denied: asking again shows nothing. */
static const char *kza_cam_sys_open(int64_t index, kza_cam_frame *frame, void **out) {
    void *pool;
    kza_cam_id devices, device, input, number, settings, queue, error = NULL;
    kza_cam_device *d;
    size_t count;
    long status;
    int i, placed = 0;
    if (!kza_cam_av_load()) return KZA_MSG_CAM_FAILED;
    pool = kza_av.pool_push();
    status = KZA_AV1(long, kza_cam_id, kza_av.cls("AVCaptureDevice"), "authorizationStatusForMediaType:", kza_av.video);
    if (status == 1 || status == 2) {
        kza_av.pool_pop(pool);
        return KZA_MSG_CAM_NO_PERMISSION;
    }
    devices = kza_cam_av_devices();
    count = devices ? KZA_AV0(size_t, devices, "count") : 0;
    if ((size_t)index >= count) {
        kza_av.pool_pop(pool);
        return KZA_MSG_CAM_FAILED;
    }
    device = KZA_AV1(kza_cam_id, size_t, devices, "objectAtIndex:", (size_t)index);
    input = KZA_AV2(kza_cam_id, kza_cam_id, kza_cam_id *, kza_av.cls("AVCaptureDeviceInput"), "deviceInputWithDevice:error:",
                    device, &error);
    if (!input) {
        status = KZA_AV1(long, kza_cam_id, kza_av.cls("AVCaptureDevice"), "authorizationStatusForMediaType:", kza_av.video);
        kza_av.pool_pop(pool);
        return status == 2 ? KZA_MSG_CAM_NO_PERMISSION : KZA_MSG_CAM_FAILED;
    }
    d = (kza_cam_device *)calloc(1, sizeof *d);
    if (!d) abort();
    d->session = KZA_AV0(kza_cam_id, KZA_AV0(kza_cam_id, kza_av.cls("AVCaptureSession"), "alloc"), "init");
    if (KZA_AV1(signed char, kza_cam_id, d->session, "canSetSessionPreset:", kza_av.preset))
        KZA_AV1(void, kza_cam_id, d->session, "setSessionPreset:", kza_av.preset);
    if (!KZA_AV1(signed char, kza_cam_id, d->session, "canAddInput:", input)) {
        kza_cam_av_release(d);
        kza_av.pool_pop(pool);
        return KZA_MSG_CAM_FAILED;
    }
    KZA_AV1(void, kza_cam_id, d->session, "addInput:", input);
    d->output = KZA_AV0(kza_cam_id, KZA_AV0(kza_cam_id, kza_av.cls("AVCaptureVideoDataOutput"), "alloc"), "init");
    number = KZA_AV1(kza_cam_id, unsigned int, kza_av.cls("NSNumber"), "numberWithUnsignedInt:", 0x42475241u); /* 'BGRA' */
    settings = KZA_AV2(kza_cam_id, kza_cam_id, kza_cam_id, kza_av.cls("NSDictionary"), "dictionaryWithObject:forKey:", number,
                       kza_av.format_key);
    KZA_AV1(void, kza_cam_id, d->output, "setVideoSettings:", settings);
    KZA_AV1(void, signed char, d->output, "setAlwaysDiscardsLateVideoFrames:", 1);
    d->delegate = KZA_AV0(kza_cam_id, KZA_AV0(kza_cam_id, kza_av.delegate_class, "alloc"), "init");
    pthread_mutex_lock(&kza_av.registry);
    for (i = 0; i < 16 && !placed; i++)
        if (!kza_av.delegates[i].delegate) kza_av.delegates[i].delegate = d->delegate, kza_av.delegates[i].frame = frame, placed = 1;
    pthread_mutex_unlock(&kza_av.registry);
    queue = kza_av.queue_create("kz.kza.camera", NULL);
    KZA_AV2(void, kza_cam_id, void *, d->output, "setSampleBufferDelegate:queue:", d->delegate, queue);
    if (!placed || !KZA_AV1(signed char, kza_cam_id, d->session, "canAddOutput:", d->output)) {
        kza_cam_av_release(d);
        kza_av.pool_pop(pool);
        return KZA_MSG_CAM_FAILED;
    }
    KZA_AV1(void, kza_cam_id, d->session, "addOutput:", d->output);
    KZA_AV0(void, d->session, "startRunning");
    kza_av.pool_pop(pool);
    *out = d;
    return NULL;
}

static void kza_cam_sys_close(void *device) {
    void *pool;
    if (!device) return;
    pool = kza_av.pool_push();
    kza_cam_av_release((kza_cam_device *)device);
    kza_av.pool_pop(pool);
}

/* ------------------------------------------------------------ Windows: Media Foundation */
#elif defined(_WIN32)

typedef struct {
    unsigned long a;
    unsigned short b, c;
    unsigned char d[8];
} kza_cam_guid;

static const kza_cam_guid KZA_CAM_SOURCE_TYPE = {0xc60ac5fe, 0x252a, 0x478f, {0xa0, 0xef, 0xbc, 0x8f, 0xa5, 0xf7, 0xca, 0xd3}};
static const kza_cam_guid KZA_CAM_VIDCAP = {0x8ac3587a, 0x4ae7, 0x42d8, {0x99, 0xe0, 0x0a, 0x60, 0x13, 0xee, 0xf9, 0x0f}};
static const kza_cam_guid KZA_CAM_FRIENDLY_NAME = {0x60d0e559, 0x52f8, 0x4fa2, {0xbb, 0xce, 0xac, 0xdb, 0x34, 0xa8, 0xec, 0x01}};
static const kza_cam_guid KZA_CAM_IID_SOURCE = {0x279a808d, 0xaec7, 0x40c8, {0x9c, 0x6b, 0xa6, 0xb4, 0x92, 0xc7, 0x8a, 0x66}};
static const kza_cam_guid KZA_CAM_VIDEO_PROCESSING = {0xfb394f3d, 0xccf1, 0x42ee, {0xbb, 0xb3, 0xf9, 0xb8, 0x45, 0xd5, 0x68, 0x1d}};
static const kza_cam_guid KZA_CAM_MAJOR_TYPE = {0x48eba18e, 0xf8c9, 0x4687, {0xbf, 0x11, 0x0a, 0x74, 0xc9, 0xf9, 0x6a, 0x8f}};
static const kza_cam_guid KZA_CAM_SUBTYPE = {0xf7e34c9a, 0x42e8, 0x4714, {0xb7, 0x4b, 0xcb, 0x29, 0xd7, 0x2c, 0x35, 0xe5}};
static const kza_cam_guid KZA_CAM_FRAME_SIZE = {0x1652c33d, 0xd6b2, 0x4012, {0xb8, 0x34, 0x72, 0x03, 0x08, 0x49, 0xa3, 0x7d}};
static const kza_cam_guid KZA_CAM_STRIDE = {0x644b4e48, 0x1e02, 0x4516, {0xb0, 0xeb, 0xc0, 0x1c, 0xa9, 0xd4, 0x9a, 0xc6}};
static const kza_cam_guid KZA_CAM_VIDEO = {0x73646976, 0x0000, 0x0010, {0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71}};
static const kza_cam_guid KZA_CAM_RGB32 = {0x00000016, 0x0000, 0x0010, {0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71}};

#define KZA_CAM_FIRST_VIDEO 0xfffffffcu
#define KZA_CAM_VT(o, i) ((*(void ***)(o))[i])

static struct {
    int loaded, ok;
    long(WINAPI *startup)(unsigned long, unsigned long);
    long(WINAPI *attributes)(void **, unsigned int);
    long(WINAPI *enumerate)(void *, void ***, unsigned int *);
    long(WINAPI *reader)(void *, void *, void **);
    long(WINAPI *media_type)(void **);
    long(WINAPI *co_init)(void *, unsigned long);
    void(WINAPI *task_free)(void *);
} kza_mf;

static int kza_cam_mf_load(void) {
    HMODULE plat, mf, rw, ole;
    if (kza_mf.loaded) return kza_mf.ok;
    kza_mf.loaded = 1;
    plat = LoadLibraryW(L"mfplat.dll");
    mf = LoadLibraryW(L"mf.dll");
    rw = LoadLibraryW(L"mfreadwrite.dll");
    ole = LoadLibraryW(L"ole32.dll");
    if (!plat || !mf || !rw || !ole) return 0;
    *(FARPROC *)&kza_mf.startup = GetProcAddress(plat, "MFStartup");
    *(FARPROC *)&kza_mf.attributes = GetProcAddress(plat, "MFCreateAttributes");
    *(FARPROC *)&kza_mf.enumerate = GetProcAddress(mf, "MFEnumDeviceSources");
    *(FARPROC *)&kza_mf.reader = GetProcAddress(rw, "MFCreateSourceReaderFromMediaSource");
    *(FARPROC *)&kza_mf.media_type = GetProcAddress(plat, "MFCreateMediaType");
    *(FARPROC *)&kza_mf.co_init = GetProcAddress(ole, "CoInitializeEx");
    *(FARPROC *)&kza_mf.task_free = GetProcAddress(ole, "CoTaskMemFree");
    if (!kza_mf.startup || !kza_mf.attributes || !kza_mf.enumerate || !kza_mf.reader || !kza_mf.media_type ||
        !kza_mf.co_init || !kza_mf.task_free)
        return 0;
    kza_mf.startup(0x00020070, 0);
    kza_mf.ok = 1;
    return 1;
}

/* A device's name (UTF-16) as text. */
static kza_str kza_cam_utf8(const wchar_t *wide) {
    int n = WideCharToMultiByte(CP_UTF8, 0, wide, -1, NULL, 0, NULL, NULL);
    char *text;
    if (n <= 1) return kza_str_lit("", 0);
    text = kza_alloc_text((size_t)n);
    WideCharToMultiByte(CP_UTF8, 0, wide, -1, text, n, NULL, NULL);
    return kza_str_lit(text, (int64_t)n - 1);
}

static void kza_cam_release(void *o) {
    if (o) ((unsigned long(WINAPI *)(void *))KZA_CAM_VT(o, 2))(o);
}

/* IMFAttributes: GetUINT32 7, GetUINT64 8, GetAllocatedString 13, SetUINT32 21, SetGUID 24;
 * IMFActivate::ActivateObject 33; IMFSourceReader: GetCurrentMediaType 6, SetCurrentMediaType 7,
 * ReadSample 9; IMFSample::ConvertToContiguousBuffer 41; IMFMediaBuffer: Lock 3, Unlock 4;
 * IMFMediaSource::Shutdown 12. */
static long kza_cam_set_guid(void *o, const kza_cam_guid *key, const kza_cam_guid *value) {
    return ((long(WINAPI *)(void *, const kza_cam_guid *, const kza_cam_guid *))KZA_CAM_VT(o, 24))(o, key, value);
}

/* The video devices (IMFActivate, released by the caller); their number. */
static unsigned int kza_cam_mf_devices(void ***out) {
    void *attrs = NULL, **list = NULL;
    unsigned int count = 0;
    long hr;
    *out = NULL;
    kza_mf.co_init(NULL, 0);
    if (kza_mf.attributes(&attrs, 1) < 0) return 0;
    kza_cam_set_guid(attrs, &KZA_CAM_SOURCE_TYPE, &KZA_CAM_VIDCAP);
    hr = kza_mf.enumerate(attrs, &list, &count);
    kza_cam_release(attrs);
    if (hr < 0 || !list) return 0;
    *out = list;
    return count;
}

static void kza_cam_sys_names(kza_list *names) {
    void **list;
    unsigned int count, i;
    if (!kza_cam_mf_load()) return;
    count = kza_cam_mf_devices(&list);
    for (i = 0; i < count; i++) {
        wchar_t *text = NULL;
        unsigned int len = 0;
        long hr = ((long(WINAPI *)(void *, const kza_cam_guid *, wchar_t **, unsigned int *))KZA_CAM_VT(list[i], 13))(
            list[i], &KZA_CAM_FRIENDLY_NAME, &text, &len);
        KZA_PUSH(names, kza_str, hr >= 0 && text ? kza_cam_utf8(text) : kza_str_lit("", 0));
        if (text) kza_mf.task_free(text);
        kza_cam_release(list[i]);
    }
    if (list) kza_mf.task_free(list);
}

typedef struct {
    void *source, *reader;
    kza_cam_frame *frame;
    int64_t width, height, stride;
    volatile LONG stop;
    HANDLE thread;
} kza_cam_device;

static DWORD WINAPI kza_cam_mf_read(void *arg) {
    kza_cam_device *d = (kza_cam_device *)arg;
    long(WINAPI * read)(void *, unsigned long, unsigned long, unsigned long *, unsigned long *, long long *, void **) =
        (long(WINAPI *)(void *, unsigned long, unsigned long, unsigned long *, unsigned long *, long long *, void **))
            KZA_CAM_VT(d->reader, 9);
    kza_mf.co_init(NULL, 0);
    while (!d->stop) {
        unsigned long stream = 0, flags = 0;
        long long time = 0;
        void *sample = NULL, *buffer = NULL;
        long hr = read(d->reader, KZA_CAM_FIRST_VIDEO, 0, &stream, &flags, &time, &sample);
        if (hr < 0 || (flags & 2)) { /* MF_SOURCE_READERF_ENDOFSTREAM */
            kza_cam_release(sample);
            break;
        }
        if (!sample) continue;
        if (((long(WINAPI *)(void *, void **))KZA_CAM_VT(sample, 41))(sample, &buffer) >= 0 && buffer) {
            unsigned char *bytes = NULL;
            unsigned long max = 0, len = 0;
            if (((long(WINAPI *)(void *, unsigned char **, unsigned long *, unsigned long *))KZA_CAM_VT(buffer, 3))(
                    buffer, &bytes, &max, &len) >= 0 &&
                bytes) {
                kza_cam_mutex_lock(&d->frame->lock);
                kza_cam_bgra_into(d->frame, bytes, len, d->width, d->height, d->stride);
                kza_cam_mutex_unlock(&d->frame->lock);
                ((long(WINAPI *)(void *))KZA_CAM_VT(buffer, 4))(buffer);
            }
            kza_cam_release(buffer);
        }
        kza_cam_release(sample);
    }
    return 0;
}

static void kza_cam_mf_shutdown(void *source) {
    ((long(WINAPI *)(void *))KZA_CAM_VT(source, 12))(source);
    kza_cam_release(source);
}

static const char *kza_cam_sys_open(int64_t index, kza_cam_frame *frame, void **out) {
    void **list, *source = NULL, *attrs = NULL, *reader = NULL, *wanted = NULL, *current = NULL;
    unsigned int count, i, stride = 0;
    unsigned long long size = 0;
    long hr;
    kza_cam_device *d;
    if (!kza_cam_mf_load()) return KZA_MSG_CAM_FAILED;
    count = kza_cam_mf_devices(&list);
    if ((uint64_t)index >= count) {
        for (i = 0; i < count; i++) kza_cam_release(list[i]);
        if (list) kza_mf.task_free(list);
        return KZA_MSG_CAM_FAILED;
    }
    hr = ((long(WINAPI *)(void *, const kza_cam_guid *, void **))KZA_CAM_VT(list[index], 33))(list[index], &KZA_CAM_IID_SOURCE,
                                                                                              &source);
    for (i = 0; i < count; i++) kza_cam_release(list[i]);
    kza_mf.task_free(list);
    if (hr < 0) return hr == (long)0x80070005 ? KZA_MSG_CAM_NO_PERMISSION : KZA_MSG_CAM_FAILED;
    kza_mf.attributes(&attrs, 1);
    ((long(WINAPI *)(void *, const kza_cam_guid *, unsigned int))KZA_CAM_VT(attrs, 21))(attrs, &KZA_CAM_VIDEO_PROCESSING, 1);
    hr = kza_mf.reader(source, attrs, &reader);
    kza_cam_release(attrs);
    if (hr < 0) {
        kza_cam_mf_shutdown(source);
        return hr == (long)0x80070005 ? KZA_MSG_CAM_NO_PERMISSION : KZA_MSG_CAM_FAILED;
    }
    kza_mf.media_type(&wanted);
    kza_cam_set_guid(wanted, &KZA_CAM_MAJOR_TYPE, &KZA_CAM_VIDEO);
    kza_cam_set_guid(wanted, &KZA_CAM_SUBTYPE, &KZA_CAM_RGB32);
    hr = ((long(WINAPI *)(void *, unsigned long, unsigned long *, void *))KZA_CAM_VT(reader, 7))(reader, KZA_CAM_FIRST_VIDEO, NULL,
                                                                                               wanted);
    kza_cam_release(wanted);
    if (hr < 0 || ((long(WINAPI *)(void *, unsigned long, void **))KZA_CAM_VT(reader, 6))(reader, KZA_CAM_FIRST_VIDEO, &current) < 0) {
        kza_cam_release(reader);
        kza_cam_mf_shutdown(source);
        return KZA_MSG_CAM_FAILED;
    }
    ((long(WINAPI *)(void *, const kza_cam_guid *, unsigned long long *))KZA_CAM_VT(current, 8))(current, &KZA_CAM_FRAME_SIZE, &size);
    d = (kza_cam_device *)calloc(1, sizeof *d);
    if (!d) abort();
    d->width = (int64_t)(size >> 32);
    d->height = (int64_t)(size & 0xffffffffu);
    if (((long(WINAPI *)(void *, const kza_cam_guid *, unsigned int *))KZA_CAM_VT(current, 7))(current, &KZA_CAM_STRIDE, &stride) >= 0)
        d->stride = (int64_t)(int32_t)stride;
    else
        d->stride = d->width * 4;
    kza_cam_release(current);
    if (d->width <= 0 || d->height <= 0) {
        free(d);
        kza_cam_release(reader);
        kza_cam_mf_shutdown(source);
        return KZA_MSG_CAM_FAILED;
    }
    d->source = source;
    d->reader = reader;
    d->frame = frame;
    d->thread = CreateThread(NULL, 0, kza_cam_mf_read, d, 0, NULL);
    if (!d->thread) {
        free(d);
        kza_cam_release(reader);
        kza_cam_mf_shutdown(source);
        return KZA_MSG_CAM_FAILED;
    }
    *out = d;
    return NULL;
}

static void kza_cam_sys_close(void *device) {
    kza_cam_device *d = (kza_cam_device *)device;
    if (!d) return;
    d->stop = 1;
    WaitForSingleObject(d->thread, INFINITE); /* the next frame comes within a frame's time */
    CloseHandle(d->thread);
    kza_cam_release(d->reader);
    kza_cam_mf_shutdown(d->source);
    free(d);
}

/* ------------------------------------------------------------ Linux: V4L2 */
#elif defined(__linux__)
#include <fcntl.h>
#include <linux/videodev2.h>
#include <poll.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <unistd.h>

/* The capture devices: up to 64, their paths in paths[] and names pushed. */
static int kza_cam_v4l2_devices(char paths[][24], kza_list *names) {
    int i, found = 0;
    for (i = 0; i < 64; i++) {
        char path[24];
        struct v4l2_capability cap;
        int fd, ok;
        uint32_t caps;
        snprintf(path, sizeof path, "/dev/video%d", i);
        fd = open(path, O_RDWR | O_NONBLOCK | O_CLOEXEC); /* the light comes on with VIDIOC_STREAMON */
        if (fd < 0) continue;
        memset(&cap, 0, sizeof cap);
        ok = ioctl(fd, VIDIOC_QUERYCAP, &cap) == 0;
        close(fd);
        if (!ok) continue;
        caps = (cap.capabilities & V4L2_CAP_DEVICE_CAPS) ? cap.device_caps : cap.capabilities;
        if (!(caps & V4L2_CAP_VIDEO_CAPTURE) || !(caps & V4L2_CAP_STREAMING)) continue;
        if (paths) memcpy(paths[found], path, sizeof path);
        if (names) {
            size_t n = 0;
            while (n < sizeof cap.card && cap.card[n]) n++;
            KZA_PUSH(names, kza_str, kza_str_copy((const char *)cap.card, n));
        }
        found++;
    }
    return found;
}

static void kza_cam_sys_names(kza_list *names) {
    kza_cam_v4l2_devices(NULL, names);
}

typedef struct {
    int fd;
    void *at[4];
    size_t length[4];
    int count;
    int64_t width, height, row;
    kza_cam_frame *frame;
    volatile int stop;
    pthread_t thread;
} kza_cam_device;

/* media::linux::yuyv_into (the caller holds the frame's lock). */
static void kza_cam_yuyv_into(kza_cam_frame *f, const unsigned char *bytes, size_t len, int64_t w, int64_t h, int64_t row) {
    int64_t x, y;
    int k;
    if (f->width * f->height != w * h || !f->pixels) {
        uint32_t *p = (uint32_t *)realloc(f->pixels, (size_t)(w * h) * sizeof(uint32_t));
        if (!p) return;
        f->pixels = p;
    }
    for (y = 0; y < h; y++)
        for (x = 0; x < w; x += 2) {
            size_t at = (size_t)(y * row + x * 2);
            int u, v;
            if (at + 4 > len) return;
            u = bytes[at + 1] - 128;
            v = bytes[at + 3] - 128;
            for (k = 0; k < 2 && x + k < w; k++) {
                int c = 298 * (bytes[at + 2 * k] - 16) + 128, r = c + 409 * v, g = c - 100 * u - 208 * v, b = c + 516 * u;
                r = r < 0 ? 0 : r > 255 * 256 ? 255 * 256 : r;
                g = g < 0 ? 0 : g > 255 * 256 ? 255 * 256 : g;
                b = b < 0 ? 0 : b > 255 * 256 ? 255 * 256 : b;
                f->pixels[y * w + x + k] = 0xff000000u | (uint32_t)(r >> 8) << 16 | (uint32_t)(g >> 8) << 8 | (uint32_t)(b >> 8);
            }
        }
    f->width = w;
    f->height = h;
    f->number++;
}

static void *kza_cam_v4l2_read(void *arg) {
    kza_cam_device *d = (kza_cam_device *)arg;
    while (!d->stop) {
        struct pollfd wait;
        struct v4l2_buffer b;
        wait.fd = d->fd;
        wait.events = POLLIN;
        wait.revents = 0;
        if (poll(&wait, 1, 100) <= 0) continue; /* 100 ms, so that stopping is noticed */
        memset(&b, 0, sizeof b);
        b.type = V4L2_BUF_TYPE_VIDEO_CAPTURE;
        b.memory = V4L2_MEMORY_MMAP;
        if (ioctl(d->fd, VIDIOC_DQBUF, &b) != 0) continue;
        if ((int)b.index < d->count) {
            size_t used = b.bytesused < d->length[b.index] ? b.bytesused : d->length[b.index];
            kza_cam_mutex_lock(&d->frame->lock);
            kza_cam_yuyv_into(d->frame, (const unsigned char *)d->at[b.index], used, d->width, d->height, d->row);
            kza_cam_mutex_unlock(&d->frame->lock);
        }
        ioctl(d->fd, VIDIOC_QBUF, &b);
    }
    return NULL;
}

static void kza_cam_v4l2_unmap(kza_cam_device *d) {
    int i;
    for (i = 0; i < d->count; i++) munmap(d->at[i], d->length[i]);
}

static const char *kza_cam_sys_open(int64_t index, kza_cam_frame *frame, void **out) {
    char paths[64][24];
    int n = kza_cam_v4l2_devices(paths, NULL), fd, i, type = V4L2_BUF_TYPE_VIDEO_CAPTURE;
    struct v4l2_format format;
    struct v4l2_requestbuffers request;
    kza_cam_device *d;
    if (index < 0 || index >= n) return KZA_MSG_CAM_FAILED;
    fd = open(paths[index], O_RDWR | O_CLOEXEC);
    if (fd < 0) return errno == EACCES ? KZA_MSG_CAM_NO_PERMISSION : KZA_MSG_CAM_FAILED;
    memset(&format, 0, sizeof format);
    format.type = V4L2_BUF_TYPE_VIDEO_CAPTURE;
    format.fmt.pix.width = 640;
    format.fmt.pix.height = 480;
    format.fmt.pix.pixelformat = V4L2_PIX_FMT_YUYV;
    format.fmt.pix.field = V4L2_FIELD_ANY;
    if (ioctl(fd, VIDIOC_S_FMT, &format) != 0 || format.fmt.pix.pixelformat != V4L2_PIX_FMT_YUYV) {
        close(fd);
        return KZA_MSG_CAM_FAILED;
    }
    memset(&request, 0, sizeof request);
    request.count = 4;
    request.type = V4L2_BUF_TYPE_VIDEO_CAPTURE;
    request.memory = V4L2_MEMORY_MMAP;
    if (ioctl(fd, VIDIOC_REQBUFS, &request) != 0 || request.count == 0) {
        close(fd);
        return KZA_MSG_CAM_FAILED;
    }
    d = (kza_cam_device *)calloc(1, sizeof *d);
    if (!d) abort();
    d->fd = fd;
    d->frame = frame;
    d->width = format.fmt.pix.width;
    d->height = format.fmt.pix.height;
    d->row = format.fmt.pix.bytesperline > (uint32_t)(d->width * 2) ? format.fmt.pix.bytesperline : d->width * 2;
    for (i = 0; i < (int)request.count && i < 4; i++) {
        struct v4l2_buffer b;
        void *at;
        memset(&b, 0, sizeof b);
        b.index = (uint32_t)i;
        b.type = V4L2_BUF_TYPE_VIDEO_CAPTURE;
        b.memory = V4L2_MEMORY_MMAP;
        if (ioctl(fd, VIDIOC_QUERYBUF, &b) != 0) break;
        at = mmap(NULL, b.length, PROT_READ, MAP_SHARED, fd, (off_t)b.m.offset);
        if (at == MAP_FAILED) break;
        d->at[d->count] = at;
        d->length[d->count] = b.length;
        d->count++;
        if (ioctl(fd, VIDIOC_QBUF, &b) != 0) break;
    }
    if (d->count != (int)(request.count < 4 ? request.count : 4) || ioctl(fd, VIDIOC_STREAMON, &type) != 0 ||
        pthread_create(&d->thread, NULL, kza_cam_v4l2_read, d) != 0) {
        kza_cam_v4l2_unmap(d);
        close(fd);
        free(d);
        return KZA_MSG_CAM_FAILED;
    }
    *out = d;
    return NULL;
}

static void kza_cam_sys_close(void *device) {
    kza_cam_device *d = (kza_cam_device *)device;
    int type = V4L2_BUF_TYPE_VIDEO_CAPTURE;
    if (!d) return;
    d->stop = 1;
    pthread_join(d->thread, NULL);
    ioctl(d->fd, VIDIOC_STREAMOFF, &type);
    kza_cam_v4l2_unmap(d);
    close(d->fd);
    free(d);
}

/* ------------------------------------------------------------ elsewhere: none */
#else
static void kza_cam_sys_names(kza_list *names) {
    (void)names;
}

static const char *kza_cam_sys_open(int64_t index, kza_cam_frame *frame, void **out) {
    (void)index, (void)frame, (void)out;
    return KZA_MSG_CAM_NONE;
}

static void kza_cam_sys_close(void *device) {
    (void)device;
}
#endif

/* ------------------------------------------------------------ sound: the systems */
#if defined(__APPLE__)

/* AudioStreamBasicDescription and AudioQueueBuffer. */
typedef struct {
    double rate;
    uint32_t format, flags, bytes_per_packet, frames_per_packet, bytes_per_frame, channels, bits, reserved;
} kza_asbd;

typedef struct {
    uint32_t capacity;
    void *data;
    uint32_t size;
    void *user;
    uint32_t description_capacity;
    void *descriptions;
    uint32_t description_count;
} kza_aq_buffer;

static struct {
    int loaded, ok;
    int32_t (*new_input)(const kza_asbd *, void *, void *, void *, void *, uint32_t, void **);
    int32_t (*new_output)(const kza_asbd *, void *, void *, void *, void *, uint32_t, void **);
    int32_t (*allocate)(void *, uint32_t, kza_aq_buffer **);
    int32_t (*enqueue)(void *, kza_aq_buffer *, uint32_t, const void *);
    int32_t (*start)(void *, const void *);
    int32_t (*stop)(void *, unsigned char);
    int32_t (*dispose)(void *, unsigned char);
} kza_aq;

static int kza_aq_load(void) {
    void *at;
    if (kza_aq.loaded) return kza_aq.ok;
    kza_aq.loaded = 1;
    at = dlopen("/System/Library/Frameworks/AudioToolbox.framework/AudioToolbox", RTLD_NOW | RTLD_GLOBAL);
    if (!at) return 0;
    *(void **)&kza_aq.new_input = dlsym(at, "AudioQueueNewInput");
    *(void **)&kza_aq.new_output = dlsym(at, "AudioQueueNewOutput");
    *(void **)&kza_aq.allocate = dlsym(at, "AudioQueueAllocateBuffer");
    *(void **)&kza_aq.enqueue = dlsym(at, "AudioQueueEnqueueBuffer");
    *(void **)&kza_aq.start = dlsym(at, "AudioQueueStart");
    *(void **)&kza_aq.stop = dlsym(at, "AudioQueueStop");
    *(void **)&kza_aq.dispose = dlsym(at, "AudioQueueDispose");
    kza_aq.ok = kza_aq.new_input && kza_aq.new_output && kza_aq.allocate && kza_aq.enqueue && kza_aq.start &&
                kza_aq.stop && kza_aq.dispose;
    return kza_aq.ok;
}

static kza_asbd kza_aq_pcm(uint32_t rate, uint32_t channels, uint32_t bits) {
    kza_asbd d;
    d.rate = (double)rate;
    d.format = 0x6c70636d; /* 'lpcm' */
    d.flags = bits == 16 ? 0x4 | 0x8 : 0x8; /* signed (16 bits), packed */
    d.bytes_per_packet = d.bytes_per_frame = channels * bits / 8;
    d.frames_per_packet = 1;
    d.channels = channels;
    d.bits = bits;
    d.reserved = 0;
    return d;
}

typedef struct {
    void *queue;
    kza_recorded *recorded;
    volatile int running;
} kza_mic_device;

static void kza_aq_heard(void *user, void *queue, kza_aq_buffer *buffer, const void *start, uint32_t count, const void *descs) {
    kza_mic_device *d = (kza_mic_device *)user;
    (void)start, (void)count, (void)descs;
    if (buffer->data && buffer->size >= 2) kza_recorded_push(d->recorded, (const int16_t *)buffer->data, buffer->size / 2);
    if (d->running) kza_aq.enqueue(queue, buffer, 0, NULL);
}

static void kza_aq_played(void *user, void *queue, kza_aq_buffer *buffer) {
    (void)user, (void)queue, (void)buffer;
}

static const char *kza_sys_mic_open(kza_recorded *r, void **out) {
    void *pool;
    long status;
    size_t count;
    kza_mic_device *d;
    kza_asbd desc;
    int i;
    if (!kza_cam_av_load() || !kza_aq_load()) return KZA_MSG_MIC_FAILED;
    pool = kza_av.pool_push();
    status = KZA_AV1(long, kza_cam_id, kza_av.cls("AVCaptureDevice"), "authorizationStatusForMediaType:", kza_av.audio);
    {
        kza_cam_id devices = KZA_AV1(kza_cam_id, kza_cam_id, kza_av.cls("AVCaptureDevice"), "devicesWithMediaType:", kza_av.audio);
        count = devices ? KZA_AV0(size_t, devices, "count") : 0;
    }
    kza_av.pool_pop(pool);
    if (status == 1 || status == 2) return KZA_MSG_MIC_NO_PERMISSION;
    if (count == 0) return KZA_MSG_MIC_NONE;
    d = (kza_mic_device *)calloc(1, sizeof *d);
    if (!d) abort();
    d->recorded = r;
    d->running = 1;
    desc = kza_aq_pcm(44100, 1, 16);
    if (kza_aq.new_input(&desc, (void *)kza_aq_heard, d, NULL, NULL, 0, &d->queue) != 0 || !d->queue) {
        free(d);
        return KZA_MSG_MIC_FAILED;
    }
    for (i = 0; i < 3; i++) {
        kza_aq_buffer *b = NULL;
        if (kza_aq.allocate(d->queue, 8820, &b) == 0 && b) kza_aq.enqueue(d->queue, b, 0, NULL);
    }
    if (kza_aq.start(d->queue, NULL) != 0) {
        kza_aq.dispose(d->queue, 1);
        free(d);
        return KZA_MSG_MIC_FAILED;
    }
    *out = d;
    return NULL;
}

static void kza_sys_mic_close(void *device) {
    kza_mic_device *d = (kza_mic_device *)device;
    d->running = 0;
    kza_aq.stop(d->queue, 1); /* the buffers come back: the last samples are in */
    kza_aq.dispose(d->queue, 1);
    free(d);
}

static const char *kza_sys_snd_open(int channels, int rate, int bits, const unsigned char *data, size_t len, void **out) {
    void *queue = NULL;
    kza_aq_buffer *b = NULL;
    kza_asbd desc;
    if (!kza_aq_load()) return KZA_MSG_SND_FAILED;
    desc = kza_aq_pcm((uint32_t)rate, (uint32_t)channels, (uint32_t)bits);
    if (kza_aq.new_output(&desc, (void *)kza_aq_played, NULL, NULL, NULL, 0, &queue) != 0 || !queue)
        return KZA_MSG_SND_FAILED;
    if (kza_aq.allocate(queue, len ? (uint32_t)len : 1, &b) != 0 || !b) {
        kza_aq.dispose(queue, 1);
        return KZA_MSG_SND_FAILED;
    }
    if (len) memcpy(b->data, data, len);
    b->size = (uint32_t)len;
    if (kza_aq.enqueue(queue, b, 0, NULL) != 0 || kza_aq.start(queue, NULL) != 0) {
        kza_aq.dispose(queue, 1);
        return KZA_MSG_SND_FAILED;
    }
    kza_aq.stop(queue, 0); /* after what is queued */
    *out = queue;
    return NULL;
}

static void kza_sys_snd_close(void *device) {
    kza_aq.stop(device, 1);
    kza_aq.dispose(device, 1);
}

#elif defined(_WIN32)

typedef struct {
    unsigned short tag, channels;
    unsigned long rate, bytes_per_second;
    unsigned short block, bits, extra;
} kza_wave_format;

typedef struct kza_wave_header {
    char *data;
    unsigned long length, recorded;
    uintptr_t user;
    unsigned long flags, loops;
    struct kza_wave_header *next;
    uintptr_t reserved;
} kza_wave_header;

static struct {
    int loaded, ok;
    unsigned(WINAPI *in_count)(void);
    unsigned(WINAPI *in_open)(void **, unsigned, const kza_wave_format *, uintptr_t, uintptr_t, unsigned long);
    unsigned(WINAPI *in_prepare)(void *, kza_wave_header *, unsigned);
    unsigned(WINAPI *in_unprepare)(void *, kza_wave_header *, unsigned);
    unsigned(WINAPI *in_add)(void *, kza_wave_header *, unsigned);
    unsigned(WINAPI *in_start)(void *);
    unsigned(WINAPI *in_reset)(void *);
    unsigned(WINAPI *in_close)(void *);
    unsigned(WINAPI *out_open)(void **, unsigned, const kza_wave_format *, uintptr_t, uintptr_t, unsigned long);
    unsigned(WINAPI *out_prepare)(void *, kza_wave_header *, unsigned);
    unsigned(WINAPI *out_unprepare)(void *, kza_wave_header *, unsigned);
    unsigned(WINAPI *out_write)(void *, kza_wave_header *, unsigned);
    unsigned(WINAPI *out_reset)(void *);
    unsigned(WINAPI *out_close)(void *);
} kza_wm;

static int kza_wm_load(void) {
    HMODULE w;
    if (kza_wm.loaded) return kza_wm.ok;
    kza_wm.loaded = 1;
    w = LoadLibraryW(L"winmm.dll");
    if (!w) return 0;
    *(FARPROC *)&kza_wm.in_count = GetProcAddress(w, "waveInGetNumDevs");
    *(FARPROC *)&kza_wm.in_open = GetProcAddress(w, "waveInOpen");
    *(FARPROC *)&kza_wm.in_prepare = GetProcAddress(w, "waveInPrepareHeader");
    *(FARPROC *)&kza_wm.in_unprepare = GetProcAddress(w, "waveInUnprepareHeader");
    *(FARPROC *)&kza_wm.in_add = GetProcAddress(w, "waveInAddBuffer");
    *(FARPROC *)&kza_wm.in_start = GetProcAddress(w, "waveInStart");
    *(FARPROC *)&kza_wm.in_reset = GetProcAddress(w, "waveInReset");
    *(FARPROC *)&kza_wm.in_close = GetProcAddress(w, "waveInClose");
    *(FARPROC *)&kza_wm.out_open = GetProcAddress(w, "waveOutOpen");
    *(FARPROC *)&kza_wm.out_prepare = GetProcAddress(w, "waveOutPrepareHeader");
    *(FARPROC *)&kza_wm.out_unprepare = GetProcAddress(w, "waveOutUnprepareHeader");
    *(FARPROC *)&kza_wm.out_write = GetProcAddress(w, "waveOutWrite");
    *(FARPROC *)&kza_wm.out_reset = GetProcAddress(w, "waveOutReset");
    *(FARPROC *)&kza_wm.out_close = GetProcAddress(w, "waveOutClose");
    kza_wm.ok = kza_wm.in_count && kza_wm.in_open && kza_wm.in_prepare && kza_wm.in_unprepare && kza_wm.in_add &&
                kza_wm.in_start && kza_wm.in_reset && kza_wm.in_close && kza_wm.out_open && kza_wm.out_prepare &&
                kza_wm.out_unprepare && kza_wm.out_write && kza_wm.out_reset && kza_wm.out_close;
    return kza_wm.ok;
}

static kza_wave_format kza_wm_format(int rate, int channels, int bits) {
    kza_wave_format f;
    f.tag = 1;
    f.channels = (unsigned short)channels;
    f.rate = (unsigned long)rate;
    f.block = (unsigned short)(channels * bits / 8);
    f.bytes_per_second = (unsigned long)rate * f.block;
    f.bits = (unsigned short)bits;
    f.extra = 0;
    return f;
}

typedef struct {
    void *h;
    kza_recorded *recorded;
    volatile LONG stop;
    HANDLE thread;
    kza_wave_header headers[4];
    char buffers[4][8820];
} kza_mic_device;

static void kza_wm_take(kza_mic_device *d, kza_wave_header *h) {
    if (h->recorded >= 2) kza_recorded_push(d->recorded, (const int16_t *)h->data, h->recorded / 2);
    h->recorded = 0;
}

/* A callback may not call winmm back: a thread polls the buffers. */
static DWORD WINAPI kza_wm_listen(void *arg) {
    kza_mic_device *d = (kza_mic_device *)arg;
    int i;
    while (!d->stop) {
        for (i = 0; i < 4; i++)
            if (d->headers[i].flags & 1) { /* WHDR_DONE */
                kza_wm_take(d, &d->headers[i]);
                d->headers[i].flags &= ~1ul;
                kza_wm.in_add(d->h, &d->headers[i], sizeof(kza_wave_header));
            }
        Sleep(10);
    }
    kza_wm.in_reset(d->h); /* the buffers come back done, with what they have */
    for (i = 0; i < 4; i++) {
        if (d->headers[i].flags & 1) kza_wm_take(d, &d->headers[i]);
        kza_wm.in_unprepare(d->h, &d->headers[i], sizeof(kza_wave_header));
    }
    kza_wm.in_close(d->h);
    return 0;
}

static const char *kza_sys_mic_open(kza_recorded *r, void **out) {
    kza_mic_device *d;
    kza_wave_format f;
    int i;
    if (!kza_wm_load()) return KZA_MSG_MIC_FAILED;
    if (kza_wm.in_count() == 0) return KZA_MSG_MIC_NONE;
    d = (kza_mic_device *)calloc(1, sizeof *d);
    if (!d) abort();
    d->recorded = r;
    f = kza_wm_format(44100, 1, 16);
    if (kza_wm.in_open(&d->h, 0xffffffffu, &f, 0, 0, 0) != 0 || !d->h) {
        free(d);
        return KZA_MSG_MIC_FAILED;
    }
    for (i = 0; i < 4; i++) {
        d->headers[i].data = d->buffers[i];
        d->headers[i].length = sizeof d->buffers[i];
        kza_wm.in_prepare(d->h, &d->headers[i], sizeof(kza_wave_header));
        kza_wm.in_add(d->h, &d->headers[i], sizeof(kza_wave_header));
    }
    kza_wm.in_start(d->h);
    d->thread = CreateThread(NULL, 0, kza_wm_listen, d, 0, NULL);
    if (!d->thread) {
        kza_wm.in_reset(d->h);
        for (i = 0; i < 4; i++) kza_wm.in_unprepare(d->h, &d->headers[i], sizeof(kza_wave_header));
        kza_wm.in_close(d->h);
        free(d);
        return KZA_MSG_MIC_FAILED;
    }
    *out = d;
    return NULL;
}

static void kza_sys_mic_close(void *device) {
    kza_mic_device *d = (kza_mic_device *)device;
    d->stop = 1;
    WaitForSingleObject(d->thread, INFINITE);
    CloseHandle(d->thread);
    free(d);
}

typedef struct {
    void *h;
    kza_wave_header header;
    unsigned char *data;
} kza_snd_device;

static const char *kza_sys_snd_open(int channels, int rate, int bits, const unsigned char *data, size_t len, void **out) {
    kza_snd_device *d;
    kza_wave_format f;
    if (!kza_wm_load()) return KZA_MSG_SND_FAILED;
    d = (kza_snd_device *)calloc(1, sizeof *d);
    if (!d) abort();
    d->data = (unsigned char *)malloc(len ? len : 1);
    if (!d->data) abort();
    if (len) memcpy(d->data, data, len);
    f = kza_wm_format(rate, channels, bits);
    if (kza_wm.out_open(&d->h, 0xffffffffu, &f, 0, 0, 0) != 0 || !d->h) {
        free(d->data);
        free(d);
        return KZA_MSG_SND_FAILED;
    }
    d->header.data = (char *)d->data;
    d->header.length = (unsigned long)len;
    if (kza_wm.out_prepare(d->h, &d->header, sizeof(kza_wave_header)) != 0 ||
        kza_wm.out_write(d->h, &d->header, sizeof(kza_wave_header)) != 0) {
        kza_wm.out_close(d->h);
        free(d->data);
        free(d);
        return KZA_MSG_SND_FAILED;
    }
    *out = d;
    return NULL;
}

static void kza_sys_snd_close(void *device) {
    kza_snd_device *d = (kza_snd_device *)device;
    kza_wm.out_reset(d->h);
    kza_wm.out_unprepare(d->h, &d->header, sizeof(kza_wave_header));
    kza_wm.out_close(d->h);
    free(d->data);
    free(d);
}

#elif defined(__linux__)
#include <dlfcn.h>

static struct {
    int loaded, ok;
    int (*open)(void **, const char *, int, int);
    int (*set_params)(void *, int, int, unsigned, unsigned, int, unsigned);
    long (*readi)(void *, void *, unsigned long);
    long (*writei)(void *, const void *, unsigned long);
    int (*recover)(void *, int, int);
    int (*drain)(void *);
    int (*drop)(void *);
    int (*close)(void *);
} kza_alsa;

static int kza_alsa_load(void) {
    void *lib;
    if (kza_alsa.loaded) return kza_alsa.ok;
    kza_alsa.loaded = 1;
    lib = dlopen("libasound.so.2", RTLD_NOW);
    if (!lib) return 0;
    *(void **)&kza_alsa.open = dlsym(lib, "snd_pcm_open");
    *(void **)&kza_alsa.set_params = dlsym(lib, "snd_pcm_set_params");
    *(void **)&kza_alsa.readi = dlsym(lib, "snd_pcm_readi");
    *(void **)&kza_alsa.writei = dlsym(lib, "snd_pcm_writei");
    *(void **)&kza_alsa.recover = dlsym(lib, "snd_pcm_recover");
    *(void **)&kza_alsa.drain = dlsym(lib, "snd_pcm_drain");
    *(void **)&kza_alsa.drop = dlsym(lib, "snd_pcm_drop");
    *(void **)&kza_alsa.close = dlsym(lib, "snd_pcm_close");
    kza_alsa.ok = kza_alsa.open && kza_alsa.set_params && kza_alsa.readi && kza_alsa.writei && kza_alsa.recover &&
                  kza_alsa.drain && kza_alsa.drop && kza_alsa.close;
    return kza_alsa.ok;
}

typedef struct {
    void *pcm;
    kza_recorded *recorded;
    volatile int stop;
    pthread_t thread;
} kza_mic_device;

static void *kza_alsa_listen(void *arg) {
    kza_mic_device *d = (kza_mic_device *)arg;
    int16_t buffer[2205];
    while (!d->stop) {
        long got = kza_alsa.readi(d->pcm, buffer, 2205);
        if (got > 0) kza_recorded_push(d->recorded, buffer, (size_t)got);
        else if (got < 0 && kza_alsa.recover(d->pcm, (int)got, 1) < 0) break;
    }
    kza_alsa.close(d->pcm);
    return NULL;
}

static const char *kza_sys_mic_open(kza_recorded *r, void **out) {
    kza_mic_device *d;
    int opened;
    if (!kza_alsa_load()) return KZA_MSG_MIC_NONE;
    d = (kza_mic_device *)calloc(1, sizeof *d);
    if (!d) abort();
    d->recorded = r;
    opened = kza_alsa.open(&d->pcm, "default", 1 /* capture */, 0);
    if (opened < 0) {
        free(d);
        return -opened == ENOENT || -opened == ENODEV ? KZA_MSG_MIC_NONE
               : -opened == EACCES || -opened == EPERM ? KZA_MSG_MIC_NO_PERMISSION
                                                       : KZA_MSG_MIC_FAILED;
    }
    /* S16_LE, read/write interleaved, mono, 44 100 Hz, resampling allowed, 100 ms */
    if (kza_alsa.set_params(d->pcm, 2, 3, 1, 44100, 1, 100000) < 0 || pthread_create(&d->thread, NULL, kza_alsa_listen, d) != 0) {
        kza_alsa.close(d->pcm);
        free(d);
        return KZA_MSG_MIC_FAILED;
    }
    *out = d;
    return NULL;
}

static void kza_sys_mic_close(void *device) {
    kza_mic_device *d = (kza_mic_device *)device;
    d->stop = 1;
    pthread_join(d->thread, NULL);
    free(d);
}

typedef struct {
    void *pcm;
    unsigned char *data;
    size_t len, frame;
    volatile int stop;
    pthread_t thread;
} kza_snd_device;

static void *kza_alsa_play(void *arg) {
    kza_snd_device *d = (kza_snd_device *)arg;
    size_t at = 0;
    while (at + d->frame <= d->len && !d->stop) {
        size_t frames = (d->len - at) / d->frame;
        long wrote = kza_alsa.writei(d->pcm, d->data + at, frames < 4410 ? frames : 4410);
        if (wrote > 0) at += (size_t)wrote * d->frame;
        else if (wrote < 0 && kza_alsa.recover(d->pcm, (int)wrote, 1) < 0) break;
    }
    if (d->stop) kza_alsa.drop(d->pcm);
    else kza_alsa.drain(d->pcm);
    kza_alsa.close(d->pcm);
    return NULL;
}

static const char *kza_sys_snd_open(int channels, int rate, int bits, const unsigned char *data, size_t len, void **out) {
    kza_snd_device *d;
    if (!kza_alsa_load()) return KZA_MSG_SND_FAILED;
    d = (kza_snd_device *)calloc(1, sizeof *d);
    if (!d) abort();
    if (kza_alsa.open(&d->pcm, "default", 0 /* playback */, 0) < 0) {
        free(d);
        return KZA_MSG_SND_FAILED;
    }
    if (kza_alsa.set_params(d->pcm, bits == 16 ? 2 : 1, 3, (unsigned)channels, (unsigned)rate, 1, 100000) < 0) {
        kza_alsa.close(d->pcm);
        free(d);
        return KZA_MSG_SND_FAILED;
    }
    d->data = (unsigned char *)malloc(len ? len : 1);
    if (!d->data) abort();
    if (len) memcpy(d->data, data, len);
    d->len = len;
    d->frame = (size_t)(channels * bits / 8);
    if (pthread_create(&d->thread, NULL, kza_alsa_play, d) != 0) {
        kza_alsa.close(d->pcm);
        free(d->data);
        free(d);
        return KZA_MSG_SND_FAILED;
    }
    *out = d;
    return NULL;
}

static void kza_sys_snd_close(void *device) {
    kza_snd_device *d = (kza_snd_device *)device;
    d->stop = 1;
    pthread_join(d->thread, NULL);
    free(d->data);
    free(d);
}

#else
static const char *kza_sys_mic_open(kza_recorded *r, void **out) {
    (void)r, (void)out;
    return KZA_MSG_MIC_NONE;
}

static void kza_sys_mic_close(void *device) {
    (void)device;
}

static const char *kza_sys_snd_open(int channels, int rate, int bits, const unsigned char *data, size_t len, void **out) {
    (void)channels, (void)rate, (void)bits, (void)data, (void)len, (void)out;
    return KZA_MSG_SND_FAILED;
}

static void kza_sys_snd_close(void *device) {
    (void)device;
}
#endif

/* ------------------------------------------------------------ sound: arecord and aplay */
/* media::commands: when the system's library cannot be reached (Linux without libasound: a
 * static musl program, `--target linux`), or KZA_SOUND_COMMANDS asks for it (tests, with
 * stand-in arecord and aplay first on PATH), sound goes through alsa-utils' programs. */
#if !defined(_WIN32)
#include <fcntl.h>
#include <signal.h>
#include <spawn.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

extern char **environ;

static int kza_snd_commands(void) {
    const char *v = getenv("KZA_SOUND_COMMANDS");
    if (v && *v) return 1;
#if defined(__linux__)
    return !kza_alsa_load();
#else
    return 0;
#endif
}

/* A pause that is not the program's (kza_sleep_ms counts into its clock). */
static void kza_cmd_nap(long ms) {
    struct timespec t;
    t.tv_sec = ms / 1000;
    t.tv_nsec = ms % 1000 * 1000000L;
    nanosleep(&t, NULL);
}

/* A pipe whose ends other programs do not get. */
static int kza_cmd_pipe(int ends[2]) {
    if (pipe(ends) != 0) return -1;
    fcntl(ends[0], F_SETFD, FD_CLOEXEC);
    fcntl(ends[1], F_SETFD, FD_CLOEXEC);
    return 0;
}

/* Starts a program found on PATH with its input, output and errors on these descriptors (-1:
 * /dev/null): its process, or -1 with errno (ENOENT: there is no such program). */
static pid_t kza_cmd_spawn(char *const argv[], int in, int out, int err) {
    posix_spawn_file_actions_t actions;
    pid_t pid;
    int failed;
    posix_spawn_file_actions_init(&actions);
    if (in >= 0) posix_spawn_file_actions_adddup2(&actions, in, 0);
    else posix_spawn_file_actions_addopen(&actions, 0, "/dev/null", O_RDONLY, 0);
    if (out >= 0) posix_spawn_file_actions_adddup2(&actions, out, 1);
    else posix_spawn_file_actions_addopen(&actions, 1, "/dev/null", O_WRONLY, 0);
    if (err >= 0) posix_spawn_file_actions_adddup2(&actions, err, 2);
    else posix_spawn_file_actions_addopen(&actions, 2, "/dev/null", O_WRONLY, 0);
    failed = posix_spawnp(&pid, argv[0], &actions, NULL, argv, environ);
    posix_spawn_file_actions_destroy(&actions);
    if (failed) {
        errno = failed;
        return -1;
    }
    return pid;
}

typedef struct {
    pid_t pid;
    int out, err;
    kza_recorded *recorded;
    volatile int began; /* 1 samples came, 2 it ended without */
    char said[512];     /* what it wrote as errors: the first bytes */
    size_t said_len;
    pthread_t thread, errors;
} kza_cmd_mic;

static void *kza_cmd_listen(void *arg) {
    kza_cmd_mic *d = (kza_cmd_mic *)arg;
    unsigned char bytes[4410];
    int16_t samples[2206];
    int odd = -1;
    for (;;) {
        ssize_t got = read(d->out, bytes, sizeof bytes);
        size_t i = 0, n = 0;
        if (got < 0 && errno == EINTR) continue;
        if (got <= 0) break;
        d->began = 1;
        if (odd >= 0) {
            samples[n++] = (int16_t)(uint16_t)(odd | bytes[0] << 8);
            odd = -1;
            i = 1;
        }
        for (; i + 1 < (size_t)got; i += 2) samples[n++] = (int16_t)(uint16_t)(bytes[i] | bytes[i + 1] << 8);
        if (i < (size_t)got) odd = bytes[i];
        if (n) kza_recorded_push(d->recorded, samples, n);
    }
    if (!d->began) d->began = 2;
    return NULL;
}

/* Its errors are read as they come, so that the pipe never fills. */
static void *kza_cmd_errors(void *arg) {
    kza_cmd_mic *d = (kza_cmd_mic *)arg;
    char buffer[256];
    for (;;) {
        ssize_t got = read(d->err, buffer, sizeof buffer);
        if (got < 0 && errno == EINTR) continue;
        if (got <= 0) break;
        if (d->said_len + (size_t)got < sizeof d->said) {
            memcpy(d->said + d->said_len, buffer, (size_t)got);
            d->said_len += (size_t)got;
        }
    }
    return NULL;
}

/* commands::record: arecord on the default capture device, 16-bit mono at 44 100 Hz. */
static const char *kza_cmd_mic_open(kza_recorded *r, void **out) {
    char *argv[] = {"arecord", "-q", "-t", "raw", "-f", "S16_LE", "-c", "1", "-r", "44100", NULL};
    kza_cmd_mic *d;
    int o[2], e[2], waited, status = 0, missing;
    if (kza_cmd_pipe(o) != 0) return KZA_MSG_MIC_FAILED;
    if (kza_cmd_pipe(e) != 0) {
        close(o[0]);
        close(o[1]);
        return KZA_MSG_MIC_FAILED;
    }
    d = (kza_cmd_mic *)calloc(1, sizeof *d);
    if (!d) abort();
    d->recorded = r;
    d->out = o[0];
    d->err = e[0];
    d->pid = kza_cmd_spawn(argv, -1, o[1], e[1]);
    missing = d->pid < 0 && errno == ENOENT;
    close(o[1]);
    close(e[1]);
    if (d->pid < 0) {
        close(d->out);
        close(d->err);
        free(d);
        return missing ? KZA_MSG_SND_TOOLS : KZA_MSG_MIC_FAILED;
    }
    if (pthread_create(&d->thread, NULL, kza_cmd_listen, d) != 0) {
        kill(d->pid, SIGKILL);
        waitpid(d->pid, NULL, 0);
        close(d->out);
        close(d->err);
        free(d);
        return KZA_MSG_MIC_FAILED;
    }
    if (pthread_create(&d->errors, NULL, kza_cmd_errors, d) != 0) {
        kill(d->pid, SIGKILL);
        waitpid(d->pid, NULL, 0);
        pthread_join(d->thread, NULL);
        close(d->out);
        close(d->err);
        free(d);
        return KZA_MSG_MIC_FAILED;
    }
    /* Up to five seconds for the first samples (arecord gives them in a moment), or for the
     * program to end: an error. */
    for (waited = 0; waited < 5000 && !d->began; waited += 10) kza_cmd_nap(10);
    if (d->began == 2) {
        const char *why;
        waitpid(d->pid, &status, 0);
        pthread_join(d->thread, NULL);
        pthread_join(d->errors, NULL);
        d->said[d->said_len] = '\0';
        why = WIFEXITED(status) && WEXITSTATUS(status) == 127 ? KZA_MSG_SND_TOOLS
              : strstr(d->said, "Permission denied") || strstr(d->said, "Operation not permitted")
                  ? KZA_MSG_MIC_NO_PERMISSION
              : strstr(d->said, "No such file") || strstr(d->said, "No such device") || strstr(d->said, "no soundcards") ||
                      strstr(d->said, "Unknown PCM")
                  ? KZA_MSG_MIC_NONE
                  : KZA_MSG_MIC_FAILED;
        close(d->out);
        close(d->err);
        free(d);
        return why;
    }
    *out = d;
    return NULL;
}

static void kza_cmd_mic_close(void *device) {
    kza_cmd_mic *d = (kza_cmd_mic *)device;
    kill(d->pid, SIGKILL);
    waitpid(d->pid, NULL, 0);
    /* The pipes end: the threads read what is left (the last samples are in) and stop. */
    pthread_join(d->thread, NULL);
    pthread_join(d->errors, NULL);
    close(d->out);
    close(d->err);
    free(d);
}

typedef struct {
    pid_t pid;
    int in;
    unsigned char *data;
    size_t len;
    int64_t ends; /* when it ends (ms, as kza_time_ms) */
    volatile int stop;
    pthread_t thread;
} kza_cmd_snd;

static void *kza_cmd_feed(void *arg) {
    kza_cmd_snd *d = (kza_cmd_snd *)arg;
    size_t at = 0;
    sigset_t pipe_signal;
    /* aplay ended early: write fails (EPIPE) instead of SIGPIPE ending the program. */
    sigemptyset(&pipe_signal);
    sigaddset(&pipe_signal, SIGPIPE);
    pthread_sigmask(SIG_BLOCK, &pipe_signal, NULL);
    while (at < d->len && !d->stop) {
        size_t n = d->len - at < 4410 ? d->len - at : 4410;
        ssize_t wrote = write(d->in, d->data + at, n);
        if (wrote < 0 && errno == EINTR) continue;
        if (wrote <= 0) break;
        at += (size_t)wrote;
    }
    close(d->in); /* aplay plays what it still has and ends */
    return NULL;
}

/* commands::play: aplay in the sound's own format. */
static const char *kza_cmd_snd_open(int channels, int rate, int bits, const unsigned char *data, size_t len, void **out) {
    char c[16], r[16];
    char *argv[] = {"aplay", "-q", "-t", "raw", "-f", bits == 16 ? "S16_LE" : "U8", "-c", c, "-r", r, NULL};
    kza_cmd_snd *d;
    int p[2], missing;
    uint64_t frame = (uint64_t)(channels * bits / 8);
    /* Before aplay starts (that can take a while): no later than the program's own end. */
    int64_t ends = kza_time_ms() + (int64_t)((uint64_t)len / (frame ? frame : 1) * 1000 / (uint64_t)rate);
    snprintf(c, sizeof c, "%d", channels);
    snprintf(r, sizeof r, "%d", rate);
    if (kza_cmd_pipe(p) != 0) return KZA_MSG_SND_FAILED;
#ifdef F_SETNOSIGPIPE
    fcntl(p[1], F_SETNOSIGPIPE, 1);
#endif
    d = (kza_cmd_snd *)calloc(1, sizeof *d);
    if (!d) abort();
    d->pid = kza_cmd_spawn(argv, p[0], -1, -1);
    missing = d->pid < 0 && errno == ENOENT;
    close(p[0]);
    if (d->pid < 0) {
        close(p[1]);
        free(d);
        return missing ? KZA_MSG_SND_TOOLS : KZA_MSG_SND_FAILED;
    }
    d->in = p[1];
    d->data = (unsigned char *)malloc(len ? len : 1);
    if (!d->data) abort();
    if (len) memcpy(d->data, data, len);
    d->len = len;
    d->ends = ends;
    if (pthread_create(&d->thread, NULL, kza_cmd_feed, d) != 0) {
        kill(d->pid, SIGKILL);
        waitpid(d->pid, NULL, 0);
        close(d->in);
        free(d->data);
        free(d);
        return KZA_MSG_SND_FAILED;
    }
    *out = d;
    return NULL;
}

static void kza_cmd_snd_close(void *device) {
    kza_cmd_snd *d = (kza_cmd_snd *)device;
    int waited;
    d->stop = 1;
    /* Stopped early: at once. At its end (the program waited for it, give or take a
     * moment): what aplay still has plays. */
    if (kza_time_ms() + 100 < d->ends) kill(d->pid, SIGKILL);
    pthread_join(d->thread, NULL);
    /* Up to five seconds (aplay ends in a moment; a slow start under load takes longer). */
    for (waited = 0; waited < 5000 && waitpid(d->pid, NULL, WNOHANG) == 0; waited += 10) kza_cmd_nap(10);
    if (waited >= 5000) {
        kill(d->pid, SIGKILL);
        waitpid(d->pid, NULL, 0);
    }
    free(d->data);
    free(d);
}
#endif

/* The microphone and speakers: the system's, or arecord and aplay. */
typedef struct {
    int commands;
    void *device;
} kza_snd_handle;

static const char *kza_mic_open(kza_recorded *r, void **out) {
    kza_snd_handle *h = (kza_snd_handle *)calloc(1, sizeof *h);
    const char *error;
    if (!h) abort();
#if !defined(_WIN32)
    h->commands = kza_snd_commands();
    error = h->commands ? kza_cmd_mic_open(r, &h->device) : kza_sys_mic_open(r, &h->device);
#else
    error = kza_sys_mic_open(r, &h->device);
#endif
    if (error) {
        free(h);
        return error;
    }
    *out = h;
    return NULL;
}

static void kza_mic_close(void *device) {
    kza_snd_handle *h = (kza_snd_handle *)device;
#if !defined(_WIN32)
    if (h->commands) kza_cmd_mic_close(h->device);
    else
#endif
        kza_sys_mic_close(h->device);
    free(h);
}

static const char *kza_snd_open(int channels, int rate, int bits, const unsigned char *data, size_t len, void **out) {
    kza_snd_handle *h = (kza_snd_handle *)calloc(1, sizeof *h);
    const char *error;
    if (!h) abort();
#if !defined(_WIN32)
    h->commands = kza_snd_commands();
    error = h->commands ? kza_cmd_snd_open(channels, rate, bits, data, len, &h->device)
                        : kza_sys_snd_open(channels, rate, bits, data, len, &h->device);
#else
    error = kza_sys_snd_open(channels, rate, bits, data, len, &h->device);
#endif
    if (error) {
        free(h);
        return error;
    }
    *out = h;
    return NULL;
}

static void kza_snd_close(void *device) {
    kza_snd_handle *h = (kza_snd_handle *)device;
#if !defined(_WIN32)
    if (h->commands) kza_cmd_snd_close(h->device);
    else
#endif
        kza_sys_snd_close(h->device);
    free(h);
}

/* ------------------------------------------------------------ the cameras */

typedef struct {
    int on, fake, has_shown;
    uint64_t from, shown; /* fake: the program's frame when turned on; the frame in picture */
    kza_image picture;    /* malloc'd pixels */
    kza_image file;       /* fake: the PNG KZA_CAMERA_FAKE names (no pixels: the colour bars) */
    kza_cam_frame *frame; /* a system's camera: shared with its thread */
    void *device;
} kza_camera;

static kza_camera *kza_cams;
static size_t kza_cam_count;

static int kza_cam_env(const char *name) {
    const char *v = getenv(name);
    return v && *v;
}

/* media::fake_frame */
static void kza_cam_fake_frame(uint64_t n, uint32_t *px) {
    static const uint32_t bars[8] = {0xffffff, 0xffff00, 0x00ffff, 0x00ff00, 0xff00ff, 0xff0000, 0x0000ff, 0x000000};
    int64_t x, y;
    for (y = 0; y < KZA_CAM_FAKE_HEIGHT; y++)
        for (x = 0; x < KZA_CAM_FAKE_WIDTH; x++) {
            uint32_t rgb;
            if (y < 180) rgb = bars[((uint64_t)(x / 40) + n) % 8];
            else if (y >= 196 && y < 212 && x >= 8 && (x - 8) % 19 < 16 && (x - 8) / 19 < 16)
                rgb = (n >> (15 - (x - 8) / 19)) & 1 ? 0xffffff : 0x505050;
            else rgb = 0x202020;
            px[y * KZA_CAM_FAKE_WIDTH + x] = 0xff000000u | rgb;
        }
}

/* камералар() */
static kza_list *kza_cam_list(void) {
    kza_list *l = kza_list_new(sizeof(kza_str), 4);
    if (kza_cam_env("KZA_CAMERA_FAKE")) KZA_PUSH(l, kza_str, kza_cstr(KZA_CAM_FAKE_NAME));
    else if (!kza_cam_env("KZA_UI_HEADLESS")) kza_cam_sys_names(l);
    return l;
}

static void kza_cam_stop(kza_camera *c) {
    if (!c->on) return;
    c->on = 0;
    if (c->device) kza_cam_sys_close(c->device);
    c->device = NULL;
    if (c->frame) {
        kza_cam_mutex_free(&c->frame->lock);
        free(c->frame->pixels);
        free(c->frame);
        c->frame = NULL;
    }
    free(c->picture.pixels);
    c->picture.pixels = NULL;
    c->picture.width = c->picture.height = 0;
    free(c->file.pixels);
    c->file.pixels = NULL;
}

static void kza_cam_stop_all(void) {
    size_t i;
    for (i = 0; i < kza_cam_count; i++) kza_cam_stop(&kza_cams[i]);
}

/* media::picture: the camera's newest frame, 0 x 0 until the first comes. */
static const kza_image *kza_cam_picture(int64_t index, kza_str name, int line, int col) {
    kza_camera *c;
    if (index < 0 || (size_t)index >= kza_cam_count || !kza_cams[index].on) kza_cam_name_error(name, KZA_MSG_CAM_NOT_ON, line, col);
    c = &kza_cams[index];
    if (c->fake && c->file.pixels) {
        uint64_t n = kza_ui.frame >= c->from ? kza_ui.frame - c->from : 0;
        if (!c->has_shown || c->shown != n) {
            size_t bytes = (size_t)(c->file.width * c->file.height) * sizeof(uint32_t);
            if (!c->picture.pixels) {
                c->picture.pixels = (uint32_t *)malloc(bytes);
                if (!c->picture.pixels) abort();
            }
            memcpy(c->picture.pixels, c->file.pixels, bytes);
            c->picture.width = c->file.width;
            c->picture.height = c->file.height;
            c->shown = n;
            c->has_shown = 1;
        }
    } else if (c->fake) {
        uint64_t n = kza_ui.frame >= c->from ? kza_ui.frame - c->from : 0;
        if (!c->has_shown || c->shown != n) {
            if (!c->picture.pixels) {
                c->picture.pixels = (uint32_t *)malloc(KZA_CAM_FAKE_WIDTH * KZA_CAM_FAKE_HEIGHT * sizeof(uint32_t));
                if (!c->picture.pixels) abort();
            }
            kza_cam_fake_frame(n, c->picture.pixels);
            c->picture.width = KZA_CAM_FAKE_WIDTH;
            c->picture.height = KZA_CAM_FAKE_HEIGHT;
            c->shown = n;
            c->has_shown = 1;
        }
    } else {
        kza_cam_frame *f = c->frame;
        kza_cam_mutex_lock(&f->lock);
        if (f->number > 0 && (!c->has_shown || c->shown != f->number)) {
            uint32_t *p = (uint32_t *)realloc(c->picture.pixels, (size_t)(f->width * f->height) * sizeof(uint32_t));
            if (!p) abort();
            memcpy(p, f->pixels, (size_t)(f->width * f->height) * sizeof(uint32_t));
            c->picture.pixels = p;
            c->picture.width = f->width;
            c->picture.height = f->height;
            c->shown = f->number;
            c->has_shown = 1;
        }
        kza_cam_mutex_unlock(&f->lock);
    }
    return &c->picture;
}

/* камера_қос(нөмір) */
static kza_str kza_cam_on(int64_t number, int line, int col) {
    kza_list *names = kza_cam_list();
    kza_camera *c;
    char text[48];
    if (names->len == 0) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_CAM_NONE, line, col);
    if (number < 0 || number >= names->len) {
        kza_buf m;
        kza_buf_init(&m);
        snprintf(text, sizeof text, "%" PRId64, number);
        kza_buf_add_cstr(&m, text);
        kza_buf_add_cstr(&m, KZA_MSG_CAM_NO_SUCH);
        kza_fail(KZA_TITLE_RUNTIME, kza_buf_finish(&m).ptr, line, col);
    }
    if ((size_t)number >= kza_cam_count) {
        kza_camera *more = (kza_camera *)realloc(kza_cams, (size_t)(number + 1) * sizeof *more);
        if (!more) abort();
        memset(more + kza_cam_count, 0, ((size_t)number + 1 - kza_cam_count) * sizeof *more);
        kza_cams = more;
        kza_cam_count = (size_t)number + 1;
    }
    if (!kza_ui_camera_hook) {
        kza_ui_camera_hook = kza_cam_picture;
        kza_media_at_exit();
    }
    c = &kza_cams[number];
    if (!c->on) {
        memset(c, 0, sizeof *c);
        if (kza_cam_env("KZA_CAMERA_FAKE")) {
            FILE *f = fopen(getenv("KZA_CAMERA_FAKE"), "rb");
            c->fake = 1;
            c->from = kza_ui.frame;
            if (f) { /* a PNG file: the stand-in shows it */
                unsigned char *bytes = NULL, chunk[4096];
                size_t n = 0, got, cap = 0;
                while ((got = fread(chunk, 1, sizeof chunk, f)) > 0) {
                    if (n + got > cap) {
                        unsigned char *more;
                        cap = cap ? cap * 2 : 65536;
                        while (n + got > cap) cap *= 2;
                        more = (unsigned char *)realloc(bytes, cap);
                        if (!more) abort();
                        bytes = more;
                    }
                    memcpy(bytes + n, chunk, got);
                    n += got;
                }
                fclose(f);
                if (!bytes || kza_png_decode(bytes, n, &c->file) != KZA_IMG_OK) c->file.pixels = NULL;
                free(bytes);
            }
        } else {
            const char *error;
            c->frame = (kza_cam_frame *)calloc(1, sizeof *c->frame);
            if (!c->frame) abort();
            kza_cam_mutex_init(&c->frame->lock);
            error = kza_cam_sys_open(number, c->frame, &c->device);
            if (error) {
                kza_cam_mutex_free(&c->frame->lock);
                free(c->frame);
                c->frame = NULL;
                kza_fail(KZA_TITLE_RUNTIME, error, line, col);
            }
        }
        c->on = 1;
    }
    snprintf(text, sizeof text, "%s%" PRId64, KZA_CAM_PREFIX, number);
    return kza_str_copy(text, strlen(text));
}

/* камера_тоқтат(камера) */
static void kza_cam_off(kza_str name, int line, int col) {
    int64_t index = kza_cam_parse(name);
    if (index < 0) kza_cam_name_error(name, KZA_MSG_CAM_NOT_A_CAMERA, line, col);
    if ((size_t)index < kza_cam_count) kza_cam_stop(&kza_cams[index]);
}

/* суретке_түсір(камера, жол) */
static void kza_cam_snapshot(kza_str name, kza_str path, int line, int col) {
    int64_t index = kza_cam_parse(name);
    const kza_image *img;
    kza_buf png;
    if (index < 0) kza_cam_name_error(name, KZA_MSG_CAM_NOT_A_CAMERA, line, col);
    img = kza_cam_picture(index, name, line, col);
    if (img->width == 0) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_CAM_NO_FRAME, line, col);
    kza_buf_init(&png);
    kza_png_encode(img->pixels, (size_t)img->width, (size_t)img->height, &png);
    kza_write_file(path, kza_str_lit(png.data, (int64_t)png.len), 0, line, col);
}

/* ------------------------------------------------------------ sound */

/* The recording (media::sound::Recording) and the sound playing. The path is copied with
 * malloc: the collector does not look into these. */
static struct {
    int on, fake;
    char *path;
    size_t path_len;
    int16_t *fake_samples;
    size_t fake_len;
    uint64_t from;
    kza_recorded *recorded;
    void *device;
} kza_rec;

static struct {
    int on;
    void *device;
    int64_t ends;
} kza_play;

static void kza_media_finish(void);
static int kza_vid_is_on(void);
static int kza_vid_finish(void);

static void kza_media_at_exit(void) {
    static int registered;
    if (!registered) {
        registered = 1;
        atexit(kza_media_finish);
    }
}

static int kza_snd_silent(void) {
    return kza_cam_env("KZA_MIC_FAKE") || kza_cam_env("KZA_UI_HEADLESS");
}

/* sound::clock: 735 samples a frame, 44.1 a millisecond of күт. */
static uint64_t kza_snd_clock(void) {
    return kza_ui.frame * 735 + kza_slept_ms * 441 / 10;
}

/* sound::parse_wav: 0, or 1 not a WAV, 2 a kind that does not play. */
static int kza_parse_wav(const unsigned char *b, size_t n, int *channels, int *rate, int *bits, size_t *data, size_t *len) {
    size_t at = 12;
    int have = 0, tag = 0;
    if (n < 12 || memcmp(b, "RIFF", 4) != 0 || memcmp(b + 8, "WAVE", 4) != 0) return 1;
    while (at + 8 <= n) {
        size_t size = (size_t)b[at + 4] | (size_t)b[at + 5] << 8 | (size_t)b[at + 6] << 16 | (size_t)b[at + 7] << 24;
        size_t body = at + 8;
        if (memcmp(b + at, "fmt ", 4) == 0 && body + 16 <= n) {
            tag = b[body] | b[body + 1] << 8;
            *channels = b[body + 2] | b[body + 3] << 8;
            *rate = (int)((uint32_t)b[body + 4] | (uint32_t)b[body + 5] << 8 | (uint32_t)b[body + 6] << 16 | (uint32_t)b[body + 7] << 24);
            *bits = b[body + 14] | b[body + 15] << 8;
            have = 1;
        } else if (memcmp(b + at, "data", 4) == 0) {
            if (!have) return 1;
            if (tag != 1 || *channels < 1 || *channels > 2 || (*bits != 8 && *bits != 16) || *rate == 0) return 2;
            *data = body;
            *len = size < n - body ? size : n - body;
            return 0;
        }
        if (size > n) break;
        at = body + size + (size & 1);
    }
    return 1;
}

/* sound::wav_bytes */
static void kza_wav_bytes(const int16_t *s, size_t n, kza_buf *out) {
    unsigned char h[44];
    uint32_t data = (uint32_t)(n * 2), v;
    size_t i;
    memcpy(h, "RIFF", 4);
    v = 36 + data;
    h[4] = (unsigned char)v, h[5] = (unsigned char)(v >> 8), h[6] = (unsigned char)(v >> 16), h[7] = (unsigned char)(v >> 24);
    memcpy(h + 8, "WAVEfmt ", 8);
    h[16] = 16, h[17] = h[18] = h[19] = 0;
    h[20] = 1, h[21] = 0, h[22] = 1, h[23] = 0;
    v = 44100;
    h[24] = (unsigned char)v, h[25] = (unsigned char)(v >> 8), h[26] = (unsigned char)(v >> 16), h[27] = (unsigned char)(v >> 24);
    v = 88200;
    h[28] = (unsigned char)v, h[29] = (unsigned char)(v >> 8), h[30] = (unsigned char)(v >> 16), h[31] = (unsigned char)(v >> 24);
    h[32] = 2, h[33] = 0, h[34] = 16, h[35] = 0;
    memcpy(h + 36, "data", 4);
    h[40] = (unsigned char)data, h[41] = (unsigned char)(data >> 8), h[42] = (unsigned char)(data >> 16), h[43] = (unsigned char)(data >> 24);
    kza_buf_add_bytes(out, (const char *)h, 44);
    for (i = 0; i < n; i++) {
        unsigned char two[2];
        two[0] = (unsigned char)((uint16_t)s[i] & 255);
        two[1] = (unsigned char)((uint16_t)s[i] >> 8);
        kza_buf_add_bytes(out, (const char *)two, 2);
    }
}

/* A file's bytes, with the errors of файл_оқы. */
static unsigned char *kza_snd_read(kza_str path, size_t *n, int line, int col) {
    FILE *f = kza_fopen(path, "rb");
    unsigned char *bytes = NULL, chunk[4096];
    size_t got, cap = 0;
    int failed;
    *n = 0;
    if (!f) kza_file_error(path, kza_file_fail(errno), KZA_MSG_FILE_NOT_FOUND, KZA_MSG_FILE_READ, line, col);
    while ((got = fread(chunk, 1, sizeof chunk, f)) > 0) {
        if (*n + got > cap) {
            unsigned char *more;
            cap = cap ? cap * 2 : 65536;
            while (*n + got > cap) cap *= 2;
            more = (unsigned char *)realloc(bytes, cap);
            if (!more) abort();
            bytes = more;
        }
        memcpy(bytes + *n, chunk, got);
        *n += got;
    }
    failed = ferror(f);
    fclose(f);
    if (failed) {
        free(bytes);
        kza_parse_error(path, KZA_MSG_FILE_READ, line, col);
    }
    return bytes;
}

/* sound::fake_samples into out (count samples). */
static void kza_snd_fake(int16_t *out, size_t count) {
    size_t i;
    for (i = 0; i < count; i++) out[i] = kza_rec.fake_len ? kza_rec.fake_samples[i % kza_rec.fake_len] : 0;
}

/* микрофон_жазу(жол) */
static void kza_snd_record(kza_str path, int line, int col) {
    const char *fake = getenv("KZA_MIC_FAKE");
    kza_buf empty;
    if (kza_rec.on || kza_vid_is_on()) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_SND_BUSY, line, col);
    memset(&kza_rec, 0, sizeof kza_rec);
    if (fake && *fake) {
        size_t n = 0, data = 0, len = 0, i;
        int channels = 0, rate = 0, bits = 0;
        unsigned char *bytes = NULL, chunk[4096];
        FILE *f = fopen(fake, "rb");
        size_t got, cap = 0;
        if (f) {
            while ((got = fread(chunk, 1, sizeof chunk, f)) > 0) {
                if (n + got > cap) {
                    unsigned char *more;
                    cap = cap ? cap * 2 : 65536;
                    while (n + got > cap) cap *= 2;
                    more = (unsigned char *)realloc(bytes, cap);
                    if (!more) abort();
                    bytes = more;
                }
                memcpy(bytes + n, chunk, got);
                n += got;
            }
            fclose(f);
        }
        if (!bytes || kza_parse_wav(bytes, n, &channels, &rate, &bits, &data, &len) != 0 || channels != 1 || bits != 16) {
            free(bytes);
            kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_SND_FAKE_BAD, line, col);
        }
        kza_rec.fake_len = len / 2;
        kza_rec.fake_samples = (int16_t *)malloc((kza_rec.fake_len ? kza_rec.fake_len : 1) * sizeof(int16_t));
        if (!kza_rec.fake_samples) abort();
        for (i = 0; i < kza_rec.fake_len; i++)
            kza_rec.fake_samples[i] = (int16_t)(uint16_t)(bytes[data + 2 * i] | bytes[data + 2 * i + 1] << 8);
        free(bytes);
        kza_rec.fake = 1;
        kza_rec.from = kza_snd_clock();
    } else if (kza_cam_env("KZA_UI_HEADLESS")) {
        kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_MIC_NONE, line, col);
    } else {
        const char *error;
        kza_rec.recorded = (kza_recorded *)calloc(1, sizeof *kza_rec.recorded);
        if (!kza_rec.recorded) abort();
        kza_cam_mutex_init(&kza_rec.recorded->lock);
        error = kza_mic_open(kza_rec.recorded, &kza_rec.device);
        if (error) {
            kza_cam_mutex_free(&kza_rec.recorded->lock);
            free(kza_rec.recorded);
            kza_rec.recorded = NULL;
            kza_fail(KZA_TITLE_RUNTIME, error, line, col);
        }
    }
    /* The file now: a folder that is not there is an error before anything is recorded. */
    kza_buf_init(&empty);
    kza_wav_bytes(NULL, 0, &empty);
    kza_rec.on = 1; /* so that an error below still stops the microphone at exit */
    kza_rec.path = (char *)malloc((size_t)path.len + 1);
    if (!kza_rec.path) abort();
    memcpy(kza_rec.path, path.ptr, (size_t)path.len);
    kza_rec.path_len = (size_t)path.len;
    kza_media_at_exit();
    {
        FILE *f = kza_fopen(path, "wb");
        int ok = f != NULL;
        if (!f) {
            int fail = kza_file_fail(errno);
            if (kza_rec.device) kza_mic_close(kza_rec.device);
            kza_rec.device = NULL;
            kza_rec.on = 0;
            kza_file_error(path, fail, KZA_MSG_FILE_NO_FOLDER, KZA_MSG_FILE_WRITE, line, col);
        }
        if (ok) ok = fwrite(empty.data, 1, empty.len, f) == empty.len;
        if (fclose(f) != 0) ok = 0;
        if (!ok) {
            if (kza_rec.device) kza_mic_close(kza_rec.device);
            kza_rec.device = NULL;
            kza_rec.on = 0;
            kza_parse_error(path, KZA_MSG_FILE_WRITE, line, col);
        }
    }
}

/* жазып_жатыр_ма() */
static bool kza_snd_recording(void) {
    return kza_rec.on != 0 || kza_vid_is_on();
}

/* дыбыс_деңгейі() */
static int64_t kza_snd_level(void) {
    if (!kza_rec.on) return 0;
    if (kza_rec.fake) {
        uint64_t now = kza_snd_clock(), start = now > 2205 ? now - 2205 : 0, i;
        int peak = 0;
        if (start < kza_rec.from) start = kza_rec.from;
        for (i = start; i < now; i++) {
            int16_t s = kza_rec.fake_len ? kza_rec.fake_samples[(i - kza_rec.from) % kza_rec.fake_len] : 0;
            int a = s < 0 ? -(int)s : s;
            if (a > peak) peak = a;
        }
        if (peak > 32767) peak = 32767;
        return peak * 100 / 32767;
    }
    return kza_rec.recorded ? kza_rec.recorded->level : 0;
}

/* The recording's samples, the microphone stopped (malloc'd). */
static int16_t *kza_snd_take(size_t *n) {
    int16_t *samples;
    if (kza_rec.fake) {
        uint64_t now = kza_snd_clock();
        *n = (size_t)(now > kza_rec.from ? now - kza_rec.from : 0);
        samples = (int16_t *)malloc((*n ? *n : 1) * sizeof(int16_t));
        if (!samples) abort();
        kza_snd_fake(samples, *n);
        free(kza_rec.fake_samples);
        return samples;
    }
    if (kza_rec.device) kza_mic_close(kza_rec.device); /* its last samples are in */
    *n = kza_rec.recorded->count;
    samples = kza_rec.recorded->samples;
    kza_cam_mutex_free(&kza_rec.recorded->lock);
    free(kza_rec.recorded);
    return samples;
}

/* жазуды_тоқтат() */
static void kza_snd_stop(int line, int col) {
    size_t n;
    int16_t *samples;
    kza_buf wav;
    kza_str path;
    if (kza_vid_is_on()) {
        int ok = kza_vid_finish();
        path = kza_str_copy(kza_rec.path, kza_rec.path_len);
        free(kza_rec.path);
        kza_rec.path = NULL;
        if (!ok) kza_parse_error(path, KZA_MSG_FILE_WRITE, line, col);
        return;
    }
    if (!kza_rec.on) return;
    kza_rec.on = 0;
    samples = kza_snd_take(&n);
    kza_buf_init(&wav);
    kza_wav_bytes(samples, n, &wav);
    free(samples);
    path = kza_str_copy(kza_rec.path, kza_rec.path_len);
    free(kza_rec.path);
    kza_write_file(path, kza_str_lit(wav.data, (int64_t)wav.len), 0, line, col);
}

/* дыбысты_тоқтат() */
static void kza_snd_stop_playing(void) {
    if (kza_play.on && kza_play.device) kza_snd_close(kza_play.device);
    kza_play.on = 0;
    kza_play.device = NULL;
}

/* дыбыс_ойнат(жол) */
static void kza_snd_play(kza_str path, int line, int col) {
    size_t n, data = 0, len = 0;
    int channels = 0, rate = 0, bits = 0, kind;
    unsigned char *bytes = kza_snd_read(path, &n, line, col);
    uint64_t frame, millis;
    kind = kza_parse_wav(bytes, n, &channels, &rate, &bits, &data, &len);
    if (kind != 0) {
        free(bytes);
        kza_cam_name_error(path, kind == 2 ? KZA_MSG_SND_WAV_KIND : KZA_MSG_SND_NOT_WAV, line, col);
    }
    frame = (uint64_t)(channels * bits / 8);
    millis = (uint64_t)len / (frame ? frame : 1) * 1000 / (uint64_t)rate;
    if (kza_cam_env("KZA_UI_TRACE")) {
        fflush(stdout);
        fprintf(stderr, "\xd0\xb4\xd1\x8b\xd0\xb1\xd1\x8b\xd1\x81 %.*s %" PRIu64 "\n", (int)path.len, path.ptr, millis);
    }
    kza_snd_stop_playing();
    kza_media_at_exit();
    if (!kza_snd_silent()) {
        const char *error = kza_snd_open(channels, rate, bits, bytes + data, len, &kza_play.device);
        if (error) {
            free(bytes);
            kza_fail(KZA_TITLE_RUNTIME, error, line, col);
        }
        kza_play.on = 1;
        kza_play.ends = kza_time_ms() + (int64_t)millis;
    }
    free(bytes);
}

/* The program ends: a recording is written (errors are not told), a sound plays to its end,
 * the cameras go off. */
static void kza_media_finish(void) {
    if (kza_vid_is_on()) {
        kza_vid_finish();
        free(kza_rec.path);
        kza_rec.path = NULL;
    } else if (kza_rec.on) {
        size_t n;
        int16_t *samples;
        kza_buf wav;
        FILE *f;
        kza_rec.on = 0;
        samples = kza_snd_take(&n);
        kza_buf_init(&wav);
        kza_wav_bytes(samples, n, &wav);
        free(samples);
        f = kza_fopen(kza_str_lit(kza_rec.path, (int64_t)kza_rec.path_len), "wb");
        if (f) {
            fwrite(wav.data, 1, wav.len, f);
            fclose(f);
        }
        free(kza_rec.path);
    }
    if (kza_play.on) {
        int64_t left = kza_play.ends - kza_time_ms();
        if (left > 0) kza_sleep_ms(left);
        kza_snd_stop_playing();
    }
    kza_cam_stop_all();
}

/* ------------------------------------------------------------ video: JPEG (media::video) */

static const uint8_t kza_jpeg_luma_q[64] = {16, 11, 10, 16, 24,  40,  51,  61,  12, 12, 14, 19, 26,  58,  60,  55,
                                            14, 13, 16, 24, 40,  57,  69,  56,  14, 17, 22, 29, 51,  87,  80,  62,
                                            18, 22, 37, 56, 68,  109, 103, 77,  24, 35, 55, 64, 81,  104, 113, 92,
                                            49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99};
static const uint8_t kza_jpeg_chroma_q[64] = {17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99,
                                              24, 26, 56, 99, 99, 99, 99, 99, 47, 66, 99, 99, 99, 99, 99, 99,
                                              99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
                                              99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99};
static const uint8_t kza_jpeg_zigzag[64] = {0,  1,  8,  16, 9,  2,  3,  10, 17, 24, 32, 25, 18, 11, 4,  5,
                                            12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6,  7,  14, 21, 28,
                                            35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51,
                                            58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63};
static const uint8_t kza_jpeg_dc_luma_bits[16] = {0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0};
static const uint8_t kza_jpeg_dc_chroma_bits[16] = {0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0};
static const uint8_t kza_jpeg_dc_values[12] = {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11};
static const uint8_t kza_jpeg_ac_luma_bits[16] = {0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 0x7d};
static const uint8_t kza_jpeg_ac_luma_values[162] = {
    0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14,
    0x32, 0x81, 0x91, 0xa1, 0x08, 0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09,
    0x0a, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a,
    0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65,
    0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88,
    0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9,
    0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca,
    0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea,
    0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa};
static const uint8_t kza_jpeg_ac_chroma_bits[16] = {0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 0x77};
static const uint8_t kza_jpeg_ac_chroma_values[162] = {
    0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71, 0x13, 0x22, 0x32,
    0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33, 0x52, 0xf0, 0x15, 0x62, 0x72, 0xd1, 0x0a, 0x16,
    0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38, 0x39,
    0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64,
    0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x82, 0x83, 0x84, 0x85, 0x86,
    0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7,
    0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8,
    0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9,
    0xea, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa};

static struct {
    int ready;
    uint32_t quant[2][64];
    uint32_t dc_code[2][256], dc_len[2][256], ac_code[2][256], ac_len[2][256];
} kza_jpeg;

static void kza_jpeg_huffman(const uint8_t *bits, const uint8_t *values, uint32_t *code_of, uint32_t *len_of) {
    uint32_t code = 0;
    int i, j, k = 0;
    for (i = 0; i < 16; i++) {
        for (j = 0; j < bits[i]; j++) {
            code_of[values[k]] = code++;
            len_of[values[k]] = (uint32_t)i + 1;
            k++;
        }
        code <<= 1;
    }
}

static void kza_jpeg_init(void) {
    int i, t;
    uint32_t scale = 200 - 85 * 2; /* quality 85 (video::QUALITY) */
    if (kza_jpeg.ready) return;
    for (t = 0; t < 2; t++)
        for (i = 0; i < 64; i++) {
            uint32_t q = ((t ? kza_jpeg_chroma_q[i] : kza_jpeg_luma_q[i]) * scale + 50) / 100;
            kza_jpeg.quant[t][i] = q < 1 ? 1 : q > 255 ? 255 : q;
        }
    kza_jpeg_huffman(kza_jpeg_dc_luma_bits, kza_jpeg_dc_values, kza_jpeg.dc_code[0], kza_jpeg.dc_len[0]);
    kza_jpeg_huffman(kza_jpeg_dc_chroma_bits, kza_jpeg_dc_values, kza_jpeg.dc_code[1], kza_jpeg.dc_len[1]);
    kza_jpeg_huffman(kza_jpeg_ac_luma_bits, kza_jpeg_ac_luma_values, kza_jpeg.ac_code[0], kza_jpeg.ac_len[0]);
    kza_jpeg_huffman(kza_jpeg_ac_chroma_bits, kza_jpeg_ac_chroma_values, kza_jpeg.ac_code[1], kza_jpeg.ac_len[1]);
    kza_jpeg.ready = 1;
}

/* Bytes into a malloc'd buffer. */
typedef struct {
    unsigned char *data;
    size_t len, cap;
} kza_bytes;

static void kza_bytes_add(kza_bytes *b, const void *p, size_t n) {
    if (b->len + n > b->cap) {
        size_t cap = b->cap ? b->cap : 4096;
        unsigned char *more;
        while (b->len + n > cap) cap *= 2;
        more = (unsigned char *)realloc(b->data, cap);
        if (!more) abort();
        b->data = more;
        b->cap = cap;
    }
    if (n) memcpy(b->data + b->len, p, n);
    b->len += n;
}

static void kza_bytes_byte(kza_bytes *b, unsigned v) {
    unsigned char c = (unsigned char)v;
    kza_bytes_add(b, &c, 1);
}

typedef struct {
    kza_bytes *out;
    uint32_t bits, count;
} kza_jbits;

static void kza_jbits_put(kza_jbits *w, uint32_t value, uint32_t count) {
    int i;
    for (i = (int)count - 1; i >= 0; i--) {
        w->bits = (w->bits << 1) | ((value >> i) & 1u);
        if (++w->count == 8) {
            kza_bytes_byte(w->out, w->bits & 255);
            if ((w->bits & 255) == 0xff) kza_bytes_byte(w->out, 0);
            w->bits = 0;
            w->count = 0;
        }
    }
}

#define KZA_DESCALE(x, n) (((x) + (1 << ((n)-1))) >> (n))

/* video::fdct (libjpeg's jpeg_fdct_islow) */
static void kza_fdct(int32_t *d) {
    int pass, i;
    for (pass = 0; pass < 2; pass++)
        for (i = 0; i < 8; i++) {
            int32_t *p[8], tmp0, tmp1, tmp2, tmp3, tmp4, tmp5, tmp6, tmp7, tmp10, tmp11, tmp12, tmp13, z1, z2, z3, z4, z5;
            int k, shift = pass == 0 ? 13 - 2 : 13 + 2;
            for (k = 0; k < 8; k++) p[k] = pass == 0 ? &d[i * 8 + k] : &d[k * 8 + i];
            tmp0 = *p[0] + *p[7], tmp7 = *p[0] - *p[7];
            tmp1 = *p[1] + *p[6], tmp6 = *p[1] - *p[6];
            tmp2 = *p[2] + *p[5], tmp5 = *p[2] - *p[5];
            tmp3 = *p[3] + *p[4], tmp4 = *p[3] - *p[4];
            tmp10 = tmp0 + tmp3, tmp13 = tmp0 - tmp3;
            tmp11 = tmp1 + tmp2, tmp12 = tmp1 - tmp2;
            if (pass == 0) {
                *p[0] = (tmp10 + tmp11) * 4; /* << PASS1_BITS */
                *p[4] = (tmp10 - tmp11) * 4;
            } else {
                *p[0] = KZA_DESCALE(tmp10 + tmp11, 2);
                *p[4] = KZA_DESCALE(tmp10 - tmp11, 2);
            }
            z1 = (tmp12 + tmp13) * 4433;
            *p[2] = KZA_DESCALE(z1 + tmp13 * 6270, shift);
            *p[6] = KZA_DESCALE(z1 - tmp12 * 15137, shift);
            z1 = tmp4 + tmp7, z2 = tmp5 + tmp6, z3 = tmp4 + tmp6, z4 = tmp5 + tmp7;
            z5 = (z3 + z4) * 9633;
            tmp4 *= 2446, tmp5 *= 16819, tmp6 *= 25172, tmp7 *= 12299;
            z1 = -z1 * 7373, z2 = -z2 * 20995;
            z3 = -z3 * 16069 + z5, z4 = -z4 * 3196 + z5;
            *p[7] = KZA_DESCALE(tmp4 + z1 + z3, shift);
            *p[5] = KZA_DESCALE(tmp5 + z2 + z4, shift);
            *p[3] = KZA_DESCALE(tmp6 + z2 + z3, shift);
            *p[1] = KZA_DESCALE(tmp7 + z1 + z4, shift);
        }
}

static void kza_jpeg_category(int32_t v, uint32_t *size, uint32_t *bits) {
    uint32_t a = (uint32_t)(v < 0 ? -v : v), s = 0;
    while (a) s++, a >>= 1;
    *size = s;
    *bits = v < 0 ? (uint32_t)(v - 1) & ((1u << s) - 1) : (uint32_t)v;
}

/* video::block */
static void kza_jpeg_block(kza_jbits *w, int32_t *samples, int t, int32_t *prev) {
    int32_t zz[64], diff;
    uint32_t size, bits;
    int k, run = 0;
    kza_fdct(samples);
    for (k = 0; k < 64; k++) {
        int natural = kza_jpeg_zigzag[k];
        int32_t q = (int32_t)(kza_jpeg.quant[t][natural] * 8), v = samples[natural];
        zz[k] = v < 0 ? -((-v + q / 2) / q) : (v + q / 2) / q;
    }
    diff = zz[0] - *prev;
    *prev = zz[0];
    kza_jpeg_category(diff, &size, &bits);
    kza_jbits_put(w, kza_jpeg.dc_code[t][size], kza_jpeg.dc_len[t][size]);
    kza_jbits_put(w, bits, size);
    for (k = 1; k < 64; k++) {
        int symbol;
        if (zz[k] == 0) {
            run++;
            continue;
        }
        while (run > 15) {
            kza_jbits_put(w, kza_jpeg.ac_code[t][0xf0], kza_jpeg.ac_len[t][0xf0]);
            run -= 16;
        }
        kza_jpeg_category(zz[k], &size, &bits);
        symbol = (run << 4) | (int)size;
        kza_jbits_put(w, kza_jpeg.ac_code[t][symbol], kza_jpeg.ac_len[t][symbol]);
        kza_jbits_put(w, bits, size);
        run = 0;
    }
    if (run > 0) kza_jbits_put(w, kza_jpeg.ac_code[t][0], kza_jpeg.ac_len[t][0]);
}

static void kza_jpeg_segment(kza_bytes *out, unsigned marker, const unsigned char *body, size_t n) {
    kza_bytes_byte(out, 0xff);
    kza_bytes_byte(out, marker);
    kza_bytes_byte(out, (unsigned)((n + 2) >> 8));
    kza_bytes_byte(out, (unsigned)((n + 2) & 255));
    kza_bytes_add(out, body, n);
}

static void kza_jpeg_ycc(const uint32_t *px, int64_t w, int64_t h, int64_t x, int64_t y, int32_t *ycc) {
    uint32_t p = px[(y < h ? y : h - 1) * w + (x < w ? x : w - 1)];
    int32_t r = (int32_t)((p >> 16) & 255), g = (int32_t)((p >> 8) & 255), b = (int32_t)(p & 255);
    ycc[0] = (19595 * r + 38470 * g + 7471 * b + 32768) >> 16;
    ycc[1] = (-11059 * r - 21709 * g + 32768 * b + (128 << 16) + 32767) >> 16;
    ycc[2] = (32768 * r - 27439 * g - 5329 * b + (128 << 16) + 32767) >> 16;
}

/* video::encode_jpeg into out. */
static void kza_jpeg_encode(const uint32_t *px, int64_t w, int64_t h, kza_bytes *out) {
    unsigned char dqt[130], sof[15], sos[10] = {3, 1, 0x00, 2, 0x11, 3, 0x11, 0, 63, 0};
    kza_bytes dht = {NULL, 0, 0};
    kza_jbits bits;
    int32_t prev[3] = {0, 0, 0}, samples[64], ycc[4][3];
    int64_t mx, my;
    int i, t, c, k;
    kza_jpeg_init();
    kza_bytes_byte(out, 0xff);
    kza_bytes_byte(out, 0xd8);
    for (t = 0; t < 2; t++) {
        dqt[t * 65] = (unsigned char)t;
        for (i = 0; i < 64; i++) dqt[t * 65 + 1 + i] = (unsigned char)kza_jpeg.quant[t][kza_jpeg_zigzag[i]];
    }
    kza_jpeg_segment(out, 0xdb, dqt, 130);
    sof[0] = 8;
    sof[1] = (unsigned char)(h >> 8), sof[2] = (unsigned char)h;
    sof[3] = (unsigned char)(w >> 8), sof[4] = (unsigned char)w;
    sof[5] = 3, sof[6] = 1, sof[7] = 0x22, sof[8] = 0, sof[9] = 2, sof[10] = 0x11, sof[11] = 1, sof[12] = 3, sof[13] = 0x11,
    sof[14] = 1;
    kza_jpeg_segment(out, 0xc0, sof, 15);
    kza_bytes_byte(&dht, 0x00);
    kza_bytes_add(&dht, kza_jpeg_dc_luma_bits, 16);
    kza_bytes_add(&dht, kza_jpeg_dc_values, 12);
    kza_bytes_byte(&dht, 0x10);
    kza_bytes_add(&dht, kza_jpeg_ac_luma_bits, 16);
    kza_bytes_add(&dht, kza_jpeg_ac_luma_values, 162);
    kza_bytes_byte(&dht, 0x01);
    kza_bytes_add(&dht, kza_jpeg_dc_chroma_bits, 16);
    kza_bytes_add(&dht, kza_jpeg_dc_values, 12);
    kza_bytes_byte(&dht, 0x11);
    kza_bytes_add(&dht, kza_jpeg_ac_chroma_bits, 16);
    kza_bytes_add(&dht, kza_jpeg_ac_chroma_values, 162);
    kza_jpeg_segment(out, 0xc4, dht.data, dht.len);
    free(dht.data);
    kza_jpeg_segment(out, 0xda, sos, 10);
    bits.out = out;
    bits.bits = bits.count = 0;
    for (my = 0; my < h; my += 16)
        for (mx = 0; mx < w; mx += 16) {
            static const int corner[4][2] = {{0, 0}, {8, 0}, {0, 8}, {8, 8}};
            for (k = 0; k < 4; k++) {
                for (i = 0; i < 64; i++) {
                    kza_jpeg_ycc(px, w, h, mx + corner[k][0] + i % 8, my + corner[k][1] + i / 8, ycc[0]);
                    samples[i] = ycc[0][0] - 128;
                }
                kza_jpeg_block(&bits, samples, 0, &prev[0]);
            }
            for (c = 1; c < 3; c++) {
                for (i = 0; i < 64; i++) {
                    int64_t x = mx + (i % 8) * 2, y = my + (i / 8) * 2;
                    kza_jpeg_ycc(px, w, h, x, y, ycc[0]);
                    kza_jpeg_ycc(px, w, h, x + 1, y, ycc[1]);
                    kza_jpeg_ycc(px, w, h, x, y + 1, ycc[2]);
                    kza_jpeg_ycc(px, w, h, x + 1, y + 1, ycc[3]);
                    samples[i] = ((ycc[0][c] + ycc[1][c] + ycc[2][c] + ycc[3][c] + 2) >> 2) - 128;
                }
                kza_jpeg_block(&bits, samples, 1, &prev[c]);
            }
        }
    if (bits.count > 0) {
        uint32_t fill = 8 - bits.count;
        kza_jbits_put(&bits, (1u << fill) - 1, fill);
    }
    kza_bytes_byte(out, 0xff);
    kza_bytes_byte(out, 0xd9);
}

/* ------------------------------------------------------------ video: QuickTime */

static void kza_mov_u16(kza_bytes *b, unsigned v) {
    kza_bytes_byte(b, (v >> 8) & 255);
    kza_bytes_byte(b, v & 255);
}

static void kza_mov_u32(kza_bytes *b, uint32_t v) {
    kza_bytes_byte(b, v >> 24);
    kza_bytes_byte(b, (v >> 16) & 255);
    kza_bytes_byte(b, (v >> 8) & 255);
    kza_bytes_byte(b, v & 255);
}

static void kza_mov_u64(kza_bytes *b, uint64_t v) {
    kza_mov_u32(b, (uint32_t)(v >> 32));
    kza_mov_u32(b, (uint32_t)v);
}

/* A box begins: its size is filled in by kza_mov_end. */
static size_t kza_mov_begin(kza_bytes *b, const char *kind) {
    size_t at = b->len;
    kza_mov_u32(b, 0);
    kza_bytes_add(b, kind, 4);
    return at;
}

static void kza_mov_end(kza_bytes *b, size_t at) {
    uint32_t size = (uint32_t)(b->len - at);
    b->data[at] = (unsigned char)(size >> 24);
    b->data[at + 1] = (unsigned char)(size >> 16);
    b->data[at + 2] = (unsigned char)(size >> 8);
    b->data[at + 3] = (unsigned char)size;
}

static void kza_mov_zeros(kza_bytes *b, size_t n) {
    while (n--) kza_bytes_byte(b, 0);
}

static void kza_mov_matrix(kza_bytes *b) {
    static const uint32_t m[9] = {0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x40000000};
    int i;
    for (i = 0; i < 9; i++) kza_mov_u32(b, m[i]);
}

static void kza_mov_handler(kza_bytes *b, const char *component, const char *kind) {
    size_t at = kza_mov_begin(b, "hdlr");
    kza_mov_zeros(b, 4);
    kza_bytes_add(b, component, 4);
    kza_bytes_add(b, kind, 4);
    kza_mov_zeros(b, 13);
    kza_mov_end(b, at);
}

static void kza_mov_data_info(kza_bytes *b) {
    size_t dinf = kza_mov_begin(b, "dinf"), dref = kza_mov_begin(b, "dref"), url;
    kza_mov_zeros(b, 4);
    kza_mov_u32(b, 1);
    url = kza_mov_begin(b, "url ");
    kza_mov_u32(b, 1);
    kza_mov_end(b, url);
    kza_mov_end(b, dref);
    kza_mov_end(b, dinf);
}

static void kza_mov_tkhd(kza_bytes *b, uint32_t id, uint64_t duration, unsigned volume, uint32_t w, uint32_t h) {
    size_t at = kza_mov_begin(b, "tkhd");
    kza_mov_u32(b, 3);
    kza_mov_u32(b, 0), kza_mov_u32(b, 0), kza_mov_u32(b, id), kza_mov_u32(b, 0), kza_mov_u32(b, (uint32_t)duration);
    kza_mov_u32(b, 0), kza_mov_u32(b, 0);
    kza_mov_u16(b, 0), kza_mov_u16(b, 0), kza_mov_u16(b, volume), kza_mov_u16(b, 0);
    kza_mov_matrix(b);
    kza_mov_u32(b, w << 16), kza_mov_u32(b, h << 16);
    kza_mov_end(b, at);
}

static void kza_mov_mdhd(kza_bytes *b, uint64_t duration) {
    size_t at = kza_mov_begin(b, "mdhd");
    kza_mov_u32(b, 0), kza_mov_u32(b, 0), kza_mov_u32(b, 0), kza_mov_u32(b, 44100), kza_mov_u32(b, (uint32_t)duration);
    kza_mov_u16(b, 0), kza_mov_u16(b, 0);
    kza_mov_end(b, at);
}

/* video::moov: frames[i] = {size, duration}. */
static void kza_mov_moov(kza_bytes *b, uint32_t w, uint32_t h, const uint32_t (*frames)[2], size_t count, uint64_t samples) {
    uint64_t video_duration = 0, duration, offset = 36;
    uint32_t next_id = 1;
    size_t i, moov, at;
    for (i = 0; i < count; i++) video_duration += frames[i][1];
    duration = video_duration > samples ? video_duration : samples;
    moov = kza_mov_begin(b, "moov");
    at = kza_mov_begin(b, "mvhd");
    kza_mov_u32(b, 0), kza_mov_u32(b, 0), kza_mov_u32(b, 0), kza_mov_u32(b, 44100), kza_mov_u32(b, (uint32_t)duration);
    kza_mov_u32(b, 0x10000);
    kza_mov_u16(b, 0x100);
    kza_mov_zeros(b, 10);
    kza_mov_matrix(b);
    kza_mov_zeros(b, 24);
    kza_mov_u32(b, (count ? 1u : 0u) + (samples ? 1u : 0u) + 1u);
    kza_mov_end(b, at);
    if (count) {
        size_t trak = kza_mov_begin(b, "trak"), mdia, minf, stbl, stsd, entry, stts, runs_at;
        uint32_t runs = 0;
        unsigned char name[32];
        kza_mov_tkhd(b, next_id++, video_duration, 0, w, h);
        mdia = kza_mov_begin(b, "mdia");
        kza_mov_mdhd(b, video_duration);
        kza_mov_handler(b, "mhlr", "vide");
        minf = kza_mov_begin(b, "minf");
        at = kza_mov_begin(b, "vmhd");
        kza_mov_u32(b, 1);
        kza_mov_u16(b, 0x40), kza_mov_u16(b, 0x8000), kza_mov_u16(b, 0x8000), kza_mov_u16(b, 0x8000);
        kza_mov_end(b, at);
        kza_mov_handler(b, "dhlr", "url ");
        kza_mov_data_info(b);
        stbl = kza_mov_begin(b, "stbl");
        stsd = kza_mov_begin(b, "stsd");
        kza_mov_zeros(b, 4);
        kza_mov_u32(b, 1);
        entry = kza_mov_begin(b, "jpeg");
        kza_mov_zeros(b, 6);
        kza_mov_u16(b, 1), kza_mov_u16(b, 0), kza_mov_u16(b, 0);
        kza_bytes_add(b, "KZA ", 4);
        kza_mov_u32(b, 0x200), kza_mov_u32(b, 0x200);
        kza_mov_u16(b, w), kza_mov_u16(b, h);
        kza_mov_u32(b, 72u << 16), kza_mov_u32(b, 72u << 16), kza_mov_u32(b, 0);
        kza_mov_u16(b, 1);
        memset(name, 0, sizeof name);
        name[0] = 12;
        memcpy(name + 1, "Photo - JPEG", 12);
        kza_bytes_add(b, name, 32);
        kza_mov_u16(b, 24), kza_mov_u16(b, 0xffff);
        kza_mov_end(b, entry);
        kza_mov_end(b, stsd);
        stts = kza_mov_begin(b, "stts");
        kza_mov_u32(b, 0);
        runs_at = b->len;
        kza_mov_u32(b, 0);
        for (i = 0; i < count;) {
            size_t j = i;
            while (j < count && frames[j][1] == frames[i][1]) j++;
            kza_mov_u32(b, (uint32_t)(j - i));
            kza_mov_u32(b, frames[i][1]);
            runs++;
            i = j;
        }
        b->data[runs_at] = (unsigned char)(runs >> 24), b->data[runs_at + 1] = (unsigned char)(runs >> 16);
        b->data[runs_at + 2] = (unsigned char)(runs >> 8), b->data[runs_at + 3] = (unsigned char)runs;
        kza_mov_end(b, stts);
        at = kza_mov_begin(b, "stsc");
        kza_mov_u32(b, 0), kza_mov_u32(b, 1), kza_mov_u32(b, 1), kza_mov_u32(b, 1), kza_mov_u32(b, 1);
        kza_mov_end(b, at);
        at = kza_mov_begin(b, "stsz");
        kza_mov_u32(b, 0), kza_mov_u32(b, 0), kza_mov_u32(b, (uint32_t)count);
        for (i = 0; i < count; i++) kza_mov_u32(b, frames[i][0]);
        kza_mov_end(b, at);
        at = kza_mov_begin(b, "co64");
        kza_mov_u32(b, 0), kza_mov_u32(b, (uint32_t)count);
        for (i = 0; i < count; i++) {
            kza_mov_u64(b, offset);
            offset += frames[i][0];
        }
        kza_mov_end(b, at);
        kza_mov_end(b, stbl);
        kza_mov_end(b, minf);
        kza_mov_end(b, mdia);
        kza_mov_end(b, trak);
    }
    if (samples) {
        size_t trak = kza_mov_begin(b, "trak"), mdia, minf, stbl, stsd, entry;
        kza_mov_tkhd(b, next_id++, samples, 0x100, 0, 0);
        mdia = kza_mov_begin(b, "mdia");
        kza_mov_mdhd(b, samples);
        kza_mov_handler(b, "mhlr", "soun");
        minf = kza_mov_begin(b, "minf");
        at = kza_mov_begin(b, "smhd");
        kza_mov_zeros(b, 8);
        kza_mov_end(b, at);
        kza_mov_handler(b, "dhlr", "url ");
        kza_mov_data_info(b);
        stbl = kza_mov_begin(b, "stbl");
        stsd = kza_mov_begin(b, "stsd");
        kza_mov_zeros(b, 4);
        kza_mov_u32(b, 1);
        entry = kza_mov_begin(b, "sowt");
        kza_mov_zeros(b, 6);
        kza_mov_u16(b, 1), kza_mov_u16(b, 0), kza_mov_u16(b, 0);
        kza_mov_zeros(b, 4);
        kza_mov_u16(b, 1), kza_mov_u16(b, 16), kza_mov_u16(b, 0), kza_mov_u16(b, 0);
        kza_mov_u32(b, 44100u << 16);
        kza_mov_end(b, entry);
        kza_mov_end(b, stsd);
        at = kza_mov_begin(b, "stts");
        kza_mov_u32(b, 0), kza_mov_u32(b, 1), kza_mov_u32(b, (uint32_t)samples), kza_mov_u32(b, 1);
        kza_mov_end(b, at);
        at = kza_mov_begin(b, "stsc");
        kza_mov_u32(b, 0), kza_mov_u32(b, 1), kza_mov_u32(b, 1), kza_mov_u32(b, (uint32_t)samples), kza_mov_u32(b, 1);
        kza_mov_end(b, at);
        at = kza_mov_begin(b, "stsz");
        kza_mov_u32(b, 0), kza_mov_u32(b, 2), kza_mov_u32(b, (uint32_t)samples);
        kza_mov_end(b, at);
        at = kza_mov_begin(b, "co64");
        kza_mov_u32(b, 0), kza_mov_u32(b, 1);
        kza_mov_u64(b, offset);
        kza_mov_end(b, at);
        kza_mov_end(b, stbl);
        kza_mov_end(b, minf);
        kza_mov_end(b, mdia);
        kza_mov_end(b, trak);
    }
    kza_mov_end(b, moov);
}

/* ------------------------------------------------------------ video: recording */

/* sound::Video, kept beside kza_rec (which keeps the sound). */
static struct {
    int on, program_clock, written;
    char *camera;
    size_t camera_len;
    FILE *file;
    uint32_t (*frames)[2]; /* size, then the time it came (samples since the start) */
    size_t count, cap;
    int has_shown;
    uint64_t shown, start_clock;
    int64_t start_ms;
    int64_t w, h;
} kza_vid;

static int kza_vid_is_on(void) {
    return kza_vid.on;
}

static uint64_t kza_vid_now(void) {
    if (kza_vid.program_clock) return kza_snd_clock() - kza_vid.start_clock;
    return (uint64_t)(kza_time_ms() - kza_vid.start_ms) * 441 / 10;
}

/* Video::take: the camera's frame, when it is a new one. */
static void kza_vid_take(void) {
    kza_str name;
    int64_t index;
    kza_camera *c;
    const kza_image *img;
    kza_bytes jpeg = {NULL, 0, 0};
    if (!kza_vid.on) return;
    name = kza_str_lit(kza_vid.camera, (int64_t)kza_vid.camera_len);
    index = kza_cam_parse(name);
    if (index < 0 || (size_t)index >= kza_cam_count || !kza_cams[index].on) return;
    img = kza_cam_picture(index, name, 0, 0);
    c = &kza_cams[index];
    if (!c->has_shown || (kza_vid.has_shown && c->shown == kza_vid.shown) || img->width == 0) return;
    if (kza_vid.count == 0) {
        kza_vid.w = img->width;
        kza_vid.h = img->height;
    } else if (kza_vid.w != img->width || kza_vid.h != img->height) {
        return; /* a frame of another size would not show */
    }
    kza_vid.shown = c->shown;
    kza_vid.has_shown = 1;
    kza_jpeg_encode(img->pixels, img->width, img->height, &jpeg);
    if (kza_vid.count == kza_vid.cap) {
        size_t cap = kza_vid.cap ? kza_vid.cap * 2 : 256;
        uint32_t(*more)[2] = (uint32_t(*)[2])realloc(kza_vid.frames, cap * sizeof *more);
        if (!more) abort();
        kza_vid.frames = more;
        kza_vid.cap = cap;
    }
    kza_vid.frames[kza_vid.count][0] = (uint32_t)jpeg.len;
    kza_vid.frames[kza_vid.count][1] = (uint32_t)kza_vid_now();
    kza_vid.count++;
    if (fwrite(jpeg.data, 1, jpeg.len, kza_vid.file) != jpeg.len) kza_vid.written = 0;
    free(jpeg.data);
}

/* бейне_жазу(камера, жол) */
static void kza_vid_record(kza_str camera, kza_str path, int line, int col) {
    /* video::header: ftyp, then an empty mdat with a 64-bit size */
    static const unsigned char header[36] = {0, 0, 0, 20, 'f', 't', 'y', 'p', 'q', 't', ' ', ' ', 0, 0, 2, 0, 'q', 't',
                                             ' ', ' ', 0, 0, 0, 1, 'm', 'd', 'a', 't', 0, 0, 0, 0, 0, 0, 0, 16};
    int64_t index;
    FILE *f;
    const char *fake;
    if (kza_rec.on || kza_vid.on) kza_fail(KZA_TITLE_RUNTIME, KZA_MSG_SND_BUSY, line, col);
    index = kza_cam_parse(camera);
    if (index < 0) kza_cam_name_error(camera, KZA_MSG_CAM_NOT_A_CAMERA, line, col);
    kza_cam_picture(index, camera, line, col); /* a camera that is on */
    f = kza_fopen(path, "wb");
    if (!f) kza_file_error(path, kza_file_fail(errno), KZA_MSG_FILE_NO_FOLDER, KZA_MSG_FILE_WRITE, line, col);
    if (fwrite(header, 1, 36, f) != 36) {
        fclose(f);
        kza_parse_error(path, KZA_MSG_FILE_WRITE, line, col);
    }
    memset(&kza_rec, 0, sizeof kza_rec);
    fake = getenv("KZA_MIC_FAKE");
    /* The microphone when there is one: a video without sound otherwise. */
    if (fake && *fake) {
        size_t n = 0, data = 0, len = 0, i, got, cap = 0;
        int channels = 0, rate = 0, bits = 0;
        unsigned char *bytes = NULL, chunk[4096];
        FILE *mf = fopen(fake, "rb");
        if (mf) {
            while ((got = fread(chunk, 1, sizeof chunk, mf)) > 0) {
                if (n + got > cap) {
                    unsigned char *more;
                    cap = cap ? cap * 2 : 65536;
                    while (n + got > cap) cap *= 2;
                    more = (unsigned char *)realloc(bytes, cap);
                    if (!more) abort();
                    bytes = more;
                }
                memcpy(bytes + n, chunk, got);
                n += got;
            }
            fclose(mf);
        }
        if (bytes && kza_parse_wav(bytes, n, &channels, &rate, &bits, &data, &len) == 0 && channels == 1 && bits == 16) {
            kza_rec.fake_len = len / 2;
            kza_rec.fake_samples = (int16_t *)malloc((kza_rec.fake_len ? kza_rec.fake_len : 1) * sizeof(int16_t));
            if (!kza_rec.fake_samples) abort();
            for (i = 0; i < kza_rec.fake_len; i++)
                kza_rec.fake_samples[i] = (int16_t)(uint16_t)(bytes[data + 2 * i] | bytes[data + 2 * i + 1] << 8);
            kza_rec.fake = 1;
            kza_rec.from = kza_snd_clock();
            kza_rec.on = 1;
        }
        free(bytes);
    } else if (!kza_cam_env("KZA_UI_HEADLESS")) {
        kza_rec.recorded = (kza_recorded *)calloc(1, sizeof *kza_rec.recorded);
        if (!kza_rec.recorded) abort();
        kza_cam_mutex_init(&kza_rec.recorded->lock);
        if (kza_mic_open(kza_rec.recorded, &kza_rec.device) == NULL) {
            kza_rec.on = 1;
        } else {
            kza_cam_mutex_free(&kza_rec.recorded->lock);
            free(kza_rec.recorded);
            kza_rec.recorded = NULL;
        }
    }
    memset(&kza_vid, 0, sizeof kza_vid);
    kza_vid.camera = (char *)malloc((size_t)camera.len + 1);
    kza_rec.path = (char *)malloc((size_t)path.len + 1);
    if (!kza_vid.camera || !kza_rec.path) abort();
    memcpy(kza_vid.camera, camera.ptr, (size_t)camera.len);
    kza_vid.camera_len = (size_t)camera.len;
    memcpy(kza_rec.path, path.ptr, (size_t)path.len);
    kza_rec.path_len = (size_t)path.len;
    kza_vid.file = f;
    kza_vid.written = 1;
    kza_vid.program_clock = kza_cam_env("KZA_CAMERA_FAKE");
    kza_vid.start_clock = kza_snd_clock();
    kza_vid.start_ms = kza_time_ms();
    kza_vid.on = 1;
    kza_ui_frame_hook = kza_vid_take;
    kza_media_at_exit();
    kza_vid_take();
}

/* The video's sound after its frames, then moov, then mdat's size: 0 when it could not. */
static int kza_vid_finish(void) {
    size_t n = 0, i;
    int16_t *samples = NULL;
    uint64_t end = kza_vid_now(), data = 0;
    uint32_t(*frames)[2];
    kza_bytes tail = {NULL, 0, 0};
    unsigned char size[8];
    int ok = kza_vid.written;
    kza_vid.on = 0;
    kza_ui_frame_hook = NULL;
    if (kza_rec.on) {
        kza_rec.on = 0;
        samples = kza_snd_take(&n);
    }
    frames = (uint32_t(*)[2])malloc((kza_vid.count ? kza_vid.count : 1) * sizeof *frames);
    if (!frames) abort();
    for (i = 0; i < kza_vid.count; i++) {
        uint64_t next = i + 1 < kza_vid.count ? kza_vid.frames[i + 1][1] : end, time = kza_vid.frames[i][1];
        uint64_t d = next > time ? next - time : 0;
        frames[i][0] = kza_vid.frames[i][0];
        frames[i][1] = (uint32_t)(d > 0 ? d : 1);
        data += kza_vid.frames[i][0];
    }
    for (i = 0; i < n; i++) {
        kza_bytes_byte(&tail, (uint16_t)samples[i] & 255);
        kza_bytes_byte(&tail, (uint16_t)samples[i] >> 8);
    }
    data += (uint64_t)n * 2;
    kza_mov_moov(&tail, (uint32_t)kza_vid.w, (uint32_t)kza_vid.h, (const uint32_t(*)[2])frames, kza_vid.count, n);
    if (tail.len && fwrite(tail.data, 1, tail.len, kza_vid.file) != tail.len) ok = 0;
    for (i = 0; i < 8; i++) size[i] = (unsigned char)((16 + data) >> (56 - 8 * i));
    if (fseek(kza_vid.file, 28, SEEK_SET) != 0 || fwrite(size, 1, 8, kza_vid.file) != 8) ok = 0;
    if (fclose(kza_vid.file) != 0) ok = 0;
    free(tail.data);
    free(frames);
    free(samples);
    free(kza_vid.frames);
    free(kza_vid.camera);
    return ok;
}
