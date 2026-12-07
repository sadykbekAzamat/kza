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
    check <file.kza>   Check a program for errors without running it
    new <name>         Create a new project
    build <file.kza>   Compile to a native executable
                       options: -o <output>
                                --target <os>  build for another system: windows, linux,
                                               macos, windows-arm64, linux-arm64, macos-x64
                                --emit c       write the C code only
    setup              Download Zig (~50 MB, once): builds for every system, no C compiler needed
    ast <file.kza>     Print the syntax tree (for compiler development)
    ir <file.kza>      Print the typed intermediate representation (for compiler development)
    help               Show this message
    --version, -V      Show the version

A file can also be run directly: kzrunb main.kza
";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map(String::as_str);
    let code = match arg(0) {
        None | Some("help" | "--help" | "-h") => {
            print!("{HELP}");
            0
        }
        Some("--version" | "-V" | "version") => {
            println!("kzrunb {}", kza::VERSION);
            0
        }
        Some("run") => cmd_run(arg(1).unwrap_or("main.kza")),
        Some("check") => with_file(arg(1), "check", cmd_check),
        Some("ast") => with_file(arg(1), "ast", cmd_ast),
        Some("ir") => with_file(arg(1), "ir", cmd_ir),
        Some("build") => cmd_build(&args[1..]),
        Some("setup") => cmd_setup(),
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

fn report(error: &kza::KzaError, source: &str, path: &str) {
    let color = io::stderr().is_terminal() && env::var_os("NO_COLOR").is_none();
    eprint!("{}", error.render(source, path, color));
}

fn report_all(errors: &[kza::KzaError], source: &str, path: &str) {
    for (i, error) in errors.iter().enumerate() {
        if i > 0 {
            eprintln!();
        }
        report(error, source, path);
    }
    if errors.len() > 1 {
        eprintln!("\n{} қате табылды", errors.len());
    }
}

fn cmd_run(path: &str) -> u8 {
    let Some(source) = read_source(path) else {
        return 1;
    };
    let thread_source = source.clone();
    let handle = thread::Builder::new()
        .name("kza-main".into())
        .stack_size(STACK_SIZE)
        .spawn(move || {
            let compiled = kza::compile(&thread_source)?;
            let stdout = io::stdout();
            let mut out = stdout.lock();
            kza::interpreter::Interpreter::new(&mut out)
                .run(&compiled.program)
                .map_err(|e| vec![e])
        });
    let result = match handle {
        Ok(handle) => handle.join(),
        Err(e) => {
            eprintln!("қате: орындау ағынын бастау мүмкін болмады: {e}");
            return 1;
        }
    };
    match result {
        Ok(Ok(())) => 0,
        Ok(Err(errors)) => {
            report_all(&errors, &source, path);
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
    match kza::compile(&source) {
        Ok(_) => {
            println!("✓ {path}: қате табылмады");
            0
        }
        Err(errors) => {
            report_all(&errors, &source, path);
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
            report(&error, &source, path);
            1
        }
    }
}

fn cmd_ir(path: &str) -> u8 {
    let Some(source) = read_source(path) else {
        return 1;
    };
    match kza::compile(&source) {
        Ok(compiled) => {
            print!("{}", compiled.module);
            0
        }
        Err(errors) => {
            report_all(&errors, &source, path);
            1
        }
    }
}

/// Exit code when no C compiler is installed (the native tests skip on it).
const NO_C_COMPILER: u8 = 3;

fn cmd_build(args: &[String]) -> u8 {
    const USAGE: &str = "build <file.kza> [-o <output>] [--target <os>] [--emit c]";
    let mut input = None;
    let mut output = None;
    let mut target = None;
    let mut emit_c = false;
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
    let compiled = match kza::compile(&source) {
        Ok(compiled) => compiled,
        Err(errors) => {
            report_all(&errors, &source, &path);
            return 1;
        }
    };
    let c_code = match kza::codegen_c::generate(&compiled.module, &source, &path) {
        Ok(code) => code,
        Err(error) => {
            report(&error, &source, &path);
            return 1;
        }
    };
    let stem = Path::new(&path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "program".to_string());

    if emit_c {
        let out = output.unwrap_or_else(|| format!("{stem}.c"));
        if let Err(e) = fs::write(&out, c_code) {
            eprintln!("қате: '{out}' файлын жазу мүмкін болмады: {e}");
            return 1;
        }
        println!("✓ {out} жасалды");
        return 0;
    }

    let mut out = PathBuf::from(output.unwrap_or(stem));
    let windows = target.map_or(cfg!(windows), |t| t.windows);
    if windows && out.extension().is_none() {
        out.set_extension("exe");
    }
    let Some(compiler) = choose_compiler(target) else {
        return NO_C_COMPILER;
    };
    let dir = env::temp_dir().join(format!("kza-build-{}", process::id()));
    let c_file = dir.join("main.c");
    if let Err(e) = fs::create_dir_all(&dir).and_then(|_| fs::write(&c_file, c_code)) {
        eprintln!("қате: уақытша C файлын жазу мүмкін болмады: {e}");
        return 1;
    }
    let result = kza::native::compile_c(&compiler, &c_file, &out);
    let _ = fs::remove_dir_all(&dir);
    match result {
        Ok(()) => {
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
fn choose_compiler(target: Option<kza::native::Target>) -> Option<kza::native::Compiler> {
    use kza::native::{find_c_compiler, find_zig, Compiler};
    if target.is_none() {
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
