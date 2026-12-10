//! Cameras on macOS: AVFoundation through the Objective-C runtime (`dlopen`, nothing linked).
//! `AVCaptureSession` with the device's `AVCaptureDeviceInput` and an
//! `AVCaptureVideoDataOutput` giving BGRA frames to a delegate class made at run time, on a
//! dispatch queue of its own. The same as the macOS part of `runtime/kza_media.c`.

use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::{Mutex, OnceLock};

use super::{Shared, FAILED, NO_PERMISSION};

type Id = *mut c_void;
type Sel = *mut c_void;

extern "C" {
    fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}

const RTLD_NOW: i32 = 2;
const RTLD_GLOBAL: i32 = 8;
/// `'BGRA'` (kCVPixelFormatType_32BGRA).
const BGRA: u32 = 0x4247_5241;

/// What is looked up once.
struct Av {
    get_class: unsafe extern "C" fn(*const c_char) -> Id,
    sel: unsafe extern "C" fn(*const c_char) -> Sel,
    send: *mut c_void,
    pool_push: unsafe extern "C" fn() -> *mut c_void,
    pool_pop: unsafe extern "C" fn(*mut c_void),
    queue_create: unsafe extern "C" fn(*const c_char, *mut c_void) -> *mut c_void,
    image_buffer: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    lock: unsafe extern "C" fn(*mut c_void, u64) -> i32,
    unlock: unsafe extern "C" fn(*mut c_void, u64) -> i32,
    base: unsafe extern "C" fn(*mut c_void) -> *mut u8,
    row_bytes: unsafe extern "C" fn(*mut c_void) -> usize,
    width: unsafe extern "C" fn(*mut c_void) -> usize,
    height: unsafe extern "C" fn(*mut c_void) -> usize,
    /// `AVMediaTypeVideo`, `AVCaptureSessionPreset640x480`, `kCVPixelBufferPixelFormatTypeKey`.
    video: Id,
    audio: Id,
    preset: Id,
    format_key: Id,
    delegate_class: Id,
}

// SAFETY: function addresses and constant objects, shared read-only.
unsafe impl Send for Av {}
unsafe impl Sync for Av {}

/// A function's address as the function (its type comes from where it goes).
unsafe fn cast<F>(address: *mut c_void) -> F {
    std::mem::transmute_copy(&address)
}

fn lib(path: &str) -> *mut c_void {
    let c = CString::new(path).unwrap();
    // SAFETY: a NUL-ended path.
    unsafe { dlopen(c.as_ptr(), RTLD_NOW | RTLD_GLOBAL) }
}

fn sym(lib: *mut c_void, name: &str) -> *mut c_void {
    let c = CString::new(name).unwrap();
    // SAFETY: a library handle (or null: the global scope) and a NUL-ended name.
    unsafe { dlsym(lib, c.as_ptr()) }
}

/// The frames of each delegate (by its address): its callback finds where to put them.
static DELEGATES: Mutex<Vec<(usize, Shared)>> = Mutex::new(Vec::new());

fn av() -> Option<&'static Av> {
    static AV: OnceLock<Option<Av>> = OnceLock::new();
    AV.get_or_init(|| unsafe { load() }).as_ref()
}

