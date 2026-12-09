//! What a program learns about the system it runs on (KZA 0.9): the battery, the network, the
//! system's version and language, the computer's and the user's names, the screen, the
//! processors, the memory and the disk; its own arguments and environment variables; and
//! opening an address or a file with the system's own program. See `docs/SPEC.md`.
//!
//! | Function | macOS | Windows | Linux | Playground |
//! |---|---|---|---|---|
//! | `батарея_деңгейі` 0–100, -1 without a battery; `қуатқа_қосулы_ма` | `pmset -g batt` | `GetSystemPowerStatus` | `/sys/class/power_supply` | `navigator.getBattery()` |
//! | `желі_бар_ма`: an interface up, not loopback, with an IPv4 or a global IPv6 address | `getifaddrs` | `GetAdaptersAddresses` | `getifaddrs` | `navigator.onLine` |
//! | `жүйе_нұсқасы` | `kern.osproductversion` | `RtlGetVersion` | `/etc/os-release` | the browser's |
//! | `жүйе_тілі` (`kk-KZ`) | preferred languages | `GetUserDefaultLocaleName` | `LC_ALL`, `LC_MESSAGES`, `LANG` | `navigator.language` |
//! | `компьютер_аты`, `пайдаланушы_аты` | `gethostname`, `getpwuid` | `GetComputerNameExW`, `GetUserNameW` | as macOS | `""` |
//! | `экран_ені`, `экран_биіктігі`: points, 0 without a screen | `CGDisplayBounds` | `GetSystemMetrics` ÷ `GetDpiForSystem` | the X11 root ÷ `Xft.dpi` | `screen` |
//! | `процессор_саны` | `sysconf` | `GetActiveProcessorCount` | `sysconf` | `hardwareConcurrency` |
//! | `жад_көлемі`, MB (-1 unknown) | `hw.memsize` | `GlobalMemoryStatusEx` | `sysconf` | `deviceMemory` |
//! | `бос_орын(жол)`, MB for the user (-1 unknown) | `statfs` | `GetDiskFreeSpaceExW` | `statvfs` | -1 |
//!
//! `KZA_SYSTEM=<file>`: lines `<функция> = <мән>` (`батарея_деңгейі = 57`, `желі_бар_ма =
//! жалған`, `жүйе_нұсқасы = Ubuntu 24.04`) answer instead of the system — for tests, the same
//! interpreted and compiled. A function not in the file asks the system.

use std::sync::OnceLock;

/// The functions whose answers `KZA_SYSTEM` can give.
pub const FACTS: [&str; 12] = [
    "батарея_деңгейі",
    "қуатқа_қосулы_ма",
    "желі_бар_ма",
    "жүйе_нұсқасы",
    "компьютер_аты",
    "пайдаланушы_аты",
    "жүйе_тілі",
    "экран_ені",
    "экран_биіктігі",
    "процессор_саны",
    "жад_көлемі",
    "бос_орын",
];

pub const NO_FAKES: &str = "KZA_SYSTEM: файл оқылмады";
/// After `KZA_SYSTEM <line>: `.
pub const BAD_FAKE: &str = "жол «атауы = мәні» емес не атауы белгісіз";

/// The answers of a `KZA_SYSTEM` file, by function; `Err(line number)` for a line that is not
/// `<one of FACTS> = <value>`. `#` starts a comment.
pub fn parse_fakes(text: &str) -> Result<Vec<(String, String)>, usize> {
    let mut fakes = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let (name, value) = line.split_once('=').ok_or(n + 1)?;
        let name = name.trim();
        if !FACTS.contains(&name) {
            return Err(n + 1);
        }
        fakes.push((name.to_string(), value.trim().to_string()));
    }
    Ok(fakes)
}

static FAKES: OnceLock<Result<Vec<(String, String)>, String>> = OnceLock::new();

/// What `KZA_SYSTEM` says `name` answers, if it says; an error for a file that cannot be used.
pub fn fake(name: &str) -> Result<Option<String>, String> {
    let fakes = FAKES.get_or_init(|| {
        let Some(path) = std::env::var_os("KZA_SYSTEM").filter(|p| !p.is_empty()) else {
            return Ok(Vec::new());
        };
        let text = std::fs::read_to_string(&path).map_err(|_| NO_FAKES.to_string())?;
        parse_fakes(&text).map_err(|line| format!("KZA_SYSTEM {line}: {BAD_FAKE}"))
    });
    match fakes {
        Ok(fakes) => Ok(fakes
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone())),
        Err(error) => Err(error.clone()),
    }
}

/// After `KZA_SYSTEM: <name> — `.
pub const NOT_INT: &str = "бүтін сан керек";
pub const NOT_BOOL: &str = "ақиқат не жалған керек";

fn fake_int(name: &str) -> Result<Option<i64>, String> {
    match fake(name)? {
        None => Ok(None),
        Some(v) => v
            .parse()
            .map(Some)
            .map_err(|_| format!("KZA_SYSTEM: {name} — {NOT_INT}")),
    }
}

fn fake_bool(name: &str) -> Result<Option<bool>, String> {
    match fake(name)?.as_deref() {
        None => Ok(None),
        Some("ақиқат") => Ok(Some(true)),
        Some("жалған") => Ok(Some(false)),
        Some(_) => Err(format!("KZA_SYSTEM: {name} — {NOT_BOOL}")),
    }
}

/// `батарея_деңгейі()`: 0–100, -1 without a battery.
pub fn battery_level() -> Result<i64, String> {
    match fake_int("батарея_деңгейі")? {
        Some(level) => Ok(level),
        None => Ok(real::power().0),
    }
}

/// `қуатқа_қосулы_ма()`: the computer runs from the mains.
pub fn on_power() -> Result<bool, String> {
    match fake_bool("қуатқа_қосулы_ма")? {
        Some(on) => Ok(on),
        None => Ok(real::power().1),
    }
}

