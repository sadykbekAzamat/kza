//! `kzrunb` — the KZA command-line tool.

use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{env, fs, process, thread};

/// The interpreter recurses on the native stack, so programs run on a thread with a large one.
const STACK_SIZE: usize = 512 * 1024 * 1024;

const HELP: &str = "\
kzrunb — the KZA programming language

USAGE:
    kzrunb <COMMAND> [ARGS]

COMMANDS:
    run [file.kza]     Run a program (default: main.kza)
    repl               Type KZA a line at a time (also `kzrunb` alone, in a terminal)
    check <file.kza>   Check a program for errors without running it
    new <name>         Create a new project
    build <file.kza>   Compile to a native executable
                       options: -o <output>
                                --target <os>  build for another system: windows, linux,
                                               macos, windows-arm64, linux-arm64, macos-x64
                                --emit c       write the C code only
                                --icon <file>  the program's icon, .ico or .png (default: KZA's)
                                --app          a macOS application: <name>.app with its icon
    fmt <files.kza>    Put programs in the standard layout (indentation, spaces); --check only checks
    lsp                Language server for editors (Language Server Protocol over stdio)
    setup              Download Zig (~50 MB, once): builds for every system, no C compiler needed
    ast <file.kza>     Print the syntax tree (for compiler development)
    ir <file.kza>      Print the typed intermediate representation (for compiler development)
    licenses           Show the licences of KZA and of the font programs draw text with
    help               Show this message
    --version, -V      Show the version

A file can also be run directly: kzrunb main.kza
";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map(String::as_str);
    let code = match arg(0) {
        // In a terminal, `kzrunb` alone starts the REPL.
        None if io::stdin().is_terminal() => cmd_repl(),
        Some("repl") => cmd_repl(),
        None | Some("help" | "--help" | "-h") => {
            print!("{HELP}");
            0
        }
        Some("--version" | "-V" | "version") => {
            println!("kzrunb {}", kza::VERSION);
            0
        }
        Some("run") => {
            // `kzrunb run main.kza а б`: what follows the file is the program's (аргументтер()).
            kza::system::set_args(args.iter().skip(2).cloned().collect());
            cmd_run(arg(1).unwrap_or("main.kza"))
        }
        Some("check") => with_file(arg(1), "check", cmd_check),
        Some("ast") => with_file(arg(1), "ast", cmd_ast),
        Some("ir") => with_file(arg(1), "ir", cmd_ir),
        Some("build") => cmd_build(&args[1..]),
        Some("setup") => cmd_setup(),
        Some("licenses" | "licences") => {
            println!(
                "{}\n----------------------------------------------------------------------\n\n{}",
                include_str!("../LICENSE").trim_end(),
                kza::ui::font::font().notice.trim_end()
            );
            0
        }
        Some("fmt") => cmd_fmt(&args[1..]),
        Some("lsp") => match kza::lsp::serve(io::stdin().lock(), io::stdout().lock()) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("қате: {e}");
                1
            }
        },
        Some("new") => match arg(1) {
            Some(name) => cmd_new(name),
            None => usage("new <name>"),
        },
        Some(path) if path.ends_with(".kza") => cmd_run(path),
        Some(other) => {
            eprintln!("қате: белгісіз команда '{other}'\n");
            eprint!("{HELP}");
            2
        }
    };
    ExitCode::from(code)
}

fn with_file(path: Option<&str>, command: &str, f: fn(&str) -> u8) -> u8 {
    match path {
        Some(path) => f(path),
        None => usage(&format!("{command} <file.kza>")),
    }
}

fn usage(text: &str) -> u8 {
    eprintln!("usage: kzrunb {text}");
    2
}

fn read_source(path: &str) -> Option<String> {
    match fs::read_to_string(path) {
        Ok(source) => Some(source),
        Err(e) => {
            eprintln!("қате: '{path}' файлын оқу мүмкін болмады: {e}");
            None
        }
    }
}

fn report(error: &kza::KzaError, sources: &kza::Sources) {
    let color = io::stderr().is_terminal() && env::var_os("NO_COLOR").is_none();
    eprint!("{}", sources.render(error, color));
}

