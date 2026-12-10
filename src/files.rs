//! Files and folders for programs: `файл_оқы`, `файл_жаз`, `бума_жаса`, `бума_тізімі`,
//! `файл_жой`, `деректер_бумасы`, … On a computer they are the system's (the same rules as
//! `runtime/kza_runtime.c`); in the browser (WebAssembly) an in-memory tree whose data folders
//! (`деректер_бумасы`) the page keeps between runs (`set_file_host`).
//!
//! Errors are messages for the program: `"а.txt" жоқ`, `"а" — рұқсат жоқ`, …

use crate::stdlib::{FILE_CANNOT_READ, FILE_CANNOT_WRITE, FILE_NOT_UTF8};

/// `"<path>` comes first in each.
pub const NOT_FOUND: &str = "\" жоқ";
pub const NO_PERMISSION: &str = "\" — рұқсат жоқ";
pub const NO_FOLDER: &str = "\" — оның бумасы жоқ";
pub const NOT_A_FOLDER: &str = "\" бума емес";
pub const NOT_A_FILE: &str = "\" файл емес";
pub const NOT_EMPTY: &str = "\" бумасы бос емес";
pub const CANNOT_CREATE: &str = "\" бумасын жасау мүмкін болмады";
pub const CANNOT_LIST: &str = "\" бумасын оқу мүмкін болмады";
pub const CANNOT_DELETE: &str = "\" жою мүмкін болмады";
pub const CANNOT_RENAME: &str = "\" атын өзгерту мүмкін болмады";
pub const BAD_NAME: &str =
    "\" — бағдарламаның атауы емес: бос болмасын, ішінде / \\ : болмасын, . не .. болмасын";
pub const NO_HOME: &str = "деректер бумасы табылмады: HOME (Windows-та APPDATA) белгісіз";

/// Why something could not be done.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fail {
    NotFound,
    NoPermission,
    Other,
}

type Done<T> = Result<T, Fail>;

fn message(path: &str, tail: &str) -> String {
    format!("\"{path}{tail}")
}

/// The message for `fail`, with `otherwise` when it is neither of the two known reasons.
fn explain(path: &str, fail: Fail, not_found: &str, otherwise: &str) -> String {
    match fail {
        Fail::NotFound => message(path, not_found),
        Fail::NoPermission => message(path, NO_PERMISSION),
        Fail::Other => message(path, otherwise),
    }
}

/// `файл_оқы`: the file's text.
pub fn read_text(path: &str) -> Result<String, String> {
    let bytes = sys::read(path).map_err(|f| explain(path, f, NOT_FOUND, FILE_CANNOT_READ))?;
    String::from_utf8(bytes).map_err(|_| message(path, FILE_NOT_UTF8))
}

/// The file's bytes (pictures).
pub fn read(path: &str) -> Result<Vec<u8>, Fail> {
    sys::read(path)
}

/// The message of `файл_оқы` for a file whose bytes could not be read (0.10: sound).
pub fn read_error(path: &str, fail: Fail) -> String {
    explain(path, fail, NOT_FOUND, FILE_CANNOT_READ)
}

/// `файл_жаз` (`append`: `файл_қос`).
pub fn write_text(path: &str, text: &str, append: bool) -> Result<(), String> {
    sys::write(path, text.as_bytes(), append)
        .map_err(|f| explain(path, f, NO_FOLDER, FILE_CANNOT_WRITE))
}

/// A file made anew, written bit by bit (0.10: video); the errors of `файл_жаз`. Not in the
/// playground, whose files are written whole.
#[cfg(not(target_family = "wasm"))]
pub fn create(path: &str) -> Result<std::fs::File, String> {
    sys::create(path).map_err(|f| explain(path, f, NO_FOLDER, FILE_CANNOT_WRITE))
}

/// The message of `файл_жаз` when writing a file made with [`create`] failed.
pub fn write_error(path: &str) -> String {
    message(path, FILE_CANNOT_WRITE)
}

/// A file of bytes, made anew (0.10: pictures, sound, video); the errors of `файл_жаз`.
pub fn write_bytes(path: &str, bytes: &[u8]) -> Result<(), String> {
    sys::write(path, bytes, false).map_err(|f| explain(path, f, NO_FOLDER, FILE_CANNOT_WRITE))
}

/// `файл_бар_ма`
pub fn exists(path: &str) -> bool {
    sys::exists(path)
}