/// `желі_бар_ма()`: an interface up, not loopback, with an IPv4 or a global IPv6 address.
pub fn online() -> Result<bool, String> {
    match fake_bool("желі_бар_ма")? {
        Some(on) => Ok(on),
        None => Ok(real::online()),
    }
}

/// `жүйе_нұсқасы()`: «macOS 26.4.1», «Windows 11 (26100)», «Ubuntu 24.04.1 LTS».
pub fn os_version() -> Result<String, String> {
    match fake("жүйе_нұсқасы")? {
        Some(v) => Ok(v),
        None => Ok(real::os_version()),
    }
}

/// `жүйе_тілі()`: `kk-KZ`, `""` when unknown.
pub fn language() -> Result<String, String> {
    match fake("жүйе_тілі")? {
        Some(v) => Ok(v),
        None => Ok(real::language()),
    }
}

/// `компьютер_аты()`: the computer's name (`gethostname` without `.local`; on Windows its DNS
/// name), `""` when unknown.
pub fn computer_name() -> Result<String, String> {
    match fake("компьютер_аты")? {
        Some(v) => Ok(v),
        None => Ok(host_name(&real::computer_name())),
    }
}

/// A host's name without mDNS's `.local`.
pub fn host_name(name: &str) -> String {
    let name = name.trim();
    name.strip_suffix(".local").unwrap_or(name).to_string()
}

/// `пайдаланушы_аты()`: the user's login name, `""` when unknown.
pub fn user_name() -> Result<String, String> {
    match fake("пайдаланушы_аты")? {
        Some(v) => Ok(v),
        None => Ok(real::user_name()),
    }
}

/// `экран_ені()`: the main screen's width in points (as windows count them); 0 without one.
pub fn screen_width() -> Result<i64, String> {
    match fake_int("экран_ені")? {
        Some(v) => Ok(v),
        None => Ok(real::screen().0),
    }
}

/// `экран_биіктігі()`.
pub fn screen_height() -> Result<i64, String> {
    match fake_int("экран_биіктігі")? {
        Some(v) => Ok(v),
        None => Ok(real::screen().1),
    }
}

/// `процессор_саны()`: the processors (logical cores) online, at least 1.
pub fn cpus() -> Result<i64, String> {
    match fake_int("процессор_саны")? {
        Some(v) => Ok(v),
        None => Ok(real::cpus().max(1)),
    }
}

/// One MB, as `жад_көлемі` and `бос_орын` count.
pub const MB: u64 = 1024 * 1024;

/// `жад_көлемі()`: the memory, MB; -1 when unknown.
pub fn memory() -> Result<i64, String> {
    match fake_int("жад_көлемі")? {
        Some(v) => Ok(v),
        None => Ok(real::memory().map_or(-1, |bytes| (bytes / MB) as i64)),
    }
}

/// `бос_орын(жол)`: the free space the user may fill on the disk of `path` (a file or folder
/// that exists), MB; -1 when unknown.
pub fn free_space(path: &str) -> Result<i64, String> {
    if !crate::files::exists(path) {
        return Err(format!("\"{path}{}", crate::files::NOT_FOUND));
    }
    match fake_int("бос_орын")? {
        Some(v) => Ok(v),
        None => Ok(real::free_space(path).map_or(-1, |bytes| (bytes / MB) as i64)),
    }
}

// ------------------------------------------------------------ arguments, variables, opening

static ARGS: OnceLock<Vec<String>> = OnceLock::new();

/// The program's arguments (`kzrunb run main.kza а б`); the first call counts.
pub fn set_args(args: Vec<String>) {
    let _ = ARGS.set(args);
}

/// `аргументтер()`.
pub fn args() -> Vec<String> {
    ARGS.get().cloned().unwrap_or_default()
}