unsafe fn load() -> Option<Av> {
    let objc = lib("/usr/lib/libobjc.A.dylib");
    let avf = lib("/System/Library/Frameworks/AVFoundation.framework/AVFoundation");
    let cm = lib("/System/Library/Frameworks/CoreMedia.framework/CoreMedia");
    let cv = lib("/System/Library/Frameworks/CoreVideo.framework/CoreVideo");
    let system = lib("/usr/lib/libSystem.B.dylib");
    if [objc, avf, cm, cv, system].iter().any(|l| l.is_null()) {
        return None;
    }
    let need = |lib: *mut c_void, name: &str| {
        let p = sym(lib, name);
        (!p.is_null()).then_some(p)
    };
    let object = |lib: *mut c_void, name: &str| need(lib, name).map(|p| *(p as *const Id));
    let mut av = Av {
        get_class: cast(need(objc, "objc_getClass")?),
        sel: cast(need(objc, "sel_registerName")?),
        send: need(objc, "objc_msgSend")?,
        pool_push: cast(need(objc, "objc_autoreleasePoolPush")?),
        pool_pop: cast(need(objc, "objc_autoreleasePoolPop")?),
        queue_create: cast(need(system, "dispatch_queue_create")?),
        image_buffer: cast(need(cm, "CMSampleBufferGetImageBuffer")?),
        lock: cast(need(cv, "CVPixelBufferLockBaseAddress")?),
        unlock: cast(need(cv, "CVPixelBufferUnlockBaseAddress")?),
        base: cast(need(cv, "CVPixelBufferGetBaseAddress")?),
        row_bytes: cast(need(cv, "CVPixelBufferGetBytesPerRow")?),
        width: cast(need(cv, "CVPixelBufferGetWidth")?),
        height: cast(need(cv, "CVPixelBufferGetHeight")?),
        video: object(avf, "AVMediaTypeVideo")?,
        audio: object(avf, "AVMediaTypeAudio")?,
        preset: object(avf, "AVCaptureSessionPreset640x480")?,
        format_key: object(cv, "kCVPixelBufferPixelFormatTypeKey")?,
        delegate_class: std::ptr::null_mut(),
    };
    // The delegate: a class of our own with the one method AVFoundation calls.
    let allocate: unsafe extern "C" fn(Id, *const c_char, usize) -> Id =
        cast(need(objc, "objc_allocateClassPair")?);
    let add_method: unsafe extern "C" fn(Id, Sel, *mut c_void, *const c_char) -> u8 =
        cast(need(objc, "class_addMethod")?);
    let register: unsafe extern "C" fn(Id) = cast(need(objc, "objc_registerClassPair")?);
    let name = c"KzaCameraDelegate";
    let mut class = (av.get_class)(name.as_ptr());
    if class.is_null() {
        class = allocate((av.get_class)(c"NSObject".as_ptr()), name.as_ptr(), 0);
        if class.is_null() {
            return None;
        }
        add_method(
            class,
            (av.sel)(c"captureOutput:didOutputSampleBuffer:fromConnection:".as_ptr()),
            frame_came as *mut c_void,
            c"v@:@^v@".as_ptr(),
        );
        register(class);
    }
    av.delegate_class = class;
    Some(av)
}

impl Av {
    fn sel(&self, name: &str) -> Sel {
        let c = CString::new(name).unwrap();
        // SAFETY: a NUL-ended name.
        unsafe { (self.sel)(c.as_ptr()) }
    }

    fn class(&self, name: &str) -> Id {
        let c = CString::new(name).unwrap();
        // SAFETY: a NUL-ended name.
        unsafe { (self.get_class)(c.as_ptr()) }
    }

    unsafe fn m0<R>(&self, o: Id, s: &str) -> R {
        let f: unsafe extern "C" fn(Id, Sel) -> R = std::mem::transmute_copy(&self.send);
        f(o, self.sel(s))
    }

    unsafe fn m1<A, R>(&self, o: Id, s: &str, a: A) -> R {
        let f: unsafe extern "C" fn(Id, Sel, A) -> R = std::mem::transmute_copy(&self.send);
        f(o, self.sel(s), a)
    }

    unsafe fn m2<A, B, R>(&self, o: Id, s: &str, a: A, b: B) -> R {
        let f: unsafe extern "C" fn(Id, Sel, A, B) -> R = std::mem::transmute_copy(&self.send);
        f(o, self.sel(s), a, b)
    }

    /// The video devices (an autoreleased `NSArray`).
    unsafe fn devices(&self) -> Id {
        self.m1(
            self.class("AVCaptureDevice"),
            "devicesWithMediaType:",
            self.video,
        )
    }
}