fn report_all(errors: &[kza::KzaError], sources: &kza::Sources) {
    for (i, error) in errors.iter().enumerate() {
        if i > 0 {
            eprintln!();
        }
        report(error, sources);
    }
    if errors.len() > 1 {
        eprintln!("\n{} қате табылды", errors.len());
    }
}

fn cmd_run(path: &str) -> u8 {
    kza::files::set_program_dir(Path::new(path));
    let Some(source) = read_source(path) else {
        return 1;
    };
    let thread_path = path.to_string();
    // This (main) thread shows the program's window, if it opens one (macOS needs that).
    let window_requests = kza::ui::host::install();
    let handle = thread::Builder::new()
        .name("kza-main".into())
        .stack_size(STACK_SIZE)
        .spawn(move || {
            let _done = kza::ui::host::DoneGuard;
            let (sources, compiled) = kza::compile_program(&thread_path, &source);
            let result = compiled.and_then(|compiled| {
                let stdout = io::stdout();
                let mut out = stdout.lock();
                kza::interpreter::Interpreter::new(&mut out)
                    .run(&compiled.program)
                    .map_err(|e| vec![e])
            });
            (sources, result)
        });
    let result = match handle {
        Ok(handle) => kza::ui::host::serve(window_requests, handle, |(_, result)| result.is_ok()),
        Err(e) => {
            eprintln!("қате: орындау ағынын бастау мүмкін болмады: {e}");
            return 1;
        }
    };
    match result {
        Ok((_, Ok(()))) => 0,
        Ok((sources, Err(errors))) => {
            report_all(&errors, &sources);
            1
        }
        // The panic message has already been printed by the default hook.
        Err(_) => 101,
    }
}

fn cmd_check(path: &str) -> u8 {
    let Some(source) = read_source(path) else {
        return 1;
    };
    match kza::compile_program(path, &source) {
        (_, Ok(_)) => {
            println!("✓ {path}: қате табылмады");
            0
        }
        (sources, Err(errors)) => {
            report_all(&errors, &sources);
            1
        }
    }
}

fn cmd_ast(path: &str) -> u8 {
    let Some(source) = read_source(path) else {
        return 1;
    };
    match kza::parse(&source) {
        Ok(program) => {
            println!("{program:#?}");
            0
        }
        Err(error) => {
            report(&error, &kza::Sources::single(path, &source));
            1
        }
    }
}

fn cmd_ir(path: &str) -> u8 {
    let Some(source) = read_source(path) else {
        return 1;
    };
    match kza::compile_program(path, &source) {
        (_, Ok(compiled)) => {
            print!("{}", compiled.module);
            0
        }
        (sources, Err(errors)) => {
            report_all(&errors, &sources);
            1
        }
    }
}

/// Exit code when no C compiler is installed (the native tests skip on it).
const NO_C_COMPILER: u8 = 3;

