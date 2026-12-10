//! A real window on macOS, for `kzrunb run`: Cocoa through the Objective-C runtime, AppKit and
//! CoreGraphics opened with `dlopen` (no crates, nothing to link). The same as the macOS part
//! of `runtime/kza_ui.c`. Everything here runs on the main thread.

// Function pointers from `dlsym` become the types of the fields they go into.
#![allow(clippy::missing_transmute_annotations)]

use std::ffi::{c_char, c_void, CString};
use std::time::{Duration, Instant};

use super::session::{Action, KEY_CMD, KEY_END, KEY_HOME, KEY_PAGE_DOWN, KEY_PAGE_UP};
use super::session::{Event, Key, KEY_BACKSPACE, KEY_CTRL, KEY_DELETE, KEY_DOWN, KEY_ENTER};
use super::session::{KEY_ESCAPE, KEY_LEFT, KEY_RIGHT, KEY_SHIFT, KEY_SPACE, KEY_TAB, KEY_UP};

type Id = *mut c_void;
type Sel = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Point {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

extern "C" {
    fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}

const RTLD_NOW: i32 = 2;
const RTLD_GLOBAL: i32 = 8;

fn open_lib(path: &str) -> *mut c_void {
    let c = CString::new(path).unwrap();
    unsafe { dlopen(c.as_ptr(), RTLD_NOW | RTLD_GLOBAL) }
}

fn sym(lib: *mut c_void, name: &str) -> *mut c_void {
    if lib.is_null() {
        return std::ptr::null_mut();
    }
    let c = CString::new(name).unwrap();
    unsafe { dlsym(lib, c.as_ptr()) }
}

type CtxCreate =
    extern "C" fn(*mut c_void, usize, usize, usize, usize, *mut c_void, u32) -> *mut c_void;

pub struct Window {
    get_class: extern "C" fn(*const c_char) -> Id,
    sel_name: extern "C" fn(*const c_char) -> Sel,
    msg: *mut c_void,
    msg_stret: *mut c_void,
    pool_push: extern "C" fn() -> *mut c_void,
    pool_pop: extern "C" fn(*mut c_void),
    ctx_create: CtxCreate,
    img_create: extern "C" fn(*mut c_void) -> *mut c_void,
    img_release: extern "C" fn(*mut c_void),
    ctx_release: extern "C" fn(*mut c_void),
    colorspace: *mut c_void,
    mode: Id,
    app: Id,
    win: Id,
    view: Id,
    layer: Id,
    /// The content's size in points, and pixels per point.
    pub width: f64,
    pub height: f64,
    pub scale: f64,
    shift: bool,
    control: bool,
    /// ⌘ is down; the keys pressed with it (their release may never come: it goes up with ⌘).
    command: bool,
    command_keys: Vec<Key>,
    /// The last left-button press (retained): `терезе_сүйре()` moves the window with it.
    last_down: Id,
}

impl Window {
    fn class(&self, name: &str) -> Id {
        let c = CString::new(name).unwrap();
        (self.get_class)(c.as_ptr())
    }

    fn sel(&self, name: &str) -> Sel {
        let c = CString::new(name).unwrap();
        (self.sel_name)(c.as_ptr())
    }

    unsafe fn m0<R>(&self, o: Id, s: &str) -> R {
        let f: extern "C" fn(Id, Sel) -> R = std::mem::transmute(self.msg);
        f(o, self.sel(s))
    }

    /// The application's icon in the Dock (a PNG): a program not in an `.app` gets the KZA
    /// icon instead of a terminal's.
    unsafe fn set_icon(&self, png: &[u8]) {
        let bytes: extern "C" fn(Id, Sel, *const u8, u64) -> Id = std::mem::transmute(self.msg);
        let data = bytes(
            self.class("NSData"),
            self.sel("dataWithBytes:length:"),
            png.as_ptr(),
            png.len() as u64,
        );
        let alloc: Id = self.m0(self.class("NSImage"), "alloc");
        let image: Id = self.m1(alloc, "initWithData:", data);
        if !image.is_null() {
            let _: () = self.m1(self.app, "setApplicationIconImage:", image);
        }
    }

    unsafe fn m1<A, R>(&self, o: Id, s: &str, a: A) -> R {
        let f: extern "C" fn(Id, Sel, A) -> R = std::mem::transmute(self.msg);
        f(o, self.sel(s), a)
    }

    unsafe fn rect(&self, o: Id, s: &str) -> Rect {
        if cfg!(target_arch = "x86_64") {
            let f: extern "C" fn(*mut Rect, Id, Sel) = std::mem::transmute(self.msg_stret);
            let mut r = Rect::default();
            f(&mut r, o, self.sel(s));
            r
        } else {
            self.m0(o, s)
        }
    }

    /// Opens the window; `None` when Cocoa cannot be reached. `focus`: take the keyboard
    /// (not for test windows).
    /// `frameless`: the content goes under a transparent title bar (the traffic lights stay).
    pub fn open(
        width: f64,
        height: f64,
        title: &str,
        focus: bool,
        frameless: bool,
    ) -> Option<Window> {
        let objc = open_lib("/usr/lib/libobjc.A.dylib");
        let appkit = open_lib("/System/Library/Frameworks/AppKit.framework/AppKit");
        let cg = open_lib("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics");
        let pointers = [
            sym(objc, "objc_getClass"),
            sym(objc, "sel_registerName"),
            sym(objc, "objc_msgSend"),
            sym(objc, "objc_autoreleasePoolPush"),
            sym(objc, "objc_autoreleasePoolPop"),
            sym(cg, "CGBitmapContextCreate"),
            sym(cg, "CGBitmapContextCreateImage"),
            sym(cg, "CGImageRelease"),
            sym(cg, "CGContextRelease"),
            sym(cg, "CGColorSpaceCreateWithName"),
            sym(cg, "kCGColorSpaceSRGB"),
            sym(appkit, "NSDefaultRunLoopMode"),
        ];
        let msg_stret = sym(objc, "objc_msgSend_stret");
        if pointers.iter().any(|p| p.is_null())
            || (cfg!(target_arch = "x86_64") && msg_stret.is_null())
        {
            return None;
        }
        unsafe {
            let space_named: extern "C" fn(*mut c_void) -> *mut c_void =
                std::mem::transmute(pointers[9]);
            let mut w = Window {
                get_class: std::mem::transmute(pointers[0]),
                sel_name: std::mem::transmute(pointers[1]),
                msg: pointers[2],
                msg_stret,
                pool_push: std::mem::transmute(pointers[3]),
                pool_pop: std::mem::transmute(pointers[4]),
                ctx_create: std::mem::transmute(pointers[5]),
                img_create: std::mem::transmute(pointers[6]),
                img_release: std::mem::transmute(pointers[7]),
                ctx_release: std::mem::transmute(pointers[8]),
                colorspace: space_named(*(pointers[10] as *const *mut c_void)),
                mode: *(pointers[11] as *const Id),
                app: std::ptr::null_mut(),
                win: std::ptr::null_mut(),
                view: std::ptr::null_mut(),
                layer: std::ptr::null_mut(),
                width,
                height,
                scale: 1.0,
                shift: false,
                control: false,
                command: false,
                command_keys: Vec::new(),
                last_down: std::ptr::null_mut(),
            };
            w.app = w.m0(w.class("NSApplication"), "sharedApplication");
            if w.app.is_null() {
                return None;
            }
            let _: () = w.m1(w.app, "setActivationPolicy:", 0i64);
            w.set_icon(crate::icon::kza_png());
            let alloc: Id = w.m0(w.class("NSWindow"), "alloc");
            let init: extern "C" fn(Id, Sel, Rect, u64, u64, i8) -> Id = std::mem::transmute(w.msg);
            let rect = Rect {
                x: 0.0,
                y: 0.0,
                w: width,
                h: height,
            };
            w.win = init(
                alloc,
                w.sel("initWithContentRect:styleMask:backing:defer:"),
                rect,
                // titled, closable, miniaturizable, resizable; full-size content view
                1 | 2 | 4 | 8 | if frameless { 1 << 15 } else { 0 },
                2,
                0,
            );
            if w.win.is_null() {
                return None;
            }
            if frameless {
                let _: () = w.m1(w.win, "setTitlebarAppearsTransparent:", 1i8);
                let _: () = w.m1(w.win, "setTitleVisibility:", 1i64); // hidden
            }
            let _: () = w.m1(w.win, "setReleasedWhenClosed:", 0i8);
            let _: () = w.m1(w.win, "setAcceptsMouseMovedEvents:", 1i8);
            w.set_title(title);
            let _: () = w.m0(w.win, "center");
            if focus {
                let _: () = w.m1(
                    w.win,
                    "makeKeyAndOrderFront:",
                    std::ptr::null_mut::<c_void>(),
                );
                let _: () = w.m1(w.app, "activateIgnoringOtherApps:", 1i8);
            } else {
                let _: () = w.m0(w.win, "orderFrontRegardless");
            }
            let _: () = w.m0(w.app, "finishLaunching");
            w.view = w.m0(w.win, "contentView");
            let _: () = w.m1(w.view, "setWantsLayer:", 1i8);
            w.layer = w.m0(w.view, "layer");
            w.measure();
            let _: () = w.m1(w.layer, "setContentsScale:", w.scale);
            Some(w)
        }
    }

    /// Reads the content's size and scale; whether they changed.
    fn measure(&mut self) -> bool {
        unsafe {
            let r = self.rect(self.view, "bounds");
            let scale: f64 = self.m0(self.win, "backingScaleFactor");
            let changed = r.w != self.width || r.h != self.height || scale != self.scale;
            self.width = r.w;
            self.height = r.h;
            self.scale = scale;
            changed
        }
    }

    /// Puts `width × height` pixels (`0xFFRRGGBB`) on the screen.
    pub fn present(&self, pixels: *const u32, width: usize, height: usize) {
        unsafe {
            let pool = (self.pool_push)();
            let ctx = (self.ctx_create)(
                pixels as *mut c_void,
                width,
                height,
                8,
                width * 4,
                self.colorspace,
                6 | (2 << 12),
            );
            if !ctx.is_null() {
                let image = (self.img_create)(ctx);
                let _: () = self.m1(self.layer, "setContents:", image);
                let _: () = self.m0(self.class("CATransaction"), "flush");
                if !image.is_null() {
                    (self.img_release)(image);
                }
                (self.ctx_release)(ctx);
            }
            (self.pool_pop)(pool);
        }
    }

    pub fn close(&self) {
        unsafe {
            let _: () = self.m0(self.win, "close");
        }
    }

    fn string(&self, text: &str) -> Id {
        let text = CString::new(text.replace('\0', "")).unwrap();
        unsafe {
            self.m1(
                self.class("NSString"),
                "stringWithUTF8String:",
                text.as_ptr(),
            )
        }
    }

    fn set_title(&self, title: &str) {
        let t = self.string(title);
        if !t.is_null() {
            unsafe {
                let _: () = self.m1(self.win, "setTitle:", t);
            }
        }
    }

    /// `терезе_атауы`, `терезе_кішірейт`, `терезе_үлкейт`, `терезе_сүйре`, `терезе_қараңғы`.
    pub fn act(&mut self, action: Action) {
        let none = std::ptr::null_mut::<c_void>();
        unsafe {
            let pool = (self.pool_push)();
            match action {
                Action::Title(title) => self.set_title(&title),
                Action::Minimize => {
                    let _: () = self.m1(self.win, "miniaturize:", none);
                }
                Action::Maximize => {
                    let _: () = self.m1(self.win, "zoom:", none);
                }
                Action::Drag => {
                    if !self.last_down.is_null() {
                        let _: () =
                            self.m1(self.win, "performWindowDragWithEvent:", self.last_down);
                    }
                }
                Action::Dark(dark) => {
                    let name = self.string(if dark {
                        "NSAppearanceNameDarkAqua"
                    } else {
                        "NSAppearanceNameAqua"
                    });
                    let look: Id = self.m1(self.class("NSAppearance"), "appearanceNamed:", name);
                    let _: () = self.m1(self.win, "setAppearance:", look);
                }
            }
            (self.pool_pop)(pool);
        }
    }

    pub fn is_visible(&self) -> bool {
        // A minimized window (`терезе_кішірейт()`, the yellow button) is still open.
        unsafe {
            self.m0::<i8>(self.win, "isVisible") != 0
                || self.m0::<i8>(self.win, "isMiniaturized") != 0
        }
    }

    /// Keeps this window above `owner` and moves it with it (`терезе_аш(…, иесі)`).
    pub fn attach_to(&self, owner: &Window) {
        unsafe {
            let add: extern "C" fn(Id, Sel, Id, i64) = std::mem::transmute(self.msg);
            add(owner.win, self.sel("addChildWindow:ordered:"), self.win, 1); // NSWindowAbove
        }
    }

    /// One event from the system; whether it is input for the program.
    unsafe fn event(&mut self, ev: Id, out: &mut Vec<Event>) -> bool {
        let kind: u64 = self.m0(ev, "type");
        let flags: u64 = self.m0(ev, "modifierFlags");
        let command = flags & (1 << 20) != 0;
        let control = flags & (1 << 18) != 0;
        match kind {
            1 | 2 | 5 | 6 => {
                let p: Point = self.m0(ev, "locationInWindow");
                out.push(Event::Mouse(p.x, self.height - p.y));
                match kind {
                    1 => {
                        out.push(Event::Press);
                        let _: Id = self.m0(ev, "retain");
                        if !self.last_down.is_null() {
                            let _: () = self.m0(self.last_down, "release");
                        }
                        self.last_down = ev;
                    }
                    2 => out.push(Event::Release),
                    _ => {}
                }
                let _: () = self.m1(self.app, "sendEvent:", ev);
                // The title bar moves the window in a loop of its own that takes the button's
                // release: the program gets it here.
                if kind == 1 {
                    let buttons: u64 = self.m0(self.class("NSEvent"), "pressedMouseButtons");
                    if buttons & 1 == 0 {
                        out.push(Event::Release);
                    }
                }
                true
            }
            3 => {
                // Right mouse down: where, then the press (a context menu).
                let p: Point = self.m0(ev, "locationInWindow");
                out.push(Event::Mouse(p.x, self.height - p.y));
                out.push(Event::RightPress);
                let _: () = self.m1(self.app, "sendEvent:", ev);
                true
            }
            22 => {
                out.push(Event::Scroll(self.m0(ev, "deltaY")));
                true
            }
            10 | 11 => {
                let code: u16 = self.m0(ev, "keyCode");
                if kind == 10 && command && (code == 12 || code == 13) {
                    out.push(Event::Close);
                    return true;
                }
                if let Some(k) = key(code) {
                    out.push(if kind == 10 {
                        Event::KeyDown(k)
                    } else {
                        Event::KeyUp(k)
                    });
                    if kind == 10 && command && !self.command_keys.contains(&k) {
                        self.command_keys.push(k);
                    }
                }
                if kind == 10 && !command && !control {
                    let chars: Id = self.m0(ev, "characters");
                    if !chars.is_null() {
                        let text: *const c_char = self.m0(chars, "UTF8String");
                        if !text.is_null() {
                            let typed: String = std::ffi::CStr::from_ptr(text)
                                .to_string_lossy()
                                .chars()
                                .filter(|&c| {
                                    c >= ' '
                                        && c != '\u{7f}'
                                        && !('\u{f700}'..='\u{f8ff}').contains(&c)
                                })
                                .collect();
                            if !typed.is_empty() {
                                out.push(Event::Text(typed));
                            }
                        }
                    }
                }
                true
            }
            12 => {
                let shift = flags & (1 << 17) != 0;
                if shift != self.shift {
                    out.push(if shift {
                        Event::KeyDown(KEY_SHIFT)
                    } else {
                        Event::KeyUp(KEY_SHIFT)
                    });
                    self.shift = shift;
                }
                if control != self.control {
                    out.push(if control {
                        Event::KeyDown(KEY_CTRL)
                    } else {
                        Event::KeyUp(KEY_CTRL)
                    });
                    self.control = control;
                }
                if command != self.command {
                    out.push(if command {
                        Event::KeyDown(KEY_CMD)
                    } else {
                        Event::KeyUp(KEY_CMD)
                    });
                    if !command {
                        // macOS keeps the release of a key pressed with ⌘ to itself.
                        out.extend(self.command_keys.drain(..).map(Event::KeyUp));
                    }
                    self.command = command;
                }
                true
            }
            _ => {
                let _: () = self.m1(self.app, "sendEvent:", ev);
                false
            }
        }
    }
}

/// Handles the system's events for all the program's windows (0.10: several): each event goes
/// to the window it is for (`[event window]`); events for none go to the system. `wait`: until
/// some input has come, at most `seconds` (`f64::INFINITY`: no limit); otherwise for
/// `seconds`. The input with its window's number, in order; `Event::Resize` and
/// `Event::Close` too.
pub fn pump(windows: &mut [(usize, &mut Window)], wait: bool, seconds: f64) -> Vec<(usize, Event)> {
    let mut events = Vec::new();
    if windows.is_empty() {
        return events;
    }
    let limit = seconds.is_finite();
    let end = Instant::now() + Duration::from_secs_f64(if limit { seconds.max(0.0) } else { 0.0 });
    unsafe {
        let first = &windows[0].1;
        let (app, mode, msg) = (first.app, first.mode, first.msg);
        let pool = (first.pool_push)();
        let pool_pop = first.pool_pop;
        let date = first.class("NSDate");
        let next: extern "C" fn(Id, Sel, u64, Id, Id, i8) -> Id = std::mem::transmute(msg);
        let next_sel = first.sel("nextEventMatchingMask:untilDate:inMode:dequeue:");
        let mut got = false;
        loop {
            let first = &windows[0].1;
            let left = end.saturating_duration_since(Instant::now()).as_secs_f64();
            let until: Id = if wait && !got && !limit {
                first.m0(date, "distantFuture")
            } else if (wait && !got || !wait) && left > 0.0 {
                first.m1(date, "dateWithTimeIntervalSinceNow:", left)
            } else {
                first.m0(date, "distantPast")
            };
            let ev = next(app, next_sel, u64::MAX, until, mode, 1);
            if ev.is_null() {
                break;
            }
            let target: Id = first.m0(ev, "window");
            let at = windows
                .iter()
                .position(|(_, w)| !target.is_null() && w.win == target);
            match at {
                Some(i) => {
                    let (n, w) = &mut windows[i];
                    let mut out = Vec::new();
                    if w.event(ev, &mut out) {
                        got = true;
                    }
                    events.extend(out.into_iter().map(|e| (*n, e)));
                }
                None => {
                    let _: () = windows[0].1.m1(app, "sendEvent:", ev);
                }
            }
            let mut closed = false;
            for (n, w) in windows.iter_mut() {
                if !w.is_visible() {
                    if !events.contains(&(*n, Event::Close)) {
                        events.push((*n, Event::Close));
                    }
                    closed = true;
                } else if w.measure() {
                    let _: () = w.m1(w.layer, "setContentsScale:", w.scale);
                    events.push((*n, Event::Resize(w.width, w.height, w.scale)));
                    got = true;
                }
            }
            if closed || events.last().is_some_and(|(_, e)| *e == Event::Close) {
                break;
            }
        }
        pool_pop(pool);
    }
    events
}

/// A key by its place on the keyboard (virtual key code).
fn key(code: u16) -> Option<Key> {
    const LETTERS: &[u8; 41] = b"asdfhgzxcv\0bqweryt123465\097\080\0ou\0ip\0lj\0k";
    if let Some(&c) = LETTERS.get(code as usize) {
        if c != 0 {
            return Some(c as Key);
        }
    }
    Some(match code {
        45 => 'n' as Key,
        46 => 'm' as Key,
        36 | 76 => KEY_ENTER,
        48 => KEY_TAB,
        49 => KEY_SPACE,
        51 => KEY_BACKSPACE,
        53 => KEY_ESCAPE,
        117 => KEY_DELETE,
        115 => KEY_HOME,
        119 => KEY_END,
        116 => KEY_PAGE_UP,
        121 => KEY_PAGE_DOWN,
        123 => KEY_LEFT,
        124 => KEY_RIGHT,
        125 => KEY_DOWN,
        126 => KEY_UP,
        56 | 60 => KEY_SHIFT,
        59 | 62 => KEY_CTRL,
        _ => return None,
    })
}

/// Objective-C's functions, for code that has no window (`dialog`, the clipboard).
struct Objc {
    get_class: extern "C" fn(*const c_char) -> Id,
    sel_name: extern "C" fn(*const c_char) -> Sel,
    msg: *mut c_void,
    pool_push: extern "C" fn() -> *mut c_void,
    pool_pop: extern "C" fn(*mut c_void),
}

impl Objc {
    fn load() -> Option<Objc> {
        let objc = open_lib("/usr/lib/libobjc.A.dylib");
        open_lib("/System/Library/Frameworks/AppKit.framework/AppKit");
        let (class, sel, msg) = (
            sym(objc, "objc_getClass"),
            sym(objc, "sel_registerName"),
            sym(objc, "objc_msgSend"),
        );
        let (push, pop) = (
            sym(objc, "objc_autoreleasePoolPush"),
            sym(objc, "objc_autoreleasePoolPop"),
        );
        if class.is_null() || sel.is_null() || msg.is_null() || push.is_null() || pop.is_null() {
            return None;
        }
        // SAFETY: the libobjc functions with their C signatures.
        unsafe {
            Some(Objc {
                get_class: std::mem::transmute(class),
                sel_name: std::mem::transmute(sel),
                msg,
                pool_push: std::mem::transmute(push),
                pool_pop: std::mem::transmute(pop),
            })
        }
    }

    fn class(&self, name: &str) -> Id {
        let c = CString::new(name).unwrap();
        (self.get_class)(c.as_ptr())
    }

    fn sel(&self, name: &str) -> Sel {
        let c = CString::new(name).unwrap();
        (self.sel_name)(c.as_ptr())
    }

    unsafe fn m0<R>(&self, o: Id, s: &str) -> R {
        let f: extern "C" fn(Id, Sel) -> R = std::mem::transmute(self.msg);
        f(o, self.sel(s))
    }

    unsafe fn m1<A, R>(&self, o: Id, s: &str, a: A) -> R {
        let f: extern "C" fn(Id, Sel, A) -> R = std::mem::transmute(self.msg);
        f(o, self.sel(s), a)
    }

    fn string(&self, text: &str) -> Id {
        let text = CString::new(text.replace('\0', "")).unwrap();
        unsafe {
            self.m1(
                self.class("NSString"),
                "stringWithUTF8String:",
                text.as_ptr(),
            )
        }
    }
}

/// `файл_ашу_терезесі`, `файл_сақтау_терезесі`, `бума_таңдау_терезесі`: a modal panel (on the
/// main thread); the chosen path, `None` when cancelled. `KZA_DIALOG_CLOSE_AFTER=<ms>`: the
/// panel closes by itself and the application does not take the focus (tests).
pub fn dialog(dialog: &crate::dialogs::Dialog) -> Option<String> {
    use crate::dialogs::Dialog;
    let o = Objc::load()?;
    let close_after: Option<f64> = std::env::var("KZA_DIALOG_CLOSE_AFTER")
        .ok()
        .and_then(|v| v.parse().ok());
    unsafe {
        let pool = (o.pool_push)();
        let app: Id = o.m0(o.class("NSApplication"), "sharedApplication");
        let none = std::ptr::null_mut::<c_void>();
        let panel: Id = match dialog {
            Dialog::Save(name) => {
                let panel: Id = o.m0(o.class("NSSavePanel"), "savePanel");
                let _: () = o.m1(panel, "setNameFieldStringValue:", o.string(name));
                panel
            }
            _ => o.m0(o.class("NSOpenPanel"), "openPanel"),
        };
        let folder = *dialog == Dialog::Folder;
        if !matches!(dialog, Dialog::Save(_)) {
            let _: () = o.m1(panel, "setCanChooseFiles:", i8::from(!folder));
            let _: () = o.m1(panel, "setCanChooseDirectories:", i8::from(folder));
            let _: () = o.m1(panel, "setAllowsMultipleSelection:", 0i8);
        }
        let _: () = o.m1(panel, "setCanCreateDirectories:", 1i8);
        if let Dialog::Open(extensions) = dialog {
            if !extensions.is_empty() {
                let types: Id = o.m0(o.class("NSMutableArray"), "array");
                for e in extensions {
                    let _: () = o.m1(types, "addObject:", o.string(e));
                }
                let _: () = o.m1(panel, "setAllowedFileTypes:", types);
            }
        }
        match close_after {
            Some(ms) => {
                // abortModal after the delay, also while the panel runs its modal loop.
                let modes: Id = o.m0(o.class("NSMutableArray"), "array");
                let _: () = o.m1(modes, "addObject:", o.string("kCFRunLoopCommonModes"));
                let f: extern "C" fn(Id, Sel, Sel, Id, f64, Id) = std::mem::transmute(o.msg);
                f(
                    app,
                    o.sel("performSelector:withObject:afterDelay:inModes:"),
                    o.sel("abortModal"),
                    none,
                    ms / 1000.0,
                    modes,
                );
            }
            None => {
                let _: () = o.m1(app, "setActivationPolicy:", 0i64);
                let _: () = o.m1(app, "activateIgnoringOtherApps:", 1i8);
            }
        }
        let response: i64 = o.m0(panel, "runModal");
        let mut path = None;
        if response == 1 {
            let url: Id = o.m0(panel, "URL");
            if !url.is_null() {
                let text: Id = o.m0(url, "path");
                let c: *const c_char = o.m0(text, "UTF8String");
                if !c.is_null() {
                    path = Some(std::ffi::CStr::from_ptr(c).to_string_lossy().into_owned());
                }
            }
        }
        (o.pool_pop)(pool);
        path
    }
}

/// The pasteboard's type for text (`NSPasteboardTypeString`).
const PASTEBOARD_TEXT: &str = "public.utf8-plain-text";

impl Objc {
    /// The general pasteboard, or one of that name (tests: the user's stays as it was).
    unsafe fn pasteboard(&self, name: Option<&str>) -> Id {
        match name {
            None => self.m0(self.class("NSPasteboard"), "generalPasteboard"),
            Some(name) => self.m1(
                self.class("NSPasteboard"),
                "pasteboardWithName:",
                self.string(name),
            ),
        }
    }
}

/// `буферден_оқы()`: the text on the general pasteboard (or the one named); `None` when it
/// holds none.
pub fn clipboard_read(name: Option<&str>) -> Option<String> {
    let o = Objc::load()?;
    unsafe {
        let pool = (o.pool_push)();
        let board = o.pasteboard(name);
        let mut text = None;
        if !board.is_null() {
            let string: Id = o.m1(board, "stringForType:", o.string(PASTEBOARD_TEXT));
            if !string.is_null() {
                let c: *const c_char = o.m0(string, "UTF8String");
                if !c.is_null() {
                    text = Some(std::ffi::CStr::from_ptr(c).to_string_lossy().into_owned());
                }
            }
        }
        (o.pool_pop)(pool);
        text
    }
}

/// `буферге_жаз(мәтін)`: the general pasteboard (or the one named) holds the text, and nothing
/// else, after.
pub fn clipboard_write(name: Option<&str>, text: &str) -> bool {
    let Some(o) = Objc::load() else {
        return false;
    };
    unsafe {
        let pool = (o.pool_push)();
        let board = o.pasteboard(name);
        let mut done = false;
        if !board.is_null() {
            let _: i64 = o.m0(board, "clearContents");
            let f: extern "C" fn(Id, Sel, Id, Id) -> i8 = std::mem::transmute(o.msg);
            done = f(
                board,
                o.sel("setString:forType:"),
                o.string(text),
                o.string(PASTEBOARD_TEXT),
            ) != 0;
        }
        (o.pool_pop)(pool);
        done
    }
}

/// Forgets the pasteboard of that name (made by a test).
#[cfg(test)]
pub fn clipboard_release(name: &str) {
    if let Some(o) = Objc::load() {
        unsafe {
            let pool = (o.pool_push)();
            let _: () = o.m0(o.pasteboard(Some(name)), "releaseGlobally");
            (o.pool_pop)(pool);
        }
    }
}