/// The delegate's method: copies the frame (BGRA) into the camera's [`Frame`].
unsafe extern "C" fn frame_came(
    this: Id,
    _cmd: Sel,
    _output: Id,
    sample: *mut c_void,
    _connection: Id,
) {
    let Some(av) = av() else { return };
    let shared = match DELEGATES.lock() {
        Ok(list) => list
            .iter()
            .find(|(d, _)| *d == this as usize)
            .map(|(_, s)| s.clone()),
        Err(_) => None,
    };
    let Some(shared) = shared else { return };
    let buffer = (av.image_buffer)(sample);
    if buffer.is_null() || (av.lock)(buffer, 1) != 0 {
        return;
    }
    let (width, height, row) = (
        (av.width)(buffer),
        (av.height)(buffer),
        (av.row_bytes)(buffer),
    );
    let base = (av.base)(buffer);
    if !base.is_null() && width > 0 && height > 0 && row >= width * 4 {
        let bytes = std::slice::from_raw_parts(base, row * height);
        if let Ok(mut frame) = shared.lock() {
            super::bgra_into(&mut frame, bytes, width, height, row as isize);
        }
    }
    (av.unlock)(buffer, 1);
}

/// `камералар()`: the video devices' names.
pub fn names() -> Vec<String> {
    let Some(av) = av() else { return Vec::new() };
    let mut names = Vec::new();
    // SAFETY: AVFoundation's documented messages; the pool keeps the autoreleased objects.
    unsafe {
        let pool = (av.pool_push)();
        let devices = av.devices();
        let count: usize = if devices.is_null() {
            0
        } else {
            av.m0(devices, "count")
        };
        for i in 0..count {
            let device: Id = av.m1(devices, "objectAtIndex:", i);
            let name: Id = av.m0(device, "localizedName");
            let text: *const c_char = if name.is_null() {
                std::ptr::null()
            } else {
                av.m0(name, "UTF8String")
            };
            names.push(if text.is_null() {
                String::new()
            } else {
                CStr::from_ptr(text).to_string_lossy().into_owned()
            });
        }
        (av.pool_pop)(pool);
    }
    names
}

/// A camera turned on: its session runs until this is dropped.
pub struct Device {
    shared: Shared,
    session: Id,
    output: Id,
    delegate: Id,
}

impl Device {
    pub fn shared(&self) -> &Shared {
        &self.shared
    }

    /// Frames come by themselves here.
    pub fn refresh(&self) {}
}

/// `камера_қос(нөмір)`: the device's session, running. macOS asks the user the first time
/// (the frames start after the answer); a refusal given before is an error.
pub fn open(index: usize) -> Result<Device, String> {
    let av = av().ok_or(FAILED)?;
    // SAFETY: AVFoundation's documented messages, inside an autorelease pool.
    unsafe {
        let pool = (av.pool_push)();
        let result = open_in(av, index);
        (av.pool_pop)(pool);
        result
    }
}

