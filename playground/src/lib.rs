//! KZA in a web browser: the interpreter compiled to WebAssembly, for the playground page in
//! `web/`. No dependencies and no generated glue code: the page calls these functions itself.
//!
//! The page provides, in the import module `env`:
//! - `kza_host_write(stream, ptr, len)`: text the program prints (`stream` 0) or an error
//!   report (`stream` 1), UTF-8;
//! - `kza_host_now() -> f64`: milliseconds since 1970 (for `уақыт` and random numbers);
//! - `kza_host_sleep(ms: f64)`: `күт`;
//! - `kza_host_ui_open(number, owner, width, height, title_ptr, title_len) -> f64`: `терезе(...)`
//!   and `терезе_аш(...)` — window `number` (1, 2, …; `owner`: the window it belongs to, 0 for
//!   none): its canvas's pixels per point, or 0 when there is no canvas;
//! - `kza_host_ui_picture(number, rgba_ptr, width, height)`: a frame's picture of an open
//!   window (RGBA, top row first), before `kza_host_ui_frame`;
//! - `kza_host_ui_frame(wait, out_ptr, out_len) -> usize`: show the pictures, then write the
//!   next frame's input into `out` (events in the headless script's words, one per line, `@k `
//!   before window k's, see `kza::ui::session::parse_window_event`) and return its length;
//!   `wait`: below 0 — a frame (`кадр`), else wait until there is some, at most `wait` ms
//!   (`оқиға_күт(мс)`; infinity — no limit, `оқиға_күт()`);
//! - `kza_host_ui_close(number)`: the program closed a window;
//! - `kza_host_ui_act(number, words, len)`: `терезе_атауы` and the like (only the title shows
//!   here);
//! - `kza_host_http(request_ptr, request_len) -> usize`: an HTTP request (JSON, see
//!   `kza::net::NetHost`), made at once; the answer's length in bytes, then
//!   `kza_host_http_take(out_ptr)` copies the answer (JSON) there.
//!
//! - `kza_host_files() -> usize`: the data files the page keeps (JSON `{path: base64}`, see
//!   `kza::files::FileHost`): their length, then `kza_host_files_take(out_ptr)` copies them;
//! - `kza_host_file_save(path, path_len, data, data_len, present)`: a data file changed
//!   (`present` 1, its bytes) or went (0).
//!
//! - `kza_host_dialog(kind, kind_len, argument, argument_len) -> usize`: a file dialog
//!   (`kza::dialogs::DialogHost`), answered at once; the answer's length, then
//!   `kza_host_dialog_take(out_ptr)` copies it (JSON).
//!
//! It calls `kza_alloc` / `kza_free` to pass text in, then `kza_run`.

use std::cell::RefCell;
use std::io::{self, Write};
use std::slice;
use std::sync::Once;

use kza::stdlib::{self, Host};
use kza::ui::session::{self, PagePicture, Wait, WindowHost};
use kza::KzaError;

#[link(wasm_import_module = "env")]
extern "C" {
    fn kza_host_write(stream: u32, ptr: *const u8, len: usize);
    fn kza_host_now() -> f64;
    fn kza_host_sleep(ms: f64);
    fn kza_host_ui_open(
        number: usize,
        owner: usize,
        width: f64,
        height: f64,
        title: *const u8,
        title_len: usize,
    ) -> f64;
    fn kza_host_ui_picture(number: usize, rgba: *const u8, width: usize, height: usize);
    fn kza_host_ui_frame(wait: f64, out: *mut u8, out_len: usize) -> usize;
    fn kza_host_ui_close(number: usize);
    fn kza_host_ui_act(number: usize, words: *const u8, len: usize);
    fn kza_host_http(request: *const u8, request_len: usize) -> usize;
    fn kza_host_http_take(out: *mut u8);
    fn kza_host_files() -> usize;
    fn kza_host_files_take(out: *mut u8);
    fn kza_host_file_save(
        path: *const u8,
        path_len: usize,
        data: *const u8,
        len: usize,
        present: u32,
    );
    fn kza_host_dialog(
        kind: *const u8,
        kind_len: usize,
        argument: *const u8,
        argument_len: usize,
    ) -> usize;
    fn kza_host_dialog_take(out: *mut u8);
    fn kza_host_clipboard(text: *const u8, len: usize);
    fn kza_host_system(name: *const u8, len: usize) -> usize;
    fn kza_host_system_take(out: *mut u8);
    fn kza_host_open(address: *const u8, len: usize);
    fn kza_host_media(request: *const u8, len: usize) -> usize;
    fn kza_host_media_take(out: *mut u8);
    fn kza_host_camera_frame(index: u32, seen: f64, out: *mut u8, cap: usize) -> f64;
    fn kza_host_mic_take(out: *mut i16, cap: usize) -> usize;
    fn kza_host_play(channels: u32, rate: u32, bits: u32, data: *const u8, len: usize);
    fn kza_host_play_stop();
}

