//! KZA in a web browser: the interpreter compiled to WebAssembly, for the playground page in
//! `web/`. No dependencies and no generated glue code: the page calls these functions itself.
//!
//! The page provides, in the import module `env`:
//! - `kza_host_write(stream, ptr, len)`: text the program prints (`stream` 0) or an error
//!   report (`stream` 1), UTF-8;
//! - `kza_host_now() -> f64`: milliseconds since 1970 (for `уақыт` and random numbers);
//! - `kza_host_sleep(ms: f64)`: `күт`;
//! - `kza_host_ui_open(width, height, title_ptr, title_len) -> f64`: `терезе(...)` — the
//!   canvas's pixels per point, or 0 when there is no canvas;
//! - `kza_host_ui_frame(rgba_ptr, width, height, wait, out_ptr, out_len) -> usize`: show the
//!   picture (RGBA, top row first), then write the next frame's input into `out` (events in
//!   the headless script's words, one per line, see `kza::ui::session::parse_event`) and
//!   return its length; `wait`: wait until there is some (`оқиға_күт`);
//! - `kza_host_ui_close()`: the program closed its window.
//!
//! It calls `kza_alloc` / `kza_free` to pass text in, then `kza_run`.

use std::cell::RefCell;
use std::io::{self, Write};
use std::slice;
use std::sync::Once;

use kza::stdlib::{self, Host};
use kza::ui::session::{self, WindowHost};
use kza::KzaError;

#[link(wasm_import_module = "env")]
extern "C" {
    fn kza_host_write(stream: u32, ptr: *const u8, len: usize);
    fn kza_host_now() -> f64;
    fn kza_host_sleep(ms: f64);
    fn kza_host_ui_open(width: f64, height: f64, title: *const u8, title_len: usize) -> f64;
    fn kza_host_ui_frame(
        rgba: *const u8,
        width: usize,
        height: usize,
        wait: u32,
        out: *mut u8,
        out_len: usize,
    ) -> usize;
    fn kza_host_ui_close();
}

fn ui_open(width: f64, height: f64, title: &str) -> Option<f64> {
    // SAFETY: the page reads the title before returning.
    let scale = unsafe { kza_host_ui_open(width, height, title.as_ptr(), title.len()) };
    (scale > 0.0).then_some(scale)
}

fn ui_frame(pixels: &[u32], width: usize, height: usize, wait: bool) -> String {
    thread_local! {
        static RGBA: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    }
    let mut input = vec![0u8; 16 * 1024];
    let written = RGBA.with(|rgba| {
        let mut rgba = rgba.borrow_mut();
        rgba.clear();
        rgba.extend(
            pixels
                .iter()
                .flat_map(|&p| [(p >> 16) as u8, (p >> 8) as u8, p as u8, 255]),
        );
        // SAFETY: the page copies the picture and writes at most `input.len()` bytes.
        unsafe {
            kza_host_ui_frame(
                rgba.as_ptr(),
                width,
                height,
                u32::from(wait),
                input.as_mut_ptr(),
                input.len(),
            )
        }
    });
    String::from_utf8_lossy(&input[..written.min(input.len())]).into_owned()
}

fn ui_close() {
    // SAFETY: a plain call into the page.
    unsafe { kza_host_ui_close() }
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
