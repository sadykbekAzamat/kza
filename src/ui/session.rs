//! A program's window: its picture, the input of the current frame, and where frames go.
//! The interpreter calls this for `терезе`, `кадр`, `тінтуір_х` and the other built-ins;
//! `runtime/kza_ui.c` does the same in native programs (the error messages below are shared
//! with it through the C generator).
//!
//! Where frames go:
//! - `KZA_UI_HEADLESS=<file>`: nowhere — an invisible window; the file is a script of input
//!   by frame number (see [`Script`]). For tests.
//! - otherwise a real window (macOS and Windows; added in 21.5/21.6) — until then an error.
//!
//! Also: `KZA_UI_TRACE=1` prints `кадр <n> <hash>` to standard error after each frame,
//! `KZA_UI_DUMP=<dir>` writes frames as `frame-<n>.ppm`, `KZA_UI_FRAMES=<n>` closes the window
//! after `n` frames, `KZA_UI_SCALE=<s>` sets the headless window's pixels per point.

use std::collections::HashSet;
use std::io::Write;

use super::render::{self, Canvas, Color};

pub const NO_WINDOW: &str = "алдымен терезе ашыңыз: терезе(ені, биіктігі, атауы)";
pub const WINDOW_TWICE: &str =
    "терезе бір-ақ рет ашылады (тағы бір терезе: терезе_аш(ені, биіктігі, атауы))";
/// After a window's number (0.10).
pub const NO_SUCH_WINDOW: &str = " нөмірлі терезе жоқ";
pub const BAD_SIZE: &str = "терезенің ені мен биіктігі 1-ден 8192-ге дейін болуы керек";
/// After `"<text>`.
pub const BAD_COLOR: &str = "\" — түс емес: #rrggbb, #rrggbbaa немесе қара, ақ, сұр, қызыл, \
қызғылт сары, сары, жасыл, көгілдір, көк, күлгін, қызғылт, қоңыр, мөлдір";
/// After `"<name>`.
pub const BAD_KEY: &str = "\" — белгісіз перне: сол, оң, жоғары, төмен, бос орын, енгізу, шығу, \
өшіру, жою, басы, соңы, бет жоғары, бет төмен, tab, shift, ctrl, пәрмен, a–z, 0–9";
/// `оқиға_күт(мс)` with `мс` below 0 (0.10).
pub const BAD_WAIT: &str = "оқиға_күт: күту уақыты 0-ден кем болмауы керек";
pub const NO_BACKEND: &str =
    "бұл жүйеде терезе әлі ашылмайды (сынақ үшін: KZA_UI_HEADLESS=<сценарий файлы>)";
/// After `KZA_UI_HEADLESS <file>:<line>: `.
pub const BAD_SCRIPT: &str = "сценарийдің бұл жолы түсініксіз";
pub const NO_SCRIPT: &str = "KZA_UI_HEADLESS: сценарий файлы оқылмады";
pub const FRAMELESS_LATE: &str =
    "терезе_жақтаусыз() терезе ашылмай тұрып шақырылады: терезе(...) алдында";

/// What a program asks of its window besides pictures (`терезе_атауы`, `терезе_кішірейт`, …).
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Title(String),
    Minimize,
    /// Maximize, or restore a maximized window.
    Maximize,
    /// Move the window with the mouse (its left button is down): the system takes it.
    Drag,
    /// A dark frame and title bar (the system's part of the window).
    Dark(bool),
}

impl Action {
    /// How `KZA_UI_TRACE` prints it after `терезе ` (and how the page gets it).
    pub fn words(&self) -> String {
        match self {
            Action::Title(title) => format!("атауы {title}"),
            Action::Minimize => "кішірейт".into(),
            Action::Maximize => "үлкейт".into(),
            Action::Drag => "сүйре".into(),
            Action::Dark(dark) => format!(
                "қараңғы {}",
                if *dark {
                    "ақиқат"
                } else {
                    "жалған"
                }
            ),
        }
    }
}

pub const MAX_SIZE: f64 = 8192.0;

/// Keys by their place on the keyboard: letters and digits by their Latin character, the
/// others by a code from 256.
pub type Key = u32;