/// `жүйеде_аш(адрес)`: the page opens a new tab.
fn system_open(address: &str) {
    // SAFETY: the page reads the address before returning.
    unsafe { kza_host_open(address.as_ptr(), address.len()) }
}

/// `батарея_деңгейі()` and the others: the page's answer, as text.
fn system_fact(name: &str) -> String {
    // SAFETY: the page reads the name before returning, then writes as many bytes as it said.
    let mut answer = vec![0u8; unsafe { kza_host_system(name.as_ptr(), name.len()) }];
    unsafe { kza_host_system_take(answer.as_mut_ptr()) };
    String::from_utf8_lossy(&answer).into_owned()
}

// ------------------------------------------------------------------ cameras and sound (0.10)

/// A request to the page about its devices, and its answer (`cameras`, `camera_on 0`,
/// `camera_off 0`, `mic_on`, `mic_off`; answers: names one a line, or `ok`, `permission`,
/// `none`, `failed`).
fn media_ask(request: &str) -> String {
    // SAFETY: the page reads the request, then copies at most the length it gave.
    let mut answer = vec![0u8; unsafe { kza_host_media(request.as_ptr(), request.len()) }];
    unsafe { kza_host_media_take(answer.as_mut_ptr()) };
    String::from_utf8_lossy(&answer).into_owned()
}

/// The page's answer to turning something on: nothing, or the program's message.
fn media_on(request: &str, none: &str, permission: &str, failed: &str) -> Result<(), String> {
    match media_ask(request).as_str() {
        "ok" => Ok(()),
        "permission" => Err(permission.into()),
        "none" => Err(none.into()),
        _ => Err(failed.into()),
    }
}

fn media_cameras() -> Vec<String> {
    media_ask("cameras").lines().map(str::to_string).collect()
}

fn media_camera_on(index: usize) -> Result<(), String> {
    use kza::media::{FAILED, NO_CAMERA, NO_PERMISSION};
    media_on(
        &format!("camera_on {index}"),
        NO_CAMERA,
        NO_PERMISSION,
        FAILED,
    )
}

fn media_camera_off(index: usize) {
    media_ask(&format!("camera_off {index}"));
}

/// The largest frame the page gives (it scales bigger ones down).
const FRAME_BYTES: usize = 8 + 1280 * 720 * 4;

fn media_camera_frame(index: usize, seen: u64) -> Option<kza::media::Frame> {
    thread_local! {
        static BYTES: RefCell<Vec<u8>> = RefCell::new(vec![0; FRAME_BYTES]);
    }
    BYTES.with(|bytes| {
        let mut bytes = bytes.borrow_mut();
        // SAFETY: the page writes at most FRAME_BYTES bytes.
        let number = unsafe {
            kza_host_camera_frame(index as u32, seen as f64, bytes.as_mut_ptr(), FRAME_BYTES)
        };
        if number < 1.0 {
            return None;
        }
        let width = u32::from_le_bytes(bytes[0..4].try_into().unwrap()) as usize;
        let height = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        let pixels = bytes[8..8 + width * height * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| 0xff00_0000 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32)
            .collect();
        Some(kza::media::Frame {
            width,
            height,
            pixels,
            number: number as u64,
        })
    })
}

fn media_mic_on() -> Result<(), String> {
    use kza::media::sound::{MIC_FAILED, MIC_NO_PERMISSION, NO_MICROPHONE};
    media_on("mic_on", NO_MICROPHONE, MIC_NO_PERMISSION, MIC_FAILED)
}

fn media_mic_take() -> Vec<i16> {
    let mut all = Vec::new();
    let mut chunk = vec![0i16; 44_100];
    loop {
        // SAFETY: the page writes at most `chunk.len()` samples.
        let n = unsafe { kza_host_mic_take(chunk.as_mut_ptr(), chunk.len()) }.min(chunk.len());
        all.extend_from_slice(&chunk[..n]);
        if n < chunk.len() {
            return all;
        }
    }
}

fn media_mic_off() {
    media_ask("mic_off");
}

