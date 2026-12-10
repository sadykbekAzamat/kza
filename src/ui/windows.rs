//! A real window on Windows, for `kzrunb run`: Win32 and GDI, the same as the Windows part of
//! `runtime/kza_ui.c`. Everything here runs on the main thread (`ui::host`). The DPI
//! functions are looked up at run time: `kzrunb` must start on Windows versions without them.
#![allow(non_snake_case, clippy::upper_case_acronyms)]

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::session::{Action, KEY_END, KEY_HOME, KEY_PAGE_DOWN, KEY_PAGE_UP};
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
#[derive(Default)]
struct MONITORINFO {
    cbSize: DWORD,
    rcMonitor: RECT,
    rcWork: RECT,
    dwFlags: DWORD,
}

#[repr(C)]
struct MARGINS {
    left: i32,
    right: i32,
    top: i32,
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
    fn LoadIconW(instance: HANDLE, name: *const u16) -> HANDLE;
    fn GetClientRect(hwnd: HWND, r: *mut RECT) -> BOOL;
    fn AdjustWindowRectEx(r: *mut RECT, style: DWORD, menu: BOOL, ex: DWORD) -> BOOL;
    fn SetWindowPos(hwnd: HWND, after: HWND, x: i32, y: i32, cx: i32, cy: i32, flags: UINT)
        -> BOOL;
    fn SetCapture(hwnd: HWND) -> HWND;
    fn ReleaseCapture() -> BOOL;
    fn IsWindowVisible(hwnd: HWND) -> BOOL;
    fn IsZoomed(hwnd: HWND) -> BOOL;
    fn SetWindowTextW(hwnd: HWND, text: *const u16) -> BOOL;
    fn GetCursorPos(p: *mut POINT) -> BOOL;
    fn GetWindowRect(hwnd: HWND, r: *mut RECT) -> BOOL;
    fn SendMessageW(hwnd: HWND, msg: UINT, wp: WPARAM, lp: LPARAM) -> LRESULT;
    fn MonitorFromWindow(hwnd: HWND, flags: DWORD) -> HANDLE;
    fn GetMonitorInfoW(monitor: HANDLE, info: *mut MONITORINFO) -> BOOL;
    fn GetActiveWindow() -> HWND;
    fn OpenClipboard(owner: HWND) -> BOOL;
    fn CloseClipboard() -> BOOL;
    fn EmptyClipboard() -> BOOL;
    fn GetClipboardData(format: UINT) -> HANDLE;
    fn SetClipboardData(format: UINT, memory: HANDLE) -> HANDLE;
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
    fn LoadLibraryW(name: *const u16) -> HANDLE;
    fn GlobalAlloc(flags: UINT, bytes: usize) -> HANDLE;
    fn GlobalLock(memory: HANDLE) -> *mut c_void;
    fn GlobalUnlock(memory: HANDLE) -> BOOL;
    fn GlobalSize(memory: HANDLE) -> usize;
    fn GlobalFree(memory: HANDLE) -> HANDLE;
}

const WS_OVERLAPPEDWINDOW: DWORD = 0x00CF_0000;
const WS_POPUP: DWORD = 0x8000_0000;
const SW_MAXIMIZE: i32 = 3;
const SW_MINIMIZE: i32 = 6;
const SW_RESTORE: i32 = 9;
const SWP_FRAMECHANGED: UINT = 0x0020;
const WM_NCCALCSIZE: UINT = 0x0083;
const WM_NCHITTEST: UINT = 0x0084;
const WM_NCLBUTTONDOWN: UINT = 0x00A1;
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
const WM_RBUTTONDOWN: UINT = 0x0204;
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
    /// `терезе_жақтаусыз()`: the whole window is the client area.
    frameless: Cell<bool>,
}

thread_local! {
    /// Each window's state by its `HWND` (0.10: several windows).
    static STATES: RefCell<Vec<(HWND, Rc<State>)>> = const { RefCell::new(Vec::new()) };
    /// The state of the window being created: its messages come before its `HWND` is known.
    static CREATING: RefCell<Option<Rc<State>>> = const { RefCell::new(None) };
    /// The window class is registered once.
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
}

