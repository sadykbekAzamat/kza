//! A real window on Windows, for `kzrunb run`: Win32 and GDI, the same as the Windows part of
//! `runtime/kza_ui.c`. Everything here runs on the main thread (`ui::host`). The DPI
//! functions are looked up at run time: `kzrunb` must start on Windows versions without them.
#![allow(non_snake_case, clippy::upper_case_acronyms)]

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::time::{Duration, Instant};

use super::session::{Event, Key, KEY_BACKSPACE, KEY_CTRL, KEY_DELETE, KEY_DOWN, KEY_ENTER};
use super::session::{KEY_ESCAPE, KEY_LEFT, KEY_RIGHT, KEY_SHIFT, KEY_SPACE, KEY_TAB, KEY_UP};

type HWND = *mut c_void;
type HANDLE = *mut c_void;
type WPARAM = usize;
type LPARAM = isize;
type LRESULT = isize;
type UINT = u32;
type DWORD = u32;
type BOOL = i32;
type WNDPROC = unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT;

#[repr(C)]
struct WNDCLASSEXW {
    cbSize: UINT,
    style: UINT,
    lpfnWndProc: Option<WNDPROC>,
    cbClsExtra: i32,
    cbWndExtra: i32,
    hInstance: HANDLE,
    hIcon: HANDLE,
    hCursor: HANDLE,
    hbrBackground: HANDLE,
    lpszMenuName: *const u16,
    lpszClassName: *const u16,
    hIconSm: HANDLE,
}

#[repr(C)]
#[derive(Default)]
struct POINT {
    x: i32,
    y: i32,
}

