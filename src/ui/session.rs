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
pub const WINDOW_TWICE: &str = "терезе бір-ақ рет ашылады";
pub const BAD_SIZE: &str = "терезенің ені мен биіктігі 1-ден 8192-ге дейін болуы керек";
/// After `"<text>`.
pub const BAD_COLOR: &str = "\" — түс емес: #rrggbb, #rrggbbaa немесе қара, ақ, сұр, қызыл, \
қызғылт сары, сары, жасыл, көгілдір, көк, күлгін, қызғылт, қоңыр, мөлдір";
/// After `"<name>`.
pub const BAD_KEY: &str = "\" — белгісіз перне: сол, оң, жоғары, төмен, бос орын, енгізу, шығу, \
өшіру, жою, басы, соңы, бет жоғары, бет төмен, tab, shift, ctrl, пәрмен, a–z, 0–9";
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
/// After the script's last frame the window closes by itself, so that every program ends.
#[derive(Default, Debug)]
pub struct Script {
    /// `(frame, event)` in the order written.
    pub events: Vec<(u64, Event)>,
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
            let rest = rest.trim_start();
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
            events.push((frame, event));
        }
        Ok(Script { events })
    }

    fn last_frame(&self) -> u64 {
        self.events.iter().map(|e| e.0).max().unwrap_or(0)
    }
}

/// A window that something other than `kzrunb` shows: the playground page's canvas. Set
/// once, before the program runs (see [`set_window_host`]).
#[derive(Clone, Copy)]
pub struct WindowHost {
    /// Opens the window: its pixels per point, or `None` when there is nowhere to show it.
    pub open: fn(width: f64, height: f64, title: &str) -> Option<f64>,
    /// Shows `width × height` pixels (`0xFFRRGGBB`), then gives the next frame's input
    /// (`wait`: once there is some), as events in the script's words, one per line, without
    /// frame numbers (see [`parse_event`]).
    pub frame: fn(pixels: &[u32], width: usize, height: usize, wait: bool) -> String,
    /// The program closed its window.
    pub close: fn(),
    /// The program asks something of its window ([`Action::words`]).
    pub act: fn(&str),
}

static WINDOW_HOST: std::sync::OnceLock<WindowHost> = std::sync::OnceLock::new();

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
    Script::parse(&format!("1 {line}"))
        .ok()?
        .events
        .pop()
        .map(|e| e.1)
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