/// The state of a window of this program.
fn state_of(hwnd: HWND) -> Option<Rc<State>> {
    STATES
        .with(|states| {
            states
                .borrow()
                .iter()
                .find(|(h, _)| *h == hwnd)
                .map(|(_, s)| s.clone())
        })
        .or_else(|| CREATING.with(|c| c.borrow().clone()))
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
        0x24 => KEY_HOME,
        0x23 => KEY_END,
        0x21 => KEY_PAGE_UP,
        0x22 => KEY_PAGE_DOWN,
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

/// A frameless window (`терезе_жақтаусыз()`): no title bar or frame of its own, but the system
/// still resizes it by its edges; maximized, it fills the monitor's work area.
unsafe fn frameless_message(hwnd: HWND, msg: UINT, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    let s = state_of(hwnd)?;
    let (frameless, scale) = (s.frameless.get(), s.scale.get());
    if !frameless {
        return None;
    }
    match msg {
        WM_NCCALCSIZE if wp != 0 => {
            if IsZoomed(hwnd) != 0 {
                let mut info = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as DWORD,
                    ..MONITORINFO::default()
                };
                let monitor = MonitorFromWindow(hwnd, 2); // the nearest
                if GetMonitorInfoW(monitor, &mut info) != 0 {
                    *(lp as *mut RECT) = info.rcWork; // NCCALCSIZE_PARAMS.rgrc[0]
                }
            }
            Some(0)
        }
        WM_NCHITTEST => {
            let (x, y) = (
                (lp & 0xFFFF) as u16 as i16 as i32,
                ((lp >> 16) & 0xFFFF) as u16 as i16 as i32,
            );
            let mut r = RECT::default();
            GetWindowRect(hwnd, &mut r);
            let border = ((6.0 * scale) as i32).max(1);
            if IsZoomed(hwnd) != 0 {
                return Some(1); // HTCLIENT
            }
            let (left, right) = (x < r.left + border, x >= r.right - border);
            let (top, bottom) = (y < r.top + border, y >= r.bottom - border);
            Some(match (top, bottom, left, right) {
                (true, _, true, _) => 13, // HTTOPLEFT
                (true, _, _, true) => 14, // HTTOPRIGHT
                (_, true, true, _) => 16, // HTBOTTOMLEFT
                (_, true, _, true) => 17, // HTBOTTOMRIGHT
                (true, _, _, _) => 12,    // HTTOP
                (_, true, _, _) => 15,    // HTBOTTOM
                (_, _, true, _) => 10,    // HTLEFT
                (_, _, _, true) => 11,    // HTRIGHT
                _ => 1,                   // HTCLIENT
            })
        }
        _ => None,
    }
}

/// A function of `dwmapi.dll` (Windows Vista and later), looked up at run time.
unsafe fn dwm(name: &[u8]) -> *mut c_void {
    let dll = LoadLibraryW(wide("dwmapi.dll").as_ptr());
    if dll.is_null() {
        std::ptr::null_mut()
    } else {
        GetProcAddress(dll, name.as_ptr())
    }
}