unsafe fn open_in(av: &Av, index: usize) -> Result<Device, String> {
    // 1 restricted, 2 denied: asking again shows nothing.
    let status: isize = av.m1(
        av.class("AVCaptureDevice"),
        "authorizationStatusForMediaType:",
        av.video,
    );
    if status == 1 || status == 2 {
        return Err(NO_PERMISSION.into());
    }
    let devices = av.devices();
    let count: usize = if devices.is_null() {
        0
    } else {
        av.m0(devices, "count")
    };
    if index >= count {
        return Err(FAILED.into());
    }
    let device: Id = av.m1(devices, "objectAtIndex:", index);
    let mut error: Id = std::ptr::null_mut();
    let input: Id = av.m2(
        av.class("AVCaptureDeviceInput"),
        "deviceInputWithDevice:error:",
        device,
        &mut error as *mut Id,
    );
    if input.is_null() {
        let status: isize = av.m1(
            av.class("AVCaptureDevice"),
            "authorizationStatusForMediaType:",
            av.video,
        );
        return Err(if status == 2 { NO_PERMISSION } else { FAILED }.into());
    }
    let session: Id = av.m0(av.m0::<Id>(av.class("AVCaptureSession"), "alloc"), "init");
    if av.m1::<Id, u8>(session, "canSetSessionPreset:", av.preset) != 0 {
        av.m1::<Id, ()>(session, "setSessionPreset:", av.preset);
    }
    if av.m1::<Id, u8>(session, "canAddInput:", input) == 0 {
        av.m0::<()>(session, "release");
        return Err(FAILED.into());
    }
    av.m1::<Id, ()>(session, "addInput:", input);
    let output: Id = av.m0(
        av.m0::<Id>(av.class("AVCaptureVideoDataOutput"), "alloc"),
        "init",
    );
    let number: Id = av.m1(av.class("NSNumber"), "numberWithUnsignedInt:", BGRA);
    let settings: Id = av.m2(
        av.class("NSDictionary"),
        "dictionaryWithObject:forKey:",
        number,
        av.format_key,
    );
    av.m1::<Id, ()>(output, "setVideoSettings:", settings);
    av.m1::<u8, ()>(output, "setAlwaysDiscardsLateVideoFrames:", 1);
    let delegate: Id = av.m0(av.m0::<Id>(av.delegate_class, "alloc"), "init");
    let shared = Shared::default();
    if let Ok(mut list) = DELEGATES.lock() {
        list.push((delegate as usize, shared.clone()));
    }
    let queue = (av.queue_create)(c"kz.kza.camera".as_ptr(), std::ptr::null_mut());
    av.m2::<Id, *mut c_void, ()>(output, "setSampleBufferDelegate:queue:", delegate, queue);
    let device = Device {
        shared,
        session,
        output,
        delegate,
    };
    if av.m1::<Id, u8>(session, "canAddOutput:", output) == 0 {
        return Err(FAILED.into()); // dropping the device lets everything go
    }
    av.m1::<Id, ()>(session, "addOutput:", output);
    av.m0::<()>(session, "startRunning");
    Ok(device)
}

impl Drop for Device {
    fn drop(&mut self) {
        let Some(av) = av() else { return };
        // SAFETY: the objects this device made; after stopRunning no frame comes.
        unsafe {
            let pool = (av.pool_push)();
            av.m0::<()>(self.session, "stopRunning");
            av.m2::<Id, *mut c_void, ()>(
                self.output,
                "setSampleBufferDelegate:queue:",
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            av.m0::<()>(self.session, "release");
            av.m0::<()>(self.output, "release");
            av.m0::<()>(self.delegate, "release");
            (av.pool_pop)(pool);
        }
        if let Ok(mut list) = DELEGATES.lock() {
            list.retain(|(d, _)| *d != self.delegate as usize);
        }
    }
}

// ------------------------------------------------------------------ sound: AudioQueue

/// AudioToolbox's queue functions, looked up once.
struct Aq {
    new_input: unsafe extern "C" fn(
        *const Asbd,
        *mut c_void,
        *mut c_void,
        *mut c_void,
        *mut c_void,
        u32,
        *mut *mut c_void,
    ) -> i32,
    new_output: unsafe extern "C" fn(
        *const Asbd,
        *mut c_void,
        *mut c_void,
        *mut c_void,
        *mut c_void,
        u32,
        *mut *mut c_void,
    ) -> i32,
    allocate: unsafe extern "C" fn(*mut c_void, u32, *mut *mut AqBuffer) -> i32,
    enqueue: unsafe extern "C" fn(*mut c_void, *mut AqBuffer, u32, *const c_void) -> i32,
    start: unsafe extern "C" fn(*mut c_void, *const c_void) -> i32,
    stop: unsafe extern "C" fn(*mut c_void, u8) -> i32,
    dispose: unsafe extern "C" fn(*mut c_void, u8) -> i32,
}

// SAFETY: function addresses.
unsafe impl Send for Aq {}
unsafe impl Sync for Aq {}

/// AudioStreamBasicDescription.
#[repr(C)]
struct Asbd {
    sample_rate: f64,
    format_id: u32,
    format_flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels: u32,
    bits: u32,
    reserved: u32,
}

/// AudioQueueBuffer.
#[repr(C)]
struct AqBuffer {
    capacity: u32,
    data: *mut c_void,
    size: u32,
    user: *mut c_void,
    description_capacity: u32,
    descriptions: *mut c_void,
    description_count: u32,
}

/// 'lpcm'; signed integers (16 bits; 8 bits are unsigned), packed.
const LINEAR_PCM: u32 = 0x6c70_636d;
const SIGNED: u32 = 0x4;
const PACKED: u32 = 0x8;

fn aq() -> Option<&'static Aq> {
    static AQ: OnceLock<Option<Aq>> = OnceLock::new();
    AQ.get_or_init(|| unsafe {
        let at = lib("/System/Library/Frameworks/AudioToolbox.framework/AudioToolbox");
        if at.is_null() {
            return None;
        }
        let need = |name: &str| {
            let p = sym(at, name);
            (!p.is_null()).then_some(p)
        };
        Some(Aq {
            new_input: cast(need("AudioQueueNewInput")?),
            new_output: cast(need("AudioQueueNewOutput")?),
            allocate: cast(need("AudioQueueAllocateBuffer")?),
            enqueue: cast(need("AudioQueueEnqueueBuffer")?),
            start: cast(need("AudioQueueStart")?),
            stop: cast(need("AudioQueueStop")?),
            dispose: cast(need("AudioQueueDispose")?),
        })
    })
    .as_ref()
}

