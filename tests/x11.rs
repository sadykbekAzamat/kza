//! X11 windows (`src/ui/x11.rs` and the X11 part of `runtime/kza_ui.c`) against a stand-in X
//! server: a thread here that speaks enough of the protocol. It checks what the program asks
//! for (authorization, the window and its properties, every picture, pixel for pixel), sends
//! input (the mouse, the wheel, Latin, Cyrillic and Kazakh keys, a held key, the window
//! manager's close button), exposes and resizes the window, and does all this at a normal and
//! a doubled scale, for `kzrunb run` and for the compiled program alike. Runs on macOS too
//! (`KZA_UI_X11=1`); on Linux the CI also opens a real window under Xvfb.

#![cfg(unix)]

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const ROOT: u32 = 0x100;
const VISUAL: u32 = 0x21;
const MAX_REQUEST: usize = 4096; // in 4-byte units: pictures come in several pieces

fn work_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("kza-x11-tests");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// What the stand-in server saw.
#[derive(Default, Debug)]
struct Report {
    auth: Vec<u8>,
    properties: HashMap<String, Vec<u8>>,
    /// The FNV-1a hash of each picture (the program's frames), in order.
    frames: Vec<u64>,
    /// Pictures sent again after an Expose: whether each was the last frame.
    repaints: Vec<bool>,
    destroyed: bool,
    /// The window the program created on this connection.
    window: u32,
    window_size: (u16, u16),
    /// Messages to the window manager (SendEvent to the root): their type and data.
    wm_messages: Vec<(String, [u32; 5])>,
    /// UngrabPointer requests.
    ungrabs: usize,
    problems: Vec<String>,
}

/// One message of the server: an event of 32 bytes.
fn event(kind: u8, detail: u8, fields: &[(usize, u32, usize)]) -> [u8; 32] {
    let mut e = [0u8; 32];
    e[0] = kind;
    e[1] = detail;
    for &(at, value, size) in fields {
        e[at..at + size].copy_from_slice(&value.to_le_bytes()[..size]);
    }
    e
}

fn key(kind: u8, code: u8, time: u32, state: u16, window: u32) -> [u8; 32] {
    event(
        kind,
        code,
        &[
            (4, time, 4),
            (8, ROOT, 4),
            (12, window, 4),
            (28, state as u32, 2),
            (30, 1, 1),
        ],
    )
}

fn pointer(kind: u8, button: u8, x: i16, y: i16, window: u32) -> [u8; 32] {
    event(
        kind,
        button,
        &[
            (8, ROOT, 4),
            (12, window, 4),
            // On the screen the window stands at (100, 200).
            (20, (x + 100) as u16 as u32, 2),
            (22, (y + 200) as u16 as u32, 2),
            (24, x as u16 as u32, 2),
            (26, y as u16 as u32, 2),
            (30, 1, 1),
        ],
    )
}

fn configure(window: u32, w: u16, h: u16) -> [u8; 32] {
    event(
        22,
        0,
        &[
            (4, window, 4),
            (8, window, 4),
            (20, w as u32, 2),
            (22, h as u32, 2),
        ],
    )
}

fn expose(window: u32, w: u16, h: u16) -> [u8; 32] {
    event(
        12,
        0,
        &[(4, window, 4), (12, w as u32, 2), (14, h as u32, 2)],
    )
}

