//! Building native executables: finds a C compiler (or Zig) and runs it on generated C code.
//!
//! Without `--target`, programs are built for this machine with the system C compiler
//! (Clang, GCC, MSVC); if there is none, with Zig. With `--target`, they are built with Zig,
//! whose `zig cc` carries Clang and the C libraries of every operating system, so a Mac can
//! build `.exe` files for Windows. `kzrunb setup` downloads a pinned Zig release into
//! `~/.kza/zig/`, checking its SHA-256.

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::sha256;

/// The Zig release `kzrunb setup` installs.
pub const ZIG_VERSION: &str = "0.17.1";

/// Zig releases for every machine `kzrunb` runs on: (Zig's platform name, URL, SHA-256, size).
const ZIG_RELEASES: [(&str, &str, &str, u64); 6] = [
    (
        "aarch64-macos",
        "https://ziglang.org/download/0.17.1/zig-aarch64-macos-0.17.1.tar.xz",
        "75f1bc7a1e9852f17ec9a0c1895f767c4ec56d46bc8a834920eece1d0359dd8d",
        54_001_240,
    ),
    (
        "x86_64-macos",
        "https://ziglang.org/download/0.17.1/zig-x86_64-macos-0.17.1.tar.xz",
        "9af07b20319fbd0c92ee46ad23e81d6a782b1aaea2cfb8dcbff35f1d2c7ddbb7",
        59_496_824,
    ),
    (
        "x86_64-linux",
        "https://ziglang.org/download/0.17.1/zig-x86_64-linux-0.17.1.tar.xz",
        "3581863e3cbcfd0fce0efc682ce7e9e93da96668a977791d356a26d2a7e9b17a",
        57_411_036,
    ),
    (
        "aarch64-linux",
        "https://ziglang.org/download/0.17.1/zig-aarch64-linux-0.17.1.tar.xz",
        "a1546d5646eb184437918d6635ca6b762a0e889eac09cef720ee7a1ed3fe7795",
        52_977_364,
    ),
    (
        "x86_64-windows",
        "https://ziglang.org/download/0.17.1/zig-x86_64-windows-0.17.1.zip",
        "b03f477a1943673e02aca0f570e8030dffd536ce1f45cbc4d3326ec31159562e",
        100_343_666,
    ),
    (
        "aarch64-windows",
        "https://ziglang.org/download/0.17.1/zig-aarch64-windows-0.17.1.zip",
        "4789895bdb1e312a2ea73b2a7c0a0cc8d2ab62ba6976e834a7c54cf443377c15",
        96_063_469,
    ),
];

// ------------------------------------------------------------------ targets

/// An operating system and processor to build for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub name: &'static str,
    /// The `-target` that `zig cc` takes.
    pub zig_triple: &'static str,
    pub windows: bool,
}

/// Every target, by its canonical name.
pub const TARGETS: [Target; 6] = [
    Target {
        name: "windows-x64",
        zig_triple: "x86_64-windows-gnu",
        windows: true,
    },
    Target {
        name: "windows-arm64",
        zig_triple: "aarch64-windows-gnu",
        windows: true,
    },
    Target {
        name: "linux-x64",
        zig_triple: "x86_64-linux-musl",
        windows: false,
    },
    Target {
        name: "linux-arm64",
        zig_triple: "aarch64-linux-musl",
        windows: false,
    },
    Target {
        name: "macos-x64",
        zig_triple: "x86_64-macos",
        windows: false,
    },
    Target {
        name: "macos-arm64",
        zig_triple: "aarch64-macos",
        windows: false,
    },
];

/// Finds a target by name. `windows`, `linux` and `macos` alone mean the most common
/// processor: x64 for Windows and Linux, Apple Silicon for macOS.
pub fn parse_target(name: &str) -> Option<Target> {
    let name = match name {
        "windows" => "windows-x64",
        "linux" => "linux-x64",
        "macos" => "macos-arm64",
        other => other,
    };
    TARGETS.iter().copied().find(|t| t.name == name)
}

/// The target this machine is, if it is one of the supported ones.
pub fn host_target() -> Option<Target> {
    let os = if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        return None;
    };
    let arch = if cfg!(target_arch = "x86_64") {
        "x64"
    } else if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        return None;
    };
    parse_target(&format!("{os}-{arch}"))
}