fn cmd_build(args: &[String]) -> u8 {
    const USAGE: &str =
        "build <file.kza> [-o <output>] [--target <os>] [--emit c] [--icon <file.ico|file.png>] [--app]";
    let mut input = None;
    let mut output = None;
    let mut icon_path: Option<String> = None;
    let mut target = None;
    let mut emit_c = false;
    let mut app = false;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "-o" => match rest.next() {
                Some(value) => output = Some(value.clone()),
                None => return usage(USAGE),
            },
            "--target" => match rest.next() {
                Some(name) => match kza::native::parse_target(name) {
                    Some(t) => target = Some(t),
                    None => {
                        let names: Vec<&str> =
                            kza::native::TARGETS.iter().map(|t| t.name).collect();
                        eprintln!(
                            "қате: белгісіз жүйе '{name}'. Мүмкін мәндер: windows, linux, macos, {}",
                            names.join(", ")
                        );
                        return 2;
                    }
                },
                None => return usage(USAGE),
            },
            "--emit" => match rest.next().map(String::as_str) {
                Some("c") => emit_c = true,
                _ => return usage(USAGE),
            },
            "--icon" => match rest.next() {
                Some(value) => icon_path = Some(value.clone()),
                None => return usage(USAGE),
            },
            "--app" => app = true,
            _ if input.is_none() => input = Some(arg.clone()),
            _ => return usage(USAGE),
        }
    }
    let Some(path) = input else {
        return usage(USAGE);
    };
    let Some(source) = read_source(&path) else {
        return 1;
    };
    // --icon: an .ico (Windows; its largest PNG image elsewhere) or a PNG (made into an .ico
    // for Windows, used as it is on macOS and for a Linux window).
    let (icon, icon_png) = match &icon_path {
        None => (None, None),
        Some(icon_path) => match fs::read(icon_path) {
            Ok(bytes) if kza::native::is_icon(&bytes) => {
                let png = kza::icon::pngs_in_ico(&bytes)
                    .into_iter()
                    .max_by_key(|(size, _)| *size)
                    .map(|(_, png)| png.to_vec());
                (Some(bytes), png)
            }
            Ok(bytes) if kza::icon::png_size(&bytes).is_some() => {
                (kza::icon::ico_from_png(&bytes), Some(bytes))
            }
            Ok(_) => {
                eprintln!("қате: '{icon_path}' белгіше (.ico не .png) файлы емес");
                return 2;
            }
            Err(e) => {
                eprintln!("қате: '{icon_path}' файлын оқу мүмкін болмады: {e}");
                return 2;
            }
        },
    };
    let macos = target.map_or(cfg!(target_os = "macos"), |t| t.name.starts_with("macos"));
    if app && !macos {
        eprintln!("қате: --app тек macOS бағдарламаларына (--target macos)");
        return 2;
    }
    // The .app's icon: checked before anything is built.
    let icns = match (&icon_png, app) {
        (_, false) => None,
        (None, true) => Some(kza::icon::kza_icns()),
        (Some(png), true) => match kza::icon::icns_from_pngs(&[png]) {
            Ok(icns) => Some(icns),
            Err(message) => {
                eprintln!("қате: {message}");
                return 2;
            }
        },
    };
    let (sources, compiled) = kza::compile_program(&path, &source);
    let compiled = match compiled {
        Ok(compiled) => compiled,
        Err(errors) => {
            report_all(&errors, &sources);
            return 1;
        }
    };
    let mut c_code = match kza::codegen_c::generate(&compiled.module, &sources) {
        Ok(code) => code,
        Err(error) => {
            report(&error, &sources);
            return 1;
        }
    };
    let stem = Path::new(&path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "program".to_string());

    if let Some(png) = &icon_png {
        kza::codegen_c::set_icon(&mut c_code, png);
    }

    if emit_c {
        let out = output.unwrap_or_else(|| format!("{stem}.c"));
        if let Err(e) = fs::write(&out, c_code) {
            eprintln!("қате: '{out}' файлын жазу мүмкін болмады: {e}");
            return 1;
        }
        println!("✓ {out} жасалды");
        return 0;
    }

    // A program that draws is a window program (`KZA_UI` comes from the generator).
    let window = c_code.contains("\n#define KZA_UI 1\n");
    let mut out = PathBuf::from(output.unwrap_or_else(|| stem.clone()));
    let windows = target.map_or(cfg!(windows), |t| t.windows);
    if windows && out.extension().is_none() {
        out.set_extension("exe");
    }
    // Linux: the icon of the program's window (`_NET_WM_ICON`, from a PNG).
    if icon.is_some() && !windows && !macos && (!window || icon_png.is_none()) {
        eprintln!("ескерту: Linux-та --icon тек терезе ашатын бағдарламаның терезесіне қолданылады (PNG суретімен)");
    }
    // --app: <name>.app/Contents/{Info.plist, MacOS/<name>, Resources/icon.icns}.
    let bundle = app.then(|| {
        let mut bundle = out.clone();
        if bundle.extension().and_then(|e| e.to_str()) != Some("app") {
            bundle.set_extension("app");
        }
        bundle
    });
    if let Some(bundle) = &bundle {
        let name = bundle
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| stem.clone());
        if bundle.exists() {
            // Only an earlier bundle is replaced, never another directory.
            if !bundle.join("Contents/Info.plist").exists() {
                eprintln!("қате: '{}' бар, бірақ ол .app емес", bundle.display());
                return 2;
            }
            let _ = fs::remove_dir_all(bundle);
        }
        let contents = bundle.join("Contents");
        let made = fs::create_dir_all(contents.join("MacOS"))
            .and_then(|_| fs::create_dir_all(contents.join("Resources")))
            .and_then(|_| {
                fs::write(
                    contents.join("Info.plist"),
                    kza::icon::info_plist(
                        &name,
                        &name,
                        &stem,
                        kza::icon::Privacy {
                            camera: c_code.contains(kza::codegen_c::CAMERA_MARK),
                            microphone: c_code.contains(kza::codegen_c::MICROPHONE_MARK),
                        },
                    ),
                )
            })
            .and_then(|_| {
                fs::write(
                    contents.join("Resources/icon.icns"),
                    icns.as_deref().unwrap_or_default(),
                )
            });
        if let Err(e) = made {
            eprintln!("қате: '{}' жасалмады: {e}", bundle.display());
            return 1;
        }
        out = contents.join("MacOS").join(&name);
    }
    let Some(compiler) = choose_compiler(target) else {
        return NO_C_COMPILER;
    };
    let with_resources = windows && matches!(compiler, kza::native::Compiler::Zig { .. });
    if icon.is_some() && windows && !with_resources {
        eprintln!(
            "ескерту: белгіше тек Zig арқылы құрастырғанда қосылады (kzrunb setup), \
             ал қазір {} қолданылады",
            compiler.path().display()
        );
    }
    let dir = env::temp_dir().join(format!("kza-build-{}", process::id()));
    let c_file = dir.join("main.c");
    let icon_file = dir.join(kza::native::ICON_FILE);
    let rc_file = dir.join("resources.rc");
    let exe_name = out
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let written = fs::create_dir_all(&dir)
        .and_then(|_| fs::write(&c_file, c_code))
        .and_then(|_| {
            if !with_resources {
                return Ok(());
            }
            let icon = icon.as_deref().unwrap_or(kza::native::KZA_ICON);
            let script = kza::native::windows_resources(&stem, &exe_name);
            fs::write(&icon_file, icon).and_then(|_| fs::write(&rc_file, script))
        });
    if let Err(e) = written {
        eprintln!("қате: уақытша C файлын жазу мүмкін болмады: {e}");
        return 1;
    }
    let resources = with_resources.then_some(rc_file.as_path());
    let result = kza::native::compile_c(&compiler, &c_file, resources, &out, window);
    let _ = fs::remove_dir_all(&dir);
    match result {
        Ok(()) => {
            if let Some(bundle) = &bundle {
                // An ad-hoc signature for the whole bundle, where macOS can make one.
                if cfg!(target_os = "macos") {
                    let _ = process::Command::new("codesign")
                        .args(["--force", "--sign", "-"])
                        .arg(bundle)
                        .output();
                }
                println!("✓ {} құрастырылды", bundle.display());
                return 0;
            }
            println!("✓ {} құрастырылды", out.display());
            0
        }
        Err(details) => {
            eprintln!(
                "қате: C компиляторы ({}) қатемен аяқталды. Бұл kzrunb-ның қатесі, \
                 хабарлаңыз: https://github.com/sadykbekAzamat/kza/issues\n{details}",
                compiler.path().display()
            );
            4
        }
    }
}

