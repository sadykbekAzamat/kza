//! The clipboard over X11 (0.9): the `CLIPBOARD` selection, on a connection of its own (not
//! the window's) with a hidden window, served by a thread of its own for as long as the program
//! runs. The same as the X11 part of `runtime/kza_clip.c`.
//!
//! - Reading: what the program owns comes back at once; otherwise `ConvertSelection` to
//!   `UTF8_STRING` (then `STRING`, Latin-1), the answer's property read and deleted — also in
//!   pieces when the owner sends it with `INCR`. No answer within a second: `""`.
//! - Writing: `SetSelectionOwner`; the thread then answers other programs' `SelectionRequest`
//!   for `TARGETS`, `UTF8_STRING`, `TEXT`, `text/plain;charset=utf-8` and `STRING`, until
//!   another program takes the clipboard (`SelectionClear`) or this one ends. A text longer than
//!   one request (about 256 KB on most servers) is an error: it is never sent in pieces.

use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::x11::{connect, hello, pad4, screens, u16_at, u32_at, Stream};

use crate::clipboard::{NO_SERVER, TOO_LONG};

const ATOM: u32 = 4;
const STRING: u32 = 31;
/// Another program's answer waits this long at most.
const PATIENCE: Duration = Duration::from_secs(1);
/// How often the thread looks for the program's requests between other programs' events.
const TICK: Duration = Duration::from_millis(20);

type Reply = Sender<Result<String, String>>;

enum Ask {
    Read(Reply),
    Write(String, Reply),
}

static THREAD: Mutex<Option<Sender<Ask>>> = Mutex::new(None);

/// Whether the clipboard is X11's here (as windows are: Linux, and macOS with `KZA_UI_X11=1`).
pub fn wanted() -> bool {
    super::x11::wanted()
}

/// Reads the clipboard (`None`) or writes the text.
pub fn ask(text: Option<&str>) -> Result<String, String> {
    let mut thread = THREAD.lock().unwrap_or_else(|e| e.into_inner());
    if thread.is_none() {
        let conn = Conn::open().ok_or_else(|| NO_SERVER.to_string())?;
        let (tx, rx) = channel();
        std::thread::Builder::new()
            .name("kza-clipboard".into())
            .spawn(move || serve(conn, rx))
            .map_err(|_| NO_SERVER.to_string())?;
        *thread = Some(tx);
    }
    let (reply, answer) = channel();
    let ask = match text {
        None => Ask::Read(reply),
        Some(text) => Ask::Write(text.to_string(), reply),
    };
    let sent = thread.as_ref().is_some_and(|t| t.send(ask).is_ok());
    match sent.then(|| answer.recv().ok()).flatten() {
        Some(result) => result,
        None => {
            // The connection is gone: the next call opens another.
            *thread = None;
            Err(NO_SERVER.into())
        }
    }
}

struct Atoms {
    clipboard: u32,
    utf8: u32,
    targets: u32,
    text: u32,
    plain: u32,
    incr: u32,
    property: u32,
}

struct Conn {
    stream: Stream,
    incoming: Vec<u8>,
    /// Events read while waiting for something else.
    events: VecDeque<Vec<u8>>,
    seq: u16,
    lost: bool,
    max_request: usize,
    window: u32,
    atoms: Atoms,
    /// What this program has on the clipboard, while it does.
    owned: Option<String>,
}

