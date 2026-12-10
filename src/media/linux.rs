//! Cameras on Linux: V4L2, `ioctl` on `/dev/video*`, no library. YUYV 640 × 480 (or what the
//! driver gives near it) in four `mmap` buffers, read on a thread of its own and turned into
//! RGB (BT.601). The same as the Linux part of `runtime/kza_media.c`. The structures are
//! byte arrays with the kernel's offsets for 64-bit systems (x86_64, aarch64).

use std::ffi::{c_char, c_int, c_ulong, c_void, CString};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use super::{Frame, Shared, FAILED, NO_PERMISSION};

extern "C" {
    #[link_name = "open"]
    fn open_file(path: *const c_char, flags: c_int, ...) -> c_int;
    fn close(fd: c_int) -> c_int;
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
    fn mmap(
        addr: *mut c_void,
        len: usize,
        prot: c_int,
        flags: c_int,
        fd: c_int,
        offset: i64,
    ) -> *mut c_void;
    fn munmap(addr: *mut c_void, len: usize) -> c_int;
    fn poll(fds: *mut PollFd, count: c_ulong, timeout: c_int) -> c_int;
    fn __errno_location() -> *mut c_int;
}

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: i16,
    revents: i16,
}

const O_RDWR: c_int = 2;
const O_NONBLOCK: c_int = 0o4000;
const O_CLOEXEC: c_int = 0o2000000;
const EACCES: c_int = 13;
const PROT_READ: c_int = 1;
const MAP_SHARED: c_int = 1;
const POLLIN: i16 = 1;

// _IOR / _IOWR / _IOW ('V', n, size) for 64-bit systems.
const VIDIOC_QUERYCAP: c_ulong = 0x8068_5600;
const VIDIOC_S_FMT: c_ulong = 0xc0d0_5605;
const VIDIOC_REQBUFS: c_ulong = 0xc014_5608;
const VIDIOC_QUERYBUF: c_ulong = 0xc058_5609;
const VIDIOC_QBUF: c_ulong = 0xc058_560f;
const VIDIOC_DQBUF: c_ulong = 0xc058_5611;
const VIDIOC_STREAMON: c_ulong = 0x4004_5612;
const VIDIOC_STREAMOFF: c_ulong = 0x4004_5613;

const CAPTURE: u32 = 1; // V4L2_BUF_TYPE_VIDEO_CAPTURE
const MEMORY_MMAP: u32 = 1;
const CAP_VIDEO_CAPTURE: u32 = 0x1;
const CAP_STREAMING: u32 = 0x0400_0000;
const CAP_DEVICE_CAPS: u32 = 0x8000_0000;
const YUYV: u32 = 0x5659_5559; // 'YUYV'
const BUFFERS: usize = 4;

fn get(bytes: &[u8], at: usize) -> u32 {
    u32::from_ne_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn put(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_ne_bytes());
}

fn errno() -> c_int {
    // SAFETY: glibc's thread-local errno.
    unsafe { *__errno_location() }
}

/// The capture devices: their paths and names (`VIDIOC_QUERYCAP`; metadata nodes left out).
fn devices() -> Vec<(String, String)> {
    let mut found = Vec::new();
    for i in 0..64 {
        let path = format!("/dev/video{i}");
        let c = CString::new(path.clone()).unwrap();
        // SAFETY: a NUL-ended path; the descriptor is closed below. Opening does not start the
        // camera (its light comes on with VIDIOC_STREAMON).
        let fd = unsafe { open_file(c.as_ptr(), O_RDWR | O_NONBLOCK | O_CLOEXEC) };
        if fd < 0 {
            continue;
        }
        let mut cap = [0u8; 104];
        // SAFETY: a buffer of v4l2_capability's size.
        let ok = unsafe { ioctl(fd, VIDIOC_QUERYCAP, cap.as_mut_ptr()) } == 0;
        unsafe { close(fd) };
        if !ok {
            continue;
        }
        let caps = if get(&cap, 84) & CAP_DEVICE_CAPS != 0 {
            get(&cap, 88)
        } else {
            get(&cap, 84)
        };
        if caps & CAP_VIDEO_CAPTURE == 0 || caps & CAP_STREAMING == 0 {
            continue;
        }
        let card = &cap[16..48];
        let end = card.iter().position(|&b| b == 0).unwrap_or(card.len());
        found.push((path, String::from_utf8_lossy(&card[..end]).into_owned()));
    }
    found
}

/// `камералар()`: the capture devices' names.
pub fn names() -> Vec<String> {
    devices().into_iter().map(|(_, name)| name).collect()
}

/// What the reading thread owns.
struct Stream {
    fd: c_int,
    buffers: Vec<(*mut c_void, usize)>,
    width: usize,
    height: usize,
    row: usize,
}

