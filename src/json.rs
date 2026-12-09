//! A small JSON reader and writer for the language server (`kzrunb lsp`): KZA has no
//! dependencies.

use std::fmt::{self, Write as _};

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Json>),
    /// Keys in the order they were written.
    Object(Vec<(String, Json)>),
}

impl Json {
    /// `json[key]`, or `Null`.
    pub fn get(&self, key: &str) -> &Json {
        match self {
            Json::Object(entries) => entries
                .iter()
                .find(|(k, _)| k == key)
                .map_or(&Json::Null, |(_, v)| v),
            _ => &Json::Null,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Json::Number(n) if n.fract() == 0.0 => Some(*n as i64),
            _ => None,
        }
    }

    pub fn as_array(&self) -> &[Json] {
        match self {
            Json::Array(items) => items,
            _ => &[],
        }
    }

    pub fn object(entries: impl IntoIterator<Item = (&'static str, Json)>) -> Json {
        Json::Object(
            entries
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        )
    }

    pub fn str(text: impl Into<String>) -> Json {
        Json::String(text.into())
    }

    pub fn int(n: usize) -> Json {
        Json::Number(n as f64)
    }
}

impl fmt::Display for Json {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Json::Null => f.write_str("null"),
            Json::Bool(b) => write!(f, "{b}"),
            Json::Number(n) if n.fract() == 0.0 && n.abs() < 1e15 => write!(f, "{}", *n as i64),
            Json::Number(n) => write!(f, "{n}"),
            Json::String(s) => write_string(f, s),
            Json::Array(items) => {
                f.write_char('[')?;
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        f.write_char(',')?;
                    }
                    write!(f, "{item}")?;
                }
                f.write_char(']')
            }
            Json::Object(entries) => {
                f.write_char('{')?;
                for (i, (key, value)) in entries.iter().enumerate() {
                    if i > 0 {
                        f.write_char(',')?;
                    }
                    write_string(f, key)?;
                    write!(f, ":{value}")?;
                }
                f.write_char('}')
            }
        }
    }
}

fn write_string(f: &mut fmt::Formatter<'_>, s: &str) -> fmt::Result {
    f.write_char('"')?;
    for c in s.chars() {
        match c {
            '"' => f.write_str("\\\"")?,
            '\\' => f.write_str("\\\\")?,
            '\n' => f.write_str("\\n")?,
            '\r' => f.write_str("\\r")?,
            '\t' => f.write_str("\\t")?,
            c if (c as u32) < 0x20 => write!(f, "\\u{:04x}", c as u32)?,
            c => f.write_char(c)?,
        }
    }
    f.write_char('"')
}

