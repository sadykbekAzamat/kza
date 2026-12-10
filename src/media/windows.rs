//! Cameras on Windows: Media Foundation through `LoadLibrary` and COM vtables (no headers,
//! nothing linked but ole32): `MFEnumDeviceSources` for the names; the device's source behind
//! an `IMFSourceReader` that gives RGB32 (`MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING`), read
//! on a thread of its own. The same as the Windows part of `runtime/kza_media.c`.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use super::{Shared, FAILED, NO_PERMISSION};

type Ptr = *mut c_void;
type Hr = i32;

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

const SOURCE_TYPE: Guid = Guid(
    0xc60ac5fe,
    0x252a,
    0x478f,
    [0xa0, 0xef, 0xbc, 0x8f, 0xa5, 0xf7, 0xca, 0xd3],
);
const SOURCE_TYPE_VIDCAP: Guid = Guid(
    0x8ac3587a,
    0x4ae7,
    0x42d8,
    [0x99, 0xe0, 0x0a, 0x60, 0x13, 0xee, 0xf9, 0x0f],
);
const FRIENDLY_NAME: Guid = Guid(
    0x60d0e559,
    0x52f8,
    0x4fa2,
    [0xbb, 0xce, 0xac, 0xdb, 0x34, 0xa8, 0xec, 0x01],
);
const IID_MEDIA_SOURCE: Guid = Guid(
    0x279a808d,
    0xaec7,
    0x40c8,
    [0x9c, 0x6b, 0xa6, 0xb4, 0x92, 0xc7, 0x8a, 0x66],
);
const ENABLE_VIDEO_PROCESSING: Guid = Guid(
    0xfb394f3d,
    0xccf1,
    0x42ee,
    [0xbb, 0xb3, 0xf9, 0xb8, 0x45, 0xd5, 0x68, 0x1d],
);
const MT_MAJOR_TYPE: Guid = Guid(
    0x48eba18e,
    0xf8c9,
    0x4687,
    [0xbf, 0x11, 0x0a, 0x74, 0xc9, 0xf9, 0x6a, 0x8f],
);
const MT_SUBTYPE: Guid = Guid(
    0xf7e34c9a,
    0x42e8,
    0x4714,
    [0xb7, 0x4b, 0xcb, 0x29, 0xd7, 0x2c, 0x35, 0xe5],
);
const MT_FRAME_SIZE: Guid = Guid(
    0x1652c33d,
    0xd6b2,
    0x4012,
    [0xb8, 0x34, 0x72, 0x03, 0x08, 0x49, 0xa3, 0x7d],
);
const MT_DEFAULT_STRIDE: Guid = Guid(
    0x644b4e48,
    0x1e02,
    0x4516,
    [0xb0, 0xeb, 0xc0, 0x1c, 0xa9, 0xd4, 0x9a, 0xc6],
);
const MEDIA_TYPE_VIDEO: Guid = Guid(
    0x73646976,
    0x0000,
    0x0010,
    [0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71],
);
const VIDEO_FORMAT_RGB32: Guid = Guid(
    0x00000016,
    0x0000,
    0x0010,
    [0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71],
);

const MF_VERSION: u32 = 0x0002_0070;
const FIRST_VIDEO_STREAM: u32 = 0xffff_fffc;
const E_ACCESSDENIED: Hr = 0x8007_0005_u32 as i32;
const END_OF_STREAM: u32 = 2;

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryW(name: *const u16) -> Ptr;
    fn GetProcAddress(module: Ptr, name: *const u8) -> Ptr;
}

#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(reserved: Ptr, flags: u32) -> Hr;
    fn CoTaskMemFree(p: Ptr);
}

/// Media Foundation's functions, looked up once.
struct Mf {
    startup: unsafe extern "system" fn(u32, u32) -> Hr,
    attributes: unsafe extern "system" fn(*mut Ptr, u32) -> Hr,
    enumerate: unsafe extern "system" fn(Ptr, *mut *mut Ptr, *mut u32) -> Hr,
    reader: unsafe extern "system" fn(Ptr, Ptr, *mut Ptr) -> Hr,
    media_type: unsafe extern "system" fn(*mut Ptr) -> Hr,
}