// SAFETY: the descriptor and the mapped buffers belong to the reading thread alone.
unsafe impl Send for Stream {}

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

/// `камера_қос(нөмір)`: the device streaming YUYV. A device the user may not open is
/// `камераға рұқсат берілмеді`.
pub fn open(index: usize) -> Result<Device, String> {
    let (path, _) = devices().into_iter().nth(index).ok_or(FAILED)?;
    let c = CString::new(path).unwrap();
    // SAFETY: a NUL-ended path.
    let fd = unsafe { open_file(c.as_ptr(), O_RDWR | O_CLOEXEC) };
    if fd < 0 {
        return Err(if errno() == EACCES {
            NO_PERMISSION
        } else {
            FAILED
        }
        .into());
    }
    // SAFETY: the kernel's structures as byte arrays of their sizes; on any failure the
    // buffers mapped so far and the descriptor are let go.
    let stream = unsafe { start(fd) };
    let stream = match stream {
        Some(stream) => stream,
        None => {
            unsafe { close(fd) };
            return Err(FAILED.into());
        }
    };
    let shared = Shared::default();
    let stop = Arc::new(AtomicBool::new(false));
    let (into, stopping) = (shared.clone(), stop.clone());
    let thread = std::thread::spawn(move || read_frames(stream, &into, &stopping));
    Ok(Device {
        shared,
        stop,
        thread: Some(thread),
    })
}

unsafe fn start(fd: c_int) -> Option<Stream> {
    let mut format = [0u8; 208];
    put(&mut format, 0, CAPTURE);
    put(&mut format, 8, 640);
    put(&mut format, 12, 480);
    put(&mut format, 16, YUYV);
    put(&mut format, 20, 0); // V4L2_FIELD_ANY
    if ioctl(fd, VIDIOC_S_FMT, format.as_mut_ptr()) != 0 || get(&format, 16) != YUYV {
        return None;
    }
    let (width, height) = (get(&format, 8) as usize, get(&format, 12) as usize);
    let row = (get(&format, 24) as usize).max(width * 2);
    let mut request = [0u8; 20];
    put(&mut request, 0, BUFFERS as u32);
    put(&mut request, 4, CAPTURE);
    put(&mut request, 8, MEMORY_MMAP);
    if ioctl(fd, VIDIOC_REQBUFS, request.as_mut_ptr()) != 0 || get(&request, 0) == 0 {
        return None;
    }
    let mut stream = Stream {
        fd,
        buffers: Vec::new(),
        width,
        height,
        row,
    };
    for i in 0..get(&request, 0) {
        let mut buffer = [0u8; 88];
        put(&mut buffer, 0, i);
        put(&mut buffer, 4, CAPTURE);
        put(&mut buffer, 60, MEMORY_MMAP);
        if ioctl(fd, VIDIOC_QUERYBUF, buffer.as_mut_ptr()) != 0 {
            unmap(&stream);
            return None;
        }
        let (offset, length) = (get(&buffer, 64), get(&buffer, 72) as usize);
        let at = mmap(
            std::ptr::null_mut(),
            length,
            PROT_READ,
            MAP_SHARED,
            fd,
            offset as i64,
        );
        if at as isize == -1 {
            unmap(&stream);
            return None;
        }
        stream.buffers.push((at, length));
        if ioctl(fd, VIDIOC_QBUF, buffer.as_mut_ptr()) != 0 {
            unmap(&stream);
            return None;
        }
    }
    let mut kind = CAPTURE as c_int;
    if ioctl(fd, VIDIOC_STREAMON, &mut kind) != 0 {
        unmap(&stream);
        return None;
    }
    Some(stream)
}

unsafe fn unmap(stream: &Stream) {
    for &(at, length) in &stream.buffers {
        munmap(at, length);
    }
}

fn read_frames(stream: Stream, into: &Shared, stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        let mut wait = PollFd {
            fd: stream.fd,
            events: POLLIN,
            revents: 0,
        };
        // SAFETY: one pollfd; 100 ms, so that stopping is noticed.
        if unsafe { poll(&mut wait, 1, 100) } <= 0 {
            continue;
        }
        let mut buffer = [0u8; 88];
        put(&mut buffer, 4, CAPTURE);
        put(&mut buffer, 60, MEMORY_MMAP);
        // SAFETY: a v4l2_buffer's size; the buffer handed back is one this thread mapped.
        if unsafe { ioctl(stream.fd, VIDIOC_DQBUF, buffer.as_mut_ptr()) } != 0 {
            continue;
        }
        let index = get(&buffer, 0) as usize;
        if let Some(&(at, length)) = stream.buffers.get(index) {
            let used = (get(&buffer, 8) as usize).min(length);
            // SAFETY: the mapped buffer the driver just filled.
            let bytes = unsafe { std::slice::from_raw_parts(at as *const u8, used) };
            if let Ok(mut frame) = into.lock() {
                yuyv_into(&mut frame, bytes, stream.width, stream.height, stream.row);
            }
        }
        // SAFETY: the same buffer, back to the driver.
        unsafe { ioctl(stream.fd, VIDIOC_QBUF, buffer.as_mut_ptr()) };
    }
    let mut kind = CAPTURE as c_int;
    // SAFETY: the stream this thread started; then its buffers and descriptor go.
    unsafe {
        ioctl(stream.fd, VIDIOC_STREAMOFF, &mut kind);
        unmap(&stream);
        close(stream.fd);
    }
}