/// Parses JSON text; `None` if it is not valid.
pub fn parse(text: &str) -> Option<Json> {
    let mut parser = Parser {
        chars: text.chars().collect(),
        pos: 0,
    };
    let value = parser.value()?;
    parser.space();
    (parser.pos == parser.chars.len()).then_some(value)
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    fn space(&mut self) {
        while self.chars.get(self.pos).is_some_and(|c| c.is_whitespace()) {
            self.pos += 1;
        }
    }

    fn eat(&mut self, c: char) -> bool {
        self.space();
        if self.chars.get(self.pos) == Some(&c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn word(&mut self, word: &str, value: Json) -> Option<Json> {
        let end = self.pos + word.chars().count();
        let found: String = self.chars.get(self.pos..end)?.iter().collect();
        (found == word).then(|| {
            self.pos = end;
            value
        })
    }

    fn value(&mut self) -> Option<Json> {
        self.space();
        match *self.chars.get(self.pos)? {
            'n' => self.word("null", Json::Null),
            't' => self.word("true", Json::Bool(true)),
            'f' => self.word("false", Json::Bool(false)),
            '"' => self.string().map(Json::String),
            '[' => {
                self.pos += 1;
                let mut items = Vec::new();
                if self.eat(']') {
                    return Some(Json::Array(items));
                }
                loop {
                    items.push(self.value()?);
                    if self.eat(']') {
                        return Some(Json::Array(items));
                    }
                    if !self.eat(',') {
                        return None;
                    }
                }
            }
            '{' => {
                self.pos += 1;
                let mut entries = Vec::new();
                if self.eat('}') {
                    return Some(Json::Object(entries));
                }
                loop {
                    self.space();
                    let key = self.string()?;
                    if !self.eat(':') {
                        return None;
                    }
                    entries.push((key, self.value()?));
                    if self.eat('}') {
                        return Some(Json::Object(entries));
                    }
                    if !self.eat(',') {
                        return None;
                    }
                }
            }
            _ => self.number(),
        }
    }

    fn number(&mut self) -> Option<Json> {
        let start = self.pos;
        while self
            .chars
            .get(self.pos)
            .is_some_and(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E'))
        {
            self.pos += 1;
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        text.parse().ok().map(Json::Number)
    }

    fn string(&mut self) -> Option<String> {
        if self.chars.get(self.pos) != Some(&'"') {
            return None;
        }
        self.pos += 1;
        let mut out = String::new();
        loop {
            let c = *self.chars.get(self.pos)?;
            self.pos += 1;
            match c {
                '"' => return Some(out),
                '\\' => {
                    let e = *self.chars.get(self.pos)?;
                    self.pos += 1;
                    match e {
                        'n' => out.push('\n'),
                        't' => out.push('\t'),
                        'r' => out.push('\r'),
                        'b' => out.push('\u{8}'),
                        'f' => out.push('\u{c}'),
                        'u' => {
                            let mut code = self.hex4()?;
                            // A surrogate pair: two \u escapes make one character.
                            if (0xD800..0xDC00).contains(&code)
                                && self.chars.get(self.pos) == Some(&'\\')
                                && self.chars.get(self.pos + 1) == Some(&'u')
                            {
                                self.pos += 2;
                                let low = self.hex4()?;
                                code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                            }
                            out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                        }
                        other => out.push(other),
                    }
                }
                c => out.push(c),
            }
        }
    }

    fn hex4(&mut self) -> Option<u32> {
        let text: String = self.chars.get(self.pos..self.pos + 4)?.iter().collect();
        self.pos += 4;
        u32::from_str_radix(&text, 16).ok()
    }
}

// ------------------------------------------------------------------ for KZA programs (@json)

/// `json_бөлшектер(мәтін)`: the tokens of a JSON text for the `@json` library, each followed
/// by its place (`"жол:баған"`, counted from 1, in characters): `{ } [ ] : ,`; a string as
/// `"` and its decoded text; a number as `#` and its text as written; `t`, `f`, `n` for
/// `true`, `false`, `null`; and at the end `$`. `runtime/kza_json.c` does the same.
pub fn tokens(text: &str) -> Result<Vec<String>, String> {
    let b = text.as_bytes();
    let (mut i, mut line, mut col) = (0usize, 1usize, 1usize);
    let mut out = Vec::new();
    let place = |line: usize, col: usize| format!("{line}:{col}");
    let fail = |line: usize, col: usize, why: &str| format!("{JSON_ERROR}{line}:{col}): {why}");
    while i < b.len() {
        let c = b[i];
        match c {
            b' ' | b'\t' | b'\r' => {
                i += 1;
                col += 1;
            }
            b'\n' => {
                i += 1;
                line += 1;
                col = 1;
            }
            b'{' | b'}' | b'[' | b']' | b':' | b',' => {
                out.push((c as char).to_string());
                out.push(place(line, col));
                i += 1;
                col += 1;
            }
            b'"' => {
                let (start_line, start_col) = (line, col);
                let mut s = String::from("\"");
                i += 1;
                col += 1;
                loop {
                    let Some(&c) = b.get(i) else {
                        return Err(fail(start_line, start_col, UNCLOSED));
                    };
                    match c {
                        b'"' => {
                            i += 1;
                            col += 1;
                            break;
                        }
                        b'\\' => {
                            let Some(&e) = b.get(i + 1) else {
                                return Err(fail(start_line, start_col, UNCLOSED));
                            };
                            let simple = match e {
                                b'"' => Some('"'),
                                b'\\' => Some('\\'),
                                b'/' => Some('/'),
                                b'b' => Some('\u{8}'),
                                b'f' => Some('\u{c}'),
                                b'n' => Some('\n'),
                                b'r' => Some('\r'),
                                b't' => Some('\t'),
                                _ => None,
                            };
                            if let Some(ch) = simple {
                                s.push(ch);
                                i += 2;
                                col += 2;
                                continue;
                            }
                            if e != b'u' {
                                let ch = text[i + 1..].chars().next().unwrap_or('?');
                                return Err(fail(line, col, &format!("{BAD_ESCAPE}\\{ch}")));
                            }
                            let Some(high) = hex4(b, i + 2) else {
                                return Err(fail(line, col, BAD_UNICODE));
                            };
                            let mut used = 6;
                            let code = if (0xD800..0xDC00).contains(&high)
                                && b.get(i + 6) == Some(&b'\\')
                                && b.get(i + 7) == Some(&b'u')
                            {
                                match hex4(b, i + 8) {
                                    Some(low) if (0xDC00..0xE000).contains(&low) => {
                                        used = 12;
                                        0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00)
                                    }
                                    _ => 0xFFFD,
                                }
                            } else if (0xD800..0xE000).contains(&high) {
                                0xFFFD
                            } else {
                                high
                            };
                            s.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                            i += used;
                            col += used;
                        }
                        0..=0x1F => return Err(fail(line, col, CONTROL)),
                        _ => {
                            let ch = text[i..].chars().next().expect("a UTF-8 character");
                            s.push(ch);
                            i += ch.len_utf8();
                            col += 1;
                        }
                    }
                }
                out.push(s);
                out.push(place(start_line, start_col));
            }
            b'-' | b'0'..=b'9' => {
                let start = i;
                let digits = |b: &[u8], mut i: usize| {
                    let from = i;
                    while b.get(i).is_some_and(u8::is_ascii_digit) {
                        i += 1;
                    }
                    (i, i > from)
                };
                if c == b'-' {
                    i += 1;
                }
                let ok = match b.get(i) {
                    Some(b'0') => {
                        i += 1;
                        true
                    }
                    Some(b'1'..=b'9') => {
                        i = digits(b, i).0;
                        true
                    }
                    _ => false,
                };
                let mut ok = ok;
                if ok && b.get(i) == Some(&b'.') {
                    let (next, any) = digits(b, i + 1);
                    ok = any;
                    i = next;
                }
                if ok && matches!(b.get(i), Some(b'e' | b'E')) {
                    i += 1;
                    if matches!(b.get(i), Some(b'+' | b'-')) {
                        i += 1;
                    }
                    let (next, any) = digits(b, i);
                    ok = any;
                    i = next;
                }
                if !ok {
                    return Err(fail(line, col, BAD_NUMBER));
                }
                out.push(format!("#{}", &text[start..i]));
                out.push(place(line, col));
                col += i - start;
            }
            _ => {
                let word = [("true", "t"), ("false", "f"), ("null", "n")]
                    .into_iter()
                    .find(|(w, _)| b[i..].starts_with(w.as_bytes()));
                let Some((w, token)) = word else {
                    let ch = text[i..].chars().next().expect("a UTF-8 character");
                    return Err(fail(line, col, &format!("{UNEXPECTED}{ch}")));
                };
                out.push(token.to_string());
                out.push(place(line, col));
                i += w.len();
                col += w.len();
            }
        }
    }
    out.push("$".into());
    out.push(place(line, col));
    Ok(out)
}

fn hex4(b: &[u8], at: usize) -> Option<u32> {
    let digits = b.get(at..at + 4)?;
    let mut v = 0;
    for &d in digits {
        v = v * 16 + (d as char).to_digit(16)?;
    }
    Some(v)
}

/// `json_тырнақта(мәтін)`: the text as a JSON string, in quotes: `"` `\` and control
/// characters escaped (`\n`, `\r`, `\t`, `\b`, `\f`, else `\u00XX`), the rest as it is.
pub fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The start of a JSON error: `JSON қатесі (жол:баған): …`.
pub const JSON_ERROR: &str = "JSON қатесі (";
pub const UNCLOSED: &str = "мәтін жабылмаған";
pub const BAD_ESCAPE: &str = "белгісіз экрандау: ";
pub const BAD_UNICODE: &str = "\\u-дан кейін 4 он алтылық цифр керек";
pub const CONTROL: &str = "мәтін ішінде басқару таңбасы (жол ауысуы — \\n)";
pub const BAD_NUMBER: &str = "сан дұрыс емес";
pub const UNEXPECTED: &str = "күтпеген таңба: ";

#[cfg(test)]
mod tests {
    #[test]
    fn tokens_for_kza() {
        let text = "{\"а\\u04d9\": [1, -2.5e3, true, null],\n \"b\": \"\\ud83d\\ude00\\n\"}";
        assert_eq!(
            tokens(text).unwrap(),
            [
                "{", "1:1", "\"аә", "1:2", ":", "1:11", "[", "1:13", "#1", "1:14", ",", "1:15",
                "#-2.5e3", "1:17", ",", "1:23", "t", "1:25", ",", "1:29", "n", "1:31", "]", "1:35",
                ",", "1:36", "\"b", "2:2", ":", "2:5", "\"😀\n", "2:7", "}", "2:23", "$", "2:24",
            ]
        );
        let err = |s: &str, at: &str, why: &str| {
            assert_eq!(
                tokens(s).unwrap_err(),
                format!("{JSON_ERROR}{at}): {why}"),
                "{s}"
            );
        };
        err("\"abc", "1:1", UNCLOSED);
        err("\"a\\qb\"", "1:3", &format!("{BAD_ESCAPE}\\q"));
        err("\"\\u12\"", "1:2", BAD_UNICODE);
        err("\"a\nb\"", "1:3", CONTROL);
        err("-", "1:1", BAD_NUMBER);
        err("[1.]", "1:2", BAD_NUMBER);
        err("1e+", "1:1", BAD_NUMBER);
        err(" @", "1:2", &format!("{UNEXPECTED}@"));
        err("[ә]", "1:2", &format!("{UNEXPECTED}ә"));
        assert_eq!(
            tokens("01").unwrap(),
            ["#0", "1:1", "#1", "1:2", "$", "1:3"]
        );
        assert_eq!(tokens("\"\\ud800x\"").unwrap()[0], "\"\u{FFFD}x");
        assert_eq!(tokens("").unwrap(), ["$", "1:1"]);
        assert_eq!(
            quote("a\"b\\c\n\u{1}ә\u{7f}"),
            "\"a\\\"b\\\\c\\n\\u0001ә\u{7f}\""
        );
    }

    use super::*;

    #[test]
    fn round_trip() {
        let text = r#"{"a":[1,2.5,true,null],"b":"сәлем \"x\"\n","c":{}}"#;
        let value = parse(text).unwrap();
        assert_eq!(value.get("a").as_array()[0].as_i64(), Some(1));
        assert_eq!(value.get("b").as_str(), Some("сәлем \"x\"\n"));
        assert_eq!(value.to_string(), text);
        assert_eq!(parse(r#""😀""#), Some(Json::str("😀")));
        assert_eq!(parse("{,}"), None);
    }
}