fn serve(mut conn: Conn, asks: Receiver<Ask>) {
    loop {
        match asks.recv_timeout(TICK) {
            Ok(Ask::Read(reply)) => {
                let _ = reply.send(Ok(conn.read()));
            }
            Ok(Ask::Write(text, reply)) => {
                let _ = reply.send(conn.write(text).map(|_| String::new()));
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // Other programs' requests.
        while let Some(e) = conn.next(Some(Duration::ZERO)) {
            conn.event(&e);
        }
        if conn.lost {
            return;
        }
    }
}

impl Conn {
    fn open() -> Option<Conn> {
        let display = std::env::var("DISPLAY").ok().filter(|d| !d.is_empty())?;
        let (mut stream, number, screen) = connect(&display)?;
        let s = hello(&mut stream, &number)?;
        let (id_base, id_mask) = (u32_at(&s, 4), u32_at(&s, 8));
        let max_request = u16_at(&s, 18) as usize * 4;
        let screens = screens(&s)?;
        let (root, _, _) = *screens.get(screen).or(screens.first())?;
        let mut conn = Conn {
            stream,
            incoming: Vec::new(),
            events: VecDeque::new(),
            seq: 0,
            lost: false,
            max_request,
            window: id_base | (1 << id_mask.trailing_zeros()) & id_mask,
            atoms: Atoms {
                clipboard: 0,
                utf8: 0,
                targets: 0,
                text: 0,
                plain: 0,
                incr: 0,
                property: 0,
            },
            owned: None,
        };
        // A hidden window (InputOnly, never mapped) that hears about its properties.
        let mut body = Vec::new();
        body.extend(conn.window.to_le_bytes());
        body.extend(root.to_le_bytes());
        body.extend([0u8; 4]); // x, y
        body.extend(1u16.to_le_bytes());
        body.extend(1u16.to_le_bytes());
        body.extend(0u16.to_le_bytes()); // border
        body.extend(2u16.to_le_bytes()); // InputOnly
        body.extend(0u32.to_le_bytes()); // the parent's visual
        body.extend(0x800u32.to_le_bytes()); // an event mask:
        body.extend((1u32 << 22).to_le_bytes()); // PropertyChange
        conn.request(1, 0, &body);
        conn.atoms = Atoms {
            clipboard: conn.atom("CLIPBOARD")?,
            utf8: conn.atom("UTF8_STRING")?,
            targets: conn.atom("TARGETS")?,
            text: conn.atom("TEXT")?,
            plain: conn.atom("text/plain;charset=utf-8")?,
            incr: conn.atom("INCR")?,
            property: conn.atom("KZA_CLIPBOARD")?,
        };
        Some(conn)
    }

    /// Sends a request: `opcode`, its one-byte field, then the rest.
    fn request(&mut self, opcode: u8, byte: u8, body: &[u8]) {
        let mut r = vec![opcode, byte];
        r.extend((((4 + body.len() + pad4(body.len())) / 4) as u16).to_le_bytes());
        r.extend(body);
        r.extend(vec![0; pad4(body.len())]);
        self.seq = self.seq.wrapping_add(1);
        if self.stream.write_all(&r).is_err() {
            self.lost = true;
        }
    }

    fn atom(&mut self, name: &str) -> Option<u32> {
        let mut body = Vec::new();
        body.extend((name.len() as u16).to_le_bytes());
        body.extend([0, 0]);
        body.extend(name.as_bytes());
        self.request(16, 0, &body);
        Some(u32_at(&self.reply()?, 8))
    }

    /// The next whole message that has come: an error, a reply or an event.
    fn take(&mut self) -> Option<Vec<u8>> {
        if self.incoming.len() < 32 {
            return None;
        }
        let size = if self.incoming[0] == 1 {
            32 + u32_at(&self.incoming, 4) as usize * 4
        } else {
            32
        };
        (self.incoming.len() >= size).then(|| self.incoming.drain(..size).collect())
    }

    /// Reads what the server sends, waiting up to `timeout`; whether anything came.
    fn fill(&mut self, timeout: Duration) -> bool {
        if self.lost {
            return false;
        }
        let nonblocking = timeout.is_zero();
        let _ = self.stream.set_nonblocking(nonblocking);
        if !nonblocking {
            let _ = self.stream.set_read_timeout(Some(timeout));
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
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    return false
                }
                Err(_) => {
                    self.lost = true;
                    return false;
                }
            }
        }
    }

    /// The next event, waiting up to `timeout` (`None`: a reply or an error left over).
    fn next(&mut self, timeout: Option<Duration>) -> Option<Vec<u8>> {
        if let Some(e) = self.events.pop_front() {
            return Some(e);
        }
        let end = Instant::now() + timeout.unwrap_or(PATIENCE);
        loop {
            while let Some(m) = self.take() {
                if m[0] > 1 {
                    return Some(m);
                }
            }
            if !self.fill(end.saturating_duration_since(Instant::now())) {
                return None;
            }
        }
    }

    /// The reply to the last request; events that come first wait.
    fn reply(&mut self) -> Option<Vec<u8>> {
        let end = Instant::now() + PATIENCE * 5;
        loop {
            while let Some(m) = self.take() {
                let seq = u16_at(&m, 2);
                match m[0] {
                    0 if seq == self.seq => return None,
                    1 if seq == self.seq => return Some(m),
                    0 | 1 => {}
                    _ => self.events.push_back(m),
                }
            }
            if !self.fill(end.saturating_duration_since(Instant::now())) {
                return None;
            }
        }
    }

    /// Waits for an event `wanted` picks; others are handled meanwhile. `None` after
    /// [`PATIENCE`].
    fn wait(&mut self, wanted: impl Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
        let end = Instant::now() + PATIENCE;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let e = self.next(Some(left))?;
            if wanted(&e) {
                return Some(e);
            }
            self.event(&e);
            if left.is_zero() {
                return None;
            }
        }
    }

    /// An event from the server: another program asks for the text, or takes the clipboard.
    fn event(&mut self, e: &[u8]) {
        match e[0] & 0x7f {
            29 if u32_at(e, 12) == self.atoms.clipboard => self.owned = None,
            30 => self.answer(e),
            _ => {}
        }
    }

    /// `SelectionRequest`: the text (or what it can be) into the asker's property, then
    /// `SelectionNotify` to it (no property: refused).
    fn answer(&mut self, e: &[u8]) {
        let (time, requestor, selection, target) =
            (u32_at(e, 4), u32_at(e, 12), u32_at(e, 16), u32_at(e, 20));
        // Old programs ask for no property: the target's name is used.
        let property = match u32_at(e, 24) {
            0 => target,
            p => p,
        };
        let a = &self.atoms;
        let value: Option<(u32, u8, Vec<u8>)> = match &self.owned {
            Some(text) if selection == a.clipboard => {
                if target == a.targets {
                    let atoms = [a.targets, a.utf8, a.text, a.plain, STRING];
                    Some((
                        ATOM,
                        32,
                        atoms.iter().flat_map(|t| t.to_le_bytes()).collect(),
                    ))
                } else if target == a.utf8 || target == a.text {
                    Some((a.utf8, 8, text.as_bytes().to_vec()))
                } else if target == a.plain {
                    Some((a.plain, 8, text.as_bytes().to_vec()))
                } else if target == STRING {
                    Some((STRING, 8, latin1(text)))
                } else {
                    None
                }
            }
            _ => None,
        };
        let given = value.is_some();
        if let Some((kind, format, data)) = value {
            let mut body = Vec::new();
            body.extend(requestor.to_le_bytes());
            body.extend(property.to_le_bytes());
            body.extend(kind.to_le_bytes());
            body.extend([format, 0, 0, 0]);
            body.extend(((data.len() * 8 / format as usize) as u32).to_le_bytes());
            body.extend(&data);
            self.request(18, 0, &body);
        }
        let mut notify = [0u8; 32];
        notify[0] = 31;
        notify[4..8].copy_from_slice(&time.to_le_bytes());
        notify[8..12].copy_from_slice(&requestor.to_le_bytes());
        notify[12..16].copy_from_slice(&selection.to_le_bytes());
        notify[16..20].copy_from_slice(&target.to_le_bytes());
        notify[20..24].copy_from_slice(&(if given { property } else { 0 }).to_le_bytes());
        let mut body = Vec::new();
        body.extend(requestor.to_le_bytes());
        body.extend(0u32.to_le_bytes()); // no event mask: to the window's owner
        body.extend(notify);
        self.request(25, 0, &body);
    }

    fn write(&mut self, text: String) -> Result<(), String> {
        if text.len() + 32 > self.max_request {
            return Err(TOO_LONG.into());
        }
        let mut body = Vec::new();
        body.extend(self.window.to_le_bytes());
        body.extend(self.atoms.clipboard.to_le_bytes());
        body.extend(0u32.to_le_bytes()); // CurrentTime
        self.request(22, 0, &body);
        self.request(23, 0, &self.atoms.clipboard.to_le_bytes());
        match self.reply() {
            Some(r) if u32_at(&r, 8) == self.window => {
                self.owned = Some(text);
                Ok(())
            }
            _ => Err(crate::clipboard::NOT_WRITTEN.into()),
        }
    }

    fn read(&mut self) -> String {
        if let Some(text) = &self.owned {
            return text.clone();
        }
        for target in [self.atoms.utf8, STRING] {
            let mut body = Vec::new();
            body.extend(self.window.to_le_bytes());
            body.extend(self.atoms.clipboard.to_le_bytes());
            body.extend(target.to_le_bytes());
            body.extend(self.atoms.property.to_le_bytes());
            body.extend(0u32.to_le_bytes());
            self.request(24, 0, &body);
            let window = self.window;
            let Some(notify) = self.wait(|e| e[0] & 0x7f == 31 && u32_at(e, 8) == window) else {
                return String::new();
            };
            if u32_at(&notify, 20) == 0 {
                continue; // refused: the next target
            }
            let Some((kind, bytes)) = self.take_property() else {
                return String::new();
            };
            return if kind == STRING {
                bytes.iter().map(|&b| b as char).collect()
            } else {
                String::from_utf8_lossy(&bytes).into_owned()
            };
        }
        String::new()
    }

    /// The answer's property (deleted after); `INCR`: the pieces that follow, up to an empty
    /// one. Its type and bytes.
    fn take_property(&mut self) -> Option<(u32, Vec<u8>)> {
        let (kind, mut bytes) = self.get_property()?;
        if kind != self.atoms.incr {
            return Some((kind, bytes));
        }
        // Deleting the INCR property asked for the first piece.
        bytes.clear();
        let mut kind = self.atoms.utf8;
        loop {
            let (window, property) = (self.window, self.atoms.property);
            self.wait(|e| {
                e[0] & 0x7f == 28
                    && u32_at(e, 4) == window
                    && u32_at(e, 8) == property
                    && e[16] == 0
            })?;
            let (k, piece) = self.get_property()?;
            if piece.is_empty() {
                return Some((kind, bytes));
            }
            kind = k;
            bytes.extend(piece);
        }
    }

    /// GetProperty with delete: the property's type and bytes.
    fn get_property(&mut self) -> Option<(u32, Vec<u8>)> {
        let mut body = Vec::new();
        body.extend(self.window.to_le_bytes());
        body.extend(self.atoms.property.to_le_bytes());
        body.extend(0u32.to_le_bytes()); // any type
        body.extend(0u32.to_le_bytes());
        body.extend(0x0400_0000u32.to_le_bytes());
        self.request(20, 1, &body);
        let r = self.reply()?;
        let (format, kind) = (r[1] as usize, u32_at(&r, 8));
        let len = (u32_at(&r, 16) as usize * format / 8).min(r.len().saturating_sub(32));
        Some((kind, r[32..32 + len].to_vec()))
    }
}

/// `STRING`: Latin-1, `?` for what it does not have.
fn latin1(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| if (c as u32) < 256 { c as u8 } else { b'?' })
        .collect()
}
