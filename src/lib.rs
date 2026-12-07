//! # KZA
//!
//! An open-source programming language with Kazakh syntax.
//!
//! Pipeline: source → [`lexer`] → tokens → [`parser`] → [`ast`] → [`interpreter`].
//! A native backend through LLVM is planned (see the roadmap in `README.md`).

pub mod ast;
pub mod error;
pub mod interpreter;
pub mod lexer;
pub mod parser;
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

/// Parses and runs a program, writing everything it prints to `out`.
///
/// Deeply recursive programs need a large native stack; the `kzrunb` binary runs this on a
/// thread with a big stack, and embedders should do the same.
pub fn run_source(source: &str, out: &mut dyn Write) -> Result<(), KzaError> {
    let program = parse(source)?;
    interpreter::Interpreter::new(out).run(&program)
}