fn pcm(rate: u32, channels: u32, bits: u32) -> Asbd {
    Asbd {
        sample_rate: rate as f64,
        format_id: LINEAR_PCM,
        format_flags: if bits == 16 { SIGNED | PACKED } else { PACKED },
        bytes_per_packet: channels * bits / 8,
        frames_per_packet: 1,
        bytes_per_frame: channels * bits / 8,
        channels,
        bits,
        reserved: 0,
    }
}

/// What the input queue's callback reaches.
struct Listening {
    recorded: std::sync::Arc<super::sound::Recorded>,
    running: std::sync::atomic::AtomicBool,
}

unsafe extern "C" fn heard(
    user: *mut c_void,
    queue: *mut c_void,
    buffer: *mut AqBuffer,
    _start: *const c_void,
    _count: u32,
    _descriptions: *const c_void,
) {
    let listening = &*(user as *const Listening);
    let b = &*buffer;
    if !b.data.is_null() && b.size >= 2 {
        let samples = std::slice::from_raw_parts(b.data as *const i16, b.size as usize / 2);
        listening.recorded.push(samples);
    }
    if listening.running.load(std::sync::atomic::Ordering::Relaxed) {
        if let Some(aq) = aq() {
            (aq.enqueue)(queue, buffer, 0, std::ptr::null());
        }
    }
}

unsafe extern "C" fn played(_user: *mut c_void, _queue: *mut c_void, _buffer: *mut AqBuffer) {}

/// The microphone recording (an input queue) until this is dropped.
pub struct Recorder {
    queue: *mut c_void,
    listening: *mut Listening,
}

impl Recorder {
    /// Samples come by themselves here.
    pub fn pull(&self) {}
}