pub const KEY_LEFT: Key = 256;
pub const KEY_RIGHT: Key = 257;
pub const KEY_UP: Key = 258;
pub const KEY_DOWN: Key = 259;
pub const KEY_SPACE: Key = 260;
pub const KEY_ENTER: Key = 261;
pub const KEY_ESCAPE: Key = 262;
pub const KEY_BACKSPACE: Key = 263;
pub const KEY_DELETE: Key = 264;
pub const KEY_TAB: Key = 265;
pub const KEY_SHIFT: Key = 266;
pub const KEY_CTRL: Key = 267;
pub const KEY_HOME: Key = 268;
pub const KEY_END: Key = 269;
pub const KEY_PAGE_UP: Key = 270;
pub const KEY_PAGE_DOWN: Key = 271;
/// ⌘ on macOS (and in the playground, the page's command key).
pub const KEY_CMD: Key = 272;
/// `"пәрмен"`: the key shortcuts are made with — ⌘ on macOS, Ctrl elsewhere.
pub const KEY_COMMAND: Key = if cfg!(any(target_os = "macos", target_family = "wasm")) {
    KEY_CMD
} else {
    KEY_CTRL
};

/// A key's name, in Kazakh or English.
pub fn key(name: &str) -> Option<Key> {
    Some(match name {
        "сол" | "left" => KEY_LEFT,
        "оң" | "right" => KEY_RIGHT,
        "жоғары" | "up" => KEY_UP,
        "төмен" | "down" => KEY_DOWN,
        "бос орын" | "space" => KEY_SPACE,
        "енгізу" | "enter" => KEY_ENTER,
        "шығу" | "escape" => KEY_ESCAPE,
        "өшіру" | "backspace" => KEY_BACKSPACE,
        "жою" | "delete" => KEY_DELETE,
        "tab" => KEY_TAB,
        "shift" => KEY_SHIFT,
        "ctrl" => KEY_CTRL,
        "пәрмен" | "cmd" => KEY_COMMAND,
        "басы" | "home" => KEY_HOME,
        "соңы" | "end" => KEY_END,
        "бет жоғары" | "pageup" => KEY_PAGE_UP,
        "бет төмен" | "pagedown" => KEY_PAGE_DOWN,
        _ => {
            let mut chars = name.chars();
            let c = chars.next()?;
            if chars.next().is_some() || !(c.is_ascii_lowercase() || c.is_ascii_digit()) {
                return None;
            }
            c as Key
        }
    })
}

/// How `кадр` and `оқиға_күт` wait for the next frame's input.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wait {
    /// `кадр()`: the next frame, a sixtieth of a second on.
    Frame,
    /// `оқиға_күт()`: until some input comes.
    Input,
    /// `оқиға_күт(мс)` (0.10): until some input comes, or that many milliseconds have gone by
    /// — what timers and clocks wait with.
    Upto(u64),
}

impl Wait {
    /// For the window hosts: `None` for a frame, else how long to wait at most, in seconds
    /// (`f64::INFINITY`: until input comes).
    pub fn seconds(self) -> Option<f64> {
        match self {
            Wait::Frame => None,
            Wait::Input => Some(f64::INFINITY),
            Wait::Upto(ms) => Some(ms as f64 / 1000.0),
        }
    }
}

/// The input as of the last frame.
#[derive(Default, Clone)]
pub struct Input {
    pub mouse_x: f64,
    pub mouse_y: f64,
    pub mouse_down: bool,
    pub mouse_pressed: bool,
    pub mouse_released: bool,
    /// The right button went down during the last frame (a context menu).
    pub right_pressed: bool,
    pub scroll: f64,
    pub keys_down: HashSet<Key>,
    pub keys_pressed: HashSet<Key>,
    /// Keys pressed and let go within one frame (`перне` in a script): up again next frame.
    keys_tapped: HashSet<Key>,
    pub text: String,
}

impl Input {
    /// A new frame: what happened "during the last frame" starts over.
    fn next_frame(&mut self) {
        self.mouse_pressed = false;
        self.mouse_released = false;
        self.right_pressed = false;
        self.scroll = 0.0;
        self.keys_pressed.clear();
        for k in self.keys_tapped.drain() {
            self.keys_down.remove(&k);
        }
        self.text.clear();
    }
}

/// One line of a headless script.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Mouse(f64, f64),
    Press,
    Release,
    /// The right button goes down.
    RightPress,
    Scroll(f64),
    Text(String),
    /// Pressed and let go within the frame.
    Tap(Key),
    KeyDown(Key),
    KeyUp(Key),
    Close,
    /// A real window's new size in points and pixels per point.
    Resize(f64, f64, f64),
    /// Another program put text on the clipboard (0.9): `буфер <мәтін>`, `\n` a line break.
    Clipboard(String),
}

