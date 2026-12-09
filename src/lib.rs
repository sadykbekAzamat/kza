//! # KZA
//!
//! An open-source programming language with Kazakh syntax.
//!
//! Pipeline: source → [`lexer`] → tokens → [`parser`] → [`ast`] → [`checker`] → [`ir`].
//! The [`interpreter`] runs the AST of a checked program; [`codegen_c`] turns [`ir`] into C
//! for native executables. [`load`] reads a program of several files (`жүкте`).

pub mod ast;
pub mod checker;
pub mod codegen_c;
pub mod dialogs;
pub mod error;
pub mod files;
pub mod format;
pub mod icon;
pub mod interpreter;
pub mod ir;
pub mod json;
pub mod lexer;
pub mod lsp;
pub mod native;
pub mod net;
pub mod parser;
pub mod repl;
pub mod sha256;
pub mod stdlib;
pub mod suggest;
pub mod token;
pub mod ui;
pub mod value;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub use error::{ErrorKind, KzaError};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Parses source text into a program.
pub fn parse(source: &str) -> Result<ast::Program, KzaError> {
    let tokens = lexer::tokenize(source)?;
    parser::Parser::new(tokens).parse_program()
}

/// A program that passed every check done before running.
pub struct Compiled {
    /// The syntax tree, run by the interpreter.
    pub program: ast::Program,
    /// The typed intermediate representation, used by native backends.
    pub module: ir::Module,
}

/// Parses and type-checks source text. Returns every error found before the program runs.
pub fn compile(source: &str) -> Result<Compiled, Vec<KzaError>> {
    let program = parse(source).map_err(|e| vec![e])?;
    let module = checker::check(&program)?;
    Ok(Compiled { program, module })
}

/// Compiles and runs a program, writing everything it prints to `out`.
/// Returns the first error (use [`compile`] to get all errors found before running).
///
/// Deeply recursive programs need a large native stack; the `kzrunb` binary runs this on a
/// thread with a big stack, and embedders should do the same.
pub fn run_source(source: &str, out: &mut dyn Write) -> Result<(), KzaError> {
    let compiled =
        compile(source).map_err(|errors| errors.into_iter().next().expect("not empty"))?;
    interpreter::Interpreter::new(out).run(&compiled.program)
}

/// Like [`run_source`], with `оқы` reading lines from `input`.
pub fn run_source_with_input(
    source: &str,
    out: &mut dyn Write,
    input: &mut dyn std::io::BufRead,
) -> Result<(), KzaError> {
    let compiled =
        compile(source).map_err(|errors| errors.into_iter().next().expect("not empty"))?;
    interpreter::Interpreter::with_input(out, input).run(&compiled.program)
}

// ------------------------------------------------------------------ programs of several files

/// One file of a program.
pub struct SourceFile {
    /// As error messages show it: the main file's path as given, the others joined to the
    /// directory of the file that uses them.
    pub path: String,
    pub text: String,
}

/// The files of a program: the main file first, then every file it uses (`жүкте`), in
/// the order they were loaded. A span's `file` is an index into `files`.
pub struct Sources {
    pub files: Vec<SourceFile>,
}

impl Sources {
    pub fn single(path: &str, text: &str) -> Sources {
        Sources {
            files: vec![SourceFile {
                path: path.to_string(),
                text: text.to_string(),
            }],
        }
    }

    /// The error as `kzrunb` prints it, with the line of the file it is in.
    pub fn render(&self, error: &KzaError, color: bool) -> String {
        let file = self.files.get(error.span.file).unwrap_or(&self.files[0]);
        error.render(&file.text, &file.path, color)
    }
}

/// Reads a program: `text` is the file at `path`. Each `жүкте "файл.kza";` at its top
/// level (and at the top level of the files it uses) is replaced by the statements of that
/// file, found next to the file that names it. A file is loaded once, however many files
/// use it; a file that uses itself, directly or not, is an error.
pub fn load(path: &str, text: &str) -> (Sources, Result<ast::Program, Vec<KzaError>>) {
    let mut loader = Loader {
        sources: Sources::single(path, text),
        loaded: Vec::new(),
        loading: Vec::new(),
        errors: Vec::new(),
    };
    let program = match parse_file(text, 0) {
        Ok(program) => program,
        Err(error) => return (loader.sources, Err(vec![error])),
    };
    if let Ok(canonical) = fs::canonicalize(path) {
        loader.loaded.push(canonical.clone());
        loader.loading.push(canonical);
    }
    let dir = Path::new(path)
        .parent()
        .unwrap_or(Path::new(""))
        .to_path_buf();
    let program = loader.expand(program, &dir);
    let result = if loader.errors.is_empty() {
        Ok(program)
    } else {
        Err(loader.errors)
    };
    (loader.sources, result)
}