/// `орта_айнымалысы(атау)`: the variable's text, `""` when it is not set (or the name cannot be
/// one: empty, with `=` or NUL).
pub fn env(name: &str) -> String {
    if name.is_empty() || name.contains(['=', '\0']) {
        return String::new();
    }
    std::env::var_os(name)
        .map(|v| v.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// After `'<what>' `.
pub const OPEN_BAD: &str = "ашылмады: тек http:// не https:// адрес, бар файл не бума ашылады";
pub const OPEN_PROGRAM: &str = "ашылмады: бағдарламаны іске қосуға болмайды";
pub const OPEN_FAILED: &str = "ашылмады";

/// Kinds of files that would run rather than open: `жүйеде_аш` refuses them on every system.
pub const PROGRAMS: [&str; 22] = [
    "exe", "com", "bat", "cmd", "ps1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "msi", "msc",
    "scr", "pif", "lnk", "reg", "hta", "cpl", "app", "command", "desktop",
];

/// Whether `жүйеде_аш` may open it: `Ok(true)` an address, `Ok(false)` a file or folder; the
/// error otherwise.
pub fn openable(target: &str) -> Result<bool, String> {
    let lower = target.to_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        if target.chars().any(char::is_control) {
            return Err(format!("'{target}' {OPEN_BAD}"));
        }
        return Ok(true);
    }
    if !crate::files::exists(target) {
        return Err(format!("'{target}' {OPEN_BAD}"));
    }
    let name = lower.trim_end_matches(['/', '\\']);
    let extension = name.rsplit_once('.');
    if let Some((before, ext)) = extension {
        if !before.ends_with(['/', '\\']) && !before.is_empty() && PROGRAMS.contains(&ext) {
            return Err(format!("'{target}' {OPEN_PROGRAM}"));
        }
    }
    Ok(false)
}

/// `жүйеде_аш(адрес_не_жол)`: an address in the browser, a file or folder with its program.
/// With `KZA_UI_HEADLESS` nothing opens; `KZA_UI_TRACE` prints `ашу <…>`;
/// `KZA_OPEN_PROGRAM=<program>` opens with that program instead (tests).
pub fn open(target: &str) -> Result<(), String> {
    let address = openable(target)?;
    let set = |name: &str| std::env::var_os(name).is_some_and(|v| !v.is_empty());
    if set("KZA_UI_TRACE") {
        eprintln!("ашу {target}");
    }
    if set("KZA_UI_HEADLESS") {
        return Ok(());
    }
    if let Some(program) = std::env::var_os("KZA_OPEN_PROGRAM").filter(|v| !v.is_empty()) {
        return run_opener(&program, target);
    }
    real::open(target, address)
}

/// Runs `program target` and waits; an error if it does not start or does not end well.
#[cfg(not(target_family = "wasm"))]
fn run_opener(program: &std::ffi::OsStr, target: &str) -> Result<(), String> {
    match std::process::Command::new(program)
        .arg(target)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
    {
        Ok(status) if status.success() => Ok(()),
        _ => Err(format!("'{target}' {OPEN_FAILED}")),
    }
}

#[cfg(target_family = "wasm")]
fn run_opener(_: &std::ffi::OsStr, target: &str) -> Result<(), String> {
    Err(format!("'{target}' {OPEN_FAILED}"))
}

/// Where the playground's page answers: `fact(name)` gives the answer of the function of
/// that name as text (`"57"`, `"ақиқат"`, `"kk-KZ"`); `open(address)` opens a new tab.
#[derive(Clone, Copy)]
pub struct SystemHost {
    pub fact: fn(name: &str) -> String,
    pub open: fn(address: &str),
}

static SYSTEM_HOST: OnceLock<SystemHost> = OnceLock::new();

/// The playground's page (the first call counts).
pub fn set_system_host(host: SystemHost) {
    let _ = SYSTEM_HOST.set(host);
}

/// The answers of this system.
mod real {
    /// The page's answer (the playground), or nothing.
    #[allow(dead_code)]
    fn page(name: &str) -> Option<String> {
        super::SYSTEM_HOST.get().map(|host| (host.fact)(name))
    }

    #[cfg(target_family = "wasm")]
    pub fn power() -> (i64, bool) {
        let level = page("батарея_деңгейі")
            .and_then(|v| v.parse().ok())
            .unwrap_or(-1);
        (
            level,
            page("қуатқа_қосулы_ма").map_or(true, |v| v != "жалған"),
        )
    }

    #[cfg(target_family = "wasm")]
    pub fn online() -> bool {
        page("желі_бар_ма").map_or(true, |v| v != "жалған")
    }

    #[cfg(target_family = "wasm")]
    pub fn os_version() -> String {
        page("жүйе_нұсқасы").unwrap_or_default()
    }

    #[cfg(target_family = "wasm")]
    pub fn language() -> String {
        page("жүйе_тілі").unwrap_or_default()
    }

    /// The page's answer as a number.
    #[cfg(target_family = "wasm")]
    fn page_int(name: &str) -> Option<i64> {
        page(name).and_then(|v| v.trim().parse().ok())
    }

    /// Nobody's name in a browser.
    #[cfg(target_family = "wasm")]
    pub fn computer_name() -> String {
        String::new()
    }

    #[cfg(target_family = "wasm")]
    pub fn user_name() -> String {
        String::new()
    }

    #[cfg(target_family = "wasm")]
    pub fn screen() -> (i64, i64) {
        (
            page_int("экран_ені").unwrap_or(0),
            page_int("экран_биіктігі").unwrap_or(0),
        )
    }

    #[cfg(target_family = "wasm")]
    pub fn cpus() -> i64 {
        page_int("процессор_саны").unwrap_or(1)
    }

    /// The page says it in MB (`navigator.deviceMemory`, Chrome only).
    #[cfg(target_family = "wasm")]
    pub fn memory() -> Option<u64> {
        page_int("жад_көлемі")
            .filter(|&mb| mb > 0)
            .map(|mb| mb as u64 * super::MB)
    }

    #[cfg(target_family = "wasm")]
    pub fn free_space(_: &str) -> Option<u64> {
        None
    }

    #[cfg(target_family = "wasm")]
    pub fn open(target: &str, address: bool) -> Result<(), String> {
        match (super::SYSTEM_HOST.get(), address) {
            (Some(host), true) => {
                (host.open)(target);
                Ok(())
            }
            _ => Err(format!("'{target}' {}", super::OPEN_FAILED)),
        }
    }

    /// `open` (macOS) or `xdg-open` (Linux and other Unix), without a shell.
    #[cfg(unix)]
    pub fn open(target: &str, _address: bool) -> Result<(), String> {
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        super::run_opener(std::ffi::OsStr::new(opener), target)
    }

    /// `ShellExecuteW`: what double-clicking does (programs are refused before).
    #[cfg(windows)]
    pub fn open(target: &str, _address: bool) -> Result<(), String> {
        let shell = unsafe { win::LoadLibraryW(win::wide("shell32.dll").as_ptr()) };
        let f = if shell.is_null() {
            std::ptr::null_mut()
        } else {
            unsafe { win::GetProcAddress(shell, b"ShellExecuteW\0".as_ptr()) }
        };
        if f.is_null() {
            return Err(format!("'{target}' {}", super::OPEN_FAILED));
        }
        type Execute = unsafe extern "system" fn(
            *mut std::ffi::c_void,
            *const u16,
            *const u16,
            *const u16,
            *const u16,
            i32,
        ) -> isize;
        // SAFETY: ShellExecuteW with its signature; the strings live through the call.
        let f: Execute = unsafe { std::mem::transmute(f) };
        let (verb, file) = (win::wide("open"), win::wide(target));
        let result = unsafe {
            f(
                std::ptr::null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1, // SW_SHOWNORMAL
            )
        };
        if result > 32 {
            Ok(())
        } else {
            Err(format!("'{target}' {}", super::OPEN_FAILED))
        }
    }

    // ------------------------------------------------------------ macOS

    #[cfg(target_os = "macos")]
    pub fn power() -> (i64, bool) {
        match std::process::Command::new("/usr/bin/pmset")
            .args(["-g", "batt"])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
        {
            Ok(out) => super::pmset_battery(&String::from_utf8_lossy(&out.stdout)),
            Err(_) => (-1, true),
        }
    }

    #[cfg(target_os = "macos")]
    pub fn os_version() -> String {
        extern "C" {
            fn sysctlbyname(
                name: *const std::ffi::c_char,
                old: *mut std::ffi::c_void,
                len: *mut usize,
                new: *mut std::ffi::c_void,
                new_len: usize,
            ) -> i32;
        }
        let mut buf = [0u8; 64];
        let mut len = buf.len();
        // SAFETY: the buffer is as long as we say.
        let ok = unsafe {
            sysctlbyname(
                c"kern.osproductversion".as_ptr(),
                buf.as_mut_ptr().cast(),
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        } == 0;
        let version = if ok {
            let end = buf
                .iter()
                .position(|&b| b == 0)
                .unwrap_or(len.min(buf.len()));
            String::from_utf8_lossy(&buf[..end]).into_owned()
        } else {
            String::new()
        };
        if version.is_empty() {
            "macOS".into()
        } else {
            format!("macOS {version}")
        }
    }

    /// The first of the user's preferred languages (CoreFoundation, opened with `dlopen`).
    #[cfg(target_os = "macos")]
    pub fn language() -> String {
        use std::ffi::{c_char, c_void};
        extern "C" {
            fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
            fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
        }
        type Copy = unsafe extern "C" fn() -> *const c_void;
        type Count = unsafe extern "C" fn(*const c_void) -> isize;
        type At = unsafe extern "C" fn(*const c_void, isize) -> *const c_void;
        type ToC = unsafe extern "C" fn(*const c_void, *mut c_char, isize, u32) -> u8;
        type Release = unsafe extern "C" fn(*const c_void);
        // SAFETY: CoreFoundation's functions with their C signatures; the array is released.
        unsafe {
            let cf = dlopen(
                c"/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation".as_ptr(),
                2,
            );
            if cf.is_null() {
                return String::new();
            }
            let f = |name: &std::ffi::CStr| dlsym(cf, name.as_ptr());
            let (copy, count, at, to_c, release) = (
                f(c"CFLocaleCopyPreferredLanguages"),
                f(c"CFArrayGetCount"),
                f(c"CFArrayGetValueAtIndex"),
                f(c"CFStringGetCString"),
                f(c"CFRelease"),
            );
            if [copy, count, at, to_c, release].iter().any(|p| p.is_null()) {
                return String::new();
            }
            let copy: Copy = std::mem::transmute(copy);
            let count: Count = std::mem::transmute(count);
            let at: At = std::mem::transmute(at);
            let to_c: ToC = std::mem::transmute(to_c);
            let release: Release = std::mem::transmute(release);
            let languages = copy();
            if languages.is_null() {
                return String::new();
            }
            let mut tag = String::new();
            if count(languages) > 0 {
                let mut buf = [0 as c_char; 64];
                // kCFStringEncodingUTF8
                if to_c(at(languages, 0), buf.as_mut_ptr(), 64, 0x0800_0100) != 0 {
                    tag = std::ffi::CStr::from_ptr(buf.as_ptr())
                        .to_string_lossy()
                        .into_owned();
                }
            }
            release(languages);
            super::language_tag(&tag).unwrap_or_default()
        }
    }

    /// The main display's bounds (CoreGraphics, opened with `dlopen`), in points; over X11 when
    /// windows are X11's (`KZA_UI_X11=1`).
    #[cfg(target_os = "macos")]
    pub fn screen() -> (i64, i64) {
        use std::ffi::{c_char, c_void};
        if let Some(size) = crate::ui::x11_screen() {
            return size;
        }
        extern "C" {
            fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
            fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
        }
        #[repr(C)]
        struct Rect {
            x: f64,
            y: f64,
            width: f64,
            height: f64,
        }
        // SAFETY: CoreGraphics's functions with their C signatures.
        unsafe {
            let cg = dlopen(
                c"/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics".as_ptr(),
                2,
            );
            if cg.is_null() {
                return (0, 0);
            }
            let (main, bounds) = (
                dlsym(cg, c"CGMainDisplayID".as_ptr()),
                dlsym(cg, c"CGDisplayBounds".as_ptr()),
            );
            if main.is_null() || bounds.is_null() {
                return (0, 0);
            }
            let main: unsafe extern "C" fn() -> u32 = std::mem::transmute(main);
            let bounds: unsafe extern "C" fn(u32) -> Rect = std::mem::transmute(bounds);
            let r = bounds(main());
            (r.width.round() as i64, r.height.round() as i64)
        }
    }

    #[cfg(target_os = "macos")]
    pub fn memory() -> Option<u64> {
        extern "C" {
            fn sysctlbyname(
                name: *const std::ffi::c_char,
                old: *mut std::ffi::c_void,
                len: *mut usize,
                new: *mut std::ffi::c_void,
                new_len: usize,
            ) -> i32;
        }
        let mut bytes: u64 = 0;
        let mut len = std::mem::size_of::<u64>();
        // SAFETY: hw.memsize is a 64-bit number.
        let ok = unsafe {
            sysctlbyname(
                c"hw.memsize".as_ptr(),
                (&mut bytes as *mut u64).cast(),
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        } == 0;
        (ok && bytes > 0).then_some(bytes)
    }

    /// `statfs`: the blocks free for the user, and their size.
    #[cfg(target_os = "macos")]
    pub fn free_space(path: &str) -> Option<u64> {
        extern "C" {
            #[cfg_attr(target_arch = "x86_64", link_name = "statfs$INODE64")]
            fn statfs(path: *const std::ffi::c_char, buf: *mut u64) -> i32;
        }
        let path = std::ffi::CString::new(path).ok()?;
        // struct statfs (2168 bytes): f_bsize (u32) first, f_bavail (u64) at 24.
        let mut buf = [0u64; 300];
        // SAFETY: the buffer is larger than the struct and aligned as it.
        if unsafe { statfs(path.as_ptr(), buf.as_mut_ptr()) } != 0 {
            return None;
        }
        let block = u64::from(buf[0] as u32);
        Some(buf[3].saturating_mul(block))
    }

    // ------------------------------------------------------------ Unix

    #[cfg(unix)]
    extern "C" {
        fn sysconf(name: i32) -> std::ffi::c_long;
    }

    #[cfg(unix)]
    pub fn computer_name() -> String {
        extern "C" {
            fn gethostname(name: *mut std::ffi::c_char, len: usize) -> i32;
        }
        let mut name = [0u8; 256];
        // SAFETY: the buffer is one byte longer than we say, so the name ends with a NUL.
        if unsafe { gethostname(name.as_mut_ptr().cast(), name.len() - 1) } != 0 {
            return String::new();
        }
        let end = name.iter().position(|&b| b == 0).unwrap_or(0);
        String::from_utf8_lossy(&name[..end]).into_owned()
    }

    /// `getpwuid(getuid())`'s name (the first field of `struct passwd` everywhere), else
    /// `USER`, `LOGNAME`.
    #[cfg(unix)]
    pub fn user_name() -> String {
        extern "C" {
            fn getuid() -> u32;
            fn getpwuid(uid: u32) -> *const *const std::ffi::c_char;
        }
        // SAFETY: getpwuid's record lives until the next call; the name is copied at once.
        unsafe {
            let entry = getpwuid(getuid());
            if !entry.is_null() && !(*entry).is_null() {
                let name = std::ffi::CStr::from_ptr(*entry).to_string_lossy();
                if !name.is_empty() {
                    return name.into_owned();
                }
            }
        }
        ["USER", "LOGNAME"]
            .iter()
            .find_map(|v| std::env::var(v).ok().filter(|v| !v.is_empty()))
            .unwrap_or_default()
    }

    /// `sysconf(_SC_NPROCESSORS_ONLN)`.
    #[cfg(unix)]
    pub fn cpus() -> i64 {
        let name = if cfg!(any(target_os = "linux", target_os = "android")) {
            84
        } else {
            58
        };
        // SAFETY: sysconf only reads.
        unsafe { sysconf(name) as i64 }
    }

    // ------------------------------------------------------------ Linux and other Unix

    /// The X11 screen (0 × 0 without a server).
    #[cfg(all(unix, not(target_os = "macos")))]
    pub fn screen() -> (i64, i64) {
        crate::ui::x11_screen().unwrap_or((0, 0))
    }

    /// `sysconf(_SC_PHYS_PAGES)` pages of `sysconf(_SC_PAGESIZE)` bytes.
    #[cfg(all(unix, not(target_os = "macos")))]
    pub fn memory() -> Option<u64> {
        // SAFETY: sysconf only reads.
        let (pages, size) = unsafe { (sysconf(85), sysconf(30)) };
        (pages > 0 && size > 0).then(|| (pages as u64).saturating_mul(size as u64))
    }

    /// `statvfs`: `f_bavail` blocks of `f_frsize` bytes (the second and fifth fields, as wide
    /// as `unsigned long` in glibc and, on 64-bit systems, in musl).
    #[cfg(all(unix, not(target_os = "macos")))]
    pub fn free_space(path: &str) -> Option<u64> {
        use std::ffi::c_ulong;
        extern "C" {
            fn statvfs(path: *const std::ffi::c_char, buf: *mut c_ulong) -> i32;
        }
        let path = std::ffi::CString::new(path).ok()?;
        let mut buf: [c_ulong; 64] = [0; 64];
        // SAFETY: the buffer is larger than struct statvfs and aligned as it.
        if unsafe { statvfs(path.as_ptr(), buf.as_mut_ptr()) } != 0 {
            return None;
        }
        // `unsigned long` is 32 bits wide on 32-bit systems.
        #[allow(clippy::unnecessary_cast)]
        Some((buf[4] as u64).saturating_mul(buf[1] as u64))
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    pub fn power() -> (i64, bool) {
        let read = |path: std::path::PathBuf| std::fs::read_to_string(path).unwrap_or_default();
        // In the order of their names (BAT0 before BAT1), as the C runtime reads them.
        let mut dirs: Vec<std::path::PathBuf> = std::fs::read_dir("/sys/class/power_supply")
            .map(|entries| entries.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        dirs.sort();
        let supplies: Vec<[String; 4]> = dirs
            .iter()
            .map(|dir| ["type", "capacity", "status", "online"].map(|file| read(dir.join(file))))
            .collect();
        super::linux_battery(&supplies)
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    pub fn os_version() -> String {
        std::fs::read_to_string("/etc/os-release")
            .ok()
            .and_then(|text| super::os_release(&text))
            .unwrap_or_else(|| "Linux".into())
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    pub fn language() -> String {
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|name| std::env::var(name).ok().filter(|v| !v.is_empty()))
            .next()
            .and_then(|v| super::language_tag(&v))
            .unwrap_or_default()
    }

    /// `getifaddrs`: an interface up and running, not loopback, with an IPv4 or a global IPv6
    /// address.
    #[cfg(unix)]
    pub fn online() -> bool {
        #[repr(C)]
        struct IfAddrs {
            next: *mut IfAddrs,
            name: *mut std::ffi::c_char,
            flags: u32,
            addr: *mut u8,
            netmask: *mut u8,
            dstaddr: *mut u8,
            data: *mut std::ffi::c_void,
        }
        extern "C" {
            fn getifaddrs(list: *mut *mut IfAddrs) -> i32;
            fn freeifaddrs(list: *mut IfAddrs);
        }
        const UP: u32 = 0x1;
        const LOOPBACK: u32 = 0x8;
        const RUNNING: u32 = 0x40;
        let (inet, inet6) = if cfg!(target_os = "macos") {
            (2, 30)
        } else {
            (2, 10)
        };
        let mut list = std::ptr::null_mut();
        // SAFETY: getifaddrs fills the list, which is walked and then freed.
        unsafe {
            if getifaddrs(&mut list) != 0 {
                return false;
            }
            let mut found = false;
            let mut at = list;
            while !at.is_null() && !found {
                let i = &*at;
                if i.flags & (UP | RUNNING) == UP | RUNNING
                    && i.flags & LOOPBACK == 0
                    && !i.addr.is_null()
                {
                    // macOS: length, then family (a byte); Linux: the family in two bytes.
                    let family = if cfg!(target_os = "macos") {
                        *i.addr.add(1) as u16
                    } else {
                        u16::from_ne_bytes([*i.addr, *i.addr.add(1)])
                    };
                    if family == inet {
                        found = true;
                    } else if family == inet6 {
                        let (a, b) = (*i.addr.add(8), *i.addr.add(9));
                        found = !(a == 0xfe && b & 0xc0 == 0x80); // not link-local
                    }
                }
                at = i.next;
            }
            freeifaddrs(list);
            found
        }
    }

    // ------------------------------------------------------------ Windows

    #[cfg(windows)]
    mod win {
        #[repr(C)]
        pub struct PowerStatus {
            pub ac_line: u8,
            pub battery_flag: u8,
            pub percent: u8,
            pub saver: u8,
            pub life: u32,
            pub full_life: u32,
        }

        #[link(name = "kernel32")]
        extern "system" {
            pub fn GetSystemPowerStatus(status: *mut PowerStatus) -> i32;
            pub fn GetUserDefaultLocaleName(name: *mut u16, len: i32) -> i32;
            pub fn GetModuleHandleW(name: *const u16) -> *mut std::ffi::c_void;
            pub fn LoadLibraryW(name: *const u16) -> *mut std::ffi::c_void;
            pub fn GetProcAddress(
                module: *mut std::ffi::c_void,
                name: *const u8,
            ) -> *mut std::ffi::c_void;
            pub fn GetComputerNameExW(kind: i32, name: *mut u16, len: *mut u32) -> i32;
            pub fn GetActiveProcessorCount(group: u16) -> u32;
            pub fn GlobalMemoryStatusEx(status: *mut MemoryStatus) -> i32;
            pub fn GetVolumePathNameW(path: *const u16, volume: *mut u16, len: u32) -> i32;
            pub fn GetDiskFreeSpaceExW(
                path: *const u16,
                free_to_caller: *mut u64,
                total: *mut u64,
                free: *mut u64,
            ) -> i32;
        }

        /// MEMORYSTATUSEX
        #[repr(C)]
        pub struct MemoryStatus {
            pub length: u32,
            pub load: u32,
            pub total_phys: u64,
            pub rest: [u64; 6],
        }

        /// A function of a system library, found at run time (as the C runtime does, so that a
        /// console program links nothing new); null when there is none.
        pub fn function(library: &str, name: &std::ffi::CStr) -> *mut std::ffi::c_void {
            // SAFETY: LoadLibraryW and GetProcAddress with NUL-ended names.
            unsafe {
                let lib = LoadLibraryW(wide(library).as_ptr());
                if lib.is_null() {
                    return std::ptr::null_mut();
                }
                GetProcAddress(lib, name.as_ptr().cast())
            }
        }

        #[link(name = "iphlpapi")]
        extern "system" {
            pub fn GetAdaptersAddresses(
                family: u32,
                flags: u32,
                reserved: *mut std::ffi::c_void,
                addresses: *mut u8,
                size: *mut u32,
            ) -> u32;
        }

        pub fn wide(text: &str) -> Vec<u16> {
            text.encode_utf16().chain(std::iter::once(0)).collect()
        }
    }

    #[cfg(windows)]
    pub fn power() -> (i64, bool) {
        let mut s = win::PowerStatus {
            ac_line: 255,
            battery_flag: 255,
            percent: 255,
            saver: 0,
            life: 0,
            full_life: 0,
        };
        // SAFETY: the struct is the system's SYSTEM_POWER_STATUS.
        if unsafe { win::GetSystemPowerStatus(&mut s) } == 0 {
            return (-1, true);
        }
        let no_battery = s.battery_flag == 255 || s.battery_flag & 128 != 0 || s.percent == 255;
        let level = if no_battery {
            -1
        } else {
            i64::from(s.percent.min(100))
        };
        (level, s.ac_line == 1 || (s.ac_line == 255 && no_battery))
    }

    #[cfg(windows)]
    pub fn online() -> bool {
        // GAA_FLAG_SKIP_ANYCAST | MULTICAST | DNS_SERVER
        let flags = 0x2 | 0x4 | 0x8;
        let mut size: u32 = 16 * 1024;
        let mut buf = vec![0u8; size as usize];
        // SAFETY: the system fills the buffer (asking for a larger one once if need be) with
        // IP_ADAPTER_ADDRESSES records, read by their documented offsets (64-bit).
        unsafe {
            let mut result = win::GetAdaptersAddresses(
                0,
                flags,
                std::ptr::null_mut(),
                buf.as_mut_ptr(),
                &mut size,
            );
            if result == 111 {
                buf = vec![0u8; size as usize];
                result = win::GetAdaptersAddresses(
                    0,
                    flags,
                    std::ptr::null_mut(),
                    buf.as_mut_ptr(),
                    &mut size,
                );
            }
            if result != 0 {
                return false;
            }
            let read_u32 = |p: *const u8| u32::from_ne_bytes(*(p as *const [u8; 4]));
            let read_ptr = |p: *const u8| *(p as *const *const u8);
            let mut adapter = buf.as_ptr();
            while !adapter.is_null() {
                let if_type = read_u32(adapter.add(100));
                let oper_status = read_u32(adapter.add(104));
                if oper_status == 1 && if_type != 24 {
                    let mut unicast = read_ptr(adapter.add(24));
                    while !unicast.is_null() {
                        let sockaddr = read_ptr(unicast.add(16));
                        if !sockaddr.is_null() {
                            let family = u16::from_ne_bytes([*sockaddr, *sockaddr.add(1)]);
                            if family == 2 {
                                return true;
                            }
                            if family == 23 {
                                let (a, b) = (*sockaddr.add(8), *sockaddr.add(9));
                                if !(a == 0xfe && b & 0xc0 == 0x80) {
                                    return true;
                                }
                            }
                        }
                        unicast = read_ptr(unicast.add(8));
                    }
                }
                adapter = read_ptr(adapter.add(8));
            }
            false
        }
    }

    #[cfg(windows)]
    pub fn os_version() -> String {
        #[repr(C)]
        struct Info {
            size: u32,
            major: u32,
            minor: u32,
            build: u32,
            platform: u32,
            service_pack: [u16; 128],
        }
        let mut info = Info {
            size: std::mem::size_of::<Info>() as u32,
            major: 0,
            minor: 0,
            build: 0,
            platform: 0,
            service_pack: [0; 128],
        };
        // SAFETY: RtlGetVersion from ntdll (always loaded) fills an RTL_OSVERSIONINFOW.
        unsafe {
            let ntdll = win::GetModuleHandleW(win::wide("ntdll.dll").as_ptr());
            let f = if ntdll.is_null() {
                std::ptr::null_mut()
            } else {
                win::GetProcAddress(ntdll, b"RtlGetVersion\0".as_ptr())
            };
            if f.is_null() {
                return "Windows".into();
            }
            let f: unsafe extern "system" fn(*mut Info) -> i32 = std::mem::transmute(f);
            if f(&mut info) != 0 {
                return "Windows".into();
            }
        }
        super::windows_version(info.major, info.minor, info.build)
    }

    /// The computer's DNS host name (its letters as the user wrote them).
    #[cfg(windows)]
    pub fn computer_name() -> String {
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        // SAFETY: ComputerNameDnsHostname into a buffer as long as we say.
        if unsafe { win::GetComputerNameExW(1, buf.as_mut_ptr(), &mut len) } == 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())])
    }

    /// `GetUserNameW` (advapi32), else `USERNAME`.
    #[cfg(windows)]
    pub fn user_name() -> String {
        let f = win::function("advapi32.dll", c"GetUserNameW");
        if !f.is_null() {
            let mut buf = [0u16; 257];
            let mut len = buf.len() as u32;
            // SAFETY: GetUserNameW with its signature; len counts the ending NUL.
            let f: unsafe extern "system" fn(*mut u16, *mut u32) -> i32 =
                unsafe { std::mem::transmute(f) };
            if unsafe { f(buf.as_mut_ptr(), &mut len) } != 0 && len > 1 {
                return String::from_utf16_lossy(&buf[..(len as usize - 1).min(buf.len())]);
            }
        }
        std::env::var("USERNAME").unwrap_or_default()
    }

    /// `GetSystemMetrics` (user32), in points: its pixels over the system's scale
    /// (`GetDpiForSystem`, 96 for a program unaware of it, which gets points already).
    #[cfg(windows)]
    pub fn screen() -> (i64, i64) {
        let metrics = win::function("user32.dll", c"GetSystemMetrics");
        if metrics.is_null() {
            return (0, 0);
        }
        let dpi = win::function("user32.dll", c"GetDpiForSystem");
        // SAFETY: the functions with their signatures.
        unsafe {
            let metrics: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(metrics);
            let dpi = if dpi.is_null() {
                96
            } else {
                let dpi: unsafe extern "system" fn() -> u32 = std::mem::transmute(dpi);
                dpi()
            };
            let scale = if dpi == 0 { 1.0 } else { f64::from(dpi) / 96.0 };
            let points = |pixels: i32| (f64::from(pixels.max(0)) / scale).round() as i64;
            (points(metrics(0)), points(metrics(1)))
        }
    }

    #[cfg(windows)]
    pub fn cpus() -> i64 {
        // SAFETY: ALL_PROCESSOR_GROUPS.
        i64::from(unsafe { win::GetActiveProcessorCount(0xffff) })
    }

    #[cfg(windows)]
    pub fn memory() -> Option<u64> {
        let mut status = win::MemoryStatus {
            length: std::mem::size_of::<win::MemoryStatus>() as u32,
            load: 0,
            total_phys: 0,
            rest: [0; 6],
        };
        // SAFETY: the struct is MEMORYSTATUSEX, its length set.
        let ok = unsafe { win::GlobalMemoryStatusEx(&mut status) } != 0;
        (ok && status.total_phys > 0).then_some(status.total_phys)
    }

    /// The volume of the path (a file's too), then `GetDiskFreeSpaceExW`'s space for the user.
    #[cfg(windows)]
    pub fn free_space(path: &str) -> Option<u64> {
        let mut volume = [0u16; 1024];
        let mut free = 0u64;
        // SAFETY: the buffers are as long as we say.
        unsafe {
            if win::GetVolumePathNameW(win::wide(path).as_ptr(), volume.as_mut_ptr(), 1024) == 0 {
                return None;
            }
            let ok = win::GetDiskFreeSpaceExW(
                volume.as_ptr(),
                &mut free,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            (ok != 0).then_some(free)
        }
    }

    #[cfg(windows)]
    pub fn language() -> String {
        let mut buf = [0u16; 85];
        // SAFETY: the buffer is LOCALE_NAME_MAX_LENGTH long.
        let n = unsafe { win::GetUserDefaultLocaleName(buf.as_mut_ptr(), 85) };
        if n <= 1 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..n as usize - 1])
    }
}

/// `/etc/os-release`: `PRETTY_NAME`, else `NAME` and `VERSION_ID`.
pub fn os_release(text: &str) -> Option<String> {
    let field = |key: &str| {
        text.lines().find_map(|line| {
            let value = line.trim().strip_prefix(key)?.strip_prefix('=')?;
            let value = value.trim().trim_matches(|c| c == '"' || c == '\'');
            (!value.is_empty()).then(|| value.to_string())
        })
    };
    field("PRETTY_NAME").or_else(|| {
        let name = field("NAME")?;
        Some(match field("VERSION_ID") {
            Some(version) => format!("{name} {version}"),
            None => name,
        })
    })
}

/// A locale as a language tag: `kk_KZ.UTF-8` and `kk_KZ@...` → `kk-KZ`; `C`, `POSIX` and
/// nothing → `None`.
pub fn language_tag(locale: &str) -> Option<String> {
    let tag = locale.split(['.', '@']).next().unwrap_or("").trim();
    if tag.is_empty() || tag == "C" || tag == "POSIX" {
        return None;
    }
    Some(tag.replace('_', "-"))
}

/// `pmset -g batt` (macOS): the level, -1 without a battery, and whether the computer runs from
/// the mains.
pub fn pmset_battery(output: &str) -> (i64, bool) {
    let mains = !output.contains("'Battery Power'");
    let level = output
        .lines()
        .find(|line| line.contains("InternalBattery"))
        .and_then(|line| {
            let before = line.split('%').next()?;
            let digits: String = before
                .chars()
                .rev()
                .take_while(char::is_ascii_digit)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            digits.parse().ok()
        })
        .unwrap_or(-1);
    (level, mains)
}

/// Linux's power supplies (`/sys/class/power_supply/*`): each one's `type`, `capacity`,
/// `status` and `online` (empty when missing) → the level, -1 without a battery, and whether
/// the computer runs from the mains (a mains supply online, or a battery charging or full;
/// without a battery, yes).
pub fn linux_battery(supplies: &[[String; 4]]) -> (i64, bool) {
    let batteries: Vec<&[String; 4]> = supplies
        .iter()
        .filter(|s| s[0].trim() == "Battery")
        .collect();
    let mains_online = supplies
        .iter()
        .any(|s| s[0].trim() == "Mains" && s[3].trim() == "1");
    let Some(battery) = batteries.first() else {
        return (-1, true);
    };
    let level = battery[1]
        .trim()
        .parse::<i64>()
        .map_or(-1, |l| l.clamp(0, 100));
    let status = battery[2].trim();
    let plugged = mains_online || matches!(status, "Charging" | "Full" | "Not charging");
    (level, plugged)
}

/// Windows's version: 10.0 builds from 22000 are Windows 11.
pub fn windows_version(major: u32, minor: u32, build: u32) -> String {
    let name = match (major, minor) {
        (10, 0) if build >= 22000 => "11".to_string(),
        (10, 0) => "10".to_string(),
        (6, 3) => "8.1".to_string(),
        (6, 2) => "8".to_string(),
        (6, 1) => "7".to_string(),
        _ => format!("{major}.{minor}"),
    };
    format!("Windows {name} ({build})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fakes() {
        assert_eq!(
            parse_fakes("батарея_деңгейі = 57\n# түсініктеме\n\nжүйе_нұсқасы=Ubuntu 24.04 # иә\n"),
            Ok(vec![
                ("батарея_деңгейі".into(), "57".into()),
                ("жүйе_нұсқасы".into(), "Ubuntu 24.04".into())
            ])
        );
        assert_eq!(parse_fakes("батарея = 5"), Err(1));
        assert_eq!(parse_fakes("\nжелі_бар_ма ақиқат"), Err(2));
    }

    #[test]
    fn sources() {
        assert_eq!(
            os_release(
                "NAME=\"Ubuntu\"\nVERSION_ID=\"24.04\"\nPRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\n"
            )
            .as_deref(),
            Some("Ubuntu 24.04.1 LTS")
        );
        assert_eq!(
            os_release("NAME=Alpine Linux\nVERSION_ID=3.20.3\n").as_deref(),
            Some("Alpine Linux 3.20.3")
        );
        assert_eq!(os_release(""), None);
        assert_eq!(language_tag("kk_KZ.UTF-8").as_deref(), Some("kk-KZ"));
        assert_eq!(language_tag("ru_RU@euro").as_deref(), Some("ru-RU"));
        assert_eq!(language_tag("en-KZ").as_deref(), Some("en-KZ"));
        assert_eq!(language_tag("C.UTF-8"), None);
        assert_eq!(language_tag(""), None);
        assert_eq!(
            pmset_battery("Now drawing from 'Battery Power'\n -InternalBattery-0 (id=22216803)\t80%; discharging; (no estimate) present: true\n"),
            (80, false)
        );
        assert_eq!(
            pmset_battery("Now drawing from 'AC Power'\n -InternalBattery-0 (id=1)\t100%; charged; 0:00 remaining present: true\n"),
            (100, true)
        );
        assert_eq!(pmset_battery("Now drawing from 'AC Power'\n"), (-1, true));
        let supply = |t: &str, c: &str, s: &str, o: &str| [t, c, s, o].map(String::from);
        assert_eq!(
            linux_battery(&[
                supply("Mains", "", "", "0\n"),
                supply("Battery", "57\n", "Discharging\n", "")
            ]),
            (57, false)
        );
        assert_eq!(
            linux_battery(&[supply("Battery", "100", "Full", "")]),
            (100, true)
        );
        assert_eq!(
            linux_battery(&[
                supply("Mains", "", "", "1"),
                supply("Battery", "40", "Discharging", "")
            ]),
            (40, true)
        );
        assert_eq!(linux_battery(&[]), (-1, true));
        assert_eq!(host_name("MacBookPro.local"), "MacBookPro");
        assert_eq!(host_name(" kza-pc\n"), "kza-pc");
        assert_eq!(host_name("local"), "local");
        assert_eq!(windows_version(10, 0, 26100), "Windows 11 (26100)");
        assert_eq!(windows_version(10, 0, 19045), "Windows 10 (19045)");
    }
}
