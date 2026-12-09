//! The clipboard (KZA 0.9): `буферден_оқы()` gives the text on the system's clipboard (`""`
//! when it has none), `буферге_жаз(мәтін)` puts text there. Text only. See `docs/UI.md`.
//!
//! - macOS: `NSPasteboard` (`ui::macos`), on the main thread in `kzrunb run`;
//! - Windows: `OpenClipboard` / `GetClipboardData(CF_UNICODETEXT)` / `SetClipboardData` with
//!   no owner window, so nothing is ever sent to the program and a busy program never holds
//!   up another one; retried while another program has the clipboard open;
//! - Linux and other Unix (and macOS with `KZA_UI_X11=1`): the X11 `CLIPBOARD` selection
//!   (`ui::x11_clip`), on a connection and a thread of its own;
//! - the playground: the program's own text; the page copies it to the system's clipboard and
//!   gives what the user pastes (`set_clipboard_host`, a script's `буфер` event).
//!
//! With `KZA_UI_HEADLESS` the clipboard is the program's own, in memory, so tests never touch
//! the user's: a script's `буфер <мәтін>` puts text there as another program would, and with
//! `KZA_UI_TRACE` each `буферге_жаз` is printed (`буфер <мәтін>`).
//!
//! On macOS `KZA_CLIPBOARD_NAME=<name>` uses the pasteboard of that name instead of the general
//! one: tests of the real clipboard leave the user's as it was.
//!
//! Lines end in `\n`: `\r\n` and `\r` read from the clipboard become `\n`; on Windows `\n` is
//! written as `\r\n`. A NUL character cannot be on the clipboard: it is left out.

use std::sync::Mutex;

/// Another program holds the clipboard open (Windows), even after waiting.
pub const BUSY: &str = "алмасу буферін басқа бағдарлама ұстап тұр";
/// The system refused the text.
pub const NOT_WRITTEN: &str = "мәтін алмасу буферіне жазылмады";
/// No clipboard can be reached on this system (yet).
pub const UNAVAILABLE: &str = "бұл жүйеде алмасу буфері әлі жоқ";
/// X11: no X server answers (`DISPLAY` unset, or nothing there).
pub const NO_SERVER: &str = "алмасу буфері ашылмады: X сервері жоқ (DISPLAY)";
/// X11: the text does not fit in one request.
pub const TOO_LONG: &str = "мәтін алмасу буфері үшін тым ұзын";

/// The program's own clipboard: headless, and in the playground.
static MEMORY: Mutex<String> = Mutex::new(String::new());

/// Where the playground's page takes the program's text: `write(text)` copies it to the
/// system's clipboard (the browser may refuse; the program's own copy stays).
#[derive(Clone, Copy)]
pub struct ClipboardHost {
    pub write: fn(text: &str),
}

static CLIPBOARD_HOST: std::sync::OnceLock<ClipboardHost> = std::sync::OnceLock::new();

/// The playground's page (the first call counts).
pub fn set_clipboard_host(host: ClipboardHost) {
    let _ = CLIPBOARD_HOST.set(host);
}

fn env_set(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|v| !v.is_empty())
}

/// The program's own clipboard instead of the system's.
fn in_memory() -> bool {
    cfg!(target_family = "wasm") || env_set("KZA_UI_HEADLESS")
}

/// `буферден_оқы()`: the clipboard's text, `""` when it holds none.
pub fn read() -> Result<String, String> {
    if in_memory() {
        return Ok(memory().clone());
    }
    Ok(lines(&system(None)?))
}

/// `буферге_жаз(мәтін)`.
pub fn write(text: &str) -> Result<(), String> {
    let text = text.replace('\0', "");
    if env_set("KZA_UI_TRACE") {
        eprintln!("буфер {}", escape(&text));
    }
    if in_memory() {
        *memory() = text.clone();
        if let Some(host) = CLIPBOARD_HOST.get() {
            (host.write)(&text);
        }
        return Ok(());
    }
    system(Some(&text)).map(|_| ())
}

/// Text another program put on the clipboard: a script's `буфер` event, what the user pastes
/// in the playground.
pub fn put(text: &str) {
    *memory() = lines(&text.replace('\0', ""));
}

fn memory() -> std::sync::MutexGuard<'static, String> {
    MEMORY.lock().unwrap_or_else(|e| e.into_inner())
}