/// `DwmSetWindowAttribute(hwnd, attribute, &value, 4)`: whether it worked.
unsafe fn dwm_attribute(hwnd: HWND, attribute: DWORD, value: i32) -> bool {
    let f = dwm(b"DwmSetWindowAttribute\0");
    if f.is_null() {
        return false;
    }
    let f: unsafe extern "system" fn(HWND, DWORD, *const c_void, DWORD) -> i32 =
        std::mem::transmute(f);
    f(hwnd, attribute, &value as *const i32 as *const c_void, 4) == 0
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: UINT, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some(result) = frameless_message(hwnd, msg, wp, lp) {
        return result;
    }
    let handled = state_of(hwnd).is_some_and(|s| {
        let s = &*s;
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
            WM_RBUTTONDOWN => {
                emit(s, Event::Mouse(x, y));
                emit(s, Event::RightPress);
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
    state: Rc<State>,
    /// The client area in points, and pixels per point.
    pub width: f64,
    pub height: f64,
    pub scale: f64,
}

impl Window {
    /// Opens a window; `None` when it cannot. `focus`: come to the front (not test windows).
    /// `frameless`: no title bar or frame of the system's (`терезе_жақтаусыз()`). `owner`: the
    /// window it belongs to (`терезе_аш(…, иесі)`): it stays above it and goes with it.
    pub fn open(
        width: f64,
        height: f64,
        title: &str,
        focus: bool,
        frameless: bool,
        owner: Option<&Window>,
    ) -> Option<Window> {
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
                // The program's own icon (resource 1), if it has one.
                hIcon: LoadIconW(instance, 1 as *const u16),
                hCursor: LoadCursorW(std::ptr::null_mut(), 32512 as *const u16), // IDC_ARROW
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            if !REGISTERED.with(Cell::get) {
                if RegisterClassExW(&wc) == 0 {
                    return None;
                }
                REGISTERED.with(|r| r.set(true));
            }
            let title = wide(&title.replace('\0', ""));
            let style = if frameless {
                WS_OVERLAPPEDWINDOW | WS_POPUP
            } else {
                WS_OVERLAPPEDWINDOW
            };
            let state = Rc::new(State::default());
            state.frameless.set(frameless);
            CREATING.with(|c| *c.borrow_mut() = Some(state.clone()));
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                100,
                100,
                owner.map_or(std::ptr::null_mut(), |o| o.hwnd),
                std::ptr::null_mut(),
                instance,
                std::ptr::null_mut(),
            );
            CREATING.with(|c| *c.borrow_mut() = None);
            if hwnd.is_null() {
                return None;
            }
            STATES.with(|states| states.borrow_mut().push((hwnd, state.clone())));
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
            if !frameless {
                AdjustWindowRectEx(&mut r, WS_OVERLAPPEDWINDOW, 0, 0);
            }
            state.scale.set(scale);
            if frameless {
                // The system's shadow and rounded corners (Windows 11) without its frame.
                let extend = dwm(b"DwmExtendFrameIntoClientArea\0");
                if !extend.is_null() {
                    let f: unsafe extern "system" fn(HWND, *const MARGINS) -> i32 =
                        std::mem::transmute(extend);
                    f(
                        hwnd,
                        &MARGINS {
                            left: 1,
                            right: 1,
                            top: 1,
                            bottom: 1,
                        },
                    );
                }
                dwm_attribute(hwnd, 33, 2); // DWMWA_WINDOW_CORNER_PREFERENCE: round
            }
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            measure(hwnd, &state);
            state.ready.set(true);
            ShowWindow(hwnd, if focus { SW_SHOW } else { SW_SHOWNOACTIVATE });
            if focus {
                SetForegroundWindow(hwnd);
            }
            let (width, height) = (state.width.get(), state.height.get());
            Some(Window {
                hwnd,
                state,
                width,
                height,
                scale,
            })
        }
    }

    /// Puts `width × height` pixels (`0xFFRRGGBB`) on the screen.
    pub fn present(&self, pixels: *const u32, width: usize, height: usize) {
        self.state.shown.set((pixels as usize, width, height));
        unsafe {
            let dc = GetDC(self.hwnd);
            if !dc.is_null() {
                blit(self.hwnd, dc, &self.state);
                ReleaseDC(self.hwnd, dc);
            }
        }
    }

    pub fn close(&self) {
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    /// `терезе_атауы`, `терезе_кішірейт`, `терезе_үлкейт`, `терезе_сүйре`, `терезе_қараңғы`.
    pub fn act(&mut self, action: Action) {
        unsafe {
            match action {
                Action::Title(title) => {
                    SetWindowTextW(self.hwnd, wide(&title.replace('\0', "")).as_ptr());
                }
                Action::Minimize => {
                    ShowWindow(self.hwnd, SW_MINIMIZE);
                }
                Action::Maximize => {
                    let zoomed = IsZoomed(self.hwnd) != 0;
                    ShowWindow(self.hwnd, if zoomed { SW_RESTORE } else { SW_MAXIMIZE });
                }
                Action::Drag => {
                    // The system moves the window as if its title bar were held (Aero Snap
                    // too), until the button goes up.
                    let mut p = POINT::default();
                    GetCursorPos(&mut p);
                    ReleaseCapture();
                    let at = ((p.y as u16 as LPARAM) << 16) | p.x as u16 as LPARAM;
                    SendMessageW(self.hwnd, WM_NCLBUTTONDOWN, 2, at); // HTCAPTION
                }
                Action::Dark(dark) => {
                    // DWMWA_USE_IMMERSIVE_DARK_MODE: 20, or 19 before Windows 10 20H1.
                    if !dwm_attribute(self.hwnd, 20, dark as i32) {
                        dwm_attribute(self.hwnd, 19, dark as i32);
                    }
                    SetWindowPos(
                        self.hwnd,
                        std::ptr::null_mut(),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED | 0x0001,
                    );
                }
            }
        }
    }

    pub fn is_visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd) != 0 }
    }

    /// The size the window procedure last saw.
    fn update(&mut self) {
        self.width = self.state.width.get();
        self.height = self.state.height.get();
        self.scale = self.state.scale.get();
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let hwnd = self.hwnd;
        STATES.with(|states| states.borrow_mut().retain(|(h, _)| *h != hwnd));
    }
}