// ---------------------------------------------------------------- compilers

/// A program that turns C into an executable.
pub enum Compiler {
    /// A system C compiler; `msvc` is Microsoft's `cl.exe`, which takes different flags.
    C { path: PathBuf, msvc: bool },
    /// `zig cc`, for this machine (`target: None`) or another.
    Zig {
        path: PathBuf,
        target: Option<Target>,
    },
}

impl Compiler {
    pub fn path(&self) -> &Path {
        match self {
            Compiler::C { path, .. } | Compiler::Zig { path, .. } => path,
        }
    }
}

/// Finds a C compiler: `$KZA_CC` (a name or a path) if set, else the first of `clang`,
/// `gcc`, `cc` and `cl` on the `PATH`.
pub fn find_c_compiler() -> Option<Compiler> {
    let path = if let Some(name) = env::var_os("KZA_CC").filter(|v| !v.is_empty()) {
        let path = PathBuf::from(&name);
        if path.components().count() > 1 {
            path
        } else {
            find_in_path(&name)?
        }
    } else {
        ["clang", "gcc", "cc", "cl"]
            .iter()
            .find_map(|name| find_in_path(OsStr::new(name)))?
    };
    let msvc = path
        .file_stem()
        .is_some_and(|stem| stem.eq_ignore_ascii_case("cl"));
    Some(Compiler::C { path, msvc })
}

/// Finds Zig: `$KZA_ZIG`, the one `kzrunb setup` installed, or `zig` on the `PATH`.
pub fn find_zig() -> Option<PathBuf> {
    if let Some(path) = env::var_os("KZA_ZIG").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(path));
    }
    installed_zig()
        .filter(|path| path.is_file())
        .or_else(|| find_in_path(OsStr::new("zig")))
}

/// Where `kzrunb setup` puts Zig: `~/.kza/zig/<version>/zig` (or `$KZA_HOME/zig/...`).
pub fn installed_zig() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "zig.exe" } else { "zig" };
    Some(kza_home()?.join("zig").join(ZIG_VERSION).join(exe))
}

fn kza_home() -> Option<PathBuf> {
    if let Some(home) = env::var_os("KZA_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(home));
    }
    let home = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".kza"))
}

fn find_in_path(name: &OsStr) -> Option<PathBuf> {
    let paths = env::var_os("PATH")?;
    env::split_paths(&paths).find_map(|dir| {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        if cfg!(windows) {
            let exe = candidate.with_extension("exe");
            if exe.is_file() {
                return Some(exe);
            }
        }
        None
    })
}

/// `KZA_CFLAGS`: more flags for the C compiler, for programs built for this system — for
/// example `-fsanitize=address,undefined -g` to look for memory errors in the runtime.
fn extra_flags() -> Vec<String> {
    std::env::var("KZA_CFLAGS")
        .map(|f| f.split_whitespace().map(String::from).collect())
        .unwrap_or_default()
}

/// Compiles `c_file` into the executable `output`. On failure, returns the compiler's output.
/// `resources` is a Windows resource script (icon, version information) to build in; only Zig
/// can, other compilers ignore it. `window`: the program opens a window, so on Windows it is
/// built for the GUI subsystem (no console window behind it) by Zig and MSVC.
pub fn compile_c(
    compiler: &Compiler,
    c_file: &Path,
    resources: Option<&Path>,
    output: &Path,
    window: bool,
) -> Result<(), String> {
    let mut command = Command::new(compiler.path());
    match compiler {
        Compiler::C { msvc: true, .. } => {
            // Object files go next to the C file, not into the current directory.
            let objects = c_file.parent().unwrap_or(Path::new("."));
            command
                .args(["/nologo", "/O2", "/w", "/utf-8"])
                .arg(c_file)
                .arg(format!("/Fo{}\\", objects.display()))
                .arg(format!("/Fe{}", output.display()));
            if window {
                command.args(["/link", "/SUBSYSTEM:WINDOWS", "/ENTRY:mainCRTStartup"]);
            }
        }
        Compiler::C { msvc: false, .. } => {
            // -ffp-contract=off: no fused multiply-add, so that floating-point results are the
            // interpreter's (the renderer depends on it, docs/UI.md).
            command.args(["-O2", "-w", "-ffp-contract=off"]);
            command.args(extra_flags());
            command.arg("-o").arg(output).arg(c_file);
            if !cfg!(windows) {
                // The clipboard's X11 thread (runtime/kza_clip.c) needs pthreads.
                command.args(["-lm", "-lpthread"]);
            }
            if cfg!(target_os = "linux") {
                // ALSA through dlopen (runtime/kza_media.c): in libc since glibc 2.34.
                command.arg("-ldl");
            }
        }
        Compiler::Zig { target, .. } => {
            command.arg("cc");
            if let Some(target) = target {
                command.args(["-target", target.zig_triple]);
            }
            // -s: no debug symbols (a Linux program shrinks from 1.4 MB to 30 KB).
            command.args(["-O2", "-w", "-s", "-ffp-contract=off"]);
            if target.is_none() {
                command.args(extra_flags());
            }
            command.arg("-o").arg(output).arg(c_file);
            if let Some(resources) = resources {
                command.arg(resources);
            }
            let for_windows = target.as_ref().map_or(cfg!(windows), |t| t.windows);
            if window && for_windows {
                command.arg("-Wl,--subsystem,windows");
            }
        }
    }
    let result = command
        .output()
        .map_err(|e| format!("{}: {e}", compiler.path().display()))?;
    if result.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        ))
    }
}