/// YUYV (two pixels in four bytes: Y0 U Y1 V) into RGB, BT.601 with integers.
pub(crate) fn yuyv_into(frame: &mut Frame, bytes: &[u8], width: usize, height: usize, row: usize) {
    frame.pixels.resize(width * height, 0);
    let clamp = |v: i32| (v.clamp(0, 255 * 256) >> 8) as u32;
    for y in 0..height {
        for x in (0..width).step_by(2) {
            let at = y * row + x * 2;
            if at + 4 > bytes.len() {
                return;
            }
            let (u, v) = (bytes[at + 1] as i32 - 128, bytes[at + 3] as i32 - 128);
            for (k, luma) in [bytes[at], bytes[at + 2]].into_iter().enumerate() {
                if x + k >= width {
                    break;
                }
                let c = 298 * (luma as i32 - 16) + 128;
                let (r, g, b) = (
                    clamp(c + 409 * v),
                    clamp(c - 100 * u - 208 * v),
                    clamp(c + 516 * u),
                );
                frame.pixels[y * width + x + k] = 0xff00_0000 | r << 16 | g << 8 | b;
            }
        }
    }
    frame.width = width;
    frame.height = height;
    frame.number += 1;
}

impl Drop for Device {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

// ------------------------------------------------------------------ sound: ALSA

extern "C" {
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// ALSA's functions (`libasound.so.2`, through `dlopen`: nothing to link).
struct Alsa {
    open: unsafe extern "C" fn(*mut *mut c_void, *const c_char, c_int, c_int) -> c_int,
    set_params: unsafe extern "C" fn(*mut c_void, c_int, c_int, u32, u32, c_int, u32) -> c_int,
    readi: unsafe extern "C" fn(*mut c_void, *mut c_void, c_ulong) -> isize,
    writei: unsafe extern "C" fn(*mut c_void, *const c_void, c_ulong) -> isize,
    recover: unsafe extern "C" fn(*mut c_void, c_int, c_int) -> c_int,
    drain: unsafe extern "C" fn(*mut c_void) -> c_int,
    drop: unsafe extern "C" fn(*mut c_void) -> c_int,
    close: unsafe extern "C" fn(*mut c_void) -> c_int,
}

// SAFETY: function addresses.
unsafe impl Send for Alsa {}
unsafe impl Sync for Alsa {}

const CAPTURE_STREAM: c_int = 1;
const PLAYBACK_STREAM: c_int = 0;
const FORMAT_U8: c_int = 1;
const FORMAT_S16_LE: c_int = 2;
const ACCESS_RW_INTERLEAVED: c_int = 3;
const ENOENT: c_int = 2;
const EPERM: c_int = 1;
const ENODEV: c_int = 19;

fn alsa() -> Option<&'static Alsa> {
    static ALSA: std::sync::OnceLock<Option<Alsa>> = std::sync::OnceLock::new();
    ALSA.get_or_init(|| unsafe {
        let lib = dlopen(c"libasound.so.2".as_ptr(), 2 /* RTLD_NOW */);
        if lib.is_null() {
            return None;
        }
        let need = |name: &std::ffi::CStr| {
            let p = dlsym(lib, name.as_ptr());
            (!p.is_null()).then_some(p)
        };
        Some(Alsa {
            open: std::mem::transmute_copy(&need(c"snd_pcm_open")?),
            set_params: std::mem::transmute_copy(&need(c"snd_pcm_set_params")?),
            readi: std::mem::transmute_copy(&need(c"snd_pcm_readi")?),
            writei: std::mem::transmute_copy(&need(c"snd_pcm_writei")?),
            recover: std::mem::transmute_copy(&need(c"snd_pcm_recover")?),
            drain: std::mem::transmute_copy(&need(c"snd_pcm_drain")?),
            drop: std::mem::transmute_copy(&need(c"snd_pcm_drop")?),
            close: std::mem::transmute_copy(&need(c"snd_pcm_close")?),
        })
    })
    .as_ref()
}

/// `libasound` can be loaded (not in a static musl `kzrunb`): else `commands.rs`.
pub fn has_alsa() -> bool {
    alsa().is_some()
}

struct Pcm(*mut c_void);

// SAFETY: an ALSA handle, used by one thread at a time.
unsafe impl Send for Pcm {}

/// The microphone recording until this is dropped: a thread reads 50 ms at a time.
pub struct Recorder {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Recorder {
    /// Samples come by themselves here.
    pub fn pull(&self) {}
}

/// `микрофон_жазу`: the default capture device, 16-bit mono at 44 100 Hz.
pub fn record(recorded: Arc<super::sound::Recorded>) -> Result<Recorder, String> {
    use super::sound::{MIC_FAILED, MIC_NO_PERMISSION, NO_MICROPHONE, RATE};
    let alsa = alsa().ok_or(NO_MICROPHONE)?;
    let mut pcm = std::ptr::null_mut();
    // SAFETY: ALSA's documented calls.
    unsafe {
        let opened = (alsa.open)(&mut pcm, c"default".as_ptr(), CAPTURE_STREAM, 0);
        if opened < 0 {
            return Err(match -opened {
                ENOENT | ENODEV => NO_MICROPHONE,
                EACCES | EPERM => MIC_NO_PERMISSION,
                _ => MIC_FAILED,
            }
            .into());
        }
        if (alsa.set_params)(
            pcm,
            FORMAT_S16_LE,
            ACCESS_RW_INTERLEAVED,
            1,
            RATE,
            1,
            100_000,
        ) < 0
        {
            (alsa.close)(pcm);
            return Err(MIC_FAILED.into());
        }
    }
    let pcm = Pcm(pcm);
    let stop = Arc::new(AtomicBool::new(false));
    let stopping = stop.clone();
    let thread = std::thread::spawn(move || {
        let pcm = pcm;
        let mut buffer = vec![0i16; 2205];
        // SAFETY: the handle this thread owns; reads fill at most the buffer.
        unsafe {
            while !stopping.load(Ordering::Relaxed) {
                let got = (alsa.readi)(
                    pcm.0,
                    buffer.as_mut_ptr() as *mut c_void,
                    buffer.len() as c_ulong,
                );
                if got > 0 {
                    recorded.push(&buffer[..got as usize]);
                } else if got < 0 && (alsa.recover)(pcm.0, got as c_int, 1) < 0 {
                    break;
                }
            }
            (alsa.close)(pcm.0);
        }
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

/// A sound playing on a thread until it ends or this is dropped.
pub struct Player {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// `дыбыс_ойнат`: the default playback device in the sound's own format.
pub fn play(sound: super::sound::Sound) -> Result<Player, String> {
    use super::sound::PLAY_FAILED;
    let alsa = alsa().ok_or(PLAY_FAILED)?;
    let mut pcm = std::ptr::null_mut();
    let format = if sound.bits == 16 {
        FORMAT_S16_LE
    } else {
        FORMAT_U8
    };
    // SAFETY: ALSA's documented calls.
    unsafe {
        if (alsa.open)(&mut pcm, c"default".as_ptr(), PLAYBACK_STREAM, 0) < 0 {
            return Err(PLAY_FAILED.into());
        }
        if (alsa.set_params)(
            pcm,
            format,
            ACCESS_RW_INTERLEAVED,
            sound.channels as u32,
            sound.rate,
            1,
            100_000,
        ) < 0
        {
            (alsa.close)(pcm);
            return Err(PLAY_FAILED.into());
        }
    }
    let pcm = Pcm(pcm);
    let stop = Arc::new(AtomicBool::new(false));
    let stopping = stop.clone();
    let frame = (sound.channels as usize * sound.bits as usize / 8).max(1);
    let thread = std::thread::spawn(move || {
        let pcm = pcm;
        let mut at = 0;
        // SAFETY: the handle this thread owns; writes read within the sound's data.
        unsafe {
            while at + frame <= sound.data.len() && !stopping.load(Ordering::Relaxed) {
                let frames = ((sound.data.len() - at) / frame).min(4410);
                let wrote = (alsa.writei)(
                    pcm.0,
                    sound.data[at..].as_ptr() as *const c_void,
                    frames as c_ulong,
                );
                if wrote > 0 {
                    at += wrote as usize * frame;
                } else if wrote < 0 && (alsa.recover)(pcm.0, wrote as c_int, 1) < 0 {
                    break;
                }
            }
            if stopping.load(Ordering::Relaxed) {
                (alsa.drop)(pcm.0);
            } else {
                (alsa.drain)(pcm.0);
            }
            (alsa.close)(pcm.0);
        }
    });
    Ok(Player {
        stop,
        thread: Some(thread),
    })
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
