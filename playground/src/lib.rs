//! KZA in a web browser: the interpreter compiled to WebAssembly, for the playground page in
//! `web/`. No dependencies and no generated glue code: the page calls these functions itself.
//!
//! The page provides, in the import module `env`:
//! - `kza_host_write(stream, ptr, len)`: text the program prints (`stream` 0) or an error
//!   report (`stream` 1), UTF-8;
//! - `kza_host_now() -> f64`: milliseconds since 1970 (for `уақыт` and random numbers);
//! - `kza_host_sleep(ms: f64)`: `күт`.
//!
//! It calls `kza_alloc` / `kza_free` to pass text in, then `kza_run`.

use std::io::{self, Write};
use std::slice;
use std::sync::Once;

use kza::stdlib::{self, Host};
use kza::KzaError;

#[link(wasm_import_module = "env")]
extern "C" {
    fn kza_host_write(stream: u32, ptr: *const u8, len: usize);
    fn kza_host_now() -> f64;
    fn kza_host_sleep(ms: f64);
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
        // A bug in the interpreter: say so, rather than fail without a word.
        std::panic::set_hook(Box::new(|info| {
            send(
                ERRORS,
                format!("\nІшкі қате (KZA-ның өз қатесі): {info}\n").as_bytes(),
            );
        }));
    });
}

/// Reports errors as `kzrunb run` prints them, without colours.
fn report(errors: &[KzaError], source: &str) {
    let mut text = String::new();
    for (i, error) in errors.iter().enumerate() {
        if i > 0 {
            text.push('\n');
        }
        text.push_str(&error.render(source, "main.kza", false));
    }
    if errors.len() > 1 {
        text.push_str(&format!("\n{} қате табылды\n", errors.len()));
    }
    send(ERRORS, text.as_bytes());
}

/// Runs a program: 0 when it ran to the end, 1 after an error.
fn run(source: &str, mut input: &[u8]) -> u32 {
    let compiled = match kza::compile(source) {
        Ok(compiled) => compiled,
        Err(errors) => {
            report(&errors, source);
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
            report(&[error], source);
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
