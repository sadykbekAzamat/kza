//! # KZA
//!
//! An open-source programming language with Kazakh syntax.
//!
//! Pipeline: source → [`lexer`] → tokens → [`parser`] → [`ast`] → [`checker`] → [`ir`].
//! The [`interpreter`] runs the AST of a checked program; [`codegen_c`] turns [`ir`] into C
//! for native executables. [`load`] reads a program of several files (`жүкте`).

pub mod ast;
pub mod checker;
pub mod clipboard;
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
pub mod media;
pub mod modules;
pub mod native;
pub mod net;
pub mod parser;
pub mod repl;
pub mod sha256;
pub mod stdlib;
pub mod suggest;
pub mod system;
pub mod token;
pub mod ui;
pub mod value;

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use token::Span;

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
/// use it; a file that uses itself, directly or not, is an error. `жүкте "файл.kza" ретінде
/// атау;` loads it as a module (see [`modules`]): its names are renamed to `атау.…`, and the
/// file's `атау.…` become those names.
pub fn load(path: &str, text: &str) -> (Sources, Result<ast::Program, Vec<KzaError>>) {
    let mut loader = Loader {
        sources: Sources::single(path, text),
        loaded: Vec::new(),
        loading: Vec::new(),
        errors: Vec::new(),
    };
    let program = match parse_file(text, 0) {
        Ok((program, _)) => program,
        Err(error) => return (loader.sources, Err(vec![error])),
    };
    if let Ok(canonical) = fs::canonicalize(path) {
        loader
            .loaded
            .push((canonical.clone(), LoadedAs::Plain(None)));
        loader.loading.push(canonical);
    }
    let dir = Path::new(path)
        .parent()
        .unwrap_or(Path::new(""))
        .to_path_buf();
    let expanded = loader.expand(program, &dir, None);
    let program = expanded.stmts.into_iter().map(|(stmt, _)| stmt).collect();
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

/// A file's statements, and the names of its top-level declarations marked `жеке`.
fn parse_file(text: &str, file: usize) -> Result<(ast::Program, Vec<String>), KzaError> {
    let in_file = |mut error: KzaError| {
        error.span.file = file;
        error
    };
    let mut tokens = lexer::tokenize(text).map_err(in_file)?;
    for token in &mut tokens {
        token.span.file = file;
        token.end.file = file;
    }
    let mut parser = parser::Parser::new(tokens);
    let program = parser.parse_program().map_err(in_file)?;
    Ok((program, parser.private_names().to_vec()))
}

struct Loader {
    sources: Sources,
    /// Every file loaded so far (canonical paths; a library by its name), and how.
    loaded: Vec<(PathBuf, LoadedAs)>,
    /// The files whose `жүкте` lines are being followed now.
    loading: Vec<PathBuf>,
    errors: Vec<KzaError>,
}

/// How a file was loaded.
#[derive(Clone)]
enum LoadedAs {
    /// Its statements went into the program, or into a module (its name).
    Plain(Option<String>),
    /// As a module.
    Module(Rc<modules::ModuleInfo>),
}

/// Where a statement of a loaded file comes from.
#[derive(Clone, Copy, PartialEq)]
enum Origin {
    /// The file itself: its uses of modules are still to be resolved.
    File,
    /// A file it loaded into the same program or module.
    Namespace,
    /// A module it loaded: finished.
    Module,
}

/// A file's statements after loading, in order, and the `жеке` names of the files it loaded
/// into its own program or module.
struct Expanded {
    stmts: Vec<(ast::Stmt, Origin)>,
    private: Vec<String>,
}

impl Loader {
    /// A file named by `жүкте`: its key, text, path to show and folder; `None` after an
    /// error.
    fn find(
        &mut self,
        name: &str,
        dir: &Path,
        span: Span,
    ) -> Option<(PathBuf, String, String, PathBuf)> {
        let fail = |message: String| KzaError::new(ErrorKind::Name, message, span);
        // A library built into kzrunb: no file to read.
        if name.starts_with('@') {
            let Some(text) = library(name) else {
                let known: Vec<&str> = LIBRARIES.iter().map(|(n, _)| *n).collect();
                let message = format!("'{name}' кітапханасы жоқ; бары: {}", known.join(", "));
                self.errors.push(fail(message));
                return None;
            };
            return Some((
                PathBuf::from(name),
                text.to_string(),
                name.to_string(),
                dir.to_path_buf(),
            ));
        }
        let path = dir.join(name);
        let Ok(canonical) = fs::canonicalize(&path) else {
            self.errors.push(fail(format!("'{name}' файлы табылмады")));
            return None;
        };
        if self.loading.contains(&canonical) || self.loaded.iter().any(|(k, _)| *k == canonical) {
            // Read only when it is new.
            return Some((
                canonical,
                String::new(),
                path.display().to_string(),
                PathBuf::new(),
            ));
        }
        let Ok(text) = fs::read_to_string(&path) else {
            self.errors
                .push(fail(format!("'{name}' файлын оқу мүмкін болмады")));
            return None;
        };
        let sub_dir = path.parent().unwrap_or(Path::new("")).to_path_buf();
        Some((canonical, text, path.display().to_string(), sub_dir))
    }

    /// Reads a new file of the program: its statements and `жеке` names.
    fn read(&mut self, text: String, shown: String) -> Option<(ast::Program, Vec<String>)> {
        let file = self.sources.files.len();
        self.sources.files.push(SourceFile {
            path: shown,
            text: text.clone(),
        });
        match parse_file(&text, file) {
            Ok(parsed) => Some(parsed),
            Err(error) => {
                self.errors.push(error);
                None
            }
        }
    }

    /// The statements of a file of the program or of module `namespace`, its `жүкте` lines
    /// followed.
    fn expand(&mut self, program: ast::Program, dir: &Path, namespace: Option<String>) -> Expanded {
        let mut out: Vec<(ast::Stmt, Origin)> = Vec::new();
        let mut private = Vec::new();
        let mut aliases: HashMap<String, Rc<modules::ModuleInfo>> = HashMap::new();
        let mut alias_spans: Vec<(String, Span)> = Vec::new();
        for stmt in program {
            let ast::StmtKind::Use { path: name, alias } = &stmt.kind else {
                out.push((stmt, Origin::File));
                continue;
            };
            let (name, alias, span) = (name.clone(), alias.clone(), stmt.span);
            let fail = |message: String| KzaError::new(ErrorKind::Name, message, span);
            if let Some(alias) = &alias {
                if alias_spans.iter().any(|(a, _)| a == alias) {
                    self.errors.push(fail(format!(
                        "'{alias}' деген модуль атауы бұл файлда бұрыннан бар"
                    )));
                    continue;
                }
                alias_spans.push((alias.clone(), span));
            }
            let Some((key, text, shown, sub_dir)) = self.find(&name, dir, span) else {
                continue;
            };
            if self.loading.contains(&key) {
                let what = if name.starts_with('@') {
                    ""
                } else {
                    " файлы"
                };
                self.errors.push(fail(format!(
                    "'{name}'{what} өзін-өзі қолданады (тұйық қолдану)"
                )));
                continue;
            }
            let before = self
                .loaded
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, how)| how.clone());
            match (alias, before) {
                (None, None) => {
                    self.loaded
                        .push((key.clone(), LoadedAs::Plain(namespace.clone())));
                    let Some((program, file_private)) = self.read(text, shown) else {
                        continue;
                    };
                    self.loading.push(key);
                    let sub = self.expand(program, &sub_dir, namespace.clone());
                    self.loading.pop();
                    private.extend(file_private);
                    private.extend(sub.private);
                    out.extend(sub.stmts.into_iter().map(|(stmt, origin)| {
                        let origin = if origin == Origin::File {
                            Origin::Namespace
                        } else {
                            origin
                        };
                        (stmt, origin)
                    }));
                }
                (None, Some(LoadedAs::Plain(there))) => {
                    if there != namespace {
                        self.errors.push(fail(format!(
                            "'{name}' бағдарламада да, модульде де жүктелді: оны модуль ретінде жүктеңіз (жүкте \"{name}\" ретінде атау;)"
                        )));
                    }
                }
                (None, Some(LoadedAs::Module(_))) | (Some(_), Some(LoadedAs::Plain(_))) => {
                    self.errors.push(fail(format!(
                        "'{name}' әрі модуль ретінде, әрі онсыз жүктелді: бір бағдарламада бір түрлі жүктеңіз"
                    )));
                }
                (Some(alias), Some(LoadedAs::Module(info))) => {
                    aliases.insert(alias, info);
                }
                (Some(alias), None) => {
                    let Some((program, file_private)) = self.read(text, shown) else {
                        continue;
                    };
                    self.loading.push(key.clone());
                    let mut sub = self.expand(program, &sub_dir, Some(alias.clone()));
                    self.loading.pop();
                    let mut module_private = file_private;
                    module_private.extend(sub.private);
                    let own: Vec<&mut ast::Stmt> = sub
                        .stmts
                        .iter_mut()
                        .filter(|(_, origin)| *origin != Origin::Module)
                        .map(|(stmt, _)| stmt)
                        .collect();
                    let (info, errors) = modules::make_module(own, &alias, &module_private);
                    self.errors.extend(errors);
                    self.loaded.push((key, LoadedAs::Module(info.clone())));
                    aliases.insert(alias, info);
                    out.extend(
                        sub.stmts
                            .into_iter()
                            .map(|(stmt, _)| (stmt, Origin::Module)),
                    );
                }
            }
        }
        if !aliases.is_empty() {
            let own_names = modules::top_level_names(
                out.iter()
                    .filter(|(_, o)| *o != Origin::Module)
                    .map(|(s, _)| s),
            );
            for (alias, span) in &alias_spans {
                if own_names.contains(alias) {
                    self.errors.push(KzaError::new(
                        ErrorKind::Name,
                        format!("'{alias}' — бұл файлда әрі модуль, әрі өз атауы: модульге басқа атау беріңіз"),
                        *span,
                    ));
                }
            }
            let mine = out
                .iter_mut()
                .filter(|(_, o)| *o == Origin::File)
                .map(|(s, _)| s);
            self.errors.extend(modules::resolve_aliases(mine, &aliases));
        }
        Expanded {
            stmts: out,
            private,
        }
    }
}