/// Handles the thread's messages — every window's — for `seconds`, or (`wait`) until some input
/// has come to any window, at most `seconds` (`f64::INFINITY`: no limit). The input with its
/// window's number, in order per window; `Event::Resize` and `Event::Close` too.
pub fn pump(windows: &mut [(usize, &mut Window)], wait: bool, seconds: f64) -> Vec<(usize, Event)> {
    let limit = seconds.is_finite();
    let end = Instant::now() + Duration::from_secs_f64(if limit { seconds.max(0.0) } else { 0.0 });
    for (_, w) in windows.iter() {
        w.state.input.set(false);
    }
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        loop {
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let input = windows.iter().any(|(_, w)| w.state.input.get());
            let closed = windows
                .iter()
                .any(|(_, w)| w.state.events.borrow().contains(&Event::Close));
            if closed {
                break;
            }
            if wait {
                if input {
                    break;
                }
                let timeout = if limit {
                    let left = end.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        break;
                    }
                    // Rounded up: a millisecond short would wake once more for nothing.
                    left.as_micros().div_ceil(1000) as DWORD
                } else {
                    INFINITE
                };
                MsgWaitForMultipleObjects(0, std::ptr::null(), 0, timeout, QS_ALLINPUT);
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
    let mut events = Vec::new();
    for (n, w) in windows.iter_mut() {
        events.extend(w.state.events.take().into_iter().map(|e| (*n, e)));
        w.update();
    }
    events
}

#[repr(C)]
struct OPENFILENAMEW {
    lStructSize: DWORD,
    hwndOwner: HWND,
    hInstance: HANDLE,
    lpstrFilter: *const u16,
    lpstrCustomFilter: *mut u16,
    nMaxCustFilter: DWORD,
    nFilterIndex: DWORD,
    lpstrFile: *mut u16,
    nMaxFile: DWORD,
    lpstrFileTitle: *mut u16,
    nMaxFileTitle: DWORD,
    lpstrInitialDir: *const u16,
    lpstrTitle: *const u16,
    Flags: DWORD,
    nFileOffset: u16,
    nFileExtension: u16,
    lpstrDefExt: *const u16,
    lCustData: LPARAM,
    lpfnHook: *mut c_void,
    lpTemplateName: *const u16,
    pvReserved: *mut c_void,
    dwReserved: DWORD,
    FlagsEx: DWORD,
}

#[repr(C)]
struct BROWSEINFOW {
    hwndOwner: HWND,
    pidlRoot: *mut c_void,
    pszDisplayName: *mut u16,
    lpszTitle: *const u16,
    ulFlags: UINT,
    lpfn: *mut c_void,
    lParam: LPARAM,
    iImage: i32,
}

/// A function of a system library, looked up at run time.
unsafe fn system_function(dll: &str, name: &[u8]) -> *mut c_void {
    let lib = LoadLibraryW(wide(dll).as_ptr());
    if lib.is_null() {
        std::ptr::null_mut()
    } else {
        GetProcAddress(lib, name.as_ptr())
    }
}

/// The text before the first NUL.
fn from_wide(text: &[u16]) -> String {
    let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end])
}