// ------------------------------------------------------------ Windows resources

/// The KZA icon, built into Windows programs unless `--icon` gives another.
pub const KZA_ICON: &[u8] = include_bytes!("../runtime/kza.ico");

/// Whether `bytes` look like an `.ico` file (with at least one image).
pub fn is_icon(bytes: &[u8]) -> bool {
    bytes.len() >= 22 && bytes[..4] == [0, 0, 1, 0] && u16::from_le_bytes([bytes[4], bytes[5]]) > 0
}

/// The file name of the icon that a resource script from `windows_resources` uses: it must be
/// in the script's directory (Zig refuses absolute paths there).
pub const ICON_FILE: &str = "icon.ico";

/// A Windows resource script: the icon `ICON_FILE` and version information that names the
/// program (Explorer shows it in the file's properties).
pub fn windows_resources(program: &str, exe_name: &str) -> String {
    // Resource scripts escape like C, and write a quote inside a string as "".
    let text = |s: &str| {
        s.chars()
            .filter(|c| !c.is_control())
            .collect::<String>()
            .replace('\\', "\\\\")
            .replace('"', "\"\"")
    };
    let program = text(program);
    let exe_name = text(exe_name);
    let version = crate::VERSION;
    format!(
        r#"#pragma code_page(65001)
1 ICON "{ICON_FILE}"
1 VERSIONINFO
FILEVERSION 1,0,0,0
PRODUCTVERSION 1,0,0,0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "043F04B0"
    BEGIN
      VALUE "FileDescription", "{program}"
      VALUE "ProductName", "{program}"
      VALUE "InternalName", "{program}"
      VALUE "OriginalFilename", "{exe_name}"
      VALUE "FileVersion", "1.0.0.0"
      VALUE "ProductVersion", "1.0.0.0"
      VALUE "Comments", "KZA тілінде жазылған (kzrunb {version})"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x043F, 1200
  END
END
"#
    )
}

// ------------------------------------------------------------ installing Zig

