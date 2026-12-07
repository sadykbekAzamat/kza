//! Building native executables: finds a C compiler and runs it on generated C code.

use std::env;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A C compiler found on this machine.
pub struct CCompiler {
    pub path: PathBuf,
    /// Microsoft's `cl.exe`, which takes different flags.
    pub msvc: bool,
}

/// Finds a C compiler: `$KZA_CC` (a name or a path) if set, else the first of `clang`,
/// `gcc`, `cc` and `cl` on the `PATH`.
pub fn find_c_compiler() -> Option<CCompiler> {
    if let Some(name) = env::var_os("KZA_CC").filter(|v| !v.is_empty()) {
        let path = PathBuf::from(&name);
        let path = if path.components().count() > 1 {
            path
        } else {
            find_in_path(&name)?
        };
        return Some(compiler(path));
    }
    ["clang", "gcc", "cc", "cl"]
        .iter()
        .find_map(|name| find_in_path(OsStr::new(name)))
        .map(compiler)
}

fn compiler(path: PathBuf) -> CCompiler {
    let msvc = path
        .file_stem()
        .is_some_and(|stem| stem.eq_ignore_ascii_case("cl"));
    CCompiler { path, msvc }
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

/// Compiles `c_file` into the executable `output`. On failure, returns the compiler's output.
pub fn compile_c(compiler: &CCompiler, c_file: &Path, output: &Path) -> Result<(), String> {
    let mut command = Command::new(&compiler.path);
    if compiler.msvc {
        // Object files go next to the C file, not into the current directory.
        let objects = c_file.parent().unwrap_or(Path::new("."));
        command
            .args(["/nologo", "/O2", "/w", "/utf-8"])
            .arg(c_file)
            .arg(format!("/Fo{}\\", objects.display()))
            .arg(format!("/Fe{}", output.display()));
    } else {
        command.args(["-O2", "-w", "-o"]).arg(output).arg(c_file);
        if !cfg!(windows) {
            command.arg("-lm");
        }
    }
    let result = command
        .output()
        .map_err(|e| format!("{}: {e}", compiler.path.display()))?;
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