/// `микрофон_жазу`: an input queue of 16-bit mono at 44 100 Hz with three buffers of 100 ms.
/// A refusal given before is `микрофонға рұқсат берілмеді`; macOS asks the first time.
pub fn record(recorded: std::sync::Arc<super::sound::Recorded>) -> Result<Recorder, String> {
    use super::sound::{MIC_FAILED, MIC_NO_PERMISSION, NO_MICROPHONE, RATE};
    let (av, aq) = (av().ok_or(MIC_FAILED)?, aq().ok_or(MIC_FAILED)?);
    // SAFETY: AVFoundation's and AudioToolbox's documented calls.
    unsafe {
        let pool = (av.pool_push)();
        let status: isize = av.m1(
            av.class("AVCaptureDevice"),
            "authorizationStatusForMediaType:",
            av.audio,
        );
        let devices: Id = av.m1(
            av.class("AVCaptureDevice"),
            "devicesWithMediaType:",
            av.audio,
        );
        let count: usize = if devices.is_null() {
            0
        } else {
            av.m0(devices, "count")
        };
        (av.pool_pop)(pool);
        if status == 1 || status == 2 {
            return Err(MIC_NO_PERMISSION.into());
        }
        if count == 0 {
            return Err(NO_MICROPHONE.into());
        }
        let listening = Box::into_raw(Box::new(Listening {
            recorded,
            running: std::sync::atomic::AtomicBool::new(true),
        }));
        let desc = pcm(RATE, 1, 16);
        let mut queue = std::ptr::null_mut();
        let made = (aq.new_input)(
            &desc,
            heard as *mut c_void,
            listening as *mut c_void,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0,
            &mut queue,
        );
        if made != 0 || queue.is_null() {
            drop(Box::from_raw(listening));
            return Err(MIC_FAILED.into());
        }
        let recorder = Recorder { queue, listening };
        for _ in 0..3 {
            let mut buffer = std::ptr::null_mut();
            if (aq.allocate)(queue, RATE / 10 * 2, &mut buffer) != 0 {
                return Err(MIC_FAILED.into());
            }
            (aq.enqueue)(queue, buffer, 0, std::ptr::null());
        }
        if (aq.start)(queue, std::ptr::null()) != 0 {
            return Err(MIC_FAILED.into());
        }
        Ok(recorder)
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        let Some(aq) = aq() else { return };
        // SAFETY: the queue this recorder made; stopping at once returns the buffers (the
        // callback gets the last samples), then nothing calls back.
        unsafe {
            (*self.listening)
                .running
                .store(false, std::sync::atomic::Ordering::Relaxed);
            (aq.stop)(self.queue, 1);
            (aq.dispose)(self.queue, 1);
            drop(Box::from_raw(self.listening));
        }
    }
}

/// A sound playing (an output queue with one buffer of it all) until it ends or this is
/// dropped.
pub struct Player {
    queue: *mut c_void,
}

/// `дыбыс_ойнат`.
pub fn play(sound: super::sound::Sound) -> Result<Player, String> {
    use super::sound::PLAY_FAILED;
    let aq = aq().ok_or(PLAY_FAILED)?;
    // SAFETY: AudioToolbox's documented calls; the buffer gets a copy of the sound.
    unsafe {
        let desc = pcm(sound.rate, sound.channels as u32, sound.bits as u32);
        let mut queue = std::ptr::null_mut();
        if (aq.new_output)(
            &desc,
            played as *mut c_void,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0,
            &mut queue,
        ) != 0
            || queue.is_null()
        {
            return Err(PLAY_FAILED.into());
        }
        let player = Player { queue };
        let size = sound.data.len().max(1) as u32;
        let mut buffer: *mut AqBuffer = std::ptr::null_mut();
        if (aq.allocate)(queue, size, &mut buffer) != 0 || buffer.is_null() {
            return Err(PLAY_FAILED.into());
        }
        std::ptr::copy_nonoverlapping(
            sound.data.as_ptr(),
            (*buffer).data as *mut u8,
            sound.data.len(),
        );
        (*buffer).size = sound.data.len() as u32;
        if (aq.enqueue)(queue, buffer, 0, std::ptr::null()) != 0
            || (aq.start)(queue, std::ptr::null()) != 0
        {
            return Err(PLAY_FAILED.into());
        }
        (aq.stop)(queue, 0); // after what is queued
        Ok(player)
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        if let Some(aq) = aq() {
            // SAFETY: the queue this player made.
            unsafe {
                (aq.stop)(self.queue, 1);
                (aq.dispose)(self.queue, 1);
            }
        }
    }
}