/// A function's address as the function (its type comes from where it goes).
unsafe fn cast<F>(address: Ptr) -> F {
    std::mem::transmute_copy(&address)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn mf() -> Option<&'static Mf> {
    static MF: std::sync::OnceLock<Option<Mf>> = std::sync::OnceLock::new();
    MF.get_or_init(|| unsafe {
        let plat = LoadLibraryW(wide("mfplat.dll").as_ptr());
        let mf = LoadLibraryW(wide("mf.dll").as_ptr());
        let rw = LoadLibraryW(wide("mfreadwrite.dll").as_ptr());
        if plat.is_null() || mf.is_null() || rw.is_null() {
            return None;
        }
        let get = |lib: Ptr, name: &[u8]| {
            let p = GetProcAddress(lib, name.as_ptr());
            (!p.is_null()).then_some(p)
        };
        let found = Mf {
            startup: cast(get(plat, b"MFStartup\0")?),
            attributes: cast(get(plat, b"MFCreateAttributes\0")?),
            enumerate: cast(get(mf, b"MFEnumDeviceSources\0")?),
            reader: cast(get(rw, b"MFCreateSourceReaderFromMediaSource\0")?),
            media_type: cast(get(plat, b"MFCreateMediaType\0")?),
        };
        (found.startup)(MF_VERSION, 0);
        Some(found)
    })
    .as_ref()
}

/// Method `index` of a COM object's vtable.
unsafe fn method(object: Ptr, index: usize) -> Ptr {
    *(*(object as *mut *mut Ptr)).add(index)
}

unsafe fn release(object: Ptr) {
    if !object.is_null() {
        let f: unsafe extern "system" fn(Ptr) -> u32 = std::mem::transmute(method(object, 2));
        f(object);
    }
}

// IMFAttributes (after IUnknown's 3): GetUINT32 7, GetUINT64 8, GetAllocatedString 13,
// SetUINT32 21, SetGUID 24. IMFActivate::ActivateObject 33. IMFSourceReader: GetCurrentMediaType
// 6, SetCurrentMediaType 7, ReadSample 9. IMFSample::ConvertToContiguousBuffer 41.
// IMFMediaBuffer: Lock 3, Unlock 4. IMFMediaSource::Shutdown 12.
unsafe fn set_guid(object: Ptr, key: &Guid, value: &Guid) -> Hr {
    let f: unsafe extern "system" fn(Ptr, *const Guid, *const Guid) -> Hr =
        std::mem::transmute(method(object, 24));
    f(object, key, value)
}

/// The video devices (`IMFActivate`s, which the caller releases, and the array, freed with
/// CoTaskMemFree).
unsafe fn devices(mf: &Mf) -> Vec<Ptr> {
    CoInitializeEx(std::ptr::null_mut(), 0);
    let mut attrs = std::ptr::null_mut();
    if (mf.attributes)(&mut attrs, 1) < 0 {
        return Vec::new();
    }
    set_guid(attrs, &SOURCE_TYPE, &SOURCE_TYPE_VIDCAP);
    let mut list: *mut Ptr = std::ptr::null_mut();
    let mut count = 0u32;
    let hr = (mf.enumerate)(attrs, &mut list, &mut count);
    release(attrs);
    if hr < 0 || list.is_null() {
        return Vec::new();
    }
    let found = (0..count as usize).map(|i| *list.add(i)).collect();
    CoTaskMemFree(list as Ptr);
    found
}

/// `камералар()`: the video devices' friendly names.
pub fn names() -> Vec<String> {
    let Some(mf) = mf() else { return Vec::new() };
    // SAFETY: Media Foundation's documented calls; every object found is released.
    unsafe {
        devices(mf)
            .into_iter()
            .map(|device| {
                let mut text: *mut u16 = std::ptr::null_mut();
                let mut len = 0u32;
                let f: unsafe extern "system" fn(Ptr, *const Guid, *mut *mut u16, *mut u32) -> Hr =
                    std::mem::transmute(method(device, 13));
                let name = if f(device, &FRIENDLY_NAME, &mut text, &mut len) >= 0 && !text.is_null()
                {
                    let s =
                        String::from_utf16_lossy(std::slice::from_raw_parts(text, len as usize));
                    CoTaskMemFree(text as Ptr);
                    s
                } else {
                    String::new()
                };
                release(device);
                name
            })
            .collect()
    }
}

/// COM objects that cross to the reading thread.
struct Objects {
    source: Ptr,
    reader: Ptr,
}

// SAFETY: Media Foundation's objects here live in the multithreaded apartment.
unsafe impl Send for Objects {}