/// `\r\n` and a lone `\r` become `\n`.
pub fn lines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// How a script and `KZA_UI_TRACE` write text on one line: `\n` for a line break, `\\` for `\`,
/// `\#` for `#` (a script's comments start with `#`).
pub fn escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('#', "\\#")
}

/// The other way round: `\n` is a line break, `\\` a `\`, `\#` a `#`; any other `\` stays.
pub fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('\\') => out.push('\\'),
            Some('#') => out.push('#'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// The system's clipboard: read it (`None`) or write the text. In `kzrunb run` the window's
/// (main) thread does it, as macOS wants.
fn system(text: Option<&str>) -> Result<String, String> {
    #[cfg(all(any(unix, windows), not(target_family = "wasm")))]
    if let Some(host) = crate::ui::host::sender() {
        let (reply, answer) = std::sync::mpsc::channel();
        let request = crate::ui::host::Request::Clipboard(text.map(str::to_string), reply);
        if host.send(request).is_ok() {
            if let Ok(result) = answer.recv() {
                return result;
            }
        }
    }
    here(text)
}

/// The system's clipboard, on this thread.
pub fn here(text: Option<&str>) -> Result<String, String> {
    #[cfg(all(unix, not(target_family = "wasm")))]
    if crate::ui::x11_clip::wanted() {
        return crate::ui::x11_clip::ask(text);
    }
    #[cfg(target_os = "macos")]
    {
        // Tests: a pasteboard of their own, so the user's stays as it was.
        let name = std::env::var("KZA_CLIPBOARD_NAME")
            .ok()
            .filter(|v| !v.is_empty());
        let name = name.as_deref();
        match text {
            None => Ok(crate::ui::macos::clipboard_read(name).unwrap_or_default()),
            Some(text) if crate::ui::macos::clipboard_write(name, text) => Ok(String::new()),
            Some(_) => Err(NOT_WRITTEN.into()),
        }
    }
    #[cfg(windows)]
    {
        match text {
            None => crate::ui::windows::clipboard_read()
                .map(Option::unwrap_or_default)
                .map_err(|_| BUSY.to_string()),
            Some(text) => crate::ui::windows::clipboard_write(&text.replace('\n', "\r\n"))
                .map(|_| String::new()),
        }
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = text;
        Err(UNAVAILABLE.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_and_escapes() {
        assert_eq!(lines("а\r\nә\rб\n"), "а\nә\nб\n");
        assert_eq!(escape("а\\б\nв"), "а\\\\б\\nв");
        assert_eq!(unescape("а\\\\б\\nв"), "а\\б\nв");
        assert_eq!(unescape("\\t \\"), "\\t \\");
        assert_eq!(escape("№1 # а"), "№1 \\# а");
        for text in ["", "жол\nжол", "\\n", "\\\\\n\\", "#\\#"] {
            assert_eq!(unescape(&escape(text)), text);
        }
    }

    /// The system's clipboard functions, for `KZA_UI_REAL=1`: what is written is read back,
    /// line breaks and Kazakh letters included. On macOS a pasteboard of the test's own, so the
    /// user's clipboard stays as it was; on Windows there is only the one: the user's text is
    /// put back after (anything else on it is lost — run it by hand).
    #[test]
    fn real_clipboard() {
        if !cfg!(any(target_os = "macos", windows)) || !env_set("KZA_UI_REAL") {
            eprintln!("skipped: the real clipboard needs KZA_UI_REAL=1 on macOS or Windows");
            return;
        }
        let text = "Сәлем, әлем!\nҚазақша: әғқңөұүһі\n\t«тырнақша» 🙂";
        #[cfg(target_os = "macos")]
        {
            use crate::ui::macos::{clipboard_read, clipboard_release, clipboard_write};
            let board = Some("kz.kza.test");
            assert_eq!(clipboard_read(board), None);
            assert!(clipboard_write(board, text));
            assert_eq!(clipboard_read(board).as_deref(), Some(text));
            assert!(clipboard_write(board, ""));
            assert_eq!(clipboard_read(board).as_deref(), Some(""));
            clipboard_release("kz.kza.test");
        }
        #[cfg(windows)]
        {
            let before = here(None).expect("read");
            let written = here(Some(&text.replace('\n', "\r\n")));
            let back = here(None).map(|t| lines(&t));
            let _ = here(Some(&before));
            written.expect("write");
            assert_eq!(back.expect("read back"), text);
        }
        let _ = text;
    }
}