fn fnv(pixels: &[u32]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &p in pixels {
        h = (h ^ (0xff00_0000 | p) as u64).wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// The keyboard: 4 keysyms for each keycode from 8 to 255.
fn keymap() -> Vec<u32> {
    let mut map = vec![0u32; 248 * 4];
    let mut set = |code: usize, syms: [u32; 4]| {
        map[(code - 8) * 4..(code - 8) * 4 + 4].copy_from_slice(&syms)
    };
    set(38, [0x61, 0x41, 0x6c6, 0x6e6]); // a A ф Ф
    set(52, [0x7a, 0x5a, 0x10004d9, 0x10004d8]); // z Z ә Ә
    set(113, [0xff51, 0, 0, 0]); // Left
    set(117, [0xff56, 0, 0, 0]); // Page Down
    set(50, [0xffe1, 0, 0, 0]); // Shift
    map
}

/// Input for the program, in points (the server scales it).
#[derive(Clone, Copy)]
enum Input {
    Motion(i16, i16),
    Button(bool, u8, i16, i16),
    Key(bool, u8, u32, u16),
    Resize(u16, u16),
    Expose,
    Close,
    /// The server waits this many milliseconds before it sends what follows.
    Wait(u64),
}

/// What to send after each frame (by its number).
type Plan = Vec<(usize, Vec<Input>)>;

struct Server {
    stream: UnixStream,
    seq: u16,
    atoms: HashMap<String, u32>,
    window: u32,
    size: (u16, u16),
    picture: Vec<u32>,
    expecting_repaint: bool,
    dpi: u32,
    /// Events to send at a time to come (after `Input::Wait`).
    later: Option<(Instant, Vec<u8>)>,
    report: Report,
}

impl Server {
    fn read(&mut self, n: usize) -> Option<Vec<u8>> {
        let mut b = vec![0u8; n];
        self.stream.read_exact(&mut b).ok()?;
        Some(b)
    }

    fn reply(&mut self, byte: u8, body: &[u8]) {
        let mut r = vec![1, byte];
        r.extend(self.seq.to_le_bytes());
        let extra = body.len().saturating_sub(24);
        r.extend(((extra / 4) as u32).to_le_bytes());
        r.extend(body);
        r.resize(32 + extra, 0);
        self.stream.write_all(&r).unwrap();
    }

    fn setup(&mut self, id_base: u32) -> Option<()> {
        let head = self.read(12)?;
        if head[0] != b'l' || u16_at(&head, 2) != 11 {
            self.report
                .problems
                .push("setup: not little-endian X11".into());
        }
        let (n, d) = (u16_at(&head, 6) as usize, u16_at(&head, 8) as usize);
        let name = self.read(n + (4 - n % 4) % 4)?;
        let data = self.read(d + (4 - d % 4) % 4)?;
        if n > 0 && &name[..n] != b"MIT-MAGIC-COOKIE-1" {
            self.report
                .problems
                .push("setup: another authorization".into());
        }
        self.report.auth = data[..d].to_vec();
        let hello = server_hello_with(id_base);
        self.stream.write_all(&hello).ok()?;
        for (name, atom) in [("RESOURCE_MANAGER", 23), ("WM_NAME", 39), ("WM_CLASS", 67)] {
            self.atoms.insert(name.into(), atom);
        }
        Some(())
    }
}

/// The server's answer to a connection's setup: one screen of 1920×1080, TrueColor 24 bits in
/// 32-bit pixels, requests up to `MAX_REQUEST`.
fn server_hello() -> Vec<u8> {
    server_hello_with(0x0040_0000)
}

/// The same with the ids of a connection of its own (0.10: a window each).
fn server_hello_with(id_base: u32) -> Vec<u8> {
    let mut s = Vec::new();
    s.extend(1u32.to_le_bytes()); // release
    s.extend(id_base.to_le_bytes()); // resource ids
    s.extend(0x001f_ffffu32.to_le_bytes());
    s.extend(0u32.to_le_bytes());
    s.extend(8u16.to_le_bytes()); // vendor
    s.extend((MAX_REQUEST as u16).to_le_bytes());
    s.extend([1, 2, 0, 0, 32, 32, 8, 255, 0, 0, 0, 0]);
    s.extend(b"KZA test");
    s.extend([1, 1, 32, 0, 0, 0, 0, 0]); // formats: depth 1, depth 24 in 32 bits
    s.extend([24, 32, 32, 0, 0, 0, 0, 0]);
    s.extend(ROOT.to_le_bytes());
    s.extend(0x20u32.to_le_bytes());
    s.extend(0xff_ffffu32.to_le_bytes());
    s.extend(0u32.to_le_bytes());
    s.extend(0u32.to_le_bytes());
    for v in [1920u16, 1080, 508, 286, 1, 1] {
        s.extend(v.to_le_bytes());
    }
    s.extend(VISUAL.to_le_bytes());
    s.extend([0, 0, 24, 1]); // root depth 24, one depth
    s.extend([24, 0, 1, 0, 0, 0, 0, 0]);
    s.extend(VISUAL.to_le_bytes());
    s.extend([4, 8, 0, 1]); // TrueColor
    for mask in [0xff0000u32, 0xff00, 0xff, 0] {
        s.extend(mask.to_le_bytes());
    }
    let mut hello = vec![1, 0, 11, 0, 0, 0];
    hello.extend(((s.len() / 4) as u16).to_le_bytes());
    hello.extend(s);
    hello
}

/// Serves one program, sending `plan` after its frames; what it saw.
fn serve(listener: UnixListener, dpi: u32, plan: Plan) -> Report {
    listener.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    let stream = loop {
        match listener.accept() {
            Ok((s, _)) => break s,
            Err(e) if e.kind() == ErrorKind::WouldBlock && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(e) => {
                return Report {
                    problems: vec![format!("no connection: {e}")],
                    ..Report::default()
                }
            }
        }
    };
    serve_stream(stream, dpi, plan, 0x0040_0000)
}

/// Serves the windows of one program until `done`, a connection each (0.10): connection `i`
/// gets `plans[i]` and ids of its own; what each saw, in the order they came.
fn serve_many(
    listener: UnixListener,
    dpi: u32,
    plans: Vec<Plan>,
    done: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Vec<Report> {
    listener.set_nonblocking(true).unwrap();
    let mut plans = plans.into_iter();
    let mut threads = Vec::new();
    while !done.load(std::sync::atomic::Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
                let plan = plans.next().unwrap_or_default();
                let base = 0x0040_0000 + threads.len() as u32 * 0x0020_0000;
                threads.push(thread::spawn(move || serve_stream(stream, dpi, plan, base)));
            }
            Err(_) => thread::sleep(Duration::from_millis(5)),
        }
    }
    threads.into_iter().map(|t| t.join().unwrap()).collect()
}

/// Serves a connection, sending `plan` after its frames; what it saw.
fn serve_stream(stream: UnixStream, dpi: u32, plan: Plan, id_base: u32) -> Report {
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    let mut server = Server {
        stream,
        seq: 0,
        atoms: HashMap::new(),
        window: 0,
        size: (0, 0),
        picture: Vec::new(),
        expecting_repaint: false,
        report: Report::default(),
        dpi,
        later: None,
    };
    if server.setup(id_base).is_none() {
        server.report.problems.push("setup failed".into());
        return server.report;
    }
    // Requests are read on a thread of their own, so that the program is never kept from
    // sending while the server waits to send something (`Input::Wait`).
    let mut reader = server.stream.try_clone().unwrap();
    let (requests, incoming) = mpsc::channel();
    thread::spawn(move || loop {
        let mut head = [0u8; 4];
        if reader.read_exact(&mut head).is_err() {
            break;
        }
        let len = u16_at(&head, 2) as usize * 4;
        let mut body = vec![0u8; len.saturating_sub(4)];
        if !(4..=MAX_REQUEST * 4).contains(&len)
            || reader.read_exact(&mut body).is_err()
            || requests.send(Ok((head, body))).is_err()
        {
            let _ = requests.send(Err(format!("request {}: length {len}", head[0])));
            break;
        }
    });
    loop {
        let timeout = match &server.later {
            Some((when, _)) => when.saturating_duration_since(Instant::now()),
            None => Duration::from_secs(30),
        };
        match incoming.recv_timeout(timeout) {
            Ok(Ok((head, body))) => {
                server.seq = server.seq.wrapping_add(1);
                server.request(head[0], head[1], &body, &plan);
            }
            Ok(Err(problem)) => {
                server.report.problems.push(problem);
                break;
            }
            Err(mpsc::RecvTimeoutError::Timeout) if server.later.is_some() => {}
            Err(_) => break,
        }
        if server
            .later
            .as_ref()
            .is_some_and(|(when, _)| *when <= Instant::now())
        {
            let (_, bytes) = server.later.take().unwrap();
            server.stream.write_all(&bytes).unwrap();
        }
    }
    server.report
}

impl Server {
    fn request(&mut self, opcode: u8, byte: u8, b: &[u8], plan: &Plan) {
        match opcode {
            16 => {
                let name = String::from_utf8_lossy(&b[4..4 + u16_at(b, 0) as usize]).into_owned();
                let next = 100 + self.atoms.len() as u32;
                let atom = *self.atoms.entry(name).or_insert(next);
                let mut body = vec![0u8; 24];
                body[0..4].copy_from_slice(&atom.to_le_bytes());
                self.reply(0, &body);
            }
            101 => {
                let (first, count) = (b[0] as usize, b[1] as usize);
                if first != 8 || count != 248 {
                    self.report
                        .problems
                        .push(format!("keyboard {first} {count}"));
                }
                let mut body = vec![0u8; 24];
                for s in keymap() {
                    body.extend(s.to_le_bytes());
                }
                self.reply(4, &body);
            }
            20 => {
                if u32_at(b, 0) != ROOT || u32_at(b, 4) != 23 {
                    self.report
                        .problems
                        .push("GetProperty: not the resources".into());
                }
                let text = format!("Xft.antialias:\t1\nXft.dpi:\t{}\n", self.dpi);
                let mut body = vec![0u8; 24];
                body[0..4].copy_from_slice(&31u32.to_le_bytes());
                body[8..12].copy_from_slice(&(text.len() as u32).to_le_bytes());
                body.extend(text.as_bytes());
                body.resize(24 + text.len().div_ceil(4) * 4, 0);
                self.reply(8, &body);
            }
            43 => self.reply(0, &[0u8; 24]),
            1 => {
                self.window = u32_at(b, 0);
                self.report.window = self.window;
                self.size = (u16_at(b, 12), u16_at(b, 14));
                self.report.window_size = self.size;
                if u32_at(b, 4) != ROOT || byte != 0 || u32_at(b, 24) != 0x811 {
                    self.report.problems.push("CreateWindow: unexpected".into());
                }
                self.picture = vec![0; self.size.0 as usize * self.size.1 as usize];
            }
            18 => {
                let name = self
                    .atoms
                    .iter()
                    .find(|(_, &v)| v == u32_at(b, 4))
                    .map(|(k, _)| k.clone())
                    .unwrap_or_else(|| format!("atom {}", u32_at(b, 4)));
                let format = b[12] as usize;
                let n = u32_at(b, 16) as usize * format / 8;
                let value = self.report.properties.entry(name).or_default();
                match byte {
                    0 => *value = b[20..20 + n].to_vec(),
                    2 => value.extend(&b[20..20 + n]),
                    _ => self.report.problems.push("ChangeProperty: prepend".into()),
                }
            }
            55 => {}
            8 => {
                // Mapped: the window manager confirms the size, as many do.
                let e = configure(self.window, self.size.0, self.size.1);
                self.stream.write_all(&e).unwrap();
            }
            72 => self.put_image(byte, b, plan),
            4 => self.report.destroyed = true,
            25 => {
                // SendEvent: a ClientMessage about our window to the root, for the window manager.
                let e = &b[8..40];
                if u32_at(b, 0) != ROOT || e[0] != 33 || e[1] != 32 || u32_at(e, 4) != self.window {
                    self.report.problems.push("SendEvent: unexpected".into());
                }
                let kind = u32_at(e, 8);
                let name = self
                    .atoms
                    .iter()
                    .find(|(_, &v)| v == kind)
                    .map(|(k, _)| k.clone())
                    .unwrap_or_default();
                let data = [0, 1, 2, 3, 4].map(|k| u32_at(e, 12 + 4 * k));
                // Atoms in the data by name (as numbers they differ from run to run).
                self.report.wm_messages.push((name, data));
            }
            27 => self.report.ungrabs += 1,
            _ => self.report.problems.push(format!("request {opcode}")),
        }
    }

    fn put_image(&mut self, format: u8, b: &[u8], plan: &Plan) {
        let (w, h) = (u16_at(b, 8) as usize, u16_at(b, 10) as usize);
        let y0 = u16_at(b, 14) as usize;
        let (fw, fh) = (self.size.0 as usize, self.size.1 as usize);
        if format != 2 || b[17] != 24 || u16_at(b, 12) != 0 || w != fw || y0 + h > fh {
            self.report
                .problems
                .push(format!("PutImage {w}x{h} at {y0} into {fw}x{fh}"));
            return;
        }
        for (i, px) in b[20..20 + w * h * 4].chunks_exact(4).enumerate() {
            self.picture[y0 * w + i] = u32::from_le_bytes([px[0], px[1], px[2], 0]);
        }
        if y0 + h < fh {
            return;
        }
        let hash = fnv(&self.picture);
        if self.expecting_repaint {
            self.expecting_repaint = false;
            let same = self.report.frames.last() == Some(&hash);
            self.report.repaints.push(same);
            return;
        }
        self.report.frames.push(hash);
        let n = self.report.frames.len();
        let mut out = Vec::new();
        let mut wait = None;
        for (_, inputs) in plan.iter().filter(|(f, _)| *f == n) {
            for &input in inputs {
                if let Input::Wait(ms) = input {
                    // What comes after goes later; meanwhile the program's requests are read.
                    self.stream.write_all(&out).unwrap();
                    out.clear();
                    wait = Some(Instant::now() + Duration::from_millis(ms));
                    continue;
                }
                let mut e = self.event_for(input);
                e[2..4].copy_from_slice(&self.seq.to_le_bytes());
                out.extend(e);
            }
        }
        match wait {
            Some(when) => self.later = Some((when, out)),
            // One write: the program reads a frame's events together.
            None => self.stream.write_all(&out).unwrap(),
        }
    }
}

impl Server {
    /// The event for `input`: this window, its atoms, the scale.
    fn event_for(&mut self, input: Input) -> [u8; 32] {
        let s = self.dpi as i16 / 96;
        let window = self.window;
        match input {
            Input::Motion(x, y) => pointer(6, 0, x * s, y * s, window),
            Input::Button(press, button, x, y) => {
                pointer(if press { 4 } else { 5 }, button, x * s, y * s, window)
            }
            Input::Key(press, code, time, state) => {
                key(if press { 2 } else { 3 }, code, time, state, window)
            }
            Input::Resize(w, h) => {
                self.size = (w * s as u16, h * s as u16);
                self.picture = vec![0; self.size.0 as usize * self.size.1 as usize];
                configure(window, self.size.0, self.size.1)
            }
            Input::Expose => {
                self.expecting_repaint = true;
                expose(window, self.size.0, self.size.1)
            }
            Input::Close => {
                let protocols = self.atoms["WM_PROTOCOLS"];
                let delete = self.atoms["WM_DELETE_WINDOW"];
                event(
                    33,
                    32,
                    &[(4, window, 4), (8, protocols, 4), (12, delete, 4)],
                )
            }
            Input::Wait(_) => unreachable!(),
        }
    }
}

/// Runs `command` against a stand-in server on a socket of its own; its output and what the
/// server saw.
fn against_server(
    name: &str,
    mut command: Command,
    dpi: u32,
    cookie: Option<&[u8]>,
    plan: Plan,
) -> (Output, Report) {
    let dir = work_dir();
    let socket = dir.join(format!("{name}:0"));
    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).unwrap();
    let xauthority = dir.join(format!("{name}.Xauthority"));
    match cookie {
        Some(secret) => {
            // FamilyWild, any address, display 0.
            let mut entry = vec![0xff, 0xff, 0, 0, 0, 1, b'0', 0, 18];
            entry.extend(b"MIT-MAGIC-COOKIE-1");
            entry.extend((secret.len() as u16).to_be_bytes());
            entry.extend(secret);
            std::fs::write(&xauthority, entry).unwrap();
        }
        None => {
            let _ = std::fs::remove_file(&xauthority);
        }
    }
    let server = thread::spawn(move || serve(listener, dpi, plan));
    let output = command
        .env("DISPLAY", &socket)
        .env("XAUTHORITY", &xauthority)
        .env("KZA_UI_X11", "1")
        .env("KZA_UI_TRACE", "1")
        .env("NO_COLOR", "1")
        .env_remove("KZA_UI_HEADLESS")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let report = server.join().unwrap();
    let _ = std::fs::remove_file(&socket);
    (output, report)
}