/// Downloads and installs the pinned Zig release for this machine; returns the path of the
/// `zig` executable. `say` reports progress. Uses `curl` and `tar`, which macOS, Linux and
/// Windows 10+ provide.
pub fn install_zig(say: impl Fn(&str)) -> Result<PathBuf, String> {
    let zig = installed_zig().ok_or("үй каталогы табылмады (HOME)")?;
    if zig.is_file() {
        return Ok(zig);
    }
    let platform = zig_platform().ok_or("бұл компьютерге арналған Zig жоқ")?;
    let (_, url, sha256, size) = ZIG_RELEASES
        .iter()
        .find(|(name, ..)| *name == platform)
        .copied()
        .ok_or("бұл компьютерге арналған Zig жоқ")?;

    let version_dir = zig
        .parent()
        .expect("zig is inside a directory")
        .to_path_buf();
    let zig_dir = version_dir
        .parent()
        .expect("versions are inside zig/")
        .to_path_buf();
    fs::create_dir_all(&zig_dir).map_err(|e| format!("{}: {e}", zig_dir.display()))?;
    let id = std::process::id();
    let archive = zig_dir.join(format!(
        "download-{id}.{}",
        if url.ends_with(".zip") {
            "zip"
        } else {
            "tar.xz"
        }
    ));
    let unpack = zig_dir.join(format!("unpack-{id}"));
    let cleanup = || {
        let _ = fs::remove_file(&archive);
        let _ = fs::remove_dir_all(&unpack);
    };

    say(&format!(
        "Zig {ZIG_VERSION} жүктелуде ({} МБ): {url}",
        size / 1_000_000
    ));
    let status = Command::new("curl")
        .args(["--fail", "--location", "--proto", "=https", "--output"])
        .arg(&archive)
        .arg(url)
        .status()
        .map_err(|e| format!("curl іске қосылмады: {e}"))?;
    if !status.success() {
        cleanup();
        return Err(format!("жүктеу сәтсіз аяқталды: {url}"));
    }

    say("SHA-256 тексерілуде");
    let data = fs::read(&archive).map_err(|e| e.to_string())?;
    let actual = sha256::hex_digest(&data);
    if actual != sha256 {
        cleanup();
        return Err(format!(
            "жүктелген файлдың SHA-256 сәйкес емес: {actual}, күтілгені {sha256}"
        ));
    }

    say("архив ашылуда");
    fs::create_dir_all(&unpack).map_err(|e| e.to_string())?;
    let status = Command::new("tar")
        .arg("-xf")
        .arg(&archive)
        .arg("-C")
        .arg(&unpack)
        .status()
        .map_err(|e| format!("tar іске қосылмады: {e}"))?;
    if !status.success() {
        cleanup();
        return Err("архивті ашу сәтсіз аяқталды".to_string());
    }
    // The archive holds one directory, `zig-<platform>-<version>`.
    let extracted = fs::read_dir(&unpack)
        .map_err(|e| e.to_string())?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .find(|path| path.is_dir())
        .ok_or("архивте Zig каталогы жоқ")?;
    let _ = fs::remove_dir_all(&version_dir);
    fs::rename(&extracted, &version_dir).map_err(|e| e.to_string())?;
    cleanup();
    if zig.is_file() {
        Ok(zig)
    } else {
        Err(format!("{} табылмады", zig.display()))
    }
}

/// Zig's name for this machine.
fn zig_platform() -> Option<&'static str> {
    let target = host_target()?;
    Some(match target.name {
        "windows-x64" => "x86_64-windows",
        "windows-arm64" => "aarch64-windows",
        "linux-x64" => "x86_64-linux",
        "linux-arm64" => "aarch64-linux",
        "macos-x64" => "x86_64-macos",
        _ => "aarch64-macos",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kza_icon_is_an_icon() {
        assert!(is_icon(KZA_ICON));
        assert!(!is_icon(b"\x89PNG\r\n\x1a\n not an icon at all"));
    }

    #[test]
    fn resource_scripts_escape_names() {
        let rc = windows_resources("ой\"ын\\", "ой\"ын.exe");
        assert!(rc.contains(r#"VALUE "FileDescription", "ой""ын\\""#));
        assert!(rc.contains(r#"VALUE "OriginalFilename", "ой""ын.exe""#));
        assert!(rc.contains(r#"1 ICON "icon.ico""#));
    }

    #[test]
    fn target_names() {
        assert_eq!(
            parse_target("windows").unwrap().zig_triple,
            "x86_64-windows-gnu"
        );
        assert_eq!(
            parse_target("linux-arm64").unwrap().zig_triple,
            "aarch64-linux-musl"
        );
        assert!(parse_target("macos").is_some());
        assert!(parse_target("amiga").is_none());
    }

    #[test]
    fn every_host_has_a_zig_release() {
        for target in TARGETS {
            let platform = match target.name {
                "windows-x64" => "x86_64-windows",
                "windows-arm64" => "aarch64-windows",
                "linux-x64" => "x86_64-linux",
                "linux-arm64" => "aarch64-linux",
                "macos-x64" => "x86_64-macos",
                _ => "aarch64-macos",
            };
            assert!(ZIG_RELEASES.iter().any(|(name, ..)| *name == platform));
        }
    }
}
