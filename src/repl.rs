//! `kzrunb repl` (and `kzrunb` alone in a terminal): type KZA a piece at a time.
//!
//! Every piece is checked together with the pieces before it, so names and types carry
//! over; then only the new piece runs, in the same interpreter. A piece that is a single
//! expression shows its value. A piece with an open bracket or string goes on to the next
//! line.

use std::io::{self, BufRead, IsTerminal, Write};

use crate::ast::{ExprKind, StmtKind};
use crate::interpreter::Interpreter;
use crate::ir::{self, Type};
use crate::KzaError;

const HELP: &str = "\
Жолды жазып Enter басыңыз: ол бірден орындалады. Өрнектің мәні көрсетіледі (`2 + 3`).
Жақша не мәтін жабылмаса, келесі жолда жалғастырыңыз.
  :көмек    осы анықтама
  :тазала   бәрін ұмыту, басынан бастау
  :шығу     шығу (немесе Ctrl+D)
";

/// Runs the REPL on standard input and output.
pub fn run() -> io::Result<()> {
    let interactive = io::stdin().is_terminal();
    let color = io::stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    if interactive {
        println!(
            "KZA {} — интерактивті режим. :көмек — анықтама, :шығу — шығу.",
            crate::VERSION
        );
    }
    let mut out = io::stdout();
    let mut session = Session::default();
    let mut interpreter = Interpreter::new(&mut out);
    while let Some(piece) = read_piece(interactive)? {
        match piece.trim() {
            "" => continue,
            ":шығу" | ":exit" | ":q" => break,
            ":көмек" | ":help" => {
                print!("{HELP}");
                continue;
            }
            ":тазала" | ":reset" => {
                drop(interpreter);
                session = Session::default();
                interpreter = Interpreter::new(&mut out);
                println!("✓ басынан бастадық");
                continue;
            }
            _ => {}
        }
        if let Err(errors) = session.step(&piece, &mut interpreter) {
            let shown: Vec<String> = errors
                .iter()
                .map(|(error, text)| error.render(text, "<repl>", color))
                .collect();
            io::stdout().flush()?;
            eprint!("{}", shown.join("\n"));
        }
    }
    if interactive {
        println!();
    }
    Ok(())
}

/// Reads one piece: a line, and more lines while brackets or a string are open. `None` at
/// the end of input.
fn read_piece(interactive: bool) -> io::Result<Option<String>> {
    let mut piece = String::new();
    loop {
        if interactive {
            print!("{}", if piece.is_empty() { "kza> " } else { "...  " });
            io::stdout().flush()?;
        }
        let mut line = String::new();
        if io::stdin().lock().read_line(&mut line)? == 0 {
            return Ok((!piece.is_empty()).then_some(piece));
        }
        piece.push_str(&line);
        if !crate::format::is_unfinished(&piece) {
            return Ok(Some(piece));
        }
    }
}

#[derive(Default)]
struct Session {
    /// Every piece accepted so far, one after another.
    history: String,
}

impl Session {
    /// Checks a piece with everything before it, then runs it. Errors come with the text to
    /// show them in (the piece).
    fn step(
        &mut self,
        piece: &str,
        interpreter: &mut Interpreter,
    ) -> Result<(), Vec<(KzaError, String)>> {
        // `2 + 3` without `;` is welcome here.
        let mut piece = piece.trim_end().to_string();
        if crate::parse(&piece).is_err() && crate::parse(&format!("{piece};")).is_ok() {
            piece.push(';');
        }
        let program = crate::parse(&piece).map_err(|e| vec![(e, piece.clone())])?;
        let offset = self.history.lines().count();
        let whole = format!("{}{piece}\n", self.history);
        let compiled = crate::compile(&whole).map_err(|errors| {
            errors
                .into_iter()
                .map(|mut error| {
                    error.span.line = error.span.line.saturating_sub(offset).max(1);
                    (error, piece.clone())
                })
                .collect::<Vec<_>>()
        })?;
        self.history = whole;

        // A single expression with a value: show the value.
        if let [stmt] = program.as_slice() {
            if let StmtKind::Expr(expr) = &stmt.kind {
                let shows = !matches!(expr.kind, ExprKind::Assign { .. })
                    && last_type(&compiled.module).is_some_and(|ty| *ty != Type::Null);
                if shows {
                    let value = interpreter
                        .evaluate(expr)
                        .map_err(|e| vec![(e, piece.clone())])?;
                    println!("{value:?}");
                    return Ok(());
                }
            }
        }
        interpreter
            .run(&program)
            .map_err(|e| vec![(e, piece.clone())])
    }
}

/// The type of the last top-level statement, when it is an expression.
fn last_type(module: &ir::Module) -> Option<&Type> {
    match module.function(ir::MAIN).body.last()? {
        ir::Stmt::Expr(expr) => Some(&expr.ty),
        _ => None,
    }
}
