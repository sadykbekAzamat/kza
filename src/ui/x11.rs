//! A real window on Linux and other Unix systems, for `kzrunb run`: the X11 protocol spoken
//! straight over the X server's socket (no Xlib, nothing to link or install). Wayland desktops
//! show it through XWayland. The same as the X11 part of `runtime/kza_ui.c`. On macOS it is
//! used only with `KZA_UI_X11=1` (XQuartz, and the tests' stand-in server).

use std::collections::VecDeque;
use std::ffi::c_char;
use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::session::{Action, KEY_END, KEY_HOME, KEY_PAGE_DOWN, KEY_PAGE_UP};
use super::session::{Event, Key, KEY_BACKSPACE, KEY_CTRL, KEY_DELETE, KEY_DOWN, KEY_ENTER};
use super::session::{KEY_ESCAPE, KEY_LEFT, KEY_RIGHT, KEY_SHIFT, KEY_SPACE, KEY_TAB, KEY_UP};

/// Whether a real window is an X11 window here.
pub fn wanted() -> bool {
    cfg!(not(target_os = "macos")) || std::env::var_os("KZA_UI_X11").is_some_and(|v| v == "1")
}

// Predefined atoms.
const ATOM: u32 = 4;
const CARDINAL: u32 = 6;
const RESOURCE_MANAGER: u32 = 23;
const STRING: u32 = 31;
const WM_NAME: u32 = 39;
const WM_CLASS: u32 = 67;

/// The events the window asks for: keys, buttons, motion, exposure, structure, focus.
const EVENT_MASK: u32 = 1 | 2 | 4 | 8 | (1 << 6) | (1 << 15) | (1 << 17) | (1 << 21);

/// A server's answer waits this long at most.
const PATIENCE: Duration = Duration::from_secs(5);

extern "C" {
    fn gethostname(name: *mut c_char, len: usize) -> i32;
}

pub(super) enum Stream {
    Unix(UnixStream),
    Tcp(TcpStream),
}

impl Stream {
    /// The socket, for `poll`.
    fn fd(&self) -> i32 {
        use std::os::fd::AsRawFd;
        match self {
            Stream::Unix(s) => s.as_raw_fd(),
            Stream::Tcp(s) => s.as_raw_fd(),
        }
    }

    pub(super) fn set_nonblocking(&self, on: bool) -> std::io::Result<()> {
        match self {
            Stream::Unix(s) => s.set_nonblocking(on),
            Stream::Tcp(s) => s.set_nonblocking(on),
        }
    }

    pub(super) fn set_read_timeout(&self, timeout: Option<Duration>) -> std::io::Result<()> {
        match self {
            Stream::Unix(s) => s.set_read_timeout(timeout),
            Stream::Tcp(s) => s.set_read_timeout(timeout),
        }
    }

    pub(super) fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Stream::Unix(s) => s.read(buf),
            Stream::Tcp(s) => s.read(buf),
        }
    }

    pub(super) fn write_all(&mut self, buf: &[u8]) -> std::io::Result<()> {
        match self {
            Stream::Unix(s) => s.write_all(buf),
            Stream::Tcp(s) => s.write_all(buf),
        }
    }
}

/// `DISPLAY`: `:0`, `:0.1`, `unix:0`, `host:0`, or a socket's path (`/…/org.xquartz:0`).
/// The stream, the display's number and the screen.
pub(super) fn connect(display: &str) -> Option<(Stream, String, usize)> {
    let colon = display.rfind(':')?;
    let (host, rest) = (&display[..colon], &display[colon + 1..]);
    let (number, screen) = match rest.split_once('.') {
        Some((n, s)) => (n, s.parse().unwrap_or(0)),
        None => (rest, 0),
    };
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let stream = if host.starts_with('/') {
        Stream::Unix(
            UnixStream::connect(display)
                .or_else(|_| UnixStream::connect(host))
                .ok()?,
        )
    } else if host.is_empty() || host == "unix" {
        Stream::Unix(UnixStream::connect(format!("/tmp/.X11-unix/X{number}")).ok()?)
    } else {
        let port = 6000 + number.parse::<u16>().ok()?;
        Stream::Tcp(TcpStream::connect((host, port)).ok()?)
    };
    Some((stream, number.to_string(), screen))
}

fn hostname() -> Vec<u8> {
    let mut name = [0u8; 256];
    // SAFETY: the buffer is as long as we say.
    let ok = unsafe { gethostname(name.as_mut_ptr().cast(), name.len()) } == 0;
    let len = name.iter().position(|&b| b == 0).unwrap_or(0);
    if ok {
        name[..len].to_vec()
    } else {
        Vec::new()
    }
}

/// This display's MIT-MAGIC-COOKIE-1 from `XAUTHORITY` (or `~/.Xauthority`), if there is one.
pub(super) fn cookie(number: &str) -> Option<Vec<u8>> {
    let path = std::env::var_os("XAUTHORITY")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".Xauthority")))?;
    let data = std::fs::read(path).ok()?;
    let host = hostname();
    let mut at = 0;
    let field = |at: &mut usize| -> Option<Vec<u8>> {
        let n = u16::from_be_bytes([*data.get(*at)?, *data.get(*at + 1)?]) as usize;
        let f = data.get(*at + 2..*at + 2 + n)?.to_vec();
        *at += 2 + n;
        Some(f)
    };
    while at + 2 <= data.len() {
        let family = u16::from_be_bytes([data[at], data[at + 1]]);
        at += 2;
        let address = field(&mut at)?;
        let display = field(&mut at)?;
        let name = field(&mut at)?;
        let secret = field(&mut at)?;
        // FamilyWild, or FamilyLocal with this machine's name.
        let ours = family == 0xffff || (family == 256 && address == host);
        if ours
            && (display.is_empty() || display == number.as_bytes())
            && name == b"MIT-MAGIC-COOKIE-1"
        {
            return Some(secret);
        }
    }
    None
}

