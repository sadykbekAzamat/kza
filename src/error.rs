//! Diagnostics. Messages are written in Kazakh.

use crate::token::Span;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// The source text is not a valid program.
    Syntax,
    /// A name is unknown or declared twice (found before the program runs).
    Name,
    /// A value has the wrong type.
    Type,
    /// Any other error raised while the program runs.
    Runtime,
    /// The program is correct, but `kzrunb build` cannot compile one of its features yet.
    Unsupported,
}

impl ErrorKind {
    pub fn title(self) -> &'static str {
        match self {
            ErrorKind::Syntax => "Синтаксис қатесі",
            ErrorKind::Name => "Атау қатесі",
            ErrorKind::Type => "Түр қатесі",
            ErrorKind::Runtime => "Орындау қатесі",
            ErrorKind::Unsupported => "Компиляция шектеуі",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct KzaError {
    pub kind: ErrorKind,
    pub message: String,
    pub span: Span,
}

impl KzaError {
    pub fn new(kind: ErrorKind, message: impl Into<String>, span: Span) -> Self {
        KzaError {
            kind,
            message: message.into(),
            span,
        }
    }

    pub fn syntax(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorKind::Syntax, message, span)
    }

    pub fn type_error(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorKind::Type, message, span)
    }

    pub fn runtime(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorKind::Runtime, message, span)
    }

    /// Formats the error with the offending source line and a caret under the column.
    ///
    /// ```text
    /// Синтаксис қатесі: ';' күтілді
    ///  --> main.kza:1:15
    ///   |
    /// 1 | айнымалы x = 5
    ///   |               ^
    /// ```
    pub fn render(&self, source: &str, file: &str, color: bool) -> String {
        let (red, blue, bold, reset) = if color {
            ("\x1b[1;31m", "\x1b[1;34m", "\x1b[1m", "\x1b[0m")
        } else {
            ("", "", "", "")
        };
        let Span { line, col, .. } = self.span;
        let gutter = " ".repeat(line.to_string().len());

        let mut out = format!(
            "{red}{}{reset}{bold}: {}{reset}\n{gutter}{blue}-->{reset} {file}:{line}:{col}\n",
            self.kind.title(),
            self.message
        );
        if let Some(text) = source.lines().nth(line.saturating_sub(1)) {
            // Keep tabs so the caret lines up with the source line.
            let pad: String = text
                .chars()
                .take(col.saturating_sub(1))
                .map(|c| if c == '\t' { '\t' } else { ' ' })
                .collect();
            out.push_str(&format!("{gutter} {blue}|{reset}\n"));
            out.push_str(&format!("{blue}{line} |{reset} {text}\n"));
            out.push_str(&format!("{gutter} {blue}|{reset} {pad}{red}^{reset}\n"));
        }
        out
    }
}

impl fmt::Display for KzaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: {} ({}:{})",
            self.kind.title(),
            self.message,
            self.span.line,
            self.span.col
        )
    }
}

impl std::error::Error for KzaError {}