/// The frames a program traced (`KZA_UI_TRACE`): their hashes.
fn traced(stderr: &str) -> Vec<u64> {
    stderr
        .lines()
        .filter_map(|l| l.strip_prefix("кадр "))
        .map(|l| u64::from_str_radix(l.split(' ').nth(1).unwrap(), 16).unwrap())
        .collect()
}

/// `kzrunb build`; `None` when there is no C compiler.
fn build(source: &Path, name: &str) -> Option<PathBuf> {
    let exe = work_dir().join(name);
    let out = Command::new(env!("CARGO_BIN_EXE_kzrunb"))
        .arg("build")
        .arg(source)
        .arg("-o")
        .arg(&exe)
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    if out.status.code() == Some(3) {
        assert!(
            std::env::var_os("KZA_REQUIRE_CC").is_none(),
            "no C compiler"
        );
        eprintln!("skipped: no C compiler");
        return None;
    }
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    Some(exe)
}

const PROGRAM: &str = r##"терезе(200, 120, "Сынақ: ә");
айнымалы басылды = 0;
айнымалы жазу = "";
әзірге терезе_ашық_па() {
    фон("#f5f6f8");
    егер тінтуір_жіберілді() { басылды = басылды + 1; }
    тіктөртбұрыш(тінтуір_х() - 10, тінтуір_у() - 10, 20, 20, "көк", 4);
    жазу = жазу + енгізілген_мәтін();
    егер перне_басылды("бет төмен") { жазу = жазу + "↓"; }
    егер тінтуір_оң_басылды() { жазу = жазу + "о"; }
    мәтін_сал(жазу, 8, 8, 16, "қара");
    жаз(тінтуір_х(), тінтуір_у(), тінтуір_басулы(), перне_басулы("сол"), перне_басылды("a"), айналдыру(), терезе_ені());
    оқиға_күт();
}
жаз("соңы", басылды, жазу);
"##;

/// What the program prints with [`plan`].
const EXPECTED: &str = "0.0 0.0 жалған жалған жалған 0.0 200
50.0 60.0 жалған жалған жалған 0.0 200
50.0 60.0 ақиқат жалған жалған 0.0 200
50.0 60.0 жалған жалған жалған 0.0 200
50.0 60.0 жалған жалған ақиқат 0.0 200
50.0 60.0 жалған жалған ақиқат 0.0 200
50.0 60.0 жалған ақиқат жалған 0.0 200
50.0 60.0 жалған ақиқат жалған 1.0 200
50.0 60.0 жалған жалған жалған 0.0 200
50.0 60.0 жалған жалған жалған 0.0 300
соңы 1 a↓офӘ
";

fn plan() -> Plan {
    use Input::*;
    vec![
        (1, vec![Motion(50, 60)]),
        // An Expose first: the same picture again, then the press.
        (2, vec![Expose, Button(true, 1, 50, 60)]),
        (3, vec![Button(false, 1, 50, 60)]),
        (
            4,
            vec![
                Key(true, 38, 1, 0),
                Key(false, 38, 2, 0),
                Key(true, 117, 3, 0),
                Key(false, 117, 4, 0),
                Button(true, 3, 50, 60),
                Button(false, 3, 50, 60),
            ],
        ),
        // The second layout (group 2): ф; with Shift: Ә.
        (
            5,
            vec![
                Key(true, 38, 10, 0x2000),
                Key(false, 38, 11, 0x2000),
                Key(true, 52, 12, 0x2001),
                Key(false, 52, 13, 0x2001),
            ],
        ),
        (6, vec![Key(true, 113, 20, 0)]),
        // A held key repeats: a release and a press at the same time. The wheel turns up.
        (
            7,
            vec![
                Key(false, 113, 30, 0),
                Key(true, 113, 30, 0),
                Button(true, 4, 50, 60),
                Button(false, 4, 50, 60),
            ],
        ),
        (8, vec![Key(false, 113, 40, 0)]),
        (9, vec![Resize(300, 150)]),
        (10, vec![Close]),
    ]
}