/// The system C compiler for this machine, Zig otherwise; Zig for other systems. Explains
/// what to install when there is none.
///
/// On Windows, Zig comes first when it is installed (and `KZA_CC` does not name a compiler):
/// its `.exe` files carry an icon and version information, and need only the C library every
/// Windows 10 and 11 has, while Clang and MSVC programs need the Visual C++ runtime.
fn choose_compiler(target: Option<kza::native::Target>) -> Option<kza::native::Compiler> {
    use kza::native::{find_c_compiler, find_zig, Compiler};
    let prefer_zig = cfg!(windows) && !env::var_os("KZA_CC").is_some_and(|v| !v.is_empty());
    if target.is_none() && !(prefer_zig && find_zig().is_some()) {
        if let Some(compiler) = find_c_compiler() {
            return Some(compiler);
        }
    }
    if let Some(path) = find_zig() {
        return Some(Compiler::Zig { path, target });
    }
    match target {
        Some(target) => eprintln!(
            "қате: '{}' үшін құрастыру Zig-ті қажет етеді. Оны бір рет орнатыңыз:\n\n    kzrunb setup\n",
            target.name
        ),
        None => eprintln!(
            "қате: C компиляторы табылмады. Zig-ті бір рет орнатыңыз:\n\n    kzrunb setup\n\n\
             не clang немесе gcc орнатыңыз (KZA_CC айнымалысы компилятордың жолын көрсетеді)."
        ),
    }
    None
}