/// A headless window's input: `<frame> <event>` per line, frames counted from 1 (the first
/// `кадр()` or `оқиға_күт()`). `#` starts a comment. Events:
///
/// ```text
/// 3 тінтуір 120 40        the mouse moves to (120, 40)
/// 3 басу / 4 жіберу       the left button goes down / up
/// 3 оң_басу               the right button goes down
/// 5 айналдыру -2.5        the wheel turns
/// 6 мәтін Сәлем әлем      text is typed (the rest of the line)
/// 6 таңба 32              a character is typed, by its code (here a space)
/// 7 перне енгізу          a key is pressed and let go
/// 8 перне_басу сол        a key goes down … 9 перне_жіберу сол   … and up
/// 20 жабу                 the user closes the window
/// 9 буфер бір\nекі        another program copies text (`\n` a line break, `\\` a `\`,
///                         `\#` a `#`)
/// ```
///
/// After the script's last frame the windows close by themselves, so that every program ends.
///
/// Several windows (0.10): `3 @2 басу` — an event for window 2; without `@` it is window 1's.
#[derive(Default, Debug)]
pub struct Script {
    /// `(frame, window, event)` in the order written; windows from 1.
    pub events: Vec<(u64, usize, Event)>,
}

impl Script {
    /// Reads a script; `Err(line number)` for a line it does not understand.
    pub fn parse(text: &str) -> Result<Script, usize> {
        let mut events = Vec::new();
        for (n, raw) in text.lines().enumerate() {
            let line = without_comment(raw).trim();
            if line.is_empty() {
                continue;
            }
            let bad = || n + 1;
            let (frame, rest) = line.split_once(' ').ok_or_else(bad)?;
            let frame: u64 = frame.parse().map_err(|_| bad())?;
            let mut rest = rest.trim_start();
            let mut window = 1;
            if let Some(after) = rest.strip_prefix('@') {
                let (number, tail) = after.split_once(' ').unwrap_or((after, ""));
                window = number
                    .parse::<usize>()
                    .ok()
                    .filter(|&w| w >= 1)
                    .ok_or_else(bad)?;
                rest = tail.trim_start();
            }
            let (word, arg) = rest.split_once(' ').unwrap_or((rest, ""));
            let number = |s: &str| s.trim().parse::<f64>().ok().filter(|v| v.is_finite());
            let event = match word {
                "тінтуір" => {
                    let mut parts = arg.split_whitespace();
                    let (x, y) = (parts.next().and_then(number), parts.next().and_then(number));
                    match (x, y, parts.next()) {
                        (Some(x), Some(y), None) => Event::Mouse(x, y),
                        _ => return Err(bad()),
                    }
                }
                "басу" if arg.is_empty() => Event::Press,
                "жіберу" if arg.is_empty() => Event::Release,
                "оң_басу" if arg.is_empty() => Event::RightPress,
                "айналдыру" => Event::Scroll(number(arg).ok_or_else(bad)?),
                "мәтін" => Event::Text(arg.to_string()),
                // A character by its code (a space, `#`): what a page types.
                "таңба" => Event::Text(
                    arg.trim()
                        .parse::<u32>()
                        .ok()
                        .and_then(char::from_u32)
                        .filter(|c| *c >= ' ' && *c != '\u{7f}')
                        .ok_or_else(bad)?
                        .to_string(),
                ),
                "перне" => Event::Tap(key(arg.trim()).ok_or_else(bad)?),
                "перне_басу" => Event::KeyDown(key(arg.trim()).ok_or_else(bad)?),
                "перне_жіберу" => Event::KeyUp(key(arg.trim()).ok_or_else(bad)?),
                "жабу" if arg.is_empty() => Event::Close,
                "буфер" => Event::Clipboard(crate::clipboard::unescape(arg)),
                _ => return Err(bad()),
            };
            events.push((frame, window, event));
        }
        Ok(Script { events })
    }

    fn last_frame(&self) -> u64 {
        self.events.iter().map(|e| e.0).max().unwrap_or(0)
    }
}

/// A window's picture for [`WindowHost::frame`]: `width × height` pixels (`0xFFRRGGBB`).
pub struct PagePicture<'a> {
    pub number: usize,
    pub pixels: &'a [u32],
    pub width: usize,
    pub height: usize,
}

/// Windows that something other than `kzrunb` shows: the playground page's canvases (0.10: a
/// canvas for each window). Set once, before the program runs (see [`set_window_host`]).
#[derive(Clone, Copy)]
pub struct WindowHost {
    /// Opens window `number` (`owner`: the window it belongs to, 0 for none): its pixels per
    /// point, or `None` when there is nowhere to show it.
    pub open: fn(number: usize, owner: usize, width: f64, height: f64, title: &str) -> Option<f64>,
    /// Shows the open windows' pictures, then gives the next frame's input as events in the
    /// script's words, one per line, without frame numbers, `@k ` before an event of window
    /// `k` other than 1 (see [`parse_window_event`]). `wait` says how long to wait for it
    /// ([`Wait`]).
    pub frame: fn(pictures: &[PagePicture], wait: Wait) -> String,
    /// The program closed window `number`.
    pub close: fn(number: usize),
    /// The program asks something of window `number` ([`Action::words`]).
    pub act: fn(number: usize, words: &str),
}