/// Libraries built into `kzrunb`, by the name `жүкте` gives them: `жүкте "@терезе";`.
pub const LIBRARIES: [(&str, &str); 5] = [
    ("@терезе", include_str!("../lib/tereze.kza")),
    ("@json", include_str!("../lib/json.kza")),
    ("@желі", include_str!("../lib/zheli.kza")),
    ("@кадр", include_str!("../lib/kadr.kza")),
    ("@баптаулар", include_str!("../lib/baptaular.kza")),
];

/// A built-in library's source.
pub fn library(name: &str) -> Option<&'static str> {
    LIBRARIES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, text)| *text)
}

/// [`load`], then the checks: what running or building a program file needs.
pub fn compile_program(path: &str, text: &str) -> (Sources, Result<Compiled, Vec<KzaError>>) {
    let (sources, program) = load(path, text);
    let result = program.and_then(|program| {
        let module = checker::check(&program)?;
        Ok(Compiled { program, module })
    });
    (sources, result)
}

fn parse_file(text: &str, file: usize) -> Result<ast::Program, KzaError> {
    let in_file = |mut error: KzaError| {
        error.span.file = file;
        error
    };
    let mut tokens = lexer::tokenize(text).map_err(in_file)?;
    for token in &mut tokens {
        token.span.file = file;
        token.end.file = file;
    }
    parser::Parser::new(tokens).parse_program().map_err(in_file)
}

struct Loader {
    sources: Sources,
    /// Every file loaded so far (canonical paths).
    loaded: Vec<PathBuf>,
    /// The files whose `жүкте` lines are being followed now.
    loading: Vec<PathBuf>,
    errors: Vec<KzaError>,
}

impl Loader {
    fn expand(&mut self, program: ast::Program, dir: &Path) -> ast::Program {
        let mut statements = Vec::new();
        for stmt in program {
            let ast::StmtKind::Use(name) = &stmt.kind else {
                statements.push(stmt);
                continue;
            };
            let fail = |message: String| KzaError::new(ErrorKind::Name, message, stmt.span);
            // A library built into kzrunb: no file to read.
            if name.starts_with('@') {
                let Some(text) = library(name) else {
                    let known: Vec<&str> = LIBRARIES.iter().map(|(n, _)| *n).collect();
                    let message = format!("'{name}' кітапханасы жоқ; бары: {}", known.join(", "));
                    self.errors.push(fail(message));
                    continue;
                };
                let key = PathBuf::from(name);
                if self.loading.contains(&key) {
                    let message = format!("'{name}' өзін-өзі қолданады (тұйық қолдану)");
                    self.errors.push(fail(message));
                    continue;
                }
                if self.loaded.contains(&key) {
                    continue;
                }
                self.loaded.push(key.clone());
                let file = self.sources.files.len();
                self.sources.files.push(SourceFile {
                    path: name.clone(),
                    text: text.to_string(),
                });
                match parse_file(text, file) {
                    Ok(program) => {
                        self.loading.push(key);
                        let expanded = self.expand(program, dir);
                        self.loading.pop();
                        statements.extend(expanded);
                    }
                    Err(error) => self.errors.push(error),
                }
                continue;
            }
            let path = dir.join(name);
            let Ok(canonical) = fs::canonicalize(&path) else {
                self.errors.push(fail(format!("'{name}' файлы табылмады")));
                continue;
            };
            if self.loading.contains(&canonical) {
                let message = format!("'{name}' файлы өзін-өзі қолданады (тұйық қолдану)");
                self.errors.push(fail(message));
                continue;
            }
            if self.loaded.contains(&canonical) {
                continue;
            }
            self.loaded.push(canonical.clone());
            let text = match fs::read_to_string(&path) {
                Ok(text) => text,
                Err(_) => {
                    let message = format!("'{name}' файлын оқу мүмкін болмады");
                    self.errors.push(fail(message));
                    continue;
                }
            };
            let file = self.sources.files.len();
            self.sources.files.push(SourceFile {
                path: path.display().to_string(),
                text: text.clone(),
            });
            match parse_file(&text, file) {
                Ok(program) => {
                    self.loading.push(canonical);
                    let sub_dir = path.parent().unwrap_or(Path::new("")).to_path_buf();
                    let expanded = self.expand(program, &sub_dir);
                    self.loading.pop();
                    statements.extend(expanded);
                }
                Err(error) => self.errors.push(error),
            }
        }
        statements
    }
}