/// Fills `buf` from the stream; `None` when it ends or fails first.
pub(super) fn read_all(stream: &mut Stream, buf: &mut [u8]) -> Option<()> {
    let mut got = 0;
    while got < buf.len() {
        match stream.read(&mut buf[got..]) {
            Ok(0) => return None,
            Ok(n) => got += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    Some(())
}

/// The first exchange of a connection of its own (the clipboard's, the screen's):
/// authorization, then what the server is like — its setup, without the 8 bytes before it.
pub(super) fn hello(stream: &mut Stream, number: &str) -> Option<Vec<u8>> {
    let secret = cookie(number);
    let (name, data): (&[u8], &[u8]) = match &secret {
        Some(c) => (b"MIT-MAGIC-COOKIE-1", c),
        None => (b"", b""),
    };
    let mut hello = vec![b'l', 0, 11, 0, 0, 0];
    hello.extend((name.len() as u16).to_le_bytes());
    hello.extend((data.len() as u16).to_le_bytes());
    hello.extend([0, 0]);
    hello.extend(name);
    hello.extend(vec![0; pad4(name.len())]);
    hello.extend(data);
    hello.extend(vec![0; pad4(data.len())]);
    stream.write_all(&hello).ok()?;
    stream.set_read_timeout(Some(PATIENCE)).ok()?;
    let mut head = [0u8; 8];
    read_all(stream, &mut head)?;
    let mut s = vec![0u8; u16_at(&head, 6) as usize * 4];
    read_all(stream, &mut s)?;
    (head[0] == 1 && s.len() >= 32).then_some(s)
}

/// The screens in a setup: each one's root window, width and height (pixels).
pub(super) fn screens(s: &[u8]) -> Option<Vec<(u32, u16, u16)>> {
    let (count, formats) = (s[20] as usize, s[21] as usize);
    let mut at = 32 + u16_at(s, 16) as usize;
    at += pad4(at) + formats * 8;
    let mut screens = Vec::new();
    for _ in 0..count {
        let block = s.get(at..at + 40)?;
        screens.push((u32_at(block, 0), u16_at(block, 20), u16_at(block, 22)));
        let depths = block[39] as usize;
        at += 40;
        for _ in 0..depths {
            let visuals = u16_at(s.get(at..at + 8)?, 2) as usize;
            at += 8 + visuals * 24;
        }
    }
    Some(screens)
}

/// `экран_ені()`, `экран_биіктігі()` over X11: the display's screen in points (its pixels over
/// `Xft.dpi`'s scale, as windows count them), asked on a connection of its own that ends at
/// once; `None` without a server. The same as `kza_sys_x11_screen` in `runtime/kza_system.c`.
pub fn screen_size() -> Option<(i64, i64)> {
    let display = std::env::var("DISPLAY").ok().filter(|d| !d.is_empty())?;
    let (mut stream, number, screen) = connect(&display)?;
    let setup = hello(&mut stream, &number)?;
    let screens = screens(&setup)?;
    let &(root, width, height) = screens.get(screen).or(screens.first())?;
    // GetProperty(root, RESOURCE_MANAGER, STRING): the resources, with Xft.dpi.
    let mut request = vec![20u8, 0, 6, 0];
    for v in [root, RESOURCE_MANAGER, STRING, 0, 100_000] {
        request.extend(v.to_le_bytes());
    }
    stream.write_all(&request).ok()?;
    let mut scale = 1.0;
    loop {
        let mut m = [0u8; 32];
        read_all(&mut stream, &mut m)?;
        match m[0] {
            0 => break, // an error: no resources
            1 => {
                let mut rest = vec![0u8; u32_at(&m, 4) as usize * 4];
                read_all(&mut stream, &mut rest)?;
                let len = (u32_at(&m, 16) as usize).min(rest.len());
                scale = dpi_scale(&String::from_utf8_lossy(&rest[..len]));
                break;
            }
            _ => {} // an event
        }
    }
    let points = |pixels: u16| (f64::from(pixels) / scale).round() as i64;
    Some((points(width), points(height)))
}

pub(super) fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn i16_at(b: &[u8], i: usize) -> i16 {
    i16::from_le_bytes([b[i], b[i + 1]])
}

pub(super) fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

pub(super) fn pad4(n: usize) -> usize {
    (4 - n % 4) % 4
}

pub struct Window {
    pub width: f64,
    pub height: f64,
    pub scale: f64,
    stream: Stream,
    nonblocking: bool,
    /// Bytes from the server not yet taken, and requests not yet sent.
    incoming: Vec<u8>,
    out: Vec<u8>,
    /// Messages read while waiting for a reply.
    pending: VecDeque<Vec<u8>>,
    /// The sequence number of the last request.
    seq: u16,
    /// An error came back, or the connection is gone.
    failed: bool,
    lost: bool,
    visible: bool,
    id_base: u32,
    id_mask: u32,
    ids: u32,
    root: u32,
    depth: u8,
    msb_first: bool,
    max_request: usize,
    min_keycode: u8,
    max_keycode: u8,
    per_keycode: usize,
    keysyms: Vec<u32>,
    window: u32,
    gc: u32,
    wm_protocols: u32,
    wm_delete: u32,
    /// The window's size in pixels; the last picture, as the server takes it.
    pixels_w: u16,
    pixels_h: u16,
    image: Vec<u8>,
    image_w: usize,
    image_h: usize,
    /// `терезе_жақтаусыз()`: no decorations; the program's edges resize the window.
    frameless: bool,
    /// Where the left button last went down, on the screen (`терезе_сүйре()` starts there).
    last_root: (i16, i16),
    /// Atoms for the window manager, asked for when the window opens (not while events are
    /// being read).
    wm: WmAtoms,
}

#[derive(Default)]
struct WmAtoms {
    net_wm_name: u32,
    utf8: u32,
    move_resize: u32,
    change_state: u32,
    state: u32,
    maximized_vert: u32,
    maximized_horz: u32,
    theme_variant: u32,
}

impl Window {
    /// Opens a window of `width × height` points, or `None` if no X server takes it.
    /// `focus: false` (a test window) asks the window manager not to give it the keyboard.
    /// `owner`: the X window it belongs to (`WM_TRANSIENT_FOR`: kept above it).
    pub fn open(
        width: f64,
        height: f64,
        title: &str,
        focus: bool,
        frameless: bool,
        owner: Option<u32>,
    ) -> Option<Window> {
        let display = std::env::var("DISPLAY").ok().filter(|d| !d.is_empty())?;
        let (stream, number, screen) = connect(&display)?;
        let mut w = Window {
            width,
            height,
            scale: 1.0,
            stream,
            nonblocking: false,
            incoming: Vec::new(),
            out: Vec::new(),
            pending: VecDeque::new(),
            seq: 0,
            failed: false,
            lost: false,
            visible: false,
            id_base: 0,
            id_mask: 0,
            ids: 0,
            root: 0,
            depth: 24,
            msb_first: false,
            max_request: 0,
            min_keycode: 8,
            max_keycode: 8,
            per_keycode: 0,
            keysyms: Vec::new(),
            window: 0,
            gc: 0,
            wm_protocols: 0,
            wm_delete: 0,
            pixels_w: 0,
            pixels_h: 0,
            image: Vec::new(),
            image_w: 0,
            image_h: 0,
            frameless,
            last_root: (0, 0),
            wm: WmAtoms::default(),
        };
        w.stream.set_read_timeout(Some(PATIENCE)).ok()?;
        w.setup(&number, screen)?;
        w.stream.set_read_timeout(None).ok()?;
        w.load_keymap();
        w.scale = w.screen_scale();
        let wm_protocols = w.atom("WM_PROTOCOLS")?;
        let wm_delete = w.atom("WM_DELETE_WINDOW")?;
        let net_wm_name = w.atom("_NET_WM_NAME")?;
        let utf8 = w.atom("UTF8_STRING")?;
        let user_time = if focus {
            0
        } else {
            w.atom("_NET_WM_USER_TIME")?
        };
        w.wm_protocols = wm_protocols;
        w.wm_delete = wm_delete;
        w.wm = WmAtoms {
            net_wm_name,
            utf8,
            move_resize: w.atom("_NET_WM_MOVERESIZE")?,
            change_state: w.atom("WM_CHANGE_STATE")?,
            state: w.atom("_NET_WM_STATE")?,
            maximized_vert: w.atom("_NET_WM_STATE_MAXIMIZED_VERT")?,
            maximized_horz: w.atom("_NET_WM_STATE_MAXIMIZED_HORZ")?,
            theme_variant: w.atom("_GTK_THEME_VARIANT")?,
        };
        w.pixels_w = (width * w.scale).round().clamp(1.0, 32767.0) as u16;
        w.pixels_h = (height * w.scale).round().clamp(1.0, 32767.0) as u16;
        w.window = w.new_id();
        w.gc = w.new_id();
        // CreateWindow: no background (the picture covers it), the picture stays at the top
        // left when the window grows, and the events above.
        let mut body = Vec::new();
        body.extend(w.window.to_le_bytes());
        body.extend(w.root.to_le_bytes());
        body.extend([0, 0, 0, 0]); // x, y
        body.extend(w.pixels_w.to_le_bytes());
        body.extend(w.pixels_h.to_le_bytes());
        body.extend(0u16.to_le_bytes()); // border
        body.extend(1u16.to_le_bytes()); // InputOutput
        body.extend(0u32.to_le_bytes()); // the parent's visual
        body.extend((0x1u32 | 0x10 | 0x800).to_le_bytes());
        body.extend(0u32.to_le_bytes()); // background: none
        body.extend(1u32.to_le_bytes()); // bit gravity: north-west
        body.extend(EVENT_MASK.to_le_bytes());
        w.request(1, 0, &body);
        let window = w.window;
        w.property(window, WM_NAME, utf8, 8, title.as_bytes());
        w.property(window, net_wm_name, utf8, 8, title.as_bytes());
        w.property(window, WM_CLASS, STRING, 8, b"kza\0KZA\0");
        w.property(window, wm_protocols, ATOM, 32, &wm_delete.to_le_bytes());
        if let Some(owner) = owner {
            // WM_TRANSIENT_FOR (a WINDOW): the owner's window, on its own connection.
            w.property(window, 68, 33, 32, &owner.to_le_bytes());
        }
        if !focus {
            // EWMH: a window whose user time is 0 is not focused when it appears.
            w.property(window, user_time, CARDINAL, 32, &0u32.to_le_bytes());
        }
        if frameless {
            // Motif hints: decorations (flag 2) none — the window manager draws no title bar.
            let motif = w.atom("_MOTIF_WM_HINTS")?;
            let hints: Vec<u8> = [2u32, 0, 0, 0, 0]
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect();
            w.property(window, motif, motif, 32, &hints);
        }
        // The icon in the window's title and the task bar: KZA's (programs take their own).
        if let Some(icon) = super::image::window_icon(crate::icon::kza_png()) {
            let net_wm_icon = w.atom("_NET_WM_ICON")?;
            let bytes: Vec<u8> = icon.iter().flat_map(|v| v.to_le_bytes()).collect();
            w.property(window, net_wm_icon, CARDINAL, 32, &bytes);
        }
        let mut gc = Vec::new();
        gc.extend(w.gc.to_le_bytes());
        gc.extend(window.to_le_bytes());
        gc.extend(0x10000u32.to_le_bytes()); // graphics exposures: off
        gc.extend(0u32.to_le_bytes());
        w.request(55, 0, &gc);
        w.request(8, 0, &window.to_le_bytes()); // MapWindow
                                                // GetInputFocus: once it answers, an error for the requests above would have come.
        w.request(43, 0, &[]);
        w.reply()?;
        if w.failed {
            return None;
        }
        w.visible = true;
        Some(w)
    }

    /// The connection's first exchange: authorization, then what the server is like.
    fn setup(&mut self, number: &str, screen: usize) -> Option<()> {
        let secret = cookie(number);
        let (name, data): (&[u8], &[u8]) = match &secret {
            Some(c) => (b"MIT-MAGIC-COOKIE-1", c),
            None => (b"", b""),
        };
        let mut hello = vec![b'l', 0, 11, 0, 0, 0];
        hello.extend((name.len() as u16).to_le_bytes());
        hello.extend((data.len() as u16).to_le_bytes());
        hello.extend([0, 0]);
        hello.extend(name);
        hello.extend(vec![0; pad4(name.len())]);
        hello.extend(data);
        hello.extend(vec![0; pad4(data.len())]);
        self.stream.write_all(&hello).ok()?;
        let mut head = [0u8; 8];
        self.read_exact(&mut head)?;
        let mut s = vec![0u8; u16_at(&head, 6) as usize * 4];
        self.read_exact(&mut s)?;
        if head[0] != 1 || s.len() < 32 {
            return None;
        }
        self.id_base = u32_at(&s, 4);
        self.id_mask = u32_at(&s, 8);
        self.max_request = u16_at(&s, 18) as usize * 4;
        let screens = s[20] as usize;
        let formats = s[21] as usize;
        self.msb_first = s[22] == 1;
        self.min_keycode = s[26];
        self.max_keycode = s[27];
        let mut at = 32 + u16_at(&s, 16) as usize;
        at += pad4(at);
        // Depths and the size of their pixels.
        let mut bits_per_pixel = Vec::new();
        for _ in 0..formats {
            bits_per_pixel.push((*s.get(at)?, *s.get(at + 1)?));
            at += 8;
        }
        let screen = if screen < screens { screen } else { 0 };
        for i in 0..screens {
            let root = u32_at(s.get(at..at + 40)?, 0);
            let visual = u32_at(&s, at + 32);
            let depth = s[at + 38];
            let depths = s[at + 39] as usize;
            let mut fits = false;
            at += 40;
            for _ in 0..depths {
                let d = *s.get(at)?;
                let visuals = u16_at(s.get(at..at + 8)?, 2) as usize;
                at += 8;
                for _ in 0..visuals {
                    let v = s.get(at..at + 24)?;
                    // TrueColor, 8 bits for each of red, green, blue.
                    if u32_at(v, 0) == visual
                        && d == depth
                        && v[4] == 4
                        && (u32_at(v, 8), u32_at(v, 12), u32_at(v, 16)) == (0xff0000, 0xff00, 0xff)
                    {
                        fits = true;
                    }
                    at += 24;
                }
            }
            if i == screen {
                if !fits || !bits_per_pixel.contains(&(depth, 32)) {
                    return None;
                }
                self.root = root;
                self.depth = depth;
            }
        }
        Some(())
    }

    fn read_exact(&mut self, buf: &mut [u8]) -> Option<()> {
        let mut got = 0;
        while got < buf.len() {
            match self.stream.read(&mut buf[got..]) {
                Ok(0) => return None,
                Ok(n) => got += n,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
        Some(())
    }

    fn new_id(&mut self) -> u32 {
        self.ids += 1;
        self.id_base | ((self.ids << self.id_mask.trailing_zeros()) & self.id_mask)
    }

    /// Queues a request: `opcode`, its one-byte field, then the rest.
    fn request(&mut self, opcode: u8, byte: u8, body: &[u8]) {
        let len = (4 + body.len() + pad4(body.len())) / 4;
        self.out.push(opcode);
        self.out.push(byte);
        self.out.extend((len as u16).to_le_bytes());
        self.out.extend(body);
        self.out.extend(vec![0; pad4(body.len())]);
        self.seq = self.seq.wrapping_add(1);
    }

    /// ChangeProperty: a long value (an icon) in pieces the server takes, the first replacing
    /// what was there, the others added to its end.
    fn property(&mut self, window: u32, property: u32, kind: u32, format: u8, data: &[u8]) {
        let piece = (self.max_request.saturating_sub(24) / 4 * 4).max(4);
        let mut at = 0;
        loop {
            let part = &data[at..(at + piece).min(data.len())];
            let mut body = Vec::new();
            body.extend(window.to_le_bytes());
            body.extend(property.to_le_bytes());
            body.extend(kind.to_le_bytes());
            body.extend([format, 0, 0, 0]);
            body.extend(((part.len() * 8 / format as usize) as u32).to_le_bytes());
            body.extend(part);
            self.request(18, if at == 0 { 0 } else { 2 }, &body);
            at += part.len();
            if at >= data.len() {
                break;
            }
        }
    }

    fn atom(&mut self, name: &str) -> Option<u32> {
        let mut body = Vec::new();
        body.extend((name.len() as u16).to_le_bytes());
        body.extend([0, 0]);
        body.extend(name.as_bytes());
        self.request(16, 0, &body);
        let reply = self.reply()?;
        Some(u32_at(&reply, 8))
    }

    /// The keyboard's keysyms (GetKeyboardMapping).
    fn load_keymap(&mut self) {
        let count = self.max_keycode.saturating_sub(self.min_keycode) + 1;
        self.request(101, 0, &[self.min_keycode, count, 0, 0]);
        if let Some(reply) = self.reply() {
            self.per_keycode = reply[1] as usize;
            self.keysyms = reply[32..]
                .chunks_exact(4)
                .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect();
        }
    }

    /// Xft.dpi from the root window's resources: 96 is 1, 192 is 2.
    fn screen_scale(&mut self) -> f64 {
        let mut body = Vec::new();
        body.extend(self.root.to_le_bytes());
        body.extend(RESOURCE_MANAGER.to_le_bytes());
        body.extend(STRING.to_le_bytes());
        body.extend(0u32.to_le_bytes());
        body.extend(100_000u32.to_le_bytes());
        self.request(20, 0, &body);
        let Some(reply) = self.reply() else {
            return 1.0;
        };
        let len = (u32_at(&reply, 16) as usize).min(reply.len().saturating_sub(32));
        let text = String::from_utf8_lossy(&reply[32..32 + len]);
        dpi_scale(&text)
    }

    /// Sends what is queued.
    fn flush(&mut self) {
        if self.out.is_empty() || self.lost {
            self.out.clear();
            return;
        }
        if self.nonblocking {
            self.nonblocking = false;
            let _ = self.stream.set_nonblocking(false);
        }
        let out = std::mem::take(&mut self.out);
        if self.stream.write_all(&out).is_err() {
            self.lost = true;
        }
    }

    /// Reads more from the server, waiting up to `timeout` (`None`: for as long as it takes).
    /// Whether anything came.
    fn fill(&mut self, timeout: Option<Duration>) -> bool {
        if self.lost {
            return false;
        }
        self.flush();
        let nonblocking = timeout == Some(Duration::ZERO);
        if nonblocking != self.nonblocking {
            self.nonblocking = nonblocking;
            let _ = self.stream.set_nonblocking(nonblocking);
        }
        if !nonblocking {
            let _ = self.stream.set_read_timeout(timeout);
        }
        let mut buf = [0u8; 65536];
        loop {
            match self.stream.read(&mut buf) {
                Ok(0) => {
                    self.lost = true;
                    return false;
                }
                Ok(n) => {
                    self.incoming.extend_from_slice(&buf[..n]);
                    return true;
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    return false;
                }
                Err(_) => {
                    self.lost = true;
                    return false;
                }
            }
        }
    }

    /// The next whole message in what has come: an error, a reply or an event.
    fn take(&mut self) -> Option<Vec<u8>> {
        if self.incoming.len() < 32 {
            return None;
        }
        let size = if self.incoming[0] == 1 {
            32 + u32_at(&self.incoming, 4) as usize * 4
        } else {
            32
        };
        if self.incoming.len() < size {
            return None;
        }
        Some(self.incoming.drain(..size).collect())
    }

    /// The next message, waiting up to `timeout` for it.
    fn next(&mut self, timeout: Option<Duration>) -> Option<Vec<u8>> {
        if let Some(m) = self.pending.pop_front() {
            return Some(m);
        }
        let end = timeout.map(|t| Instant::now() + t);
        loop {
            if let Some(m) = self.take() {
                return Some(m);
            }
            let left = end.map(|e| e.saturating_duration_since(Instant::now()));
            if !self.fill(left) {
                return None;
            }
        }
    }

    /// The reply to the last request; events that come first wait in `pending`.
    fn reply(&mut self) -> Option<Vec<u8>> {
        let end = Instant::now() + PATIENCE;
        loop {
            let m = match self.take() {
                Some(m) => m,
                None => {
                    if !self.fill(Some(end.saturating_duration_since(Instant::now()))) {
                        return None;
                    }
                    continue;
                }
            };
            let seq = u16_at(&m, 2);
            match m[0] {
                0 => {
                    self.failed = true;
                    if seq == self.seq {
                        return None;
                    }
                }
                1 if seq == self.seq => return Some(m),
                1 => {}
                _ => self.pending.push_back(m),
            }
        }
    }

    /// Puts `width × height` pixels (`0xFFRRGGBB`) on the screen.
    pub fn present(&mut self, pixels: *const u32, width: usize, height: usize) {
        // SAFETY: the program's picture has this many pixels and waits until it is shown.
        let pixels = unsafe { std::slice::from_raw_parts(pixels, width * height) };
        self.image.clear();
        self.image.reserve(pixels.len() * 4);
        for &p in pixels {
            let rgb = p & 0xff_ffff;
            self.image.extend(if self.msb_first {
                rgb.to_be_bytes()
            } else {
                rgb.to_le_bytes()
            });
        }
        self.image_w = width;
        self.image_h = height;
        self.put_image();
        self.flush();
    }

    /// PutImage, in as many requests as the server's limit asks for.
    fn put_image(&mut self) {
        let (w, h) = (self.image_w, self.image_h);
        if w == 0 || h == 0 || !self.visible {
            return;
        }
        let row = w * 4;
        let rows = ((self.max_request.saturating_sub(24)) / row).max(1);
        let mut y = 0;
        while y < h {
            let n = rows.min(h - y);
            let mut head = Vec::with_capacity(20);
            head.extend(self.window.to_le_bytes());
            head.extend(self.gc.to_le_bytes());
            head.extend((w as u16).to_le_bytes());
            head.extend((n as u16).to_le_bytes());
            head.extend(0u16.to_le_bytes());
            head.extend((y as u16).to_le_bytes());
            head.extend([0, self.depth, 0, 0]);
            let len = (4 + head.len() + n * row) / 4;
            self.out.extend([72, 2]); // ZPixmap
            self.out.extend((len as u16).to_le_bytes());
            self.out.extend(head);
            self.out
                .extend_from_slice(&self.image[y * row..(y + n) * row]);
            self.seq = self.seq.wrapping_add(1);
            y += n;
        }
    }

    /// In a frameless window, the edge or corner a point (pixels from the top left) is on, as
    /// a direction of `_NET_WM_MOVERESIZE`; none inside, or when the window has a frame.
    fn edge(&self, x: i16, y: i16) -> Option<u32> {
        if !self.frameless {
            return None;
        }
        let border = ((6.0 * self.scale) as i32).max(1);
        let (x, y, w, h) = (
            x as i32,
            y as i32,
            self.pixels_w as i32,
            self.pixels_h as i32,
        );
        let (left, right) = (x < border, x >= w - border);
        let (top, bottom) = (y < border, y >= h - border);
        Some(match (top, bottom, left, right) {
            (true, _, true, _) => 0,
            (true, _, _, true) => 2,
            (_, true, _, true) => 4,
            (_, true, true, _) => 6,
            (true, _, _, _) => 1,
            (_, _, _, true) => 3,
            (_, true, _, _) => 5,
            (_, _, true, _) => 7,
            _ => return None,
        })
    }

    /// A ClientMessage to the window manager (through the root window), about this window.
    fn tell_wm(&mut self, kind: u32, data: [u32; 5]) {
        let mut body = Vec::new();
        body.extend(self.root.to_le_bytes());
        body.extend(((1u32 << 20) | (1 << 19)).to_le_bytes()); // SubstructureRedirect | Notify
        body.extend([33, 32, 0, 0]); // ClientMessage, format 32
        body.extend(self.window.to_le_bytes());
        body.extend(kind.to_le_bytes());
        for v in data {
            body.extend(v.to_le_bytes());
        }
        self.request(25, 0, &body); // SendEvent
    }

    /// `_NET_WM_MOVERESIZE` from where the button went down: `direction` 0–7 the edges and
    /// corners (from the top left, clockwise), 8 a move.
    fn move_resize(&mut self, direction: u32) {
        self.request(27, 0, &0u32.to_le_bytes()); // UngrabPointer: the window manager takes it
        let (x, y) = self.last_root;
        self.tell_wm(self.wm.move_resize, [x as u32, y as u32, direction, 1, 1]);
    }

    /// `терезе_атауы`, `терезе_кішірейт`, `терезе_үлкейт`, `терезе_сүйре`, `терезе_қараңғы`:
    /// requests to the window manager (EWMH, ICCCM).
    pub fn act(&mut self, action: Action) {
        let window = self.window;
        match action {
            Action::Title(title) => {
                let (name, utf8) = (self.wm.net_wm_name, self.wm.utf8);
                self.property(window, WM_NAME, utf8, 8, title.as_bytes());
                self.property(window, name, utf8, 8, title.as_bytes());
            }
            Action::Minimize => self.tell_wm(self.wm.change_state, [3, 0, 0, 0, 0]), // iconic
            Action::Maximize => {
                let (vert, horz) = (self.wm.maximized_vert, self.wm.maximized_horz);
                self.tell_wm(self.wm.state, [2, vert, horz, 1, 0]); // toggle
            }
            Action::Drag => self.move_resize(8),
            Action::Dark(dark) => {
                let text: &[u8] = if dark { b"dark" } else { b"light" };
                let (variant, utf8) = (self.wm.theme_variant, self.wm.utf8);
                self.property(window, variant, utf8, 8, text);
            }
        }
        self.flush();
    }

    pub fn close(&mut self) {
        if self.visible {
            self.visible = false;
            let window = self.window;
            self.request(4, 0, &window.to_le_bytes()); // DestroyWindow
            self.flush();
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible && !self.lost
    }

    /// The X window's id (an owned window names it in `WM_TRANSIENT_FOR`).
    pub fn id(&self) -> u32 {
        self.window
    }

    /// Handles the server's events for `seconds`, or (`wait`) until some input has come — at
    /// most `seconds` (`f64::INFINITY`: no limit). Returns the input, in order;
    /// `Event::Resize` and `Event::Close` too.
    pub fn pump(&mut self, wait: bool, seconds: f64) -> Vec<Event> {
        let mut events = Vec::new();
        let limit = seconds.is_finite();
        let end =
            Instant::now() + Duration::from_secs_f64(if limit { seconds.max(0.0) } else { 0.0 });
        let mut got = false;
        loop {
            let timeout = if wait && !got && !limit {
                None
            } else if !wait || !got {
                Some(end.saturating_duration_since(Instant::now()))
            } else {
                Some(Duration::ZERO)
            };
            let Some(m) = self.next(timeout) else {
                break;
            };
            if self.event(&m, &mut events) {
                got = true;
            }
            if events.last() == Some(&Event::Close) {
                break;
            }
        }
        if self.lost && events.last() != Some(&Event::Close) {
            events.push(Event::Close);
        }
        events
    }

    /// One message from the server; whether it is input for the program.
    fn event(&mut self, m: &[u8], out: &mut Vec<Event>) -> bool {
        let at = |x: i16, y: i16, scale: f64| Event::Mouse(x as f64 / scale, y as f64 / scale);
        match m[0] & 0x7f {
            2 | 3 => {
                let code = m[1];
                let state = u16_at(m, 28);
                if m[0] & 0x7f == 3 {
                    // A held key repeats as a release and a press at the same time: no release.
                    if self.repeats(code, u32_at(m, 4)) {
                        return false;
                    }
                    if let Some(k) = self.key(code) {
                        out.push(Event::KeyUp(k));
                    }
                    return true;
                }
                if let Some(k) = self.key(code) {
                    out.push(Event::KeyDown(k));
                }
                if state & 4 == 0 {
                    if let Some(c) = self.char_of(code, state) {
                        out.push(Event::Text(c.to_string()));
                    }
                }
                true
            }
            4 | 5 => {
                let button = m[1];
                let press = m[0] & 0x7f == 4;
                match button {
                    4 | 5 => {
                        if press {
                            out.push(Event::Scroll(if button == 4 { 1.0 } else { -1.0 }));
                        }
                        press
                    }
                    6 | 7 => false,
                    _ => {
                        if button == 1 && press {
                            self.last_root = (i16_at(m, 20), i16_at(m, 22));
                            // A frameless window: its edges resize it, as a frame's would.
                            if let Some(direction) = self.edge(i16_at(m, 24), i16_at(m, 26)) {
                                self.move_resize(direction);
                                self.flush();
                                return false;
                            }
                        }
                        out.push(at(i16_at(m, 24), i16_at(m, 26), self.scale));
                        if button == 1 {
                            out.push(if press { Event::Press } else { Event::Release });
                        }
                        if button == 3 && press {
                            out.push(Event::RightPress);
                        }
                        true
                    }
                }
            }
            6 => {
                out.push(at(i16_at(m, 24), i16_at(m, 26), self.scale));
                true
            }
            12 => {
                if u32_at(m, 4) == self.window && u16_at(m, 16) == 0 {
                    self.put_image();
                    self.flush();
                }
                false
            }
            22 => {
                let (w, h) = (u16_at(m, 20), u16_at(m, 22));
                if u32_at(m, 8) != self.window || (w, h) == (self.pixels_w, self.pixels_h) {
                    return false;
                }
                self.pixels_w = w;
                self.pixels_h = h;
                self.width = w as f64 / self.scale;
                self.height = h as f64 / self.scale;
                out.push(Event::Resize(self.width, self.height, self.scale));
                true
            }
            33 => {
                if u32_at(m, 8) == self.wm_protocols && u32_at(m, 12) == self.wm_delete {
                    out.push(Event::Close);
                    return true;
                }
                false
            }
            34 => {
                if m[4] == 1 {
                    self.load_keymap();
                }
                false
            }
            _ => false,
        }
    }

    /// Whether the next message is a press of the same key at the same time.
    fn repeats(&mut self, code: u8, time: u32) -> bool {
        if self.pending.is_empty() && self.incoming.len() < 32 {
            self.fill(Some(Duration::ZERO));
        }
        let next = self
            .pending
            .front()
            .map(|m| m.as_slice())
            .or_else(|| self.incoming.get(..32));
        next.is_some_and(|n| n[0] & 0x7f == 2 && n[1] == code && u32_at(n, 4) == time)
    }

    fn keysym(&self, code: u8, column: usize) -> u32 {
        if code < self.min_keycode || column >= self.per_keycode {
            return 0;
        }
        let i = (code - self.min_keycode) as usize * self.per_keycode + column;
        self.keysyms.get(i).copied().unwrap_or(0)
    }

    /// A key by its keysym without modifiers; letters and digits by their place on the
    /// keyboard when the first layout is not Latin.
    fn key(&self, code: u8) -> Option<Key> {
        key_of(self.keysym(code, 0), code)
    }

    /// The character a key press types, by the keyboard's group, Shift, Caps Lock and Num Lock.
    fn char_of(&self, code: u8, state: u16) -> Option<char> {
        let group = [0, 2, 8, 12][((state >> 13) & 3) as usize];
        let base = if self.keysym(code, group) != 0 || self.keysym(code, group + 1) != 0 {
            group
        } else {
            0
        };
        let lower = self.keysym(code, base);
        let upper = match self.keysym(code, base + 1) {
            0 => lower,
            u => u,
        };
        let (shift, lock, numlock) = (state & 1 != 0, state & 2 != 0, state & 0x10 != 0);
        let sym = if numlock && (0xff80..=0xffbd).contains(&upper) {
            if shift {
                lower
            } else {
                upper
            }
        } else if shift ^ (lock && lower != upper && is_letter(lower)) {
            upper
        } else {
            lower
        };
        char::from_u32(unicode(sym)?).filter(|&c| c >= ' ' && c != '\u{7f}')
    }
}

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

#[cfg(any(target_os = "linux", target_os = "android"))]
type NFds = std::ffi::c_ulong;
#[cfg(not(any(target_os = "linux", target_os = "android")))]
type NFds = std::ffi::c_uint;

extern "C" {
    fn poll(fds: *mut PollFd, n: NFds, timeout: i32) -> i32;
}

/// Handles the server's events for all the program's windows (0.10: several), each on its own
/// connection: what has come on each, then `poll` on all of them. `wait`: until some input
/// has come, at most `seconds` (`f64::INFINITY`: no limit); otherwise for `seconds`. The input
/// with its window's number; `Event::Resize` and `Event::Close` too.
pub fn pump(windows: &mut [(usize, &mut Window)], wait: bool, seconds: f64) -> Vec<(usize, Event)> {
    if let [(n, w)] = windows {
        let n = *n;
        return w.pump(wait, seconds).into_iter().map(|e| (n, e)).collect();
    }
    let mut events = Vec::new();
    let limit = seconds.is_finite();
    let end = Instant::now() + Duration::from_secs_f64(if limit { seconds.max(0.0) } else { 0.0 });
    let mut got = false;
    loop {
        let mut closed = false;
        for (n, w) in windows.iter_mut() {
            while let Some(m) = w.next(Some(Duration::ZERO)) {
                let mut out = Vec::new();
                if w.event(&m, &mut out) {
                    got = true;
                }
                let close = out.contains(&Event::Close);
                events.extend(out.into_iter().map(|e| (*n, e)));
                if close {
                    closed = true;
                    break;
                }
            }
            if w.lost && !events.contains(&(*n, Event::Close)) {
                events.push((*n, Event::Close));
                closed = true;
            }
        }
        let left = end.saturating_duration_since(Instant::now());
        if closed || (wait && got) || ((!wait || limit) && left.is_zero()) {
            break;
        }
        let timeout = if wait && !limit {
            -1
        } else {
            left.as_micros().div_ceil(1000).min(i32::MAX as u128) as i32
        };
        let mut fds: Vec<PollFd> = windows
            .iter()
            .map(|(_, w)| PollFd {
                fd: w.stream.fd(),
                events: 1, // POLLIN
                revents: 0,
            })
            .collect();
        // SAFETY: the array is as long as we say; the sockets stay open meanwhile.
        unsafe { poll(fds.as_mut_ptr(), fds.len() as NFds, timeout) };
    }
    events
}

/// `Xft.dpi` in the X resources: the screen's scale (1 to 4).
pub fn dpi_scale(resources: &str) -> f64 {
    for line in resources.lines() {
        if let Some(value) = line.strip_prefix("Xft.dpi:") {
            if let Ok(dpi) = value.trim().parse::<f64>() {
                return (dpi / 96.0).clamp(1.0, 4.0);
            }
        }
    }
    1.0
}

/// X keycodes of Linux (evdev + 8) for digits and letters, from keycode 10.
const PLACES: &[u8; 49] = b"1234567890\0\0\0\0qwertyuiop\0\0\0\0asdfghjkl\0\0\0\0\0zxcvbnm";

/// A key by its keysym (or, for letters and digits, its keycode).
pub fn key_of(sym: u32, code: u8) -> Option<Key> {
    Some(match sym {
        0xff51 => KEY_LEFT,
        0xff52 => KEY_UP,
        0xff53 => KEY_RIGHT,
        0xff54 => KEY_DOWN,
        0x20 => KEY_SPACE,
        0xff0d | 0xff8d => KEY_ENTER,
        0xff1b => KEY_ESCAPE,
        0xff08 => KEY_BACKSPACE,
        0xffff => KEY_DELETE,
        0xff50 | 0xff95 => KEY_HOME,
        0xff57 | 0xff9c => KEY_END,
        0xff55 | 0xff9a => KEY_PAGE_UP,
        0xff56 | 0xff9b => KEY_PAGE_DOWN,
        0xff09 | 0xfe20 => KEY_TAB,
        0xffe1 | 0xffe2 => KEY_SHIFT,
        0xffe3 | 0xffe4 => KEY_CTRL,
        0x30..=0x39 | 0x61..=0x7a => sym as Key,
        0x41..=0x5a => (sym + 32) as Key,
        _ => {
            let c = *PLACES.get((code as usize).checked_sub(10)?)?;
            if c == 0 {
                return None;
            }
            c as Key
        }
    })
}

fn is_letter(sym: u32) -> bool {
    matches!(sym, 0x61..=0x7a | 0xe0..=0xf6 | 0xf8..=0xfe | 0x6a1..=0x6af | 0x6c0..=0x6df)
        || sym >= 0x100_0100
}

/// Cyrillic keysyms 0x6a1–0x6bf, then 0x6c0–0x6df (0x6e0–0x6ff are their capitals).
const CYRILLIC_EXTRA: [u16; 31] = [
    0x452, 0x453, 0x451, 0x454, 0x455, 0x456, 0x457, 0x458, 0x459, 0x45a, 0x45b, 0x45c, 0x491,
    0x45e, 0x45f, 0x2116, 0x402, 0x403, 0x401, 0x404, 0x405, 0x406, 0x407, 0x408, 0x409, 0x40a,
    0x40b, 0x40c, 0x490, 0x40e, 0x40f,
];
const CYRILLIC: [u16; 32] = [
    0x44e, 0x430, 0x431, 0x446, 0x434, 0x435, 0x444, 0x433, 0x445, 0x438, 0x439, 0x43a, 0x43b,
    0x43c, 0x43d, 0x43e, 0x43f, 0x44f, 0x440, 0x441, 0x442, 0x443, 0x436, 0x432, 0x44c, 0x44b,
    0x437, 0x448, 0x44d, 0x449, 0x447, 0x44a,
];

/// The character of a keysym: Latin-1, Cyrillic (Kazakh letters come as Unicode keysyms),
/// the keypad, and every Unicode keysym.
pub fn unicode(sym: u32) -> Option<u32> {
    Some(match sym {
        0x20..=0x7e | 0xa0..=0xff => sym,
        0x6a1..=0x6bf => CYRILLIC_EXTRA[(sym - 0x6a1) as usize] as u32,
        0x6c0..=0x6df => CYRILLIC[(sym - 0x6c0) as usize] as u32,
        0x6e0..=0x6ff => CYRILLIC[(sym - 0x6e0) as usize] as u32 - 0x20,
        0xff80 => 0x20,
        0xffaa => '*' as u32,
        0xffab => '+' as u32,
        0xffad => '-' as u32,
        0xffae => '.' as u32,
        0xffaf => '/' as u32,
        0xffb0..=0xffb9 => '0' as u32 + (sym - 0xffb0),
        0x100_0100..=0x110_ffff => sym - 0x100_0000,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keysyms_become_characters() {
        let text: String = [0x61, 0x6c6, 0x6e6, 0x6a6, 0x10004d9, 0x6b0, 0xffb7, 0xff51]
            .iter()
            .filter_map(|&s| unicode(s).and_then(char::from_u32))
            .collect();
        assert_eq!(text, concat!("a", "фФіә№7")); // a Latin "a" first
        assert_eq!(key_of(0x61, 38), Some('a' as Key));
        assert_eq!(key_of(0x6c6, 38), Some('a' as Key)); // a Cyrillic first layout
        assert_eq!(key_of(0xff51, 113), Some(KEY_LEFT));
        assert_eq!(key_of(0xffbe, 67), None); // F1
        assert_eq!(dpi_scale("Xft.antialias:\t1\nXft.dpi:\t192\n"), 2.0);
        assert_eq!(dpi_scale("Xcursor.size: 24\n"), 1.0);
    }
}