/// A camera turned on: a thread reads its frames until this is dropped.
pub struct Device {
    shared: Shared,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Device {
    pub fn shared(&self) -> &Shared {
        &self.shared
    }

    /// Frames come by themselves here.
    pub fn refresh(&self) {}
}

/// `камера_қос(нөмір)`: the device behind a source reader, read on a thread. A camera the
/// privacy settings forbid is `камераға рұқсат берілмеді`.
pub fn open(index: usize) -> Result<Device, String> {
    let mf = mf().ok_or(FAILED)?;
    // SAFETY: Media Foundation's documented calls; objects released on every way out.
    let (objects, width, height, stride) = unsafe {
        let found = devices(mf);
        let device = *found.get(index).ok_or(FAILED)?;
        let mut source = std::ptr::null_mut();
        let activate: unsafe extern "system" fn(Ptr, *const Guid, *mut Ptr) -> Hr =
            std::mem::transmute(method(device, 33));
        let hr = activate(device, &IID_MEDIA_SOURCE, &mut source);
        for d in found {
            release(d);
        }
        if hr < 0 {
            return Err(if hr == E_ACCESSDENIED {
                NO_PERMISSION
            } else {
                FAILED
            }
            .into());
        }
        let shutdown = |source: Ptr| {
            let f: unsafe extern "system" fn(Ptr) -> Hr = std::mem::transmute(method(source, 12));
            f(source);
            release(source);
        };
        let mut attrs = std::ptr::null_mut();
        (mf.attributes)(&mut attrs, 1);
        let set_u32: unsafe extern "system" fn(Ptr, *const Guid, u32) -> Hr =
            std::mem::transmute(method(attrs, 21));
        set_u32(attrs, &ENABLE_VIDEO_PROCESSING, 1);
        let mut reader = std::ptr::null_mut();
        let hr = (mf.reader)(source, attrs, &mut reader);
        release(attrs);
        if hr < 0 {
            shutdown(source);
            return Err(if hr == E_ACCESSDENIED {
                NO_PERMISSION
            } else {
                FAILED
            }
            .into());
        }
        let mut wanted = std::ptr::null_mut();
        (mf.media_type)(&mut wanted);
        set_guid(wanted, &MT_MAJOR_TYPE, &MEDIA_TYPE_VIDEO);
        set_guid(wanted, &MT_SUBTYPE, &VIDEO_FORMAT_RGB32);
        let set_type: unsafe extern "system" fn(Ptr, u32, *mut u32, Ptr) -> Hr =
            std::mem::transmute(method(reader, 7));
        let hr = set_type(reader, FIRST_VIDEO_STREAM, std::ptr::null_mut(), wanted);
        release(wanted);
        let mut current = std::ptr::null_mut();
        let get_type: unsafe extern "system" fn(Ptr, u32, *mut Ptr) -> Hr =
            std::mem::transmute(method(reader, 6));
        if hr < 0 || get_type(reader, FIRST_VIDEO_STREAM, &mut current) < 0 {
            release(reader);
            shutdown(source);
            return Err(FAILED.into());
        }
        let mut size = 0u64;
        let get_u64: unsafe extern "system" fn(Ptr, *const Guid, *mut u64) -> Hr =
            std::mem::transmute(method(current, 8));
        get_u64(current, &MT_FRAME_SIZE, &mut size);
        let (width, height) = ((size >> 32) as usize, (size & 0xffff_ffff) as usize);
        let mut stride = 0u32;
        let get_u32: unsafe extern "system" fn(Ptr, *const Guid, *mut u32) -> Hr =
            std::mem::transmute(method(current, 7));
        let stride = if get_u32(current, &MT_DEFAULT_STRIDE, &mut stride) >= 0 {
            stride as i32 as isize
        } else {
            (width * 4) as isize
        };
        release(current);
        if width == 0 || height == 0 {
            release(reader);
            shutdown(source);
            return Err(FAILED.into());
        }
        (Objects { source, reader }, width, height, stride)
    };
    let shared = Shared::default();
    let stop = Arc::new(AtomicBool::new(false));
    let (into, stopping) = (shared.clone(), stop.clone());
    let thread = std::thread::spawn(move || {
        let objects = objects;
        // SAFETY: the reader and the source this thread owns; each sample is released.
        unsafe {
            CoInitializeEx(std::ptr::null_mut(), 0);
            let read: unsafe extern "system" fn(
                Ptr,
                u32,
                u32,
                *mut u32,
                *mut u32,
                *mut i64,
                *mut Ptr,
            ) -> Hr = std::mem::transmute(method(objects.reader, 9));
            while !stopping.load(Ordering::Relaxed) {
                let (mut stream, mut flags, mut time) = (0u32, 0u32, 0i64);
                let mut sample = std::ptr::null_mut();
                let hr = read(
                    objects.reader,
                    FIRST_VIDEO_STREAM,
                    0,
                    &mut stream,
                    &mut flags,
                    &mut time,
                    &mut sample,
                );
                if hr < 0 || flags & END_OF_STREAM != 0 {
                    release(sample);
                    break;
                }
                if sample.is_null() {
                    continue;
                }
                let mut buffer = std::ptr::null_mut();
                let contiguous: unsafe extern "system" fn(Ptr, *mut Ptr) -> Hr =
                    std::mem::transmute(method(sample, 41));
                if contiguous(sample, &mut buffer) >= 0 && !buffer.is_null() {
                    let lock: unsafe extern "system" fn(
                        Ptr,
                        *mut *mut u8,
                        *mut u32,
                        *mut u32,
                    ) -> Hr = std::mem::transmute(method(buffer, 3));
                    let unlock: unsafe extern "system" fn(Ptr) -> Hr =
                        std::mem::transmute(method(buffer, 4));
                    let (mut bytes, mut max, mut len) = (std::ptr::null_mut(), 0u32, 0u32);
                    if lock(buffer, &mut bytes, &mut max, &mut len) >= 0 && !bytes.is_null() {
                        let data = std::slice::from_raw_parts(bytes, len as usize);
                        if let Ok(mut frame) = into.lock() {
                            super::bgra_into(&mut frame, data, width, height, stride);
                        }
                        unlock(buffer);
                    }
                    release(buffer);
                }
                release(sample);
            }
            release(objects.reader);
            let shutdown: unsafe extern "system" fn(Ptr) -> Hr =
                std::mem::transmute(method(objects.source, 12));
            shutdown(objects.source);
            release(objects.source);
        }
    });
    Ok(Device {
        shared,
        stop,
        thread: Some(thread),
    })
}

impl Drop for Device {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // The reader gives the next frame within a frame's time, then the thread ends.
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

// ------------------------------------------------------------------ sound: winmm

#[repr(C)]
struct WaveFormat {
    tag: u16,
    channels: u16,
    rate: u32,
    bytes_per_second: u32,
    block: u16,
    bits: u16,
    extra: u16,
}

/// WAVEHDR.
#[repr(C)]
struct WaveHeader {
    data: *mut u8,
    length: u32,
    recorded: u32,
    user: usize,
    flags: u32,
    loops: u32,
    next: *mut WaveHeader,
    reserved: usize,
}

const WAVE_MAPPER: u32 = 0xffff_ffff;
const WHDR_DONE: u32 = 1;
const HEADER: u32 = std::mem::size_of::<WaveHeader>() as u32;

#[link(name = "winmm")]
extern "system" {
    fn waveInGetNumDevs() -> u32;
    fn waveInOpen(
        out: *mut Ptr,
        device: u32,
        format: *const WaveFormat,
        callback: usize,
        instance: usize,
        flags: u32,
    ) -> u32;
    fn waveInPrepareHeader(h: Ptr, header: *mut WaveHeader, size: u32) -> u32;
    fn waveInUnprepareHeader(h: Ptr, header: *mut WaveHeader, size: u32) -> u32;
    fn waveInAddBuffer(h: Ptr, header: *mut WaveHeader, size: u32) -> u32;
    fn waveInStart(h: Ptr) -> u32;
    fn waveInReset(h: Ptr) -> u32;
    fn waveInClose(h: Ptr) -> u32;
    fn waveOutOpen(
        out: *mut Ptr,
        device: u32,
        format: *const WaveFormat,
        callback: usize,
        instance: usize,
        flags: u32,
    ) -> u32;
    fn waveOutPrepareHeader(h: Ptr, header: *mut WaveHeader, size: u32) -> u32;
    fn waveOutUnprepareHeader(h: Ptr, header: *mut WaveHeader, size: u32) -> u32;
    fn waveOutWrite(h: Ptr, header: *mut WaveHeader, size: u32) -> u32;
    fn waveOutReset(h: Ptr) -> u32;
    fn waveOutClose(h: Ptr) -> u32;
}

fn format(rate: u32, channels: u16, bits: u16) -> WaveFormat {
    let block = channels * bits / 8;
    WaveFormat {
        tag: 1,
        channels,
        rate,
        bytes_per_second: rate * block as u32,
        block,
        bits,
        extra: 0,
    }
}

struct Handle(Ptr);

// SAFETY: a winmm handle, used by one thread at a time.
unsafe impl Send for Handle {}

/// The microphone recording until this is dropped: a thread hands the full buffers on.
pub struct Recorder {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Recorder {
    /// Samples come by themselves here.
    pub fn pull(&self) {}
}

/// `микрофон_жазу`: `waveIn` with four buffers of 100 ms, polled by a thread (a callback may
/// not call winmm back).
pub fn record(recorded: Arc<super::sound::Recorded>) -> Result<Recorder, String> {
    use super::sound::{MIC_FAILED, NO_MICROPHONE, RATE};
    // SAFETY: winmm's documented calls.
    let handle = unsafe {
        if waveInGetNumDevs() == 0 {
            return Err(NO_MICROPHONE.into());
        }
        let mut h = std::ptr::null_mut();
        let fmt = format(RATE, 1, 16);
        if waveInOpen(&mut h, WAVE_MAPPER, &fmt, 0, 0, 0) != 0 || h.is_null() {
            return Err(MIC_FAILED.into());
        }
        Handle(h)
    };
    let stop = Arc::new(AtomicBool::new(false));
    let stopping = stop.clone();
    let thread = std::thread::spawn(move || {
        let handle = handle;
        let h = handle.0;
        let size = (RATE / 10 * 2) as usize;
        let mut buffers: Vec<Vec<u8>> = (0..4).map(|_| vec![0u8; size]).collect();
        let mut headers: Vec<Box<WaveHeader>> = buffers
            .iter_mut()
            .map(|b| {
                Box::new(WaveHeader {
                    data: b.as_mut_ptr(),
                    length: size as u32,
                    recorded: 0,
                    user: 0,
                    flags: 0,
                    loops: 0,
                    next: std::ptr::null_mut(),
                    reserved: 0,
                })
            })
            .collect();
        // SAFETY: the buffers and headers stay put (boxed, owned here) until unprepared.
        unsafe {
            for header in &mut headers {
                waveInPrepareHeader(h, &mut **header, HEADER);
                waveInAddBuffer(h, &mut **header, HEADER);
            }
            waveInStart(h);
            let take = |header: &mut WaveHeader| {
                let n = header.recorded as usize / 2;
                if n > 0 {
                    recorded.push(std::slice::from_raw_parts(header.data as *const i16, n));
                }
                header.recorded = 0;
            };
            while !stopping.load(Ordering::Relaxed) {
                for header in &mut headers {
                    if header.flags & WHDR_DONE != 0 {
                        take(header);
                        header.flags &= !WHDR_DONE;
                        waveInAddBuffer(h, &mut **header, HEADER);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            waveInReset(h); // the buffers come back done, with what they have
            for header in &mut headers {
                if header.flags & WHDR_DONE != 0 {
                    take(header);
                }
                waveInUnprepareHeader(h, &mut **header, HEADER);
            }
            waveInClose(h);
        }
        drop(buffers);
    });
    Ok(Recorder {
        stop,
        thread: Some(thread),
    })
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A sound playing (`waveOut`, one buffer of it all) until it ends or this is dropped.
pub struct Player {
    handle: Ptr,
    header: Box<WaveHeader>,
    _data: Vec<u8>,
}

/// `дыбыс_ойнат`.
pub fn play(sound: super::sound::Sound) -> Result<Player, String> {
    use super::sound::PLAY_FAILED;
    let mut data = sound.data;
    // SAFETY: winmm's documented calls; the data and its header live in the player.
    unsafe {
        let mut h = std::ptr::null_mut();
        let fmt = format(sound.rate, sound.channels, sound.bits);
        if waveOutOpen(&mut h, WAVE_MAPPER, &fmt, 0, 0, 0) != 0 || h.is_null() {
            return Err(PLAY_FAILED.into());
        }
        let mut header = Box::new(WaveHeader {
            data: data.as_mut_ptr(),
            length: data.len() as u32,
            recorded: 0,
            user: 0,
            flags: 0,
            loops: 0,
            next: std::ptr::null_mut(),
            reserved: 0,
        });
        if waveOutPrepareHeader(h, &mut *header, HEADER) != 0
            || waveOutWrite(h, &mut *header, HEADER) != 0
        {
            waveOutClose(h);
            return Err(PLAY_FAILED.into());
        }
        Ok(Player {
            handle: h,
            header,
            _data: data,
        })
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // SAFETY: the handle and header this player made.
        unsafe {
            waveOutReset(self.handle);
            waveOutUnprepareHeader(self.handle, &mut *self.header, HEADER);
            waveOutClose(self.handle);
        }
    }
}