/// `бума_ма`
pub fn is_dir(path: &str) -> bool {
    sys::is_dir(path)
}

/// `бума_жаса`: the folder and the folders above it.
pub fn create_dir(path: &str) -> Result<(), String> {
    sys::create_dir(path).map_err(|f| explain(path, f, CANNOT_CREATE, CANNOT_CREATE))
}

/// `бума_тізімі`: the names in a folder, in order (by code point; names that are not
/// UTF-8 left out).
pub fn list(path: &str) -> Result<Vec<String>, String> {
    if sys::exists(path) && !sys::is_dir(path) {
        return Err(message(path, NOT_A_FOLDER));
    }
    let mut names = sys::list(path).map_err(|f| explain(path, f, NOT_FOUND, CANNOT_LIST))?;
    names.sort();
    Ok(names)
}

/// `файл_жой`: a file, or an empty folder.
pub fn remove(path: &str) -> Result<(), String> {
    if !sys::exists_here(path) {
        return Err(message(path, NOT_FOUND));
    }
    if sys::is_dir_here(path) {
        match sys::list(path) {
            Ok(names) if !names.is_empty() => return Err(message(path, NOT_EMPTY)),
            Err(f) => return Err(explain(path, f, NOT_FOUND, CANNOT_DELETE)),
            Ok(_) => {}
        }
        sys::remove_dir(path).map_err(|f| explain(path, f, NOT_FOUND, CANNOT_DELETE))
    } else {
        sys::remove_file(path).map_err(|f| explain(path, f, NOT_FOUND, CANNOT_DELETE))
    }
}

/// `файл_атын_өзгерт`: renames or moves a file or folder (a file there is replaced).
pub fn rename(from: &str, to: &str) -> Result<(), String> {
    if !sys::exists_here(from) {
        return Err(message(from, NOT_FOUND));
    }
    sys::rename(from, to).map_err(|f| match f {
        Fail::NotFound => message(to, NO_FOLDER),
        Fail::NoPermission => message(from, NO_PERMISSION),
        Fail::Other => message(from, CANNOT_RENAME),
    })
}

/// `файл_өлшемі`: in bytes.
pub fn size(path: &str) -> Result<i64, String> {
    if sys::is_dir(path) {
        return Err(message(path, NOT_A_FILE));
    }
    sys::size(path)
        .map(|n| n as i64)
        .map_err(|f| explain(path, f, NOT_FOUND, NOT_FOUND))
}

/// The separator of paths here.
pub const SEPARATOR: char = if cfg!(windows) { '\\' } else { '/' };

/// `жол_біріктір(а, б)`: `а`, the separator (unless `а` ends with one), `б`.
pub fn join(a: &str, b: &str) -> String {
    if a.is_empty() {
        b.to_string()
    } else if a.ends_with('/') || (cfg!(windows) && a.ends_with('\\')) {
        format!("{a}{b}")
    } else {
        format!("{a}{SEPARATOR}{b}")
    }
}

/// `деректер_бумасы(атауы)`: the application's own folder for its data, made if missing:
/// `%APPDATA%\атауы` (Windows), `~/Library/Application Support/атауы` (macOS),
/// `$XDG_DATA_HOME/атауы` or `~/.local/share/атауы` (Linux and other Unix), `/деректер/атауы`
/// (the playground). `KZA_DATA_HOME` puts them elsewhere (tests).
pub fn data_dir(name: &str) -> Result<String, String> {
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\', ':', '\0']) {
        return Err(message(name, BAD_NAME));
    }
    let base = sys::data_home().ok_or_else(|| NO_HOME.to_string())?;
    let path = join(&base, name);
    create_dir(&path)?;
    Ok(path)
}

/// `бағдарлама_бумасы()`: the folder of the program — the `.kza` file's for `kzrunb run`
/// (`set_program_dir`), the executable's for a built program; `/` in the playground.
pub fn program_dir() -> String {
    PROGRAM_DIR
        .lock()
        .ok()
        .and_then(|d| d.clone())
        .unwrap_or_else(sys::program_dir)
}

static PROGRAM_DIR: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// `kzrunb run`: the program is the file at `path`.
pub fn set_program_dir(path: &std::path::Path) {
    let parent = path.parent().unwrap_or(std::path::Path::new(""));
    let dir = if parent.as_os_str().is_empty() {
        std::path::PathBuf::from(".")
    } else {
        parent.to_path_buf()
    };
    let dir = if dir.is_absolute() {
        dir
    } else {
        std::env::current_dir().map(|c| c.join(&dir)).unwrap_or(dir)
    };
    let mut text = dir.to_string_lossy().into_owned();
    if text.ends_with("/.") || text.ends_with("\\.") {
        text.truncate(text.len() - 2);
    }
    if let Ok(mut d) = PROGRAM_DIR.lock() {
        *d = Some(text);
    }
}