fn check(name: &str, output: &Output, report: &Report, dpi: u32, cookie: &[u8]) {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{name}: {stderr}");
    assert_eq!(stdout, EXPECTED, "{name}");
    assert!(report.problems.is_empty(), "{name}: {:?}", report.problems);
    assert_eq!(report.auth, cookie, "{name}: the cookie");
    let scale = (dpi / 96) as u16;
    assert_eq!(report.window_size, (200 * scale, 120 * scale), "{name}");
    assert_eq!(
        report.properties["_NET_WM_NAME"],
        "Сынақ: ә".as_bytes(),
        "{name}"
    );
    assert_eq!(report.properties["WM_CLASS"], b"kza\0KZA\0", "{name}");
    assert_eq!(
        report.properties["_NET_WM_ICON"],
        icon_bytes(kza::icon::kza_png()),
        "{name}: KZA's icon, 64, 32 and 16 pixels"
    );
    let delete = report.properties["WM_PROTOCOLS"].clone();
    assert_eq!(delete.len(), 4, "{name}");
    assert!(
        !report.properties.contains_key("_NET_WM_USER_TIME"),
        "{name}: a window that takes focus"
    );
    // Every picture the program drew arrived, pixel for pixel, and nothing else.
    assert_eq!(report.frames, traced(&stderr), "{name}: the pictures");
    assert_eq!(report.frames.len(), 10, "{name}");
    assert_eq!(report.repaints, [true], "{name}: the repaint after Expose");
    assert!(report.destroyed, "{name}: the window is gone at the end");
}

#[test]
fn x11_windows_with_a_stand_in_server() {
    let source = work_dir().join("x11.kza");
    std::fs::write(&source, PROGRAM).unwrap();
    let exe = build(&source, "x11");
    let cookie: &[u8] = b"0123456789abcdef";
    for dpi in [96, 192] {
        let mut run = Command::new(env!("CARGO_BIN_EXE_kzrunb"));
        run.arg("run").arg(&source);
        let name = format!("run-{dpi}");
        let (output, report) = against_server(&name, run, dpi, Some(cookie), plan());
        check(&name, &output, &report, dpi, cookie);
        let interpreted = report.frames;
        if let Some(exe) = &exe {
            let name = format!("exe-{dpi}");
            let mut native = Command::new(exe);
            native.env("KZA_GC_STRESS", "1");
            let (output, report) = against_server(&name, native, dpi, None, plan());
            check(&name, &output, &report, dpi, b"");
            assert_eq!(
                report.frames, interpreted,
                "{name}: the same pictures as kzrunb run"
            );
        }
    }
}

