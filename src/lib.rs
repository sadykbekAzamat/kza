//! # KZA
//!
//! An open-source programming language with Kazakh syntax.
//!
//! Pipeline: source → [`lexer`] → tokens → [`parser`] → [`ast`] → [`checker`] → [`ir`].
//! The [`interpreter`] runs the AST of a checked program; native backends work from [`ir`].
//! A native backend through LLVM is planned (see the roadmap in `README.md`).

pub mod ast;
pub mod checker;
pub mod codegen_c;
pub mod error;
pub mod interpreter;
pub mod ir;
pub mod lexer;
pub mod native;
pub mod parser;
pub mod sha256;
pub mod token;
pub mod value;

use std::io::Write;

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