pub struct Session {
    canvas: Canvas,
    width: f64,
    height: f64,
    open: bool,
    /// Frames shown so far.
    frame: u64,
    input: Input,
    backend: Backend,
    trace: bool,
    dump: Option<std::path::PathBuf>,
    frame_limit: Option<u64>,
    /// `терезе_сүйре()`: the system's move took the mouse's release; the next frame has it.
    release_after_drag: bool,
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
    /// `терезе(ені, биіктігі, атауы)`
    /// `терезе(ені, биіктігі, атауы)`; `frameless` after `терезе_жақтаусыз()`.
    pub fn open(width: f64, height: f64, title: &str, frameless: bool) -> UiResult<Session> {
        if !(1.0..=MAX_SIZE).contains(&width) || !(1.0..=MAX_SIZE).contains(&height) {
            return Err(BAD_SIZE.into());
        }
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
            canvas: Canvas::new(width, height, scale),
            width,
            height,
            open: true,
            frame: 0,
            input: Input::default(),
            backend,
            trace,
            dump: env("KZA_UI_DUMP").map(Into::into),
            frame_limit,
            release_after_drag: false,
        })
    }

    /// `терезе_атауы`, `терезе_кішірейт`, `терезе_үлкейт`, `терезе_сүйре`, `терезе_қараңғы`:
    /// nothing once the window is closed.
    pub fn act(&mut self, action: Action) {
        if !self.open {
            return;
        }
        if self.trace {
            eprintln!("терезе {}", action.words());
        }
        if action == Action::Drag {
            self.release_after_drag = true;
        }
        match &self.backend {
            Backend::Headless(_) => {}
            Backend::Page(host) => (host.act)(&action.words()),
            Backend::Window(host) => {
                let _ = host.send(super::host::Request::Act(action));
            }
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn close(&mut self) {
        if self.open {
            match &self.backend {
                Backend::Window(host) => {
                    let _ = host.send(super::host::Request::Close);
                }
                Backend::Page(host) => (host.close)(),
                Backend::Headless(_) => {}
            }
        }
        self.open = false;
    }

    /// `терезе_ені()`, `терезе_биіктігі()`: in points.
    pub fn size(&self) -> (i64, i64) {
        (self.width.round() as i64, self.height.round() as i64)
    }

    pub fn canvas(&mut self) -> &mut Canvas {
        &mut self.canvas
    }

    pub fn input(&self) -> &Input {
        &self.input
    }

    /// `кадр()` (`wait` false) and `оқиға_күт()` (`wait` true): shows the picture, then reads
    /// the input of the next frame. Nothing happens once the window is closed.
    pub fn frame(&mut self, wait: bool) {
        if !self.open {
            return;
        }
        self.canvas.reset_clip();
        self.frame += 1;
        let n = self.frame;
        if self.trace {
            let mut err = std::io::stderr().lock();
            let _ = writeln!(err, "кадр {n} {:016x}", self.canvas.hash());
        }
        if let Some(dir) = &self.dump {
            let _ = std::fs::write(dir.join(format!("frame-{n:04}.ppm")), self.canvas.ppm());
        }
        self.input.next_frame();
        // A test window (`KZA_UI_FRAMES`) gets no input to wait for; while requests run in the
        // background, frames go on so the program sees their answers.
        let wait = wait && self.frame_limit.is_none() && !crate::net::busy();
        let events = match &self.backend {
            Backend::Headless(script) => {
                for (_, event) in script.events.iter().filter(|e| e.0 == n) {
                    apply(&mut self.input, &mut self.open, event);
                }
                if n > script.last_frame() {
                    self.open = false;
                }
                Vec::new()
            }
            Backend::Page(host) => {
                let text = (host.frame)(
                    &self.canvas.pixels,
                    self.canvas.width,
                    self.canvas.height,
                    wait,
                );
                text.lines().filter_map(parse_event).collect()
            }
            Backend::Window(host) => {
                let (reply, events) = std::sync::mpsc::channel();
                let request = super::host::Request::Frame {
                    pixels: super::host::Pixels(self.canvas.pixels.as_ptr()),
                    width: self.canvas.width,
                    height: self.canvas.height,
                    wait,
                    reply,
                };
                if host.send(request).is_ok() {
                    events.recv().unwrap_or_else(|_| vec![Event::Close])
                } else {
                    vec![Event::Close]
                }
            }
        };
        if std::mem::take(&mut self.release_after_drag) {
            apply(&mut self.input, &mut self.open, &Event::Release);
        }
        for event in events {
            match event {
                Event::Resize(width, height, scale) => {
                    self.width = width;
                    self.height = height;
                    self.canvas = Canvas::new(width, height, scale);
                }
                event => apply(&mut self.input, &mut self.open, &event),
            }
        }
        if self.frame_limit.is_some_and(|limit| n >= limit) {
            self.close();
        }
    }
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
        return match (host.open)(width, height, title) {
            Some(scale) if scale > 0.0 => Ok((width, height, scale, Backend::Page(host))),
            _ => Err(NO_BACKEND.into()),
        };
    }
    #[cfg(any(unix, windows))]
    if let Some(host) = super::host::sender() {
        let (reply, answer) = std::sync::mpsc::channel();
        let request = super::host::Request::Open {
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
        assert_eq!(s.events[0], (3, Event::Mouse(120.0, 40.5)));
        assert_eq!(s.events[4], (6, Event::Text("Сәлем әлем".into())));
        assert_eq!(s.events[6], (8, Event::KeyDown(KEY_LEFT)));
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