#[repr(C)]
struct MSG {
    hwnd: HWND,
    message: UINT,
    wParam: WPARAM,
    lParam: LPARAM,
    time: DWORD,
    pt: POINT,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct RECT {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct PAINTSTRUCT {
    hdc: HANDLE,
    fErase: BOOL,
    rcPaint: RECT,
    fRestore: BOOL,
    fIncUpdate: BOOL,
    rgbReserved: [u8; 32],
}

#[repr(C)]
struct BITMAPINFOHEADER {
    biSize: u32,
    biWidth: i32,
    biHeight: i32,
    biPlanes: u16,
    biBitCount: u16,
    biCompression: u32,
    biSizeImage: u32,
    biXPelsPerMeter: i32,
    biYPelsPerMeter: i32,
    biClrUsed: u32,
    biClrImportant: u32,
}

#[repr(C)]
struct BITMAPINFO {
    bmiHeader: BITMAPINFOHEADER,
    bmiColors: [u32; 1],
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassExW(wc: *const WNDCLASSEXW) -> u16;
    fn CreateWindowExW(
        ex: DWORD,
        class: *const u16,
        title: *const u16,
        style: DWORD,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: HWND,
        menu: HANDLE,
        instance: HANDLE,
        param: *mut c_void,
    ) -> HWND;
    fn DefWindowProcW(hwnd: HWND, msg: UINT, wp: WPARAM, lp: LPARAM) -> LRESULT;
    fn PeekMessageW(msg: *mut MSG, hwnd: HWND, min: UINT, max: UINT, remove: UINT) -> BOOL;
    fn TranslateMessage(msg: *const MSG) -> BOOL;
    fn DispatchMessageW(msg: *const MSG) -> LRESULT;
    fn MsgWaitForMultipleObjects(
        n: DWORD,
        handles: *const HANDLE,
        all: BOOL,
        ms: DWORD,
        mask: DWORD,
    ) -> DWORD;
    fn GetDC(hwnd: HWND) -> HANDLE;
    fn ReleaseDC(hwnd: HWND, dc: HANDLE) -> i32;
    fn BeginPaint(hwnd: HWND, ps: *mut PAINTSTRUCT) -> HANDLE;
    fn EndPaint(hwnd: HWND, ps: *const PAINTSTRUCT) -> BOOL;
    fn ShowWindow(hwnd: HWND, cmd: i32) -> BOOL;
    fn SetForegroundWindow(hwnd: HWND) -> BOOL;
    fn LoadCursorW(instance: HANDLE, name: *const u16) -> HANDLE;
    fn GetClientRect(hwnd: HWND, r: *mut RECT) -> BOOL;
    fn AdjustWindowRectEx(r: *mut RECT, style: DWORD, menu: BOOL, ex: DWORD) -> BOOL;
    fn SetWindowPos(hwnd: HWND, after: HWND, x: i32, y: i32, cx: i32, cy: i32, flags: UINT)
        -> BOOL;
    fn SetCapture(hwnd: HWND) -> HWND;
    fn ReleaseCapture() -> BOOL;
    fn IsWindowVisible(hwnd: HWND) -> BOOL;
}

#[link(name = "gdi32")]
extern "system" {
    fn StretchDIBits(
        dc: HANDLE,
        xd: i32,
        yd: i32,
        wd: i32,
        hd: i32,
        xs: i32,
        ys: i32,
        ws: i32,
        hs: i32,
        bits: *const c_void,
        info: *const BITMAPINFO,
        usage: UINT,
        rop: DWORD,
    ) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> HANDLE;
    fn GetProcAddress(module: HANDLE, name: *const u8) -> *mut c_void;
}

const WS_OVERLAPPEDWINDOW: DWORD = 0x00CF_0000;
const CW_USEDEFAULT: i32 = i32::MIN;
const SW_HIDE: i32 = 0;
const SW_SHOW: i32 = 5;
const SW_SHOWNOACTIVATE: i32 = 4;
const PM_REMOVE: UINT = 1;
const QS_ALLINPUT: DWORD = 0x04FF;
const INFINITE: DWORD = u32::MAX;
const SWP_NOMOVE: UINT = 0x0002;
const SWP_NOZORDER: UINT = 0x0004;
const SWP_NOACTIVATE: UINT = 0x0010;
const WM_SIZE: UINT = 0x0005;
const WM_PAINT: UINT = 0x000F;
const WM_CLOSE: UINT = 0x0010;
const WM_ERASEBKGND: UINT = 0x0014;
const WM_KEYDOWN: UINT = 0x0100;
const WM_KEYUP: UINT = 0x0101;
const WM_CHAR: UINT = 0x0102;
const WM_SYSKEYDOWN: UINT = 0x0104;
const WM_SYSKEYUP: UINT = 0x0105;
const WM_MOUSEMOVE: UINT = 0x0200;
const WM_LBUTTONDOWN: UINT = 0x0201;
const WM_LBUTTONUP: UINT = 0x0202;
const WM_MOUSEWHEEL: UINT = 0x020A;
const WM_DPICHANGED: UINT = 0x02E0;

/// What the window procedure has seen: it may run inside other calls (`SetWindowPos` sends
/// `WM_SIZE` at once), so only cells, borrowed for a moment.
#[derive(Default)]
struct State {
    ready: Cell<bool>,
    input: Cell<bool>,
    width: Cell<f64>,
    height: Cell<f64>,
    scale: Cell<f64>,
    high: Cell<u16>,
    shown: Cell<(usize, usize, usize)>,
    events: RefCell<Vec<Event>>,
}

thread_local! {
    static STATE: State = State::default();
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn key(vk: WPARAM) -> Option<Key> {
    Some(match vk {
        0x41..=0x5A => (vk as Key) - 0x41 + 'a' as Key,
        0x30..=0x39 => vk as Key,
        0x25 => KEY_LEFT,
        0x27 => KEY_RIGHT,
        0x26 => KEY_UP,
        0x28 => KEY_DOWN,
        0x20 => KEY_SPACE,
        0x0D => KEY_ENTER,
        0x1B => KEY_ESCAPE,
        0x08 => KEY_BACKSPACE,
        0x2E => KEY_DELETE,
        0x09 => KEY_TAB,
        0x10 => KEY_SHIFT,
        0x11 => KEY_CTRL,
        _ => return None,
    })
}

fn emit(s: &State, event: Event) {
    s.events.borrow_mut().push(event);
    s.input.set(true);
}

/// The client area changed (size or scale): report the new size.
unsafe fn measure(hwnd: HWND, s: &State) {
    let mut r = RECT::default();
    GetClientRect(hwnd, &mut r);
    if r.right <= 0 || r.bottom <= 0 {
        return; // minimized
    }
    let scale = s.scale.get();
    let (w, h) = (r.right as f64 / scale, r.bottom as f64 / scale);
    if w != s.width.get() || h != s.height.get() {
        s.width.set(w);
        s.height.set(h);
        if s.ready.get() {
            emit(s, Event::Resize(w, h, scale));
        }
    }
}

unsafe fn blit(hwnd: HWND, dc: HANDLE, s: &State) {
    let (pixels, width, height) = s.shown.get();
    if pixels == 0 {
        return;
    }
    let mut r = RECT::default();
    GetClientRect(hwnd, &mut r);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32), // the top row first
            biPlanes: 1,
            biBitCount: 32,
            biCompression: 0, // BI_RGB
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        },
        bmiColors: [0],
    };
    StretchDIBits(
        dc,
        0,
        0,
        r.right,
        r.bottom,
        0,
        0,
        width as i32,
        height as i32,
        pixels as *const c_void,
        &info,
        0,
        0x00CC_0020, // SRCCOPY
    );
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: UINT, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let handled = STATE.with(|s| {
        if !s.ready.get() {
            return false;
        }
        let scale = s.scale.get();
        let x = (lp & 0xFFFF) as u16 as i16 as f64 / scale;
        let y = ((lp >> 16) & 0xFFFF) as u16 as i16 as f64 / scale;
        match msg {
            WM_CLOSE => {
                ShowWindow(hwnd, SW_HIDE);
                emit(s, Event::Close);
                true
            }
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
                emit(s, Event::Mouse(x, y));
                if msg == WM_LBUTTONDOWN {
                    SetCapture(hwnd);
                    emit(s, Event::Press);
                }
                if msg == WM_LBUTTONUP {
                    ReleaseCapture();
                    emit(s, Event::Release);
                }
                true
            }
            WM_MOUSEWHEEL => {
                emit(
                    s,
                    Event::Scroll(((wp >> 16) & 0xFFFF) as u16 as i16 as f64 / 120.0),
                );
                true
            }
            WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
                let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
                if let Some(k) = key(wp) {
                    emit(
                        s,
                        if down {
                            Event::KeyDown(k)
                        } else {
                            Event::KeyUp(k)
                        },
                    );
                }
                // Alt+F4 and the other system keys go on to Windows.
                msg == WM_KEYDOWN || msg == WM_KEYUP
            }
            WM_CHAR => {
                let unit = wp as u32;
                let c = match unit {
                    0xD800..=0xDBFF => {
                        s.high.set(unit as u16);
                        return true;
                    }
                    0xDC00..=0xDFFF => {
                        let high = s.high.replace(0) as u32;
                        if high == 0 {
                            return true;
                        }
                        0x10000 + ((high - 0xD800) << 10) + (unit - 0xDC00)
                    }
                    _ => unit,
                };
                s.high.set(0);
                if let Some(ch) = char::from_u32(c).filter(|&ch| ch >= ' ' && ch != '\u{7f}') {
                    emit(s, Event::Text(ch.to_string()));
                }
                true
            }
            WM_SIZE => {
                measure(hwnd, s);
                true
            }
            WM_DPICHANGED => {
                let r = *(lp as *const RECT);
                s.scale.set(((wp >> 16) & 0xFFFF) as f64 / 96.0);
                s.width.set(0.0); // report the size again, at the new scale
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                measure(hwnd, s);
                true
            }
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(hwnd, &mut ps);
                blit(hwnd, dc, s);
                EndPaint(hwnd, &ps);
                true
            }
            WM_ERASEBKGND => true,
            _ => false,
        }
    });
    if handled {
        if msg == WM_ERASEBKGND {
            1
        } else {
            0
        }
    } else {
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

pub struct Window {
    hwnd: HWND,
    /// The client area in points, and pixels per point.
    pub width: f64,
    pub height: f64,
    pub scale: f64,
}

impl Window {
    /// Opens the window; `None` when it cannot. `focus`: come to the front (not test windows).
    pub fn open(width: f64, height: f64, title: &str, focus: bool) -> Option<Window> {
        unsafe {
            let user = GetModuleHandleW(wide("user32.dll").as_ptr());
            let lookup = |name: &[u8]| -> *mut c_void {
                if user.is_null() {
                    std::ptr::null_mut()
                } else {
                    GetProcAddress(user, name.as_ptr())
                }
            };
            let set_awareness = lookup(b"SetProcessDpiAwarenessContext\0");
            if !set_awareness.is_null() {
                let f: unsafe extern "system" fn(HANDLE) -> BOOL =
                    std::mem::transmute(set_awareness);
                f(-4isize as HANDLE); // per monitor, v2
            }
            let instance = GetModuleHandleW(std::ptr::null());
            let class = wide("kza-window");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
                style: 0x0001 | 0x0002, // CS_VREDRAW | CS_HREDRAW
                lpfnWndProc: Some(window_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: instance,
                hIcon: std::ptr::null_mut(),
                hCursor: LoadCursorW(std::ptr::null_mut(), 32512 as *const u16), // IDC_ARROW
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            if RegisterClassExW(&wc) == 0 {
                return None;
            }
            let title = wide(&title.replace('\0', ""));
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                100,
                100,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null_mut(),
            );
            if hwnd.is_null() {
                return None;
            }
            let dpi_for_window = lookup(b"GetDpiForWindow\0");
            let scale = if dpi_for_window.is_null() {
                1.0
            } else {
                let f: unsafe extern "system" fn(HWND) -> UINT =
                    std::mem::transmute(dpi_for_window);
                f(hwnd) as f64 / 96.0
            };
            let scale = if scale > 0.0 { scale } else { 1.0 };
            let mut r = RECT {
                left: 0,
                top: 0,
                right: (width * scale + 0.5) as i32,
                bottom: (height * scale + 0.5) as i32,
            };
            AdjustWindowRectEx(&mut r, WS_OVERLAPPEDWINDOW, 0, 0);
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            STATE.with(|s| {
                s.scale.set(scale);
                measure(hwnd, s);
                s.ready.set(true);
            });
            ShowWindow(hwnd, if focus { SW_SHOW } else { SW_SHOWNOACTIVATE });
            if focus {
                SetForegroundWindow(hwnd);
            }
            let (width, height) = STATE.with(|s| (s.width.get(), s.height.get()));
            Some(Window {
                hwnd,
                width,
                height,
                scale,
            })
        }
    }

    /// Puts `width × height` pixels (`0xFFRRGGBB`) on the screen.
    pub fn present(&self, pixels: *const u32, width: usize, height: usize) {
        STATE.with(|s| s.shown.set((pixels as usize, width, height)));
        unsafe {
            let dc = GetDC(self.hwnd);
            if !dc.is_null() {
                STATE.with(|s| blit(self.hwnd, dc, s));
                ReleaseDC(self.hwnd, dc);
            }
        }
    }

    pub fn close(&self) {
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    pub fn is_visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd) != 0 }
    }

    /// Handles the window's messages for `seconds`, or (`wait`) until some input has come.
    /// Returns the input, in order; `Event::Resize` and `Event::Close` too.
    pub fn pump(&mut self, wait: bool, seconds: f64) -> Vec<Event> {
        let end = Instant::now() + Duration::from_secs_f64(seconds.max(0.0));
        STATE.with(|s| s.input.set(false));
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            loop {
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let (input, closed) =
                    STATE.with(|s| (s.input.get(), s.events.borrow().contains(&Event::Close)));
                if closed {
                    break;
                }
                if wait {
                    if input {
                        break;
                    }
                    MsgWaitForMultipleObjects(0, std::ptr::null(), 0, INFINITE, QS_ALLINPUT);
                } else {
                    let left = end.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        break;
                    }
                    MsgWaitForMultipleObjects(
                        0,
                        std::ptr::null(),
                        0,
                        left.as_millis() as DWORD,
                        QS_ALLINPUT,
                    );
                }
            }
        }
        let (events, width, height, scale) = STATE.with(|s| {
            (
                s.events.take(),
                s.width.get(),
                s.height.get(),
                s.scale.get(),
            )
        });
        self.width = width;
        self.height = height;
        self.scale = scale;
        events
    }
}