/// The playground: files the user chose (`файл_ашу_терезесі`) and files to download (what is
/// written under it, the page downloads).
pub const UPLOADS: &str = "/жүктелген";
pub const DOWNLOADS: &str = "/жүктеу";

/// Writes the bytes, making the folders above (a chosen file in the playground).
pub fn put(path: &str, bytes: &[u8]) -> Result<(), String> {
    if let Some(at) = path.rfind('/') {
        create_dir(&path[..at])?;
    }
    sys::write(path, bytes, false).map_err(|f| explain(path, f, NO_FOLDER, FILE_CANNOT_WRITE))
}

/// Base64 (RFC 4648, with padding) back to bytes; `None` if it is not.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut acc = 0u32;
    let mut bits = 0;
    for c in text.bytes().filter(|&c| c != b'=') {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

/// Where the page keeps the playground's data folders.
#[derive(Clone, Copy)]
pub struct FileHost {
    /// The kept files: JSON `{"/деректер/…": "<base64>", …}`.
    pub load: fn() -> String,
    /// A data file changed (`Some(bytes)`) or went (`None`); a file under `/жүктеу` was
    /// written (the page downloads it).
    pub save: fn(path: &str, bytes: Option<&[u8]>),
}

static FILE_HOST: std::sync::OnceLock<FileHost> = std::sync::OnceLock::new();

/// The playground's page (the first call counts).
pub fn set_file_host(host: FileHost) {
    let _ = FILE_HOST.set(host);
}

// ------------------------------------------------------------------ the system's files

#[cfg(not(target_family = "wasm"))]
mod sys {
    use super::{Done, Fail};
    use std::io::{ErrorKind, Write};

    fn fail(e: std::io::Error) -> Fail {
        match e.kind() {
            ErrorKind::NotFound => Fail::NotFound,
            ErrorKind::PermissionDenied => Fail::NoPermission,
            _ => Fail::Other,
        }
    }

    pub fn read(path: &str) -> Done<Vec<u8>> {
        std::fs::read(path).map_err(fail)
    }

    /// A file made anew, to be written bit by bit (0.10: video).
    pub fn create(path: &str) -> Done<std::fs::File> {
        std::fs::File::create(path).map_err(fail)
    }

    pub fn write(path: &str, bytes: &[u8], append: bool) -> Done<()> {
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .append(append)
            .truncate(!append)
            .open(path)
            .and_then(|mut f| f.write_all(bytes))
            .map_err(fail)
    }

    pub fn exists(path: &str) -> bool {
        std::path::Path::new(path).exists()
    }

    pub fn is_dir(path: &str) -> bool {
        std::path::Path::new(path).is_dir()
    }

    /// The name itself (a link, not what it points to).
    pub fn exists_here(path: &str) -> bool {
        std::fs::symlink_metadata(path).is_ok()
    }

    pub fn is_dir_here(path: &str) -> bool {
        std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
    }

    pub fn create_dir(path: &str) -> Done<()> {
        std::fs::create_dir_all(path).map_err(fail)
    }

    pub fn list(path: &str) -> Done<Vec<String>> {
        let mut names = Vec::new();
        for entry in std::fs::read_dir(path).map_err(fail)? {
            if let Some(name) = entry.map_err(fail)?.file_name().to_str() {
                names.push(name.to_string());
            }
        }
        Ok(names)
    }

    pub fn remove_dir(path: &str) -> Done<()> {
        std::fs::remove_dir(path).map_err(fail)
    }

    pub fn remove_file(path: &str) -> Done<()> {
        std::fs::remove_file(path).map_err(fail)
    }

    pub fn rename(from: &str, to: &str) -> Done<()> {
        std::fs::rename(from, to).map_err(fail)
    }

    pub fn size(path: &str) -> Done<u64> {
        std::fs::metadata(path).map(|m| m.len()).map_err(fail)
    }

    fn env(name: &str) -> Option<String> {
        std::env::var(name).ok().filter(|v| !v.is_empty())
    }

    pub fn data_home() -> Option<String> {
        if let Some(home) = env("KZA_DATA_HOME") {
            return Some(home);
        }
        if cfg!(windows) {
            env("APPDATA")
        } else if cfg!(target_os = "macos") {
            env("HOME").map(|h| super::join(&h, "Library/Application Support"))
        } else {
            env("XDG_DATA_HOME")
                .filter(|d| d.starts_with('/'))
                .or_else(|| env("HOME").map(|h| super::join(&h, ".local/share")))
        }
    }

    /// The running executable's folder (`kzrunb` itself, when nothing set another).
    pub fn program_dir() -> String {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_string_lossy().into_owned()))
            .unwrap_or_else(|| ".".into())
    }
}