/// `_NET_WM_ICON` as a program sends it for a PNG.
fn icon_bytes(png: &[u8]) -> Vec<u8> {
    let icon = kza::ui::image::window_icon(png).expect("a PNG");
    assert_eq!(icon.len(), 2 + 64 * 64 + 2 + 32 * 32 + 2 + 16 * 16);
    icon.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// A test window (`KZA_UI_FRAMES`) does not take the keyboard, gets no input to wait for and
/// closes itself; a program run where no X server answers gets the usual error.
#[test]
fn x11_test_windows_and_no_server() {
    let source = work_dir().join("x11-frames.kza");
    std::fs::write(
        &source,
        "терезе(64, 48, \"Сынақ\");\nайнымалы н = 0;\nәзірге терезе_ашық_па() {\n    фон(түс(н * 40, 0, 0));\n    н = н + 1;\n    оқиға_күт();\n}\nжаз(н);\n",
    )
    .unwrap();
    let mut run = Command::new(env!("CARGO_BIN_EXE_kzrunb"));
    run.arg("run").arg(&source).env("KZA_UI_FRAMES", "3");
    let (output, report) = against_server("frames", run, 96, None, Vec::new());
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "3\n");
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert_eq!(report.frames.len(), 3);
    assert_eq!(report.properties["_NET_WM_USER_TIME"], [0, 0, 0, 0]);
    assert!(report.destroyed);

    // A program built with its own icon (a PNG that is not square) shows it on the window.
    let png = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/images/rgb8-big.png");
    let exe = work_dir().join("x11-icon");
    let out = Command::new(env!("CARGO_BIN_EXE_kzrunb"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&exe)
        .arg("--icon")
        .arg(&png)
        .output()
        .unwrap();
    if out.status.code() != Some(3) {
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            out.stderr.is_empty(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let mut native = Command::new(&exe);
        native.env("KZA_UI_FRAMES", "2");
        let (output, report) = against_server("icon", native, 96, None, Vec::new());
        assert!(output.status.success());
        assert_eq!(
            report.properties["_NET_WM_ICON"],
            icon_bytes(&std::fs::read(&png).unwrap())
        );
    }

    let out = Command::new(env!("CARGO_BIN_EXE_kzrunb"))
        .arg("run")
        .arg(&source)
        .env("DISPLAY", work_dir().join("nobody:0"))
        .env("KZA_UI_X11", "1")
        .env("NO_COLOR", "1")
        .env_remove("KZA_UI_HEADLESS")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("терезе әлі ашылмайды"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A frameless window (`терезе_жақтаусыз()`) asks for no decorations; a press on its edge
/// goes to the window manager as a resize, not to the program; `терезе_сүйре()` ungrabs the
/// pointer and asks for a move from where the button went down; `терезе_атауы`,
/// `терезе_қараңғы`, `терезе_үлкейт`, `терезе_кішірейт` set properties and send messages —
/// interpreted and compiled the same.
#[test]
fn x11_frameless_windows_and_their_requests() {
    let source = work_dir().join("x11-frameless.kza");
    std::fs::write(
        &source,
        r#"терезе_жақтаусыз();
терезе(200, 120, "Жақтаусыз");
айнымалы н = 0;
әзірге терезе_ашық_па() {
    фон("ақ");
    егер тінтуір_басылды() {
        жаз("басылды", тінтуір_х(), тінтуір_у());
        терезе_сүйре();
    }
    егер н == 1 {
        терезе_атауы("Жаңа ә");
        терезе_қараңғы(ақиқат);
        терезе_үлкейт();
        терезе_кішірейт();
    }
    н = н + 1;
    оқиға_күт();
}
жаз("соңы", тінтуір_басулы());
"#,
    )
    .unwrap();
    use Input::*;
    let plan = || -> Plan {
        vec![
            (1, vec![Button(true, 1, 2, 60), Button(false, 1, 2, 60)]),
            // The move takes the release (a window manager's grab): the program is told.
            (2, vec![Button(true, 1, 100, 10)]),
            (3, vec![Close]),
        ]
    };
    let check = |name: &str, output: &Output, report: &Report| {
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            stdout,
            "басылды 100.0 10.0\nсоңы жалған\n",
            "{name}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(report.problems.is_empty(), "{name}: {:?}", report.problems);
        let hints: Vec<u8> = [2u32, 0, 0, 0, 0]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        assert_eq!(report.properties["_MOTIF_WM_HINTS"], hints, "{name}");
        assert_eq!(
            report.properties["_NET_WM_NAME"],
            "Жаңа ә".as_bytes(),
            "{name}"
        );
        assert_eq!(report.properties["WM_NAME"], "Жаңа ә".as_bytes(), "{name}");
        assert_eq!(report.properties["_GTK_THEME_VARIANT"], b"dark", "{name}");
        let messages: Vec<(&str, [u32; 5])> = report
            .wm_messages
            .iter()
            .map(|(kind, data)| (kind.as_str(), *data))
            .collect();
        let state = messages
            .iter()
            .find(|m| m.0 == "_NET_WM_STATE")
            .expect("maximize");
        assert_eq!((state.1[0], state.1[3]), (2, 1), "{name}: a toggle");
        assert!(
            messages.contains(&("WM_CHANGE_STATE", [3, 0, 0, 0, 0])),
            "{name}"
        );
        // The left edge (x 2 of 200): a resize from there; the press at (100, 10): a move.
        assert!(
            messages.contains(&("_NET_WM_MOVERESIZE", [102, 260, 7, 1, 1])),
            "{name}: {messages:?}"
        );
        assert!(
            messages.contains(&("_NET_WM_MOVERESIZE", [200, 210, 8, 1, 1])),
            "{name}: {messages:?}"
        );
        assert_eq!(report.ungrabs, 2, "{name}");
    };
    let mut run = Command::new(env!("CARGO_BIN_EXE_kzrunb"));
    run.arg("run").arg(&source);
    let (output, report) = against_server("frameless-run", run, 96, None, plan());
    check("run", &output, &report);
    if let Some(exe) = build(&source, "x11-frameless") {
        let (output, report) = against_server("frameless-exe", Command::new(exe), 96, None, plan());
        check("exe", &output, &report);
    }
}

/// The processor time (user + system, seconds) `command` takes, through bash's `time`.
fn processor_time(name: &str, command: &[&std::ffi::OsStr], wait: u64) -> f64 {
    let mut timed = Command::new("bash");
    timed
        .arg("-c")
        .arg("TIMEFORMAT='cpu %U %S'; time \"$@\"")
        .arg("bash")
        .args(command)
        .env("LC_ALL", "C");
    let plan = vec![(1, vec![Input::Wait(wait), Input::Close])];
    let (output, report) = against_server(name, timed, 96, None, plan);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{name}: {stderr}");
    assert!(report.problems.is_empty(), "{name}: {:?}", report.problems);
    // Waiting, it drew nothing new.
    assert_eq!(report.frames.len(), 1, "{name}");
    let line = stderr
        .lines()
        .rev()
        .find(|l| l.starts_with("cpu "))
        .unwrap();
    line.split(' ')
        .skip(1)
        .map(|n| n.parse::<f64>().unwrap())
        .sum()
}

/// A program waiting in `оқиға_күт()` sleeps: 1.5 seconds without input cost (almost) no
/// processor time, interpreted and compiled.
#[test]
fn idle_windows_use_no_processor() {
    if Command::new("bash").arg("-c").arg("true").status().is_err() {
        eprintln!("skipped: no bash");
        return;
    }
    let source = work_dir().join("x11-idle.kza");
    std::fs::write(
        &source,
        "терезе(320, 240, \"Күту\");\nәзірге терезе_ашық_па() {\n    фон(\"ақ\");\n    шеңбер(тінтуір_х(), тінтуір_у(), 20, \"көк\");\n    оқиға_күт();\n}\n",
    )
    .unwrap();
    let kzrunb = std::ffi::OsStr::new(env!("CARGO_BIN_EXE_kzrunb"));
    let mut programs: Vec<(String, Vec<&std::ffi::OsStr>)> = vec![(
        "idle-run".into(),
        vec![kzrunb, "run".as_ref(), source.as_os_str()],
    )];
    let exe = build(&source, "x11-idle");
    if let Some(exe) = &exe {
        programs.push(("idle-exe".into(), vec![exe.as_os_str()]));
    }
    for (name, command) in programs {
        let busy = processor_time(&format!("{name}-0"), &command, 0);
        let idle = processor_time(&format!("{name}-1500"), &command, 1500);
        eprintln!("{name}: {busy:.3} s without waiting, {idle:.3} s with 1.5 s of waiting");
        assert!(
            idle - busy < 0.15,
            "{name}: waiting for input took {:.3} s of processor time",
            idle - busy
        );
    }
}

/// A window that waits for input (`оқиға_күт`) while a request runs in the background goes
/// on drawing frames without any input, so it sees the answer: here the X server sends
/// nothing at all, and the program closes its window when the answer comes.
#[test]
fn background_requests_wake_a_waiting_window() {
    if Command::new("curl").arg("--version").output().is_err() {
        eprintln!("skipped: no curl");
        return;
    }
    let http = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = http.local_addr().unwrap();
    thread::spawn(move || {
        for (mut stream, _) in http.incoming().flatten().map(|s| (s, ())) {
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
                head.push(byte[0]);
            }
            thread::sleep(Duration::from_millis(300));
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
        }
    });
    let source = work_dir().join("x11-background.kza");
    std::fs::write(
        &source,
        format!(
            "тұрақты н = желі_бастау(\"GET\", \"http://{address}/\", {{}}, \"\");\nтерезе(80, 60, \"Фон\");\nайнымалы кадрлар = 0;\nәзірге терезе_ашық_па() {{\n    фон(\"ақ\");\n    кадрлар += 1;\n    егер желі_дайын_ба(н) {{\n        жаз(желі_нәтиже(н)[\"дене\"], кадрлар > 1);\n        терезе_жап();\n    }} әйтпесе {{\n        оқиға_күт();\n    }}\n}}\n"
        ),
    )
    .unwrap();
    let exe = build(&source, "x11-background");
    for way in ["run", "exe"] {
        let command = if way == "run" {
            let mut run = Command::new(env!("CARGO_BIN_EXE_kzrunb"));
            run.arg("run").arg(&source);
            run
        } else {
            match &exe {
                Some(exe) => Command::new(exe),
                None => return,
            }
        };
        let (output, report) =
            against_server(&format!("background-{way}"), command, 96, None, Vec::new());
        assert!(
            output.status.success(),
            "{way}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "ok ақиқат\n",
            "{way}"
        );
        assert!(report.problems.is_empty(), "{way}: {:?}", report.problems);
        assert!(report.frames.len() > 1, "{way}");
    }
}

// ------------------------------------------------------------ the clipboard (0.9)

/// «Another program»'s window in the clipboard server.
const OTHER: u32 = 0x0f00_0001;
/// What «another program» has on the clipboard at first, and after it takes it back (sent in
/// pieces with INCR, cut in the middle of letters).
const OTHER_TEXT: &str = "Сәлем,\nәлем! 🙂";
const INCR_PIECE: usize = 4001;

fn other_big_text() -> String {
    "ә".repeat(30_000) + "соңы"
}

/// What the clipboard server saw.
#[derive(Default, Debug)]
struct ClipReport {
    /// The program's answers to «another program»: the target, the answer's type (`""`:
    /// refused) and its bytes.
    answers: Vec<(String, String, Vec<u8>)>,
    /// SetSelectionOwner requests.
    owners: usize,
    /// INCR pieces the program took.
    pieces: usize,
    problems: Vec<String>,
}

/// A stand-in X server with selections, for any number of connections: «another program»
/// owns the clipboard and answers `ConvertSelection` (a long text with INCR); when the program
/// takes the clipboard, it asks for `TARGETS`, `UTF8_STRING`, `STRING` and a target nobody
/// has, then takes the clipboard back with a long text (`SelectionClear`).
#[derive(Default)]
struct ClipServer {
    atoms: HashMap<String, u32>,
    /// A program's window: its connection and event mask.
    windows: HashMap<u32, (usize, u32)>,
    properties: HashMap<(u32, u32), (u32, u8, Vec<u8>)>,
    /// The clipboard's owner (OTHER, or a window of the program) and OTHER's text.
    owner: u32,
    other_text: Vec<u8>,
    /// An INCR transfer: the window, the property, the pieces still to send.
    incr: Option<(u32, u32, std::collections::VecDeque<Vec<u8>>)>,
    /// What «another program» asks for, in turn, once the program owns the clipboard.
    asking: Vec<&'static str>,
    streams: HashMap<usize, UnixStream>,
    report: ClipReport,
}

impl ClipServer {
    fn atom(&mut self, name: &str) -> u32 {
        let next = 100 + self.atoms.len() as u32;
        *self.atoms.entry(name.to_string()).or_insert(next)
    }

    fn name(&self, atom: u32) -> String {
        match atom {
            4 => "ATOM".into(),
            31 => "STRING".into(),
            _ => self
                .atoms
                .iter()
                .find(|(_, &v)| v == atom)
                .map(|(k, _)| k.clone())
                .unwrap_or_else(|| format!("atom {atom}")),
        }
    }

    fn send(&mut self, conn: usize, bytes: &[u8]) {
        if let Some(s) = self.streams.get_mut(&conn) {
            let _ = s.write_all(bytes);
        }
    }

    fn send_to_window(&mut self, window: u32, e: [u8; 32]) {
        match self.windows.get(&window) {
            Some(&(conn, _)) => self.send(conn, &e),
            None => self.report.problems.push(format!("event to {window:#x}")),
        }
    }

    /// «Another program» asks the owner for the next target, or takes the clipboard back.
    fn ask_owner(&mut self) {
        let owner = self.owner;
        let clipboard = self.atom("CLIPBOARD");
        match self.asking.pop() {
            Some(target) => {
                let (target, property) = (self.atom(target), self.atom("OTHER_PROPERTY"));
                let e = event(
                    30,
                    0,
                    &[
                        (8, owner, 4),
                        (12, OTHER, 4),
                        (16, clipboard, 4),
                        (20, target, 4),
                        (24, property, 4),
                    ],
                );
                self.send_to_window(owner, e);
            }
            None => {
                self.owner = OTHER;
                self.other_text = other_big_text().into_bytes();
                let e = event(29, 0, &[(8, owner, 4), (12, clipboard, 4)]);
                self.send_to_window(owner, e);
            }
        }
    }

    /// The property was taken: the next INCR piece (the last one empty), if it is waited for.
    fn property_taken(&mut self, window: u32, property: u32) {
        let Some((w, p, pieces)) = &mut self.incr else {
            return;
        };
        if (*w, *p) != (window, property) {
            return;
        }
        let Some(piece) = pieces.pop_front() else {
            self.incr = None;
            return;
        };
        let utf8 = self.atom("UTF8_STRING");
        self.properties.insert((window, property), (utf8, 8, piece));
        if self
            .windows
            .get(&window)
            .is_some_and(|w| w.1 & (1 << 22) != 0)
        {
            self.send_to_window(window, event(28, 0, &[(4, window, 4), (8, property, 4)]));
        } else {
            self.report.problems.push("INCR: no PropertyChange".into());
        }
    }

    /// One request from connection `conn`; its reply, if it has one.
    fn request(&mut self, conn: usize, opcode: u8, byte: u8, b: &[u8]) -> Option<Vec<u8>> {
        let mut body = vec![0u8; 24];
        match opcode {
            16 => {
                let name = String::from_utf8_lossy(&b[4..4 + u16_at(b, 0) as usize]).into_owned();
                let atom = self.atom(&name);
                body[0..4].copy_from_slice(&atom.to_le_bytes());
                return Some(reply(0, &body));
            }
            1 => {
                let mask = if u32_at(b, 24) == 0x800 {
                    u32_at(b, 28)
                } else {
                    0
                };
                if u16_at(b, 18) != 2 || u32_at(b, 4) != ROOT {
                    self.report
                        .problems
                        .push("CreateWindow: not InputOnly".into());
                }
                self.windows.insert(u32_at(b, 0), (conn, mask));
            }
            22 => {
                if u32_at(b, 4) == self.atom("CLIPBOARD") {
                    self.owner = u32_at(b, 0);
                    self.report.owners += 1;
                    self.asking = vec!["image/png", "STRING", "UTF8_STRING", "TARGETS"];
                    self.ask_owner();
                }
            }
            23 => {
                let owner = if u32_at(b, 0) == self.atom("CLIPBOARD") {
                    self.owner
                } else {
                    0
                };
                body[0..4].copy_from_slice(&owner.to_le_bytes());
                return Some(reply(0, &body));
            }
            24 => {
                let (requestor, target, property) = (u32_at(b, 0), u32_at(b, 8), u32_at(b, 12));
                let utf8 = self.atom("UTF8_STRING");
                let mut given = 0;
                if self.owner == OTHER && u32_at(b, 4) == self.atom("CLIPBOARD") && target == utf8 {
                    given = property;
                    let text = self.other_text.clone();
                    if text.len() <= 1000 {
                        self.properties
                            .insert((requestor, property), (utf8, 8, text));
                    } else {
                        let incr = self.atom("INCR");
                        let size = (text.len() as u32).to_le_bytes().to_vec();
                        self.properties
                            .insert((requestor, property), (incr, 32, size));
                        let mut pieces: std::collections::VecDeque<Vec<u8>> =
                            text.chunks(INCR_PIECE).map(|c| c.to_vec()).collect();
                        pieces.push_back(Vec::new());
                        self.incr = Some((requestor, property, pieces));
                    }
                } else if self.owner != OTHER {
                    self.report
                        .problems
                        .push("ConvertSelection while owning".into());
                }
                let clipboard = self.atom("CLIPBOARD");
                let e = event(
                    31,
                    0,
                    &[
                        (8, requestor, 4),
                        (12, clipboard, 4),
                        (16, target, 4),
                        (20, given, 4),
                    ],
                );
                self.send_to_window(requestor, e);
            }
            20 => {
                let (window, property) = (u32_at(b, 0), u32_at(b, 4));
                let (kind, format, data) = self
                    .properties
                    .get(&(window, property))
                    .cloned()
                    .unwrap_or((0, 0, Vec::new()));
                if byte == 1 && self.properties.remove(&(window, property)).is_some() {
                    if self.incr.is_some() && kind == self.atom("UTF8_STRING") {
                        self.report.pieces += 1;
                    }
                    self.property_taken(window, property);
                }
                body[0..4].copy_from_slice(&kind.to_le_bytes());
                let units = if format == 0 {
                    0
                } else {
                    data.len() * 8 / format as usize
                };
                body[8..12].copy_from_slice(&(units as u32).to_le_bytes());
                body.extend(&data);
                body.resize(24 + data.len().div_ceil(4) * 4, 0);
                return Some(reply(format, &body));
            }
            19 => {
                let (window, property) = (u32_at(b, 0), u32_at(b, 4));
                if self.properties.remove(&(window, property)).is_some() {
                    self.property_taken(window, property);
                }
            }
            18 => {
                let key = (u32_at(b, 0), u32_at(b, 4));
                let (kind, format) = (u32_at(b, 8), b[12]);
                let n = u32_at(b, 16) as usize * format as usize / 8;
                let data = b[20..20 + n].to_vec();
                match byte {
                    0 => {
                        self.properties.insert(key, (kind, format, data));
                    }
                    _ => self
                        .report
                        .problems
                        .push("ChangeProperty: not replace".into()),
                }
            }
            25 => {
                let e = &b[8..40];
                if u32_at(b, 0) != OTHER || e[0] != 31 || u32_at(e, 8) != OTHER {
                    self.report.problems.push("SendEvent: unexpected".into());
                    return None;
                }
                let (target, property) = (u32_at(e, 16), u32_at(e, 20));
                let answer = match property {
                    0 => (self.name(target), String::new(), Vec::new()),
                    p => {
                        let (kind, _, mut data) =
                            self.properties
                                .remove(&(OTHER, p))
                                .unwrap_or((0, 0, Vec::new()));
                        if kind == 4 {
                            // Atoms by name (as numbers they depend on the order asked).
                            let names: Vec<String> = data
                                .chunks(4)
                                .map(|c| self.name(u32::from_le_bytes([c[0], c[1], c[2], c[3]])))
                                .collect();
                            data = names.join(" ").into_bytes();
                        }
                        (self.name(target), self.name(kind), data)
                    }
                };
                self.report.answers.push(answer);
                self.ask_owner();
            }
            _ => self.report.problems.push(format!("request {opcode}")),
        }
        None
    }
}

/// A reply to the connection's last request (its number is filled in by the caller).
fn reply(byte: u8, body: &[u8]) -> Vec<u8> {
    let mut r = vec![1, byte, 0, 0];
    let extra = body.len().saturating_sub(24);
    r.extend(((extra / 4) as u32).to_le_bytes());
    r.extend(body);
    r.resize(32 + extra, 0);
    r
}

/// Serves the clipboard until `done`; what it saw.
fn serve_clipboard(
    listener: UnixListener,
    done: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> ClipReport {
    use std::sync::{atomic::Ordering, Arc, Mutex};
    let server = Arc::new(Mutex::new(ClipServer {
        // Predefined atoms keep their numbers.
        atoms: [("PRIMARY", 1), ("ATOM", 4), ("STRING", 31)]
            .map(|(n, a)| (n.to_string(), a))
            .into(),
        owner: OTHER,
        other_text: OTHER_TEXT.as_bytes().to_vec(),
        ..ClipServer::default()
    }));
    listener.set_nonblocking(true).unwrap();
    let mut threads = Vec::new();
    let mut conn = 0;
    while !done.load(Ordering::SeqCst) {
        let mut stream = match listener.accept() {
            Ok((s, _)) => s,
            Err(_) => {
                thread::sleep(Duration::from_millis(5));
                continue;
            }
        };
        conn += 1;
        stream.set_nonblocking(false).unwrap();
        let server = server.clone();
        let id = conn;
        threads.push(thread::spawn(move || {
            let mut head = [0u8; 12];
            if stream.read_exact(&mut head).is_err() {
                return;
            }
            let (n, d) = (u16_at(&head, 6) as usize, u16_at(&head, 8) as usize);
            let mut rest = vec![0u8; n + (4 - n % 4) % 4 + d + (4 - d % 4) % 4];
            if stream.read_exact(&mut rest).is_err() {
                return;
            }
            stream.write_all(&server_hello()).unwrap();
            server
                .lock()
                .unwrap()
                .streams
                .insert(id, stream.try_clone().unwrap());
            let mut seq: u16 = 0;
            loop {
                let mut h = [0u8; 4];
                if stream.read_exact(&mut h).is_err() {
                    break;
                }
                let len = u16_at(&h, 2) as usize * 4;
                let mut b = vec![0u8; len.saturating_sub(4)];
                if len < 4 || stream.read_exact(&mut b).is_err() {
                    break;
                }
                seq = seq.wrapping_add(1);
                let mut s = server.lock().unwrap();
                if let Some(mut r) = s.request(id, h[0], h[1], &b) {
                    r[2..4].copy_from_slice(&seq.to_le_bytes());
                    s.send(id, &r);
                }
            }
            server.lock().unwrap().streams.remove(&id);
        }));
    }
    for t in threads {
        let _ = t.join();
    }
    let mut s = server.lock().unwrap();
    std::mem::take(&mut s.report)
}

const CLIPBOARD_PROGRAM: &str = r#"жаз(буферден_оқы());
буферге_жаз("KZA: ә\nжол");
айнымалы м = буферден_оқы();
айнымалы күттім = 0;
әзірге м == "KZA: ә\nжол" және күттім < 300 {
    күт(10);
    күттім = күттім + 1;
    м = буферден_оқы();
}
жаз(ұзындық(м), м[0], м[ұзындық(м) - 1]);
айнымалы ұзын = "";
әзірге ұзындық(ұзын) < 20000 {
    ұзын = ұзын + "0123456789";
}
байқа {
    буферге_жаз(ұзын);
} ұста (қате) {
    жаз(қате);
}
"#;

/// The clipboard over X11 (`src/ui/x11_clip.rs`, `runtime/kza_clip.c`): reading another
/// program's text (also in INCR pieces), owning the clipboard and answering other programs
/// (`TARGETS`, `UTF8_STRING`, `STRING` in Latin-1, a refusal), giving it up when another takes
/// it, a text too long for one request; interpreted and compiled the same. No server: an
/// error that `байқа` catches.
#[test]
fn x11_clipboard_with_a_stand_in_server() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let source = work_dir().join("x11-clipboard.kza");
    std::fs::write(&source, CLIPBOARD_PROGRAM).unwrap();
    let mut commands = vec![("run", {
        let mut c = Command::new(env!("CARGO_BIN_EXE_kzrunb"));
        c.arg("run").arg(&source);
        c
    })];
    if let Some(exe) = build(&source, "x11-clipboard") {
        commands.push(("exe", Command::new(exe)));
    }
    for (how, mut command) in commands {
        let socket = work_dir().join(format!("clip-{how}:0"));
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).unwrap();
        let done = std::sync::Arc::new(AtomicBool::new(false));
        let server = {
            let done = done.clone();
            thread::spawn(move || serve_clipboard(listener, done))
        };
        let output = command
            .env("DISPLAY", &socket)
            .env("XAUTHORITY", work_dir().join("no.Xauthority"))
            .env("KZA_UI_X11", "1")
            // Should anything miss X11 on macOS: a pasteboard of its own, not the user's.
            .env("KZA_CLIPBOARD_NAME", "kz.kza.test")
            .env("NO_COLOR", "1")
            .env_remove("KZA_UI_HEADLESS")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        done.store(true, Ordering::SeqCst);
        let report = server.join().unwrap();
        let _ = std::fs::remove_file(&socket);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            stdout,
            format!("{OTHER_TEXT}\n30004 ә ы\nмәтін алмасу буфері үшін тым ұзын\n"),
            "{how}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        // Nothing on standard error: no complaint (sanitizers' reports included).
        assert!(
            output.stderr.is_empty(),
            "{how}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(report.problems.is_empty(), "{how}: {:?}", report.problems);
        assert_eq!(report.owners, 1, "{how}");
        // Every piece, and the empty one that ends them.
        assert_eq!(
            report.pieces,
            other_big_text().len().div_ceil(INCR_PIECE) + 1,
            "{how}"
        );
        let answers: Vec<(&str, &str, &[u8])> = report
            .answers
            .iter()
            .map(|(t, k, d)| (t.as_str(), k.as_str(), d.as_slice()))
            .collect();
        assert_eq!(
            answers,
            [
                (
                    "TARGETS",
                    "ATOM",
                    b"TARGETS UTF8_STRING TEXT text/plain;charset=utf-8 STRING".as_slice()
                ),
                ("UTF8_STRING", "UTF8_STRING", "KZA: ә\nжол".as_bytes()),
                ("STRING", "STRING", b"KZA: ?\n???".as_slice()),
                ("image/png", "", b"".as_slice()),
            ],
            "{how}"
        );
    }

    // No X server: an error, caught.
    let source = work_dir().join("x11-clipboard-none.kza");
    std::fs::write(
        &source,
        "байқа { буферге_жаз(\"а\"); } ұста (қ) { жаз(қ); }\nбайқа { жаз(буферден_оқы()); } ұста (қ) { жаз(қ); }\n",
    )
    .unwrap();
    let mut commands = vec![{
        let mut c = Command::new(env!("CARGO_BIN_EXE_kzrunb"));
        c.arg("run").arg(&source);
        c
    }];
    if let Some(exe) = build(&source, "x11-clipboard-none") {
        commands.push(Command::new(exe));
    }
    for mut command in commands {
        let out = command
            .env("DISPLAY", work_dir().join("nobody:0"))
            .env("KZA_UI_X11", "1")
            .env("KZA_CLIPBOARD_NAME", "kz.kza.test")
            .env_remove("KZA_UI_HEADLESS")
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "алмасу буфері ашылмады: X сервері жоқ (DISPLAY)\n".repeat(2)
        );
    }
}

/// What a screen-size server saw of one connection: the cookie it was given and each request's
/// opcode, window and property.
type ScreenAsks = Vec<(Vec<u8>, Vec<(u8, u32, u32)>)>;

/// Serves `экран_ені()` / `экран_биіктігі()` until `done`: the setup (one screen of 1920×1080),
/// then `GetProperty` of the resources — `Xft.dpi: <dpi>`, or an error when `dpi` is 0.
fn serve_screen(
    listener: UnixListener,
    dpi: u32,
    done: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> ScreenAsks {
    use std::sync::{atomic::Ordering, Arc, Mutex};
    let seen = Arc::new(Mutex::new(ScreenAsks::new()));
    listener.set_nonblocking(true).unwrap();
    let mut threads = Vec::new();
    while !done.load(Ordering::SeqCst) {
        let Ok((mut stream, _)) = listener.accept() else {
            thread::sleep(Duration::from_millis(5));
            continue;
        };
        stream.set_nonblocking(false).unwrap();
        let seen = seen.clone();
        threads.push(thread::spawn(move || {
            let mut head = [0u8; 12];
            if stream.read_exact(&mut head).is_err() {
                return;
            }
            let (n, d) = (u16_at(&head, 6) as usize, u16_at(&head, 8) as usize);
            let mut rest = vec![0u8; n + (4 - n % 4) % 4 + d + (4 - d % 4) % 4];
            if stream.read_exact(&mut rest).is_err() {
                return;
            }
            let at = n + (4 - n % 4) % 4;
            let cookie = rest[at..at + d].to_vec();
            stream.write_all(&server_hello()).unwrap();
            let mut asks = Vec::new();
            let mut seq: u16 = 0;
            loop {
                let mut h = [0u8; 4];
                if stream.read_exact(&mut h).is_err() {
                    break;
                }
                let len = u16_at(&h, 2) as usize * 4;
                let mut b = vec![0u8; len.saturating_sub(4)];
                if len < 4 || stream.read_exact(&mut b).is_err() {
                    break;
                }
                seq = seq.wrapping_add(1);
                let (window, property) = if b.len() >= 8 {
                    (u32_at(&b, 0), u32_at(&b, 4))
                } else {
                    (0, 0)
                };
                asks.push((h[0], window, property));
                let mut answer = if h[0] != 20 || dpi == 0 {
                    // BadAtom: no such property.
                    let mut e = vec![0u8, 5, 0, 0];
                    e.extend(property.to_le_bytes());
                    e.resize(32, 0);
                    e
                } else {
                    // An event first, which the program must pass over.
                    stream.write_all(&[28u8; 32]).unwrap();
                    let text = format!("Xft.antialias:\t1\nXft.dpi:\t{dpi}\n");
                    let mut body = Vec::new();
                    body.extend(31u32.to_le_bytes()); // STRING
                    body.extend(0u32.to_le_bytes());
                    body.extend((text.len() as u32).to_le_bytes());
                    body.extend([0u8; 12]);
                    body.extend(text.as_bytes());
                    body.resize(24 + text.len().div_ceil(4) * 4, 0);
                    reply(8, &body)
                };
                answer[2..4].copy_from_slice(&seq.to_le_bytes());
                stream.write_all(&answer).unwrap();
            }
            seen.lock().unwrap().push((cookie, asks));
        }));
    }
    for t in threads {
        let _ = t.join();
    }
    let mut seen = seen.lock().unwrap();
    std::mem::take(&mut *seen)
}

/// `экран_ені()` and `экран_биіктігі()` over X11 (`ui::x11::screen_size` and
/// `kza_sys_x11_screen`), the same in `kzrunb run` and the compiled program: each asks on a
/// connection of its own, with the display's cookie — the setup's 1920×1080 over `Xft.dpi`'s
/// scale; the pixels when the server has no resources; 0 without a server.
#[test]
fn x11_screen_size_with_a_stand_in_server() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let source = work_dir().join("x11-screen.kza");
    std::fs::write(&source, "жаз(экран_ені(), экран_биіктігі());\n").unwrap();
    let exe = build(&source, "x11-screen");
    let commands = || {
        let mut c = Command::new(env!("CARGO_BIN_EXE_kzrunb"));
        c.arg("run").arg(&source);
        let mut commands = vec![("run", c)];
        if let Some(exe) = &exe {
            commands.push(("exe", Command::new(exe)));
        }
        commands
    };
    let xauthority = work_dir().join("screen.Xauthority");
    let mut entry = vec![0xff, 0xff, 0, 0, 0, 1, b'0', 0, 18];
    entry.extend(b"MIT-MAGIC-COOKIE-1");
    entry.extend(16u16.to_be_bytes());
    entry.extend(b"screen-secret-16");
    std::fs::write(&xauthority, entry).unwrap();
    let run = |command: &mut Command, display: &Path| {
        command
            .env("DISPLAY", display)
            .env("XAUTHORITY", &xauthority)
            .env("KZA_UI_X11", "1")
            .env("NO_COLOR", "1")
            .env_remove("KZA_SYSTEM")
            .env_remove("KZA_UI_HEADLESS")
            .stdin(Stdio::null())
            .output()
            .unwrap()
    };
    for (dpi, expected) in [(144, "1280 720\n"), (192, "960 540\n"), (0, "1920 1080\n")] {
        for (how, mut command) in commands() {
            let socket = work_dir().join(format!("screen-{dpi}-{how}:0"));
            let _ = std::fs::remove_file(&socket);
            let listener = UnixListener::bind(&socket).unwrap();
            let done = std::sync::Arc::new(AtomicBool::new(false));
            let server = {
                let done = done.clone();
                thread::spawn(move || serve_screen(listener, dpi, done))
            };
            let output = run(&mut command, &socket);
            done.store(true, Ordering::SeqCst);
            let seen = server.join().unwrap();
            let _ = std::fs::remove_file(&socket);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert_eq!(
                String::from_utf8_lossy(&output.stdout),
                expected,
                "{how} {dpi}: {stderr}"
            );
            assert!(output.stderr.is_empty(), "{how} {dpi}: {stderr}");
            // Two connections, each asking for the root window's resources once.
            assert_eq!(
                seen,
                vec![(b"screen-secret-16".to_vec(), vec![(20, ROOT, 23)]); 2],
                "{how} {dpi}"
            );
        }
    }
    // Nobody listens: 0 × 0, no error.
    for (how, mut command) in commands() {
        let output = run(&mut command, &work_dir().join("nobody-screen:0"));
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "0 0\n",
            "{how}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.status.success(), "{how}");
    }
}

/// `оқиға_күт(мс)` (0.10) over X11: with no input from the server the wait ends by its limit —
/// a test window (`KZA_UI_FRAMES`) keeps the limit too — and input ends it early. The same in
/// `kzrunb run` and the compiled program.
#[test]
fn x11_waits_with_a_limit() {
    let source = work_dir().join("x11-limit.kza");
    std::fs::write(
        &source,
        "терезе(64, 48, \"Таймер\");\nтұрақты басы = уақыт();\nайнымалы н = 0;\nәзірге терезе_ашық_па() {\n    фон(түс(н * 40, 0, 0));\n    н = н + 1;\n    оқиға_күт(150);\n}\nтұрақты өтті = уақыт() - басы;\nжаз(н, өтті >= 400, өтті < 5000);\n",
    )
    .unwrap();
    let mut commands = vec![("run", {
        let mut c = Command::new(env!("CARGO_BIN_EXE_kzrunb"));
        c.arg("run").arg(&source);
        c
    })];
    if let Some(exe) = build(&source, "x11-limit") {
        commands.push(("exe", Command::new(exe)));
    }
    for (how, mut command) in commands {
        command.env("KZA_UI_FRAMES", "4");
        // The mouse moves after the second frame: the third wait ends at once.
        let plan = vec![(2, vec![Input::Motion(10, 10)])];
        let (output, report) = against_server(&format!("limit-{how}"), command, 96, None, plan);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{how}: {stderr}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "4 ақиқат ақиқат\n",
            "{how}: {stderr}"
        );
        assert!(report.problems.is_empty(), "{how}: {:?}", report.problems);
        assert_eq!(report.frames.len(), 4, "{how}");
    }
}

/// Several windows (0.10) over X11: each on a connection of its own (ids of its own), the
/// second owned by the first (`WM_TRANSIENT_FOR` names the first's window), neither taking the
/// focus; a press sent to the second window reaches the program as the second window's —
/// the same in `kzrunb run` and the compiled program.
#[test]
fn x11_several_windows() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let source = work_dir().join("x11-several.kza");
    std::fs::write(
        &source,
        "терезе(64, 48, \"Бір\");\nтұрақты е = терезе_аш(32, 32, \"Екі\", 1);\nайнымалы басу = 0;\nәзірге терезе_ашық_па(1) {\n    терезені_таңда(1);\n    фон(\"қызыл\");\n    егер тінтуір_басылды() { жаз(\"бірде\"); }\n    терезені_таңда(е);\n    фон(\"көк\");\n    егер тінтуір_басылды() {\n        басу = басу + 1;\n        жаз(\"екіде\", тінтуір_х(), тінтуір_у(), белсенді_терезе());\n    }\n    оқиға_күт(50);\n}\nжаз(басу, терезе_ені(), терезе_биіктігі());\n",
    )
    .unwrap();
    let mut commands = vec![("run", {
        let mut c = Command::new(env!("CARGO_BIN_EXE_kzrunb"));
        c.arg("run").arg(&source);
        c
    })];
    if let Some(exe) = build(&source, "x11-several") {
        commands.push(("exe", Command::new(exe)));
    }
    for (how, mut command) in commands {
        let socket = work_dir().join(format!("several-{how}:0"));
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).unwrap();
        let done = std::sync::Arc::new(AtomicBool::new(false));
        // The second connection (window 2) gets a press after its first frame.
        let plans = vec![
            Vec::new(),
            vec![(
                1,
                vec![Input::Button(true, 1, 5, 6), Input::Button(false, 1, 5, 6)],
            )],
        ];
        let server = {
            let done = done.clone();
            thread::spawn(move || serve_many(listener, 96, plans, done))
        };
        let output = command
            .env("DISPLAY", &socket)
            .env("XAUTHORITY", work_dir().join("no.Xauthority"))
            .env("KZA_UI_X11", "1")
            .env("KZA_UI_FRAMES", "4")
            .env("NO_COLOR", "1")
            .env_remove("KZA_UI_HEADLESS")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        done.store(true, Ordering::SeqCst);
        let reports = server.join().unwrap();
        let _ = std::fs::remove_file(&socket);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{how}: {stderr}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "екіде 5.0 6.0 2\n1 32 32\n",
            "{how}: {stderr}"
        );
        assert_eq!(reports.len(), 2, "{how}");
        for (i, report) in reports.iter().enumerate() {
            assert!(
                report.problems.is_empty(),
                "{how} {i}: {:?}",
                report.problems
            );
            assert_eq!(report.frames.len(), 4, "{how} {i}");
            assert_eq!(
                report.properties["_NET_WM_USER_TIME"],
                [0, 0, 0, 0],
                "{how} {i}"
            );
        }
        assert_ne!(reports[0].window, reports[1].window, "{how}");
        assert_eq!(
            reports[1].properties["atom 68"],
            reports[0].window.to_le_bytes(),
            "{how}: WM_TRANSIENT_FOR"
        );
        assert_eq!(reports[1].window_size, (32, 32), "{how}");
    }
}