fn media_play(channels: u16, rate: u32, bits: u16, data: &[u8]) -> Result<(), String> {
    // SAFETY: the page copies the bytes before returning.
    unsafe {
        kza_host_play(
            channels as u32,
            rate,
            bits as u32,
            data.as_ptr(),
            data.len(),
        )
    };
    Ok(())
}

fn media_stop() {
    // SAFETY: a plain call into the page.
    unsafe { kza_host_play_stop() }
}

/// `буферге_жаз`: the page copies the text to the system's clipboard (the browser may refuse;
/// the program keeps its own copy).
fn clipboard_write(text: &str) {
    // SAFETY: the page reads the text before returning.
    unsafe { kza_host_clipboard(text.as_ptr(), text.len()) }
}

fn dialog(kind: &str, argument: &str) -> String {
    // SAFETY: the page reads both before returning, then writes exactly as many bytes as it
    // said.
    let mut answer = vec![
        0u8;
        unsafe {
            kza_host_dialog(kind.as_ptr(), kind.len(), argument.as_ptr(), argument.len())
        }
    ];
    unsafe { kza_host_dialog_take(answer.as_mut_ptr()) };
    String::from_utf8_lossy(&answer).into_owned()
}

fn files_load() -> String {
    // SAFETY: the page writes exactly as many bytes as it said.
    let mut files = vec![0u8; unsafe { kza_host_files() }];
    unsafe { kza_host_files_take(files.as_mut_ptr()) };
    String::from_utf8_lossy(&files).into_owned()
}

fn files_save(path: &str, bytes: Option<&[u8]>) {
    let data = bytes.unwrap_or(&[]);
    // SAFETY: the page reads both before returning.
    unsafe {
        kza_host_file_save(
            path.as_ptr(),
            path.len(),
            data.as_ptr(),
            data.len(),
            u32::from(bytes.is_some()),
        )
    };
}

fn http(request: &str) -> String {
    // SAFETY: the page reads the request before returning, then writes exactly as many bytes
    // as it said.
    let mut answer = vec![0u8; unsafe { kza_host_http(request.as_ptr(), request.len()) }];
    unsafe { kza_host_http_take(answer.as_mut_ptr()) };
    String::from_utf8_lossy(&answer).into_owned()
}

fn ui_open(number: usize, owner: usize, width: f64, height: f64, title: &str) -> Option<f64> {
    // SAFETY: the page reads the title before returning.
    let scale =
        unsafe { kza_host_ui_open(number, owner, width, height, title.as_ptr(), title.len()) };
    (scale > 0.0).then_some(scale)
}

fn ui_frame(pictures: &[PagePicture], wait: Wait) -> String {
    let wait = match wait {
        Wait::Frame => -1.0,
        Wait::Input => f64::INFINITY,
        Wait::Upto(ms) => ms as f64,
    };
    thread_local! {
        static RGBA: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    }
    let mut input = vec![0u8; 16 * 1024];
    RGBA.with(|rgba| {
        let mut rgba = rgba.borrow_mut();
        for picture in pictures {
            rgba.clear();
            rgba.extend(
                picture
                    .pixels
                    .iter()
                    .flat_map(|&p| [(p >> 16) as u8, (p >> 8) as u8, p as u8, 255]),
            );
            // SAFETY: the page copies the picture before returning.
            unsafe {
                kza_host_ui_picture(picture.number, rgba.as_ptr(), picture.width, picture.height)
            }
        }
    });
    // SAFETY: the page writes at most `input.len()` bytes.
    let written = unsafe { kza_host_ui_frame(wait, input.as_mut_ptr(), input.len()) };
    String::from_utf8_lossy(&input[..written.min(input.len())]).into_owned()
}

fn ui_close(number: usize) {
    // SAFETY: a plain call into the page.
    unsafe { kza_host_ui_close(number) }
}

fn ui_act(number: usize, words: &str) {
    // SAFETY: the page reads the words before returning.
    unsafe { kza_host_ui_act(number, words.as_ptr(), words.len()) }
}

const OUTPUT: u32 = 0;
const ERRORS: u32 = 1;

fn send(stream: u32, bytes: &[u8]) {
    if !bytes.is_empty() {
        // SAFETY: the page copies the bytes out before returning.
        unsafe { kza_host_write(stream, bytes.as_ptr(), bytes.len()) }
    }
}

/// Sends the program's output to the page a line at a time, while the program runs.
struct PageOutput {
    pending: Vec<u8>,
}