// ------------------------------------------------------------------ the playground's files

#[cfg(target_family = "wasm")]
mod sys {
    use super::{base64_decode, Done, Fail, DOWNLOADS, FILE_HOST, UPLOADS};
    use std::cell::RefCell;
    use std::collections::{BTreeMap, BTreeSet};

    /// Where the data folders are; the page keeps what is under it.
    const DATA: &str = "/деректер";

    #[derive(Default)]
    struct Tree {
        loaded: bool,
        files: BTreeMap<String, Vec<u8>>,
        dirs: BTreeSet<String>,
    }

    thread_local! {
        static TREE: RefCell<Tree> = RefCell::new(Tree::default());
    }

    /// An absolute path without `.`, `..` and doubled slashes (relative paths start at `/`).
    fn normal(path: &str) -> String {
        let mut parts: Vec<&str> = Vec::new();
        for part in path.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    parts.pop();
                }
                p => parts.push(p),
            }
        }
        format!("/{}", parts.join("/"))
    }

    fn parent(path: &str) -> String {
        match path.rfind('/') {
            Some(0) | None => "/".into(),
            Some(i) => path[..i].into(),
        }
    }

    fn kept(path: &str) -> bool {
        path.starts_with(&format!("{DATA}/")) || path.starts_with(&format!("{DOWNLOADS}/"))
    }

    fn with<T>(f: impl FnOnce(&mut Tree) -> T) -> T {
        TREE.with(|t| {
            let mut tree = t.borrow_mut();
            if !tree.loaded {
                tree.loaded = true;
                tree.dirs.insert("/".into());
                tree.dirs.insert(DOWNLOADS.into());
                tree.dirs.insert(UPLOADS.into());
                if let Some(host) = FILE_HOST.get() {
                    load(&mut tree, &(host.load)());
                }
            }
            f(&mut tree)
        })
    }

    /// The page's kept files: `{"path": "base64", …}`.
    fn load(tree: &mut Tree, text: &str) {
        let Some(crate::json::Json::Object(fields)) = crate::json::parse(text) else {
            return;
        };
        for (path, value) in fields {
            if let crate::json::Json::String(data) = value {
                let path = normal(&path);
                if path.starts_with(&format!("{DOWNLOADS}/")) {
                    continue;
                }
                if let Some(bytes) = base64_decode(&data) {
                    let mut dir = parent(&path);
                    while tree.dirs.insert(dir.clone()) && dir != "/" {
                        dir = parent(&dir);
                    }
                    tree.files.insert(path, bytes);
                }
            }
        }
    }

    fn keep(path: &str, bytes: Option<&[u8]>) {
        if kept(path) {
            if let Some(host) = FILE_HOST.get() {
                (host.save)(path, bytes);
            }
        }
    }

    pub fn read(path: &str) -> Done<Vec<u8>> {
        let path = normal(path);
        with(|t| match t.files.get(&path) {
            Some(bytes) => Ok(bytes.clone()),
            None if t.dirs.contains(&path) => Err(Fail::Other),
            None => Err(Fail::NotFound),
        })
    }

    pub fn write(path: &str, bytes: &[u8], append: bool) -> Done<()> {
        let path = normal(path);
        let all = with(|t| {
            if t.dirs.contains(&path) {
                return Err(Fail::Other);
            }
            if !t.dirs.contains(&parent(&path)) {
                return Err(Fail::NotFound);
            }
            let file = t.files.entry(path.clone()).or_default();
            if !append {
                file.clear();
            }
            file.extend_from_slice(bytes);
            Ok(file.clone())
        })?;
        keep(&path, Some(&all));
        Ok(())
    }

    pub fn exists(path: &str) -> bool {
        let path = normal(path);
        with(|t| t.files.contains_key(&path) || t.dirs.contains(&path))
    }

    pub fn is_dir(path: &str) -> bool {
        let path = normal(path);
        with(|t| t.dirs.contains(&path))
    }

    pub fn exists_here(path: &str) -> bool {
        exists(path)
    }

    pub fn is_dir_here(path: &str) -> bool {
        is_dir(path)
    }

    pub fn create_dir(path: &str) -> Done<()> {
        if path.is_empty() {
            return Ok(());
        }
        let path = normal(path);
        with(|t| {
            let mut dir = path.clone();
            let mut new = Vec::new();
            while !t.dirs.contains(&dir) {
                if t.files.contains_key(&dir) {
                    return Err(Fail::Other);
                }
                new.push(dir.clone());
                dir = parent(&dir);
            }
            t.dirs.extend(new);
            Ok(())
        })
    }

    pub fn list(path: &str) -> Done<Vec<String>> {
        let path = normal(path);
        with(|t| {
            if !t.dirs.contains(&path) {
                return Err(Fail::NotFound);
            }
            let names = t
                .files
                .keys()
                .chain(t.dirs.iter())
                .filter(|p| *p != "/" && parent(p) == path)
                .map(|p| p[p.rfind('/').unwrap_or(0) + 1..].to_string())
                .collect();
            Ok(names)
        })
    }

    pub fn remove_dir(path: &str) -> Done<()> {
        let path = normal(path);
        with(|t| {
            if path == "/" || !t.dirs.remove(&path) {
                return Err(Fail::Other);
            }
            Ok(())
        })
    }

    pub fn remove_file(path: &str) -> Done<()> {
        let path = normal(path);
        with(|t| t.files.remove(&path).map(|_| ()).ok_or(Fail::NotFound))?;
        keep(&path, None);
        Ok(())
    }

    pub fn rename(from: &str, to: &str) -> Done<()> {
        let (from, to) = (normal(from), normal(to));
        let moved = with(|t| {
            if !t.dirs.contains(&parent(&to)) {
                return Err(Fail::NotFound);
            }
            if let Some(bytes) = t.files.remove(&from) {
                if t.dirs.contains(&to) {
                    t.files.insert(from.clone(), bytes);
                    return Err(Fail::Other);
                }
                t.files.insert(to.clone(), bytes.clone());
                return Ok(vec![(from.clone(), None), (to.clone(), Some(bytes))]);
            }
            // A folder: everything under it moves.
            if from == "/" || to.starts_with(&format!("{from}/")) || t.files.contains_key(&to) {
                return Err(Fail::Other);
            }
            let under = |p: &String| *p == from || p.starts_with(&format!("{from}/"));
            let dirs: Vec<String> = t.dirs.iter().filter(|p| under(p)).cloned().collect();
            let files: Vec<String> = t.files.keys().filter(|p| under(p)).cloned().collect();
            let moved_name = |p: &str| format!("{to}{}", &p[from.len()..]);
            let mut changes = Vec::new();
            for d in dirs {
                t.dirs.remove(&d);
                t.dirs.insert(moved_name(&d));
            }
            for f in files {
                let bytes = t.files.remove(&f).unwrap_or_default();
                changes.push((f.clone(), None));
                changes.push((moved_name(&f), Some(bytes.clone())));
                t.files.insert(moved_name(&f), bytes);
            }
            Ok(changes)
        })?;
        for (path, bytes) in moved {
            keep(&path, bytes.as_deref());
        }
        Ok(())
    }

    pub fn size(path: &str) -> Done<u64> {
        read(path).map(|b| b.len() as u64)
    }

    pub fn data_home() -> Option<String> {
        Some(DATA.into())
    }

    pub fn program_dir() -> String {
        "/".into()
    }
}

/// Base64 (RFC 4648, with padding): how the page keeps the playground's data files.
pub fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().fold(0u32, |acc, &b| (acc << 8) | b as u32) << (8 * (3 - chunk.len()));
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(ABC[(n >> (18 - 6 * k)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_and_joining() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64("ә".as_bytes()), "05k=");
        assert_eq!(join("", "а"), "а");
        assert_eq!(join("а/", "б"), "а/б");
        assert_eq!(join("а", "б"), format!("а{SEPARATOR}б"));
    }

    #[test]
    fn names_for_data_folders() {
        for bad in ["", ".", "..", "а/б", "а\\б", "C:", "а\0"] {
            assert!(data_dir(bad).unwrap_err().ends_with(BAD_NAME), "{bad:?}");
        }
    }
}