static WINDOW_HOST: std::sync::OnceLock<WindowHost> = std::sync::OnceLock::new();

/// The program's frames so far (`кадр()`, `оқиға_күт`): a stand-in camera's frame number
/// grows with them (0.10, docs/MEDIA.md).
static FRAMES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The program's frames so far; 0 without a window.
pub fn frames() -> u64 {
    FRAMES.load(std::sync::atomic::Ordering::Relaxed)
}

/// Where windows go when this is not `kzrunb` (the playground). The first call counts.
pub fn set_window_host(host: WindowHost) {
    let _ = WINDOW_HOST.set(host);
}

/// A script's line without its comment: from the first `#` that is not `\#` (text another
/// program copied may have a `#`: `буфер a\#b`).
fn without_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let at = (0..bytes.len()).find(|&i| bytes[i] == b'#' && (i == 0 || bytes[i - 1] != b'\\'));
    &line[..at.unwrap_or(line.len())]
}

/// One event in the script's words, without its frame number: `тінтуір 12 30`, `басу`, `мәтін
/// Сәлем`, `перне_басу сол`, `жабу`, …
pub fn parse_event(line: &str) -> Option<Event> {
    parse_window_event(line).map(|e| e.1)
}

/// An event of the page's input with its window: `@2 басу` is window 2's, `басу` window 1's.
pub fn parse_window_event(line: &str) -> Option<(usize, Event)> {
    Script::parse(&format!("1 {line}"))
        .ok()?
        .events
        .pop()
        .map(|e| (e.1, e.2))
}

/// Where frames go.
enum Backend {
    Headless(Script),
    /// The page's canvas (`WindowHost`).
    Page(WindowHost),
    /// A window on the screen, hosted by `kzrunb`'s main thread (`ui::host`).
    #[allow(dead_code)] // macOS and Windows open one so far
    Window(std::sync::mpsc::Sender<super::host::Request>),
}

/// One of the program's windows: its picture, size and input.
struct Window {
    canvas: Canvas,
    width: f64,
    height: f64,
    open: bool,
    input: Input,
    /// `терезе_сүйре()`: the system's move took the mouse's release; the next frame has it.
    release_after_drag: bool,
    /// The window it belongs to (`терезе_аш(…, иесі)`), 0 for none: it closes with it.
    owner: usize,
}

impl Window {
    fn new(width: f64, height: f64, scale: f64, owner: usize) -> Window {
        Window {
            canvas: Canvas::new(width, height, scale),
            width,
            height,
            open: true,
            input: Input::default(),
            release_after_drag: false,
            owner,
        }
    }
}

/// A program's windows (0.10: several). Drawing and input go to the selected one
/// (`терезені_таңда`); `кадр()` and `оқиға_күт()` show them all and read the input of all.
pub struct Session {
    /// Window `n` is `windows[n - 1]`: numbers are never reused.
    windows: Vec<Window>,
    /// The selected window, from 1.
    current: usize,
    /// The window with the keyboard (`белсенді_терезе`): the last one opened or pressed in.
    focused: usize,
    /// Frames shown so far (all windows show each one).
    frame: u64,
    backend: Backend,
    /// Pixels per point of a headless window.
    scale: f64,
    trace: bool,
    dump: Option<std::path::PathBuf>,
    frame_limit: Option<u64>,
}

/// Run-time errors of the drawing built-ins: the message; the caller adds the place.
pub type UiResult<T> = Result<T, String>;

pub fn color(text: &str) -> UiResult<Color> {
    render::parse_color(text).ok_or_else(|| format!("\"{text}{BAD_COLOR}"))
}

pub fn key_named(name: &str) -> UiResult<Key> {
    key(name).ok_or_else(|| format!("\"{name}{BAD_KEY}"))
}