/// `kzrunb fmt [--check] files...`: rewrites each file in the standard layout; with
/// `--check`, only lists the files that are not in it (exit code 1 if any).
fn cmd_fmt(args: &[String]) -> u8 {
    let check = args.iter().any(|a| a == "--check");
    let files: Vec<&String> = args.iter().filter(|a| *a != "--check").collect();
    if files.is_empty() {
        return usage("fmt [--check] <file.kza>...");
    }
    let mut code = 0;
    for path in files {
        let Some(source) = read_source(path) else {
            code = 1;
            continue;
        };
        let formatted = kza::format::format(&source);
        if formatted == source {
            continue;
        }
        if check {
            println!("{path}: пішімдеу керек (kzrunb fmt {path})");
            code = 1;
        } else if let Err(e) = fs::write(path, &formatted) {
            eprintln!("қате: '{path}' файлын жазу мүмкін болмады: {e}");
            code = 1;
        } else {
            println!("✓ {path} пішімделді");
        }
    }
    code
}

fn cmd_repl() -> u8 {
    // Like `run`: the interpreter needs a big stack for deep recursion.
    let handle = thread::Builder::new()
        .name("kza-repl".into())
        .stack_size(STACK_SIZE)
        .spawn(kza::repl::run);
    match handle.map(|h| h.join()) {
        Ok(Ok(Ok(()))) => 0,
        Ok(Ok(Err(e))) => {
            eprintln!("қате: {e}");
            1
        }
        _ => 101,
    }
}

fn cmd_setup() -> u8 {
    if let Some(path) = kza::native::installed_zig().filter(|p| p.is_file()) {
        println!(
            "✓ Zig {} бұрыннан орнатылған: {}",
            kza::native::ZIG_VERSION,
            path.display()
        );
        return 0;
    }
    match kza::native::install_zig(|message| println!("… {message}")) {
        Ok(path) => {
            println!(
                "✓ Zig {} орнатылды: {}",
                kza::native::ZIG_VERSION,
                path.display()
            );
            println!("\nЕнді кез келген жүйеге құрастыруға болады, мысалы:\n\n    kzrunb build main.kza --target windows");
            0
        }
        Err(error) => {
            eprintln!("қате: Zig орнатылмады: {error}");
            1
        }
    }
}

fn cmd_new(name: &str) -> u8 {
    let dir = Path::new(name);
    if dir.exists() {
        eprintln!("қате: '{name}' бұрыннан бар");
        return 1;
    }
    let project = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| name.to_string());

    let main = format!(
        "// {project} — KZA жобасы\n\
         \n\
         функция сәлемдес(есім: мәтін): мәтін {{\n    \
             қайтар \"Сәлем, \" + есім + \"!\";\n\
         }}\n\
         \n\
         жаз(сәлемдес(\"әлем\"));\n"
    );
    let manifest =
        format!("[project]\nname = {project:?}\nversion = \"0.1.0\"\nentry = \"main.kza\"\n");

    let result = fs::create_dir_all(dir)
        .and_then(|_| fs::write(dir.join("main.kza"), main))
        .and_then(|_| fs::write(dir.join("kza.toml"), manifest));
    if let Err(e) = result {
        eprintln!("қате: жобаны жасау мүмкін болмады: {e}");
        return 1;
    }
    println!("✓ '{project}' жобасы жасалды\n\n    cd {name}\n    kzrunb run");
    0
}
