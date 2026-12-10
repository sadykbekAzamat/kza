//! The window's thread. macOS allows windows only on the main thread, while `kzrunb run` runs
//! the program on a thread of its own (for its large stack). So the main thread hosts the
//! window (on Windows and Linux too, the same way): the program asks it over a channel to open
//! the window, show each frame and give back the input, waiting meanwhile. `kzrunb` calls
//! [`install`] before it starts the program and [`serve`] instead of joining the program's
//! thread.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, OnceLock};
use std::thread::JoinHandle;

use super::session::{Action, Event};

/// A window of this system: Cocoa on macOS, Win32 on Windows, X11 on Linux and other Unix
/// systems (on macOS too with `KZA_UI_X11=1`).
#[cfg(any(unix, windows))]
enum Window {
    #[cfg(target_os = "macos")]
    Mac(super::macos::Window),
    #[cfg(windows)]
    Win(super::windows::Window),
    #[cfg(unix)]
    X11(super::x11::Window),
}

#[cfg(any(unix, windows))]
macro_rules! each {
    ($window:expr, $w:ident => $e:expr) => {
        match $window {
            #[cfg(target_os = "macos")]
            Window::Mac($w) => $e,
            #[cfg(windows)]
            Window::Win($w) => $e,
            #[cfg(unix)]
            Window::X11($w) => $e,
        }
    };
}

#[cfg(any(unix, windows))]
impl Window {
    fn open(
        width: f64,
        height: f64,
        title: &str,
        focus: bool,
        frameless: bool,
        owner: Option<&Window>,
    ) -> Option<Window> {
        #[cfg(unix)]
        if super::x11::wanted() {
            let owner = owner.and_then(|o| match o {
                Window::X11(w) => Some(w.id()),
                #[allow(unreachable_patterns)]
                _ => None,
            });
            return super::x11::Window::open(width, height, title, focus, frameless, owner)
                .map(Window::X11);
        }
        #[cfg(target_os = "macos")]
        return super::macos::Window::open(width, height, title, focus, frameless).map(Window::Mac);
        #[cfg(windows)]
        {
            let owner = owner.map(|o| match o {
                Window::Win(w) => w,
            });
            return super::windows::Window::open(width, height, title, focus, frameless, owner)
                .map(Window::Win);
        }
        #[allow(unreachable_code)]
        None
    }

    fn size(&self) -> (f64, f64, f64) {
        each!(self, w => (w.width, w.height, w.scale))
    }

    fn present(&mut self, pixels: *const u32, width: usize, height: usize) {
        each!(self, w => w.present(pixels, width, height))
    }

    fn close(&mut self) {
        each!(self, w => w.close())
    }

    fn act(&mut self, action: Action) {
        each!(self, w => w.act(action))
    }

    fn is_visible(&self) -> bool {
        each!(self, w => w.is_visible())
    }

    /// Keeps `self` above `owner` (and, on macOS, moves it with it).
    fn attach_to(&self, owner: &Window) {
        #[cfg(target_os = "macos")]
        if let (Window::Mac(w), Window::Mac(o)) = (self, owner) {
            w.attach_to(o);
        }
        let _ = owner;
    }
}

/// The input of all windows, each event with its window's number (see `macos::pump`); the
/// systems with one window pump it alone.
#[cfg(any(unix, windows))]
fn pump_all(windows: &mut [(usize, Window)], wait: bool, seconds: f64) -> Vec<(usize, Event)> {
    #[cfg(windows)]
    {
        let mut wins: Vec<(usize, &mut super::windows::Window)> = windows
            .iter_mut()
            .map(|(n, w)| match w {
                Window::Win(w) => (*n, w),
            })
            .collect();
        super::windows::pump(&mut wins, wait, seconds)
    }
    #[cfg(unix)]
    {
        #[cfg(target_os = "macos")]
        if windows.iter().all(|(_, w)| matches!(w, Window::Mac(_))) {
            let mut macs: Vec<(usize, &mut super::macos::Window)> = windows
                .iter_mut()
                .filter_map(|(n, w)| match w {
                    Window::Mac(m) => Some((*n, m)),
                    _ => None,
                })
                .collect();
            return super::macos::pump(&mut macs, wait, seconds);
        }
        let mut x11: Vec<(usize, &mut super::x11::Window)> = windows
            .iter_mut()
            .filter_map(|(n, w)| match w {
                Window::X11(x) => Some((*n, x)),
                #[allow(unreachable_patterns)]
                _ => None,
            })
            .collect();
        super::x11::pump(&mut x11, wait, seconds)
    }
}

/// The pixels of the program's picture. The program waits until the host has shown them, so
/// the host may read them meanwhile.
pub struct Pixels(pub *const u32);
// SAFETY: the program's thread is blocked on the reply while the host reads the pixels.
unsafe impl Send for Pixels {}