impl Write for PageOutput {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.pending.extend_from_slice(data);
        if let Some(end) = self.pending.iter().rposition(|&b| b == b'\n') {
            let rest = self.pending.split_off(end + 1);
            send(OUTPUT, &self.pending);
            self.pending = rest;
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        send(OUTPUT, &self.pending);
        self.pending.clear();
        Ok(())
    }
}

fn setup() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        stdlib::set_host(Host {
            // SAFETY: plain calls into the page.
            now_millis: || unsafe { kza_host_now() as i64 },
            sleep_millis: |ms| unsafe { kza_host_sleep(ms as f64) },
        });
        session::set_window_host(WindowHost {
            open: ui_open,
            frame: ui_frame,
            close: ui_close,
            act: ui_act,
        });
        kza::net::set_host(kza::net::NetHost { request: http });
        kza::dialogs::set_dialog_host(kza::dialogs::DialogHost { ask: dialog });
        kza::clipboard::set_clipboard_host(kza::clipboard::ClipboardHost {
            write: clipboard_write,
        });
        kza::media::set_media_host(kza::media::MediaHost {
            cameras: media_cameras,
            camera_on: media_camera_on,
            camera_off: media_camera_off,
            camera_frame: media_camera_frame,
            mic_on: media_mic_on,
            mic_take: media_mic_take,
            mic_off: media_mic_off,
            play: media_play,
            stop: media_stop,
        });
        kza::system::set_system_host(kza::system::SystemHost {
            fact: system_fact,
            open: system_open,
        });
        kza::files::set_file_host(kza::files::FileHost {
            load: files_load,
            save: files_save,
        });
        // A bug in the interpreter: say so, rather than fail without a word.
        std::panic::set_hook(Box::new(|info| {
            send(
                ERRORS,
                format!("\nІшкі қате (KZA-ның өз қатесі): {info}\n").as_bytes(),
            );
        }));
    });
}

/// Reports errors as `kzrunb run` prints them, without colours (an error in a library such
/// as `@терезе` shows that library's line).
fn report(errors: &[KzaError], sources: &kza::Sources) {
    let mut text = String::new();
    for (i, error) in errors.iter().enumerate() {
        if i > 0 {
            text.push('\n');
        }
        text.push_str(&sources.render(error, false));
    }
    if errors.len() > 1 {
        text.push_str(&format!("\n{} қате табылды\n", errors.len()));
    }
    send(ERRORS, text.as_bytes());
}

/// Runs a program: 0 when it ran to the end, 1 after an error.
fn run(source: &str, mut input: &[u8]) -> u32 {
    // `жүкте "@терезе";` works here too: the libraries are built in, no files are read.
    let (sources, compiled) = kza::compile_program("main.kza", source);
    let compiled = match compiled {
        Ok(compiled) => compiled,
        Err(errors) => {
            report(&errors, &sources);
            return 1;
        }
    };
    let mut out = PageOutput {
        pending: Vec::new(),
    };
    let result =
        kza::interpreter::Interpreter::with_input(&mut out, &mut input).run(&compiled.program);
    let _ = out.flush();
    match result {
        Ok(()) => 0,
        Err(error) => {
            report(&[error], &sources);
            1
        }
    }
}

/// Memory for `len` bytes that the page fills in.
#[no_mangle]
pub extern "C" fn kza_alloc(len: usize) -> *mut u8 {
    let mut buffer = Vec::<u8>::with_capacity(len.max(1));
    let ptr = buffer.as_mut_ptr();
    std::mem::forget(buffer);
    ptr
}

/// Gives back memory from `kza_alloc`.
///
/// # Safety
/// `ptr` and `len` must come from one call of `kza_alloc`.
#[no_mangle]
pub unsafe extern "C" fn kza_free(ptr: *mut u8, len: usize) {
    drop(Vec::from_raw_parts(ptr, 0, len.max(1)));
}

/// Runs the program `source` (UTF-8) with `input` as the lines `оқы` reads.
///
/// # Safety
/// The pointers must point to that many bytes (from `kza_alloc`).
#[no_mangle]
pub unsafe extern "C" fn kza_run(
    source: *const u8,
    source_len: usize,
    input: *const u8,
    input_len: usize,
) -> u32 {
    setup();
    let source = String::from_utf8_lossy(slice::from_raw_parts(source, source_len)).into_owned();
    let input = slice::from_raw_parts(input, input_len);
    run(&source, input)
}

#[no_mangle]
pub extern "C" fn kza_version_ptr() -> *const u8 {
    kza::VERSION.as_ptr()
}

#[no_mangle]
pub extern "C" fn kza_version_len() -> usize {
    kza::VERSION.len()
}
