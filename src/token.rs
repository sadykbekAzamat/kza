//! Tokens produced by the lexer.

use std::fmt;

/// A position in a source file (1-based line and column, counted in characters). `file`
/// tells which file of the program (0: the main one; see `Sources`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub line: usize,
    pub col: usize,
    pub file: usize,
}

impl Span {
    pub fn new(line: usize, col: usize) -> Self {
        Span { line, col, file: 0 }
    }

    /// The file and the line in one number, as compiled programs pass positions to the
    /// runtime: the file in the bits from 24 up.
    pub fn packed_line(self) -> usize {
        (self.file << 24) | self.line
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    // Literals and names
    Int(i64),
    Float(f64),
    Str(String),
    Ident(String),

    // Keywords
    Let,      // айнымалы
    Const,    // тұрақты
    Fn,       // функция
    Return,   // қайтар
    If,       // егер
    Else,     // әйтпесе
    While,    // әзірге
    For,      // үшін
    In,       // ішінде
    Break,    // тоқта
    Continue, // жалғастыр
    /// `класс`, or `сынып`, the word before 0.10.1: the same keyword; the word as written, for
    /// messages.
    Class(&'static str),
    Constructor, // конструктор
    This,        // бұл
    New,         // жаңа
    True,        // ақиқат
    False,       // жалған
    Null,        // бос
    And,         // және
    Or,          // немесе
    Not,         // емес
    Try,         // байқа
    Catch,       // ұста
    Throw,       // лақтыр
    Use,         // жүкте
    Interface,   // интерфейс
    Super,       // негіз

    // Punctuation
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Dot,
    DotDot,
    Colon,
    Semicolon,

    // Operators
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Assign,
    PlusAssign,
    MinusAssign,
    StarAssign,
    SlashAssign,
    EqEq,
    BangEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    Bang,
    AndAnd,
    OrOr,

    Eof,
}

/// Every keyword of the language: (Kazakh spelling, English meaning).
pub const KEYWORDS: &[(&str, &str)] = &[
    ("айнымалы", "let (variable)"),
    ("тұрақты", "const"),
    ("функция", "function"),
    ("қайтар", "return"),
    ("егер", "if"),
    ("әйтпесе", "else"),
    ("әзірге", "while"),
    ("үшін", "for"),
    ("ішінде", "in"),
    ("тоқта", "break"),
    ("жалғастыр", "continue"),
    ("класс", "class"),
    ("сынып", "class (the earlier word, the same as класс)"),
    ("конструктор", "constructor"),
    ("бұл", "this"),
    ("жаңа", "new"),
    ("ақиқат", "true"),
    ("жалған", "false"),
    ("бос", "null / void"),
    ("және", "and"),
    ("немесе", "or"),
    ("емес", "not"),
    ("байқа", "try"),
    ("ұста", "catch"),
    ("лақтыр", "throw"),
    ("жүкте", "use (another file)"),
    ("интерфейс", "interface"),
    ("негіз", "base (the parent class)"),
];

/// Returns the keyword token for `word`, if it is a keyword.
pub fn keyword(word: &str) -> Option<TokenKind> {
    use TokenKind::*;
    Some(match word {
        "айнымалы" => Let,
        "тұрақты" => Const,
        "функция" => Fn,
        "қайтар" => Return,
        "егер" => If,
        "әйтпесе" => Else,
        "әзірге" => While,
        "үшін" => For,
        "ішінде" => In,
        "тоқта" => Break,
        "жалғастыр" => Continue,
        // 0.10.1: `класс`; `сынып`, the earlier word, means the same.
        "класс" => Class("класс"),
        "сынып" => Class("сынып"),
        "конструктор" => Constructor,
        "бұл" => This,
        "жаңа" => New,
        "ақиқат" => True,
        "жалған" => False,
        "бос" => Null,
        "және" => And,
        "немесе" => Or,
        "емес" => Not,
        "байқа" => Try,
        "ұста" => Catch,
        "лақтыр" => Throw,
        "жүкте" => Use,
        "интерфейс" => Interface,
        "негіз" => Super,
        _ => return None,
    })
}

impl fmt::Display for TokenKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use TokenKind::*;
        let text = match self {
            Int(v) => return write!(f, "'{v}' саны"),
            Float(v) => return write!(f, "'{v}' саны"),
            Str(s) => return write!(f, "\"{s}\" мәтіні"),
            Ident(name) => return write!(f, "'{name}' атауы"),
            Eof => return write!(f, "файлдың соңы"),
            Let => "айнымалы",
            Const => "тұрақты",
            Fn => "функция",
            Return => "қайтар",
            If => "егер",
            Else => "әйтпесе",
            While => "әзірге",
            For => "үшін",
            In => "ішінде",
            Break => "тоқта",
            Continue => "жалғастыр",
            Class(word) => word,
            Constructor => "конструктор",
            This => "бұл",
            New => "жаңа",
            True => "ақиқат",
            False => "жалған",
            Null => "бос",
            And => "және",
            Or => "немесе",
            Not => "емес",
            Try => "байқа",
            Catch => "ұста",
            Throw => "лақтыр",
            Use => "жүкте",
            Interface => "интерфейс",
            Super => "негіз",
            LParen => "(",
            RParen => ")",
            LBrace => "{",
            RBrace => "}",
            LBracket => "[",
            RBracket => "]",
            Comma => ",",
            Dot => ".",
            DotDot => "..",
            Colon => ":",
            Semicolon => ";",
            Plus => "+",
            Minus => "-",
            Star => "*",
            Slash => "/",
            Percent => "%",
            Assign => "=",
            PlusAssign => "+=",
            MinusAssign => "-=",
            StarAssign => "*=",
            SlashAssign => "/=",
            EqEq => "==",
            BangEq => "!=",
            Lt => "<",
            LtEq => "<=",
            Gt => ">",
            GtEq => ">=",
            Bang => "!",
            AndAnd => "&&",
            OrOr => "||",
        };
        write!(f, "'{text}'")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    /// Where the token starts.
    pub span: Span,
    /// The position right after the token's last character.
    pub end: Span,
}