/// One window's picture in a frame.
pub struct Picture {
    /// The window's number (from 1).
    pub number: usize,
    pub pixels: Pixels,
    pub width: usize,
    pub height: usize,
}

/// What the program asks of the host. Windows go by their numbers (0.10: several); the
/// systems open one so far (30.3–30.4 bring more).
pub enum Request {
    /// Open window `number`: the reply is its size and scale, or `None` if none can be opened.
    Open {
        number: usize,
        /// The window it belongs to (0: none).
        owner: usize,
        width: f64,
        height: f64,
        title: String,
        focus: bool,
        /// `терезе_жақтаусыз()`: no title bar of the system's.
        frameless: bool,
        reply: Sender<Option<(f64, f64, f64)>>,
    },
    /// `терезе_атауы`, `терезе_кішірейт`, … for a window (no answer).
    Act(usize, Action),
    /// A file dialog (`dialogs::ask`), shown on this thread; its answer.
    Dialog(crate::dialogs::Dialog, Sender<Result<String, String>>),
    /// Read the clipboard (`None`) or write the text (`clipboard`), on this thread.
    Clipboard(Option<String>, Sender<Result<String, String>>),
    /// Show the open windows' pictures, then the input of the next frame, each event with its
    /// window's number (`wait`: until there is some, at most that many seconds —
    /// `f64::INFINITY` for no limit; `None`: a sixtieth of a second).
    Frame {
        pictures: Vec<Picture>,
        wait: Option<f64>,
        reply: Sender<Vec<(usize, Event)>>,
    },
    /// The program closed a window (`терезе_жап`, `KZA_UI_FRAMES`).
    Close(usize),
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
    #[cfg(any(unix, windows))]
    {
        // The open windows by their numbers.
        let mut windows: Vec<(usize, Window)> = Vec::new();
        let find =
            |windows: &[(usize, Window)], n: usize| windows.iter().position(|(k, _)| *k == n);
        while let Ok(request) = requests.recv() {
            match request {
                Request::Open {
                    number,
                    owner,
                    width,
                    height,
                    title,
                    focus,
                    frameless,
                    reply,
                } => {
                    let owner = find(&windows, owner);
                    let window = Window::open(
                        width,
                        height,
                        &title,
                        focus,
                        frameless,
                        owner.map(|i| &windows[i].1),
                    );
                    let size = window.as_ref().map(Window::size);
                    if let Some(w) = window {
                        if let Some(i) = owner {
                            w.attach_to(&windows[i].1);
                        }
                        windows.push((number, w));
                    }
                    let _ = reply.send(size);
                }
                Request::Frame {
                    pictures,
                    wait,
                    reply,
                } => {
                    for picture in &pictures {
                        if let Some(i) = find(&windows, picture.number) {
                            windows[i]
                                .1
                                .present(picture.pixels.0, picture.width, picture.height);
                        }
                    }
                    let events = match wait {
                        None => pump_all(&mut windows, false, 1.0 / 60.0),
                        Some(seconds) => pump_all(&mut windows, true, seconds),
                    };
                    // Windows the user closed go.
                    for (n, e) in &events {
                        if *e == Event::Close {
                            if let Some(i) = find(&windows, *n) {
                                windows.remove(i).1.close();
                            }
                        }
                    }
                    let _ = reply.send(events);
                }
                Request::Close(number) => {
                    if let Some(i) = find(&windows, number) {
                        windows.remove(i).1.close();
                    }
                }
                Request::Act(number, action) => {
                    if let Some(i) = find(&windows, number) {
                        windows[i].1.act(action);
                    }
                }
                Request::Dialog(dialog, reply) => {
                    let _ = reply.send(crate::dialogs::show(&dialog));
                }
                Request::Clipboard(text, reply) => {
                    let _ = reply.send(crate::clipboard::here(text.as_deref()));
                }
                Request::Done => break,
            }
        }
        let result = program.join();
        let test_window = std::env::var_os("KZA_UI_FRAMES").is_some_and(|v| !v.is_empty());
        // The windows stay until the user closes them.
        if result.as_ref().is_ok_and(&ended_well) && !test_window {
            while !windows.is_empty() {
                for (n, e) in pump_all(&mut windows, true, f64::INFINITY) {
                    if e == Event::Close {
                        if let Some(i) = find(&windows, n) {
                            windows.remove(i).1.close();
                        }
                    }
                }
                windows.retain(|(_, w)| w.is_visible());
            }
        }
        for (_, mut w) in windows {
            w.close();
        }
        result
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (&requests, &ended_well);
        program.join()
    }
}
