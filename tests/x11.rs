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
    window_size: (u16, u16),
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

    fn setup(&mut self) -> Option<()> {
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
        let mut s = Vec::new();
        s.extend(1u32.to_le_bytes()); // release
        s.extend(0x0040_0000u32.to_le_bytes()); // resource ids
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
        self.stream.write_all(&hello).ok()?;
        for (name, atom) in [("RESOURCE_MANAGER", 23), ("WM_NAME", 39), ("WM_CLASS", 67)] {
            self.atoms.insert(name.into(), atom);
        }
        Some(())
    }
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
    if server.setup().is_none() {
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
                self.report.properties.insert(name, b[20..20 + n].to_vec());
            }
            55 => {}
            8 => {
                // Mapped: the window manager confirms the size, as many do.
                let e = configure(self.window, self.size.0, self.size.1);
                self.stream.write_all(&e).unwrap();
            }
            72 => self.put_image(byte, b, plan),
            4 => self.report.destroyed = true,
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
соңы 1 aфӘ
";

fn plan() -> Plan {
    use Input::*;
    vec![
        (1, vec![Motion(50, 60)]),
        // An Expose first: the same picture again, then the press.
        (2, vec![Expose, Button(true, 1, 50, 60)]),
        (3, vec![Button(false, 1, 50, 60)]),
        (4, vec![Key(true, 38, 1, 0), Key(false, 38, 2, 0)]),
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
