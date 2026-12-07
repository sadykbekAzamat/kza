//! `kzrunb` — the KZA command-line tool.

use std::io::{self, IsTerminal};
use std::path::Path;
use std::process::ExitCode;
use std::{env, fs, thread};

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
    build <file.kza>   Compile to a native executable (not available yet)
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
        Some("build") => with_file(arg(1), "build", cmd_build),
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

fn cmd_build(path: &str) -> u8 {
    eprintln!("kzrunb build: the native LLVM backend is not implemented yet (roadmap phase 3).");
    eprintln!("For now, run the program with: kzrunb run {path}");
    1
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