/// `файл_ашу_терезесі`, `файл_сақтау_терезесі`, `бума_таңдау_терезесі`: the system's dialog,
/// modal over the active window; the chosen path, `None` when cancelled.
pub fn dialog(dialog: &crate::dialogs::Dialog) -> Option<String> {
    use crate::dialogs::Dialog;
    unsafe {
        let owner = GetActiveWindow();
        if *dialog == Dialog::Folder {
            let browse = system_function("shell32.dll", b"SHBrowseForFolderW\0");
            let path_of = system_function("shell32.dll", b"SHGetPathFromIDListW\0");
            let init = system_function("ole32.dll", b"CoInitializeEx\0");
            let free = system_function("ole32.dll", b"CoTaskMemFree\0");
            if browse.is_null() || path_of.is_null() || init.is_null() || free.is_null() {
                return None;
            }
            let browse: unsafe extern "system" fn(*const BROWSEINFOW) -> *mut c_void =
                std::mem::transmute(browse);
            let path_of: unsafe extern "system" fn(*mut c_void, *mut u16) -> BOOL =
                std::mem::transmute(path_of);
            let init: unsafe extern "system" fn(*mut c_void, DWORD) -> i32 =
                std::mem::transmute(init);
            let free: unsafe extern "system" fn(*mut c_void) = std::mem::transmute(free);
            init(std::ptr::null_mut(), 2); // COINIT_APARTMENTTHREADED, for the new dialog style
            let mut name = [0u16; 260];
            let title = wide("Буманы таңдаңыз");
            let info = BROWSEINFOW {
                hwndOwner: owner,
                pidlRoot: std::ptr::null_mut(),
                pszDisplayName: name.as_mut_ptr(),
                lpszTitle: title.as_ptr(),
                ulFlags: 0x0001 | 0x0040, // BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE
                lpfn: std::ptr::null_mut(),
                lParam: 0,
                iImage: 0,
            };
            let list = browse(&info);
            if list.is_null() {
                return None;
            }
            let mut path = [0u16; 260];
            let ok = path_of(list, path.as_mut_ptr());
            free(list);
            return (ok != 0).then(|| from_wide(&path));
        }
        let save = matches!(dialog, Dialog::Save(_));
        let function = system_function(
            "comdlg32.dll",
            if save {
                b"GetSaveFileNameW\0"
            } else {
                b"GetOpenFileNameW\0"
            },
        );
        if function.is_null() {
            return None;
        }
        let function: unsafe extern "system" fn(*mut OPENFILENAMEW) -> BOOL =
            std::mem::transmute(function);
        let mut file = vec![0u16; 32768];
        if let Dialog::Save(name) = dialog {
            let name: Vec<u16> = name.replace('\0', "").encode_utf16().take(32000).collect();
            file[..name.len()].copy_from_slice(&name);
        }
        let mut filter = String::new();
        if let Dialog::Open(extensions) = dialog {
            if !extensions.is_empty() {
                let patterns: Vec<String> = extensions.iter().map(|e| format!("*.{e}")).collect();
                let patterns = patterns.join(";");
                filter.push_str(&format!("Файлдар ({patterns})\0{patterns}\0"));
            }
        }
        filter.push_str("Барлық файлдар (*.*)\0*.*\0\0");
        let filter: Vec<u16> = filter.encode_utf16().collect();
        let mut ofn: OPENFILENAMEW = std::mem::zeroed();
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as DWORD;
        ofn.hwndOwner = owner;
        ofn.lpstrFilter = filter.as_ptr();
        ofn.nFilterIndex = 1;
        ofn.lpstrFile = file.as_mut_ptr();
        ofn.nMaxFile = file.len() as DWORD;
        // OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST, and OFN_OVERWRITEPROMPT (saving)
        // or OFN_FILEMUSTEXIST (opening)
        ofn.Flags = 0x0008_0000 | 0x0008 | 0x0800 | if save { 0x0002 } else { 0x1000 };
        (function(&mut ofn) != 0).then(|| from_wide(&file))
    }
}

const CF_UNICODETEXT: UINT = 13;
const GMEM_MOVEABLE: UINT = 0x0002;

/// Opens the clipboard with no owner window (nothing is ever sent to this program), waiting a
/// little while another program has it open.
unsafe fn open_clipboard() -> bool {
    for _ in 0..20 {
        if OpenClipboard(std::ptr::null_mut()) != 0 {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

/// `буферден_оқы()`: the clipboard's text (`None`: it holds none); `Err` when another program
/// keeps it open.
pub fn clipboard_read() -> Result<Option<String>, ()> {
    unsafe {
        if !open_clipboard() {
            return Err(());
        }
        let mut text = None;
        let data = GetClipboardData(CF_UNICODETEXT);
        if !data.is_null() {
            let p = GlobalLock(data) as *const u16;
            if !p.is_null() {
                let units = std::slice::from_raw_parts(p, GlobalSize(data) / 2);
                text = Some(from_wide(units));
                GlobalUnlock(data);
            }
        }
        CloseClipboard();
        Ok(text)
    }
}

/// `буферге_жаз(мәтін)` (lines already end in `\r\n`): the clipboard holds the text and
/// nothing else after; the error says why not.
pub fn clipboard_write(text: &str) -> Result<(), String> {
    unsafe {
        let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let memory = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2);
        if memory.is_null() {
            return Err(crate::clipboard::NOT_WRITTEN.into());
        }
        let p = GlobalLock(memory) as *mut u16;
        if p.is_null() {
            GlobalFree(memory);
            return Err(crate::clipboard::NOT_WRITTEN.into());
        }
        std::ptr::copy_nonoverlapping(units.as_ptr(), p, units.len());
        GlobalUnlock(memory);
        if !open_clipboard() {
            GlobalFree(memory);
            return Err(crate::clipboard::BUSY.into());
        }
        EmptyClipboard();
        // Once set, the memory is the system's.
        let set = !SetClipboardData(CF_UNICODETEXT, memory).is_null();
        CloseClipboard();
        if set {
            Ok(())
        } else {
            GlobalFree(memory);
            Err(crate::clipboard::NOT_WRITTEN.into())
        }
    }
}