/// `түс(қызыл, жасыл, көк[, мөлдірлік])`: numbers 0–255 (others are clamped) → `"#rrggbb"`
/// or `"#rrggbbaa"`.
pub fn color_text(r: i64, g: i64, b: i64, a: Option<i64>) -> String {
    let c = |v: i64| v.clamp(0, 255);
    match a {
        None => format!("#{:02x}{:02x}{:02x}", c(r), c(g), c(b)),
        Some(a) => format!("#{:02x}{:02x}{:02x}{:02x}", c(r), c(g), c(b), c(a)),
    }
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

impl Session {
    /// `терезе(ені, биіктігі, атауы)` (and the first `терезе_аш`): window 1; `frameless` after
    /// `терезе_жақтаусыз()`.
    pub fn open(width: f64, height: f64, title: &str, frameless: bool) -> UiResult<Session> {
        check_size(width, height)?;
        let trace = env("KZA_UI_TRACE").is_some();
        if trace && frameless {
            eprintln!("терезе жақтаусыз");
        }
        let frame_limit: Option<u64> = env("KZA_UI_FRAMES").and_then(|n| n.parse().ok());
        let (width, height, scale, backend) = match env("KZA_UI_HEADLESS") {
            Some(path) => {
                let text = std::fs::read_to_string(&path).map_err(|_| NO_SCRIPT.to_string())?;
                let script = Script::parse(&text)
                    .map_err(|line| format!("KZA_UI_HEADLESS {path}:{line}: {BAD_SCRIPT}"))?;
                let scale = env("KZA_UI_SCALE")
                    .and_then(|s| s.parse::<f64>().ok())
                    .filter(|s| (0.5..=4.0).contains(s))
                    .unwrap_or(1.0);
                (width, height, scale, Backend::Headless(script))
            }
            None => real_window(width, height, title, frame_limit.is_none(), frameless)?,
        };
        Ok(Session {
            windows: vec![Window::new(width, height, scale, 0)],
            current: 1,
            focused: 1,
            frame: 0,
            backend,
            scale,
            trace,
            dump: env("KZA_UI_DUMP").map(Into::into),
            frame_limit,
        })
    }

    /// `терезе_аш(ені, биіктігі, атауы, иесі)` once a window is open: the new window's number.
    /// It takes the keyboard; the selection stays where it was.
    pub fn open_another(
        &mut self,
        width: f64,
        height: f64,
        title: &str,
        owner: i64,
    ) -> UiResult<i64> {
        check_size(width, height)?;
        let owner = match owner {
            0 => 0,
            n => self.number(n)?,
        };
        let n = self.windows.len() + 1;
        let (width, height, scale) = match &self.backend {
            Backend::Headless(_) => (width, height, self.scale),
            Backend::Page(host) => match (host.open)(n, owner, width, height, title) {
                Some(scale) if scale > 0.0 => (width, height, scale),
                _ => return Err(NO_BACKEND.into()),
            },
            Backend::Window(host) => {
                let (reply, answer) = std::sync::mpsc::channel();
                let request = super::host::Request::Open {
                    number: n,
                    owner,
                    width,
                    height,
                    title: title.to_string(),
                    focus: self.frame_limit.is_none(),
                    frameless: false,
                    reply,
                };
                match host
                    .send(request)
                    .ok()
                    .and_then(|_| answer.recv().ok())
                    .flatten()
                {
                    Some(size) => size,
                    None => return Err(NO_BACKEND.into()),
                }
            }
        };
        self.windows.push(Window::new(width, height, scale, owner));
        let n = self.windows.len();
        self.focused = n;
        if self.trace {
            eprintln!("терезе @{n} ашу {title}");
        }
        Ok(n as i64)
    }

    /// A window's number as the program gives it: an error when there is no such window.
    fn number(&self, n: i64) -> UiResult<usize> {
        if n >= 1 && (n as usize) <= self.windows.len() {
            Ok(n as usize)
        } else {
            Err(format!("{n}{NO_SUCH_WINDOW}"))
        }
    }

    /// `терезені_таңда(нөмір)`: where drawing and input go from now on.
    pub fn select(&mut self, n: i64) -> UiResult<()> {
        self.current = self.number(n)?;
        Ok(())
    }

    /// `таңдалған_терезе()`.
    pub fn current(&self) -> i64 {
        self.current as i64
    }

    /// `белсенді_терезе()`: 0 when the window that had the keyboard is closed.
    pub fn focused(&self) -> i64 {
        match self.windows.get(self.focused.wrapping_sub(1)) {
            Some(w) if w.open => self.focused as i64,
            _ => 0,
        }
    }

    fn window(&self) -> &Window {
        &self.windows[self.current - 1]
    }

    fn window_mut(&mut self) -> &mut Window {
        &mut self.windows[self.current - 1]
    }

    /// `терезе_атауы`, `терезе_кішірейт`, `терезе_үлкейт`, `терезе_сүйре`, `терезе_қараңғы`
    /// for the selected window: nothing once it is closed.
    pub fn act(&mut self, action: Action) {
        if !self.window().open {
            return;
        }
        if self.trace {
            match self.current {
                1 => eprintln!("терезе {}", action.words()),
                n => eprintln!("терезе @{n} {}", action.words()),
            }
        }
        if action == Action::Drag {
            self.window_mut().release_after_drag = true;
        }
        match &self.backend {
            Backend::Headless(_) => {}
            Backend::Page(host) => (host.act)(self.current, &action.words()),
            Backend::Window(host) => {
                let _ = host.send(super::host::Request::Act(self.current, action));
            }
        }
    }

    /// `терезе_ашық_па()`: the selected window.
    pub fn is_open(&self) -> bool {
        self.window().open
    }

    /// `терезе_ашық_па(нөмір)`: 0 is the selected window; no such window is not open.
    pub fn is_open_number(&self, n: i64) -> bool {
        match n {
            0 => self.is_open(),
            n => self.number(n).is_ok_and(|n| self.windows[n - 1].open),
        }
    }

    /// `терезе_жап()`: the selected window (and the ones it owns).
    pub fn close(&mut self) {
        self.close_window(self.current, true);
    }

    /// `терезе_жап(нөмір)`: 0 is the selected window.
    pub fn close_number(&mut self, n: i64) -> UiResult<()> {
        let n = match n {
            0 => self.current,
            n => self.number(n)?,
        };
        self.close_window(n, true);
        Ok(())
    }

    /// Closes window `n` and, after it, the windows it owns; `tell`: the host closes it too
    /// (not when the user closed it there).
    fn close_window(&mut self, n: usize, tell: bool) {
        if self.windows[n - 1].open && tell {
            match &self.backend {
                Backend::Window(host) => {
                    let _ = host.send(super::host::Request::Close(n));
                }
                Backend::Page(host) => (host.close)(n),
                Backend::Headless(_) => {}
            }
        }
        self.windows[n - 1].open = false;
        let owned: Vec<usize> = (1..=self.windows.len())
            .filter(|&k| self.windows[k - 1].owner == n && self.windows[k - 1].open)
            .collect();
        for k in owned {
            self.close_window(k, true);
        }
    }

    pub fn size(&self) -> (i64, i64) {
        (self.window().width as i64, self.window().height as i64)
    }

    pub fn canvas(&mut self) -> &mut Canvas {
        &mut self.window_mut().canvas
    }

    pub fn input(&self) -> &Input {
        &self.window().input
    }

    /// `кадр()` ([`Wait::Frame`]) and `оқиға_күт(мс?)`: shows every open window's picture, then
    /// reads the input of the next frame. Nothing happens once all windows are closed. Without
    /// a window (`KZA_UI_HEADLESS`) `оқиға_күт(мс)` sleeps `мс` when the script has nothing for
    /// that frame, so timers see the time go by.
    pub fn frame(&mut self, wait: Wait) {
        if !self.windows.iter().any(|w| w.open) {
            return;
        }
        self.frame += 1;
        let n = self.frame;
        FRAMES.store(n, std::sync::atomic::Ordering::Relaxed);
        // 0.10: a video being recorded takes the camera's new frame.
        crate::media::sound::frame_shown();
        for (i, w) in self.windows.iter_mut().enumerate() {
            w.canvas.reset_clip();
            if !w.open {
                continue;
            }
            if self.trace {
                let mut err = std::io::stderr().lock();
                let _ = match i {
                    0 => writeln!(err, "кадр {n} {:016x}", w.canvas.hash()),
                    _ => writeln!(err, "кадр {n} @{} {:016x}", i + 1, w.canvas.hash()),
                };
            }
            if let Some(dir) = &self.dump {
                let name = match i {
                    0 => format!("frame-{n:04}.ppm"),
                    _ => format!("frame-{n:04}-{}.ppm", i + 1),
                };
                let _ = std::fs::write(dir.join(name), w.canvas.ppm());
            }
            w.input.next_frame();
        }
        // While requests run in the background, frames go on so the program sees their
        // answers. A test window (`KZA_UI_FRAMES`) gets no input: it does not wait for any,
        // but a wait with a limit still takes its time.
        let wait = match wait {
            _ if crate::net::busy() => Wait::Frame,
            Wait::Input if self.frame_limit.is_some() => Wait::Frame,
            wait => wait,
        };
        // (window, event).
        let mut events: Vec<(usize, Event)> = Vec::new();
        let mut last_frame = false;
        match &self.backend {
            Backend::Headless(script) => {
                events.extend(
                    script
                        .events
                        .iter()
                        .filter(|e| e.0 == n)
                        .map(|e| (e.1, e.2.clone())),
                );
                last_frame = n > script.last_frame();
            }
            Backend::Page(host) => {
                let pictures: Vec<PagePicture> = (1..=self.windows.len())
                    .filter(|&k| self.windows[k - 1].open)
                    .map(|k| {
                        let c = &self.windows[k - 1].canvas;
                        PagePicture {
                            number: k,
                            pixels: &c.pixels,
                            width: c.width,
                            height: c.height,
                        }
                    })
                    .collect();
                let text = (host.frame)(&pictures, wait);
                events.extend(text.lines().filter_map(parse_window_event));
            }
            Backend::Window(host) => {
                let pictures = (1..=self.windows.len())
                    .filter(|&k| self.windows[k - 1].open)
                    .map(|k| {
                        let c = &self.windows[k - 1].canvas;
                        super::host::Picture {
                            number: k,
                            pixels: super::host::Pixels(c.pixels.as_ptr()),
                            width: c.width,
                            height: c.height,
                        }
                    })
                    .collect();
                let (reply, answer) = std::sync::mpsc::channel();
                let request = super::host::Request::Frame {
                    pictures,
                    wait: wait.seconds(),
                    reply,
                };
                let got = if host.send(request).is_ok() {
                    answer.recv().unwrap_or_else(|_| vec![(1, Event::Close)])
                } else {
                    vec![(1, Event::Close)]
                };
                events.extend(got);
            }
        }
        let input = !events.is_empty();
        for w in &mut self.windows {
            if std::mem::take(&mut w.release_after_drag) {
                apply(&mut w.input, &mut w.open, &Event::Release);
            }
        }
        for (k, event) in events {
            // A window the program has not opened, or one closed already.
            if !self.windows.get(k.wrapping_sub(1)).is_some_and(|w| w.open) {
                continue;
            }
            if event == Event::Close {
                self.close_window(k, false);
                continue;
            }
            if event == Event::Press || event == Event::RightPress {
                self.focused = k;
            }
            let w = &mut self.windows[k - 1];
            match event {
                Event::Resize(width, height, scale) => {
                    w.width = width;
                    w.height = height;
                    w.canvas = Canvas::new(width, height, scale);
                }
                event => apply(&mut w.input, &mut w.open, &event),
            }
        }
        if last_frame || self.frame_limit.is_some_and(|limit| n >= limit) {
            for k in 1..=self.windows.len() {
                self.close_window(k, true);
            }
        }
        if let (Backend::Headless(_), Wait::Upto(ms)) = (&self.backend, wait) {
            if !input && self.windows.iter().any(|w| w.open) {
                std::thread::sleep(std::time::Duration::from_millis(ms));
            }
        }
    }
}

fn check_size(width: f64, height: f64) -> UiResult<()> {
    if !(1.0..=MAX_SIZE).contains(&width) || !(1.0..=MAX_SIZE).contains(&height) {
        return Err(BAD_SIZE.into());
    }
    Ok(())
}

/// A window on the screen, if `kzrunb` (or the page) can host one here.
fn real_window(
    width: f64,
    height: f64,
    title: &str,
    focus: bool,
    frameless: bool,
) -> UiResult<(f64, f64, f64, Backend)> {
    if let Some(host) = WINDOW_HOST.get().copied() {
        return match (host.open)(1, 0, width, height, title) {
            Some(scale) if scale > 0.0 => Ok((width, height, scale, Backend::Page(host))),
            _ => Err(NO_BACKEND.into()),
        };
    }
    #[cfg(any(unix, windows))]
    if let Some(host) = super::host::sender() {
        let (reply, answer) = std::sync::mpsc::channel();
        let request = super::host::Request::Open {
            number: 1,
            owner: 0,
            width,
            height,
            title: title.to_string(),
            focus,
            frameless,
            reply,
        };
        if host.send(request).is_ok() {
            if let Ok(Some((w, h, scale))) = answer.recv() {
                return Ok((w, h, scale, Backend::Window(host)));
            }
        }
    }
    let _ = (width, height, title, focus, frameless);
    Err(NO_BACKEND.into())
}

fn apply(input: &mut Input, open: &mut bool, event: &Event) {
    match event {
        Event::Mouse(x, y) => {
            input.mouse_x = *x;
            input.mouse_y = *y;
        }
        Event::Press => {
            if !input.mouse_down {
                input.mouse_pressed = true;
            }
            input.mouse_down = true;
        }
        Event::Release => {
            if input.mouse_down {
                input.mouse_released = true;
            }
            input.mouse_down = false;
        }
        Event::RightPress => input.right_pressed = true,
        Event::Scroll(d) => input.scroll += d,
        Event::Text(t) => input.text.push_str(t),
        Event::Tap(k) => {
            input.keys_pressed.insert(*k);
            input.keys_down.insert(*k);
            input.keys_tapped.insert(*k);
        }
        Event::KeyDown(k) => {
            if input.keys_down.insert(*k) {
                input.keys_pressed.insert(*k);
            }
        }
        Event::KeyUp(k) => {
            input.keys_down.remove(k);
        }
        Event::Close => *open = false,
        Event::Resize(..) => {}
        Event::Clipboard(text) => crate::clipboard::put(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts() {
        let s = Script::parse(
            "# сынақ\n3 тінтуір 120 40.5\n3 басу\n4 жіберу\n5 айналдыру -2\n6 мәтін Сәлем әлем\n\
             7 перне енгізу\n8 перне_басу сол\n9 перне_жіберу a\n20 жабу\n",
        )
        .unwrap();
        assert_eq!(s.events.len(), 9);
        assert_eq!(s.events[0], (3, 1, Event::Mouse(120.0, 40.5)));
        assert_eq!(s.events[4], (6, 1, Event::Text("Сәлем әлем".into())));
        assert_eq!(s.events[6], (8, 1, Event::KeyDown(KEY_LEFT)));
        let two = Script::parse("3 @2 басу\n4 @12 мәтін ә б\n5 жабу").unwrap();
        assert_eq!(two.events[0], (3, 2, Event::Press));
        assert_eq!(two.events[1], (4, 12, Event::Text("ә б".into())));
        assert_eq!(two.events[2], (5, 1, Event::Close));
        assert_eq!(Script::parse("1 @0 басу").unwrap_err(), 1);
        assert_eq!(Script::parse("1 @ басу").unwrap_err(), 1);
        assert_eq!(s.last_frame(), 20);
        assert_eq!(Script::parse("1 ұшу").unwrap_err(), 1);
        assert_eq!(Script::parse("\n\nx басу").unwrap_err(), 3);
        assert_eq!(Script::parse("1 перне жоқ_перне").unwrap_err(), 1);
        assert_eq!(Script::parse("1 тінтуір 5").unwrap_err(), 1);
    }

    #[test]
    fn single_events() {
        assert_eq!(parse_event("тінтуір 1.5 2"), Some(Event::Mouse(1.5, 2.0)));
        assert_eq!(parse_event("мәтін ә б"), Some(Event::Text("ә б".into())));
        assert_eq!(
            parse_event("перне_басу left"),
            Some(Event::KeyDown(KEY_LEFT))
        );
        assert_eq!(parse_event("таңба 32"), Some(Event::Text(" ".into())));
        assert_eq!(parse_event("таңба 1241"), Some(Event::Text("ә".into())));
        assert_eq!(parse_window_event("басу"), Some((1, Event::Press)));
        assert_eq!(
            parse_window_event("@3 тінтуір 4 5"),
            Some((3, Event::Mouse(4.0, 5.0)))
        );
        assert_eq!(parse_window_event("@2"), None);
        assert_eq!(parse_event("таңба 10"), None);
        assert_eq!(
            parse_event("буфер бір\\nекі \\\\"),
            Some(Event::Clipboard("бір\nекі \\".into()))
        );
        assert_eq!(parse_event("буфер"), Some(Event::Clipboard(String::new())));
        assert_eq!(
            parse_event("буфер №1 \\# бар # түсініктеме"),
            Some(Event::Clipboard("№1 # бар".into()))
        );
        assert_eq!(parse_event("ұшу"), None);
        assert_eq!(parse_event(""), None);
    }

    #[test]
    fn keys_and_colors() {
        assert_eq!(key("сол"), Some(KEY_LEFT));
        assert_eq!(key("space"), Some(KEY_SPACE));
        assert_eq!(key("q"), Some('q' as Key));
        assert_eq!(key("7"), Some('7' as Key));
        assert_eq!(key("Q"), None);
        assert_eq!(key("ә"), None);
        assert_eq!(color_text(300, -5, 16, None), "#ff0010");
        assert_eq!(color_text(1, 2, 3, Some(128)), "#01020380");
        assert!(color("жасыл").is_ok());
        assert!(color("green")
            .unwrap_err()
            .starts_with("\"green\" — түс емес"));
    }

    #[test]
    fn frames_and_input() {
        let mut input = Input::default();
        let mut open = true;
        apply(&mut input, &mut open, &Event::Press);
        apply(&mut input, &mut open, &Event::Release);
        assert!(input.mouse_pressed && input.mouse_released && !input.mouse_down);
        apply(&mut input, &mut open, &Event::Tap(KEY_ENTER));
        assert!(input.keys_down.contains(&KEY_ENTER));
        input.next_frame();
        assert!(!input.mouse_pressed && !input.keys_down.contains(&KEY_ENTER));
        apply(&mut input, &mut open, &Event::Close);
        assert!(!open);
    }
}
