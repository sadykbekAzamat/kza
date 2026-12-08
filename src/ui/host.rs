//! The window's thread. macOS allows windows only on the main thread, while `kzrunb run` runs
//! the program on a thread of its own (for its large stack). So the main thread hosts the
//! window (on Windows too, the same way): the program asks it over a channel to open the window, show each frame and give
//! back the input, waiting meanwhile. `kzrunb` calls [`install`] before it starts the program
//! and [`serve`] instead of joining the program's thread.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, OnceLock};
use std::thread::JoinHandle;

use super::session::Event;

#[cfg(target_os = "macos")]
use super::macos as platform;
#[cfg(windows)]
use super::windows as platform;

/// The pixels of the program's picture. The program waits until the host has shown them, so
/// the host may read them meanwhile.
pub struct Pixels(pub *const u32);
// SAFETY: the program's thread is blocked on the reply while the host reads the pixels.
unsafe impl Send for Pixels {}

pub enum Request {
    /// Open the window: the reply is its size and scale, or `None` if none can be opened.
    Open {
        width: f64,
        height: f64,
        title: String,
        focus: bool,
        reply: Sender<Option<(f64, f64, f64)>>,
    },
    /// Show the picture, then the input of the next frame (`wait`: until there is some).
    Frame {
        pixels: Pixels,
        width: usize,
        height: usize,
        wait: bool,
        reply: Sender<Vec<Event>>,
    },
    /// The program closed the window (`терезе_жап`, `KZA_UI_FRAMES`).
    Close,
    /// The program has ended.
    Done,
}

static HOST: OnceLock<Mutex<Option<Sender<Request>>>> = OnceLock::new();

/// The channel to the window's thread, when `kzrunb run` has one.
pub(crate) fn sender() -> Option<Sender<Request>> {
    HOST.get()?.lock().ok()?.clone()
}

/// Makes the calling (main) thread the window's host; returns what [`serve`] reads.
pub fn install() -> Receiver<Request> {
    let (tx, rx) = channel();
    *HOST.get_or_init(|| Mutex::new(None)).lock().unwrap() = Some(tx);
    rx
}

/// Tells the host that the program has ended, when dropped (a panic too).
pub struct DoneGuard;

impl Drop for DoneGuard {
    fn drop(&mut self) {
        if let Some(tx) = sender() {
            let _ = tx.send(Request::Done);
        }
    }
}

/// Hosts the program's window until the program ends, then returns its thread's result.
/// The program's thread must hold a [`DoneGuard`]. When the program ended well with its
/// window open, the window stays until the user closes it (a test window, `KZA_UI_FRAMES`,
/// does not).
pub fn serve<T>(
    requests: Receiver<Request>,
    program: JoinHandle<T>,
    ended_well: impl Fn(&T) -> bool,
) -> std::thread::Result<T> {
    #[cfg(any(target_os = "macos", windows))]
    {
        let mut window: Option<platform::Window> = None;
        let mut open = false;
        while let Ok(request) = requests.recv() {
            match request {
                Request::Open {
                    width,
                    height,
                    title,
                    focus,
                    reply,
                } => {
                    window = platform::Window::open(width, height, &title, focus);
                    open = window.is_some();
                    let _ = reply.send(window.as_ref().map(|w| (w.width, w.height, w.scale)));
                }
                Request::Frame {
                    pixels,
                    width,
                    height,
                    wait,
                    reply,
                } => {
                    let mut events = Vec::new();
                    if let Some(w) = window.as_mut().filter(|_| open) {
                        w.present(pixels.0, width, height);
                        events = w.pump(wait, 1.0 / 60.0);
                        if events.contains(&Event::Close) {
                            w.close();
                            open = false;
                        }
                    }
                    let _ = reply.send(events);
                }
                Request::Close => {
                    if let Some(w) = window.as_ref().filter(|_| open) {
                        w.close();
                    }
                    open = false;
                }
                Request::Done => break,
            }
        }
        let result = program.join();
        let test_window = std::env::var_os("KZA_UI_FRAMES").is_some_and(|v| !v.is_empty());
        if let (Some(w), Ok(value)) = (window.as_mut(), result.as_ref()) {
            if open && !test_window && ended_well(value) {
                while !w.pump(true, 0.0).contains(&Event::Close) && w.is_visible() {}
            }
            w.close();
        }
        result
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = (&requests, &ended_well);
        program.join()
    }
}
