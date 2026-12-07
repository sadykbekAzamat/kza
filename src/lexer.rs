//! Turns source text into a list of tokens.
//!
//! Identifiers may use any Unicode letters, so Kazakh (Cyrillic) names work out of the box.

use crate::error::KzaError;
use crate::token::{keyword, Span, Token, TokenKind};

pub fn tokenize(source: &str) -> Result<Vec<Token>, KzaError> {
    Lexer::new(source).run()
}

struct Lexer {
    chars: Vec<char>,
    pos: usize,
    line: usize,
    col: usize,
    tokens: Vec<Token>,
}

impl Lexer {
    fn new(source: &str) -> Self {
        let source = source.strip_prefix('\u{feff}').unwrap_or(source);
        Lexer {
            chars: source.chars().collect(),
            pos: 0,
            line: 1,
            col: 1,
            tokens: Vec::new(),
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_next(&self) -> Option<char> {
        self.chars.get(self.pos + 1).copied()
    }

    fn advance(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        if c == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(c)
    }

    fn eat(&mut self, expected: char) -> bool {
        if self.peek() == Some(expected) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn span(&self) -> Span {
        Span::new(self.line, self.col)
    }

    fn run(mut self) -> Result<Vec<Token>, KzaError> {
        use TokenKind::*;
        loop {
            self.skip_trivia()?;
            let start = self.span();
            let Some(c) = self.advance() else {
                self.tokens.push(Token {
                    kind: Eof,
                    span: start,
                    end: start,
                });
                return Ok(self.tokens);
            };
            let kind = match c {
                '(' => LParen,
                ')' => RParen,
                '{' => LBrace,
                '}' => RBrace,
                '[' => LBracket,
                ']' => RBracket,
                ',' => Comma,
                ':' => Colon,
                ';' => Semicolon,
                '%' => Percent,
                '.' if self.eat('.') => DotDot,
                '.' => Dot,
                '+' if self.eat('=') => PlusAssign,
                '+' => Plus,
                '-' if self.eat('=') => MinusAssign,
                '-' => Minus,
                '*' if self.eat('=') => StarAssign,
                '*' => Star,
                '/' if self.eat('=') => SlashAssign,
                '/' => Slash,
                '=' if self.eat('=') => EqEq,
                '=' => Assign,
                '!' if self.eat('=') => BangEq,
                '!' => Bang,
                '<' if self.eat('=') => LtEq,
                '<' => Lt,
                '>' if self.eat('=') => GtEq,
                '>' => Gt,
                '&' if self.eat('&') => AndAnd,
                '|' if self.eat('|') => OrOr,
                '&' => {
                    return Err(KzaError::syntax(
                        "белгісіз таңба '&' ('&&' немесе 'және' деп жазыңыз)",
                        start,
                    ))
                }
                '|' => {
                    return Err(KzaError::syntax(
                        "белгісіз таңба '|' ('||' немесе 'немесе' деп жазыңыз)",
                        start,
                    ))
                }
                '"' => self.string(start)?,
                c if c.is_ascii_digit() => self.number(c, start)?,
                c if c.is_alphabetic() || c == '_' => self.identifier(c),
                other => return Err(KzaError::syntax(format!("белгісіз таңба '{other}'"), start)),
            };
            let end = self.span();
            self.tokens.push(Token {
                kind,
                span: start,
                end,
            });
        }
    }

    /// Skips whitespace, `// line` comments and `/* block */` comments (which may nest).
    fn skip_trivia(&mut self) -> Result<(), KzaError> {
        loop {
            match (self.peek(), self.peek_next()) {
                (Some(c), _) if c.is_whitespace() => {
                    self.advance();
                }
                (Some('/'), Some('/')) => {
                    while self.peek().is_some_and(|c| c != '\n') {
                        self.advance();
                    }
                }
                (Some('/'), Some('*')) => {
                    let start = self.span();
                    self.advance();
                    self.advance();
                    let mut depth = 1;
                    while depth > 0 {
                        match self.advance() {
                            None => {
                                return Err(KzaError::syntax(
                                    "жабылмаған түсініктеме: '*/' күтілді",
                                    start,
                                ))
                            }
                            Some('*') if self.eat('/') => depth -= 1,
                            Some('/') if self.eat('*') => depth += 1,
                            Some(_) => {}
                        }
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    fn string(&mut self, start: Span) -> Result<TokenKind, KzaError> {
        let mut text = String::new();
        loop {
            let escape_span = self.span();
            match self.advance() {
                None => return Err(KzaError::syntax("жабылмаған мәтін: '\"' күтілді", start)),
                Some('"') => return Ok(TokenKind::Str(text)),
                Some('\\') => match self.advance() {
                    Some('n') => text.push('\n'),
                    Some('t') => text.push('\t'),
                    Some('r') => text.push('\r'),
                    Some('0') => text.push('\0'),
                    Some('\\') => text.push('\\'),
                    Some('"') => text.push('"'),
                    Some(other) => {
                        return Err(KzaError::syntax(
                            format!("белгісіз экрандау тізбегі '\\{other}'"),
                            escape_span,
                        ))
                    }
                    None => return Err(KzaError::syntax("жабылмаған мәтін: '\"' күтілді", start)),
                },
                Some(c) => text.push(c),
            }
        }
    }

    fn number(&mut self, first: char, start: Span) -> Result<TokenKind, KzaError> {
        let mut text = String::from(first);
        self.digits(&mut text);

        // `1.5` is a float, but `0..10` is a range: only a dot followed by a digit continues the number.
        let is_float =
            self.peek() == Some('.') && self.peek_next().is_some_and(|c| c.is_ascii_digit());
        if is_float {
            self.advance();
            text.push('.');
            self.digits(&mut text);
            text.parse::<f64>()
                .map(TokenKind::Float)
                .map_err(|_| KzaError::syntax(format!("қате сан '{text}'"), start))
        } else {
            text.parse::<i64>().map(TokenKind::Int).map_err(|_| {
                KzaError::syntax(
                    format!("'{text}' саны тым үлкен (бүтін сан 64 битке сыюы керек)"),
                    start,
                )
            })
        }
    }

    /// Reads ASCII digits, skipping `_` separators (`1_000_000`).
    fn digits(&mut self, text: &mut String) {
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() {
                text.push(c);
            } else if c != '_' {
                break;
            }
            self.advance();
        }
    }

    fn identifier(&mut self, first: char) -> TokenKind {
        let mut name = String::from(first);
        while let Some(c) = self.peek() {
            if c.is_alphanumeric() || c == '_' {
                name.push(c);
                self.advance();
            } else {
                break;
            }
        }
        keyword(&name).unwrap_or(TokenKind::Ident(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TokenKind::*;

    fn kinds(src: &str) -> Vec<TokenKind> {
        tokenize(src).unwrap().into_iter().map(|t| t.kind).collect()
    }

    #[test]
    fn kazakh_keywords_and_identifiers() {
        assert_eq!(
            kinds("айнымалы жас = 18;"),
            vec![Let, Ident("жас".into()), Assign, Int(18), Semicolon, Eof]
        );
    }

    #[test]
    fn range_is_not_a_float() {
        assert_eq!(kinds("0..10"), vec![Int(0), DotDot, Int(10), Eof]);
        assert_eq!(kinds("1.5"), vec![Float(1.5), Eof]);
    }

    #[test]
    fn comments_are_skipped() {
        assert_eq!(
            kinds("// түсініктеме\n/* a /* nested */ b */ 1"),
            vec![Int(1), Eof]
        );
    }

    #[test]
    fn string_escapes() {
        assert_eq!(kinds(r#""а\n\"б\"""#), vec![Str("а\n\"б\"".into()), Eof]);
    }

    #[test]
    fn positions_count_characters_not_bytes() {
        let tokens = tokenize("сәлем  x").unwrap();
        assert_eq!(tokens[1].span, Span::new(1, 8));
    }

    #[test]
    fn unterminated_string_is_an_error() {
        assert!(tokenize("\"сәлем").is_err());
    }
}
