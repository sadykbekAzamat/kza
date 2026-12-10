//! `kzrunb lsp`: a language server (Language Server Protocol, over standard input and
//! output) for editors: errors while typing, completion, go to definition, hover and
//! formatting. The VS Code extension starts it; any editor with an LSP client can.

use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead, Write};
use std::rc::Rc;

use crate::ast::{ClassDecl, FnDecl, Stmt, StmtKind};
use crate::json::{self, Json};
use crate::token::{Span, KEYWORDS};
use crate::value::Builtin;

/// Serves one editor until it says `exit` (or closes the input).
pub fn serve(input: impl BufRead, mut output: impl Write) -> io::Result<()> {
    let mut server = Server::default();
    let mut input = input;
    while let Some(message) = read_message(&mut input)? {
        let Some(message) = json::parse(&message) else {
            continue;
        };
        let method = message.get("method").as_str().unwrap_or("").to_string();
        if method == "exit" {
            break;
        }
        for reply in server.handle(&method, &message) {
            write_message(&mut output, &reply)?;
        }
    }
    Ok(())
}

fn read_message(input: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(value) = line.strip_prefix("Content-Length:") {
            length = value.trim().parse::<usize>().ok();
        }
    }
    let Some(length) = length else {
        return Ok(Some(String::new()));
    };
    let mut body = vec![0; length];
    input.read_exact(&mut body)?;
    Ok(Some(String::from_utf8_lossy(&body).into_owned()))
}

fn write_message(output: &mut impl Write, message: &Json) -> io::Result<()> {
    let body = message.to_string();
    write!(output, "Content-Length: {}\r\n\r\n{body}", body.len())?;
    output.flush()
}

#[derive(Default)]
struct Server {
    /// Open documents: URI → text.
    documents: HashMap<String, String>,
    /// For each open document, the files its last check reported errors in.
    reported: HashMap<String, HashSet<String>>,
}

impl Server {
    fn handle(&mut self, method: &str, message: &Json) -> Vec<Json> {
        let id = message.get("id").clone();
        let params = message.get("params");
        let uri = params
            .get("textDocument")
            .get("uri")
            .as_str()
            .unwrap_or("")
            .to_string();
        let result = match method {
            "initialize" => capabilities(),
            "shutdown" => Json::Null,
            "textDocument/didOpen" => {
                let text = params
                    .get("textDocument")
                    .get("text")
                    .as_str()
                    .unwrap_or("");
                self.documents.insert(uri.clone(), text.to_string());
                return self.diagnose(&uri);
            }
            "textDocument/didChange" => {
                // Full synchronization: the last change is the whole text.
                if let Some(change) = params.get("contentChanges").as_array().last() {
                    let text = change.get("text").as_str().unwrap_or("").to_string();
                    self.documents.insert(uri.clone(), text);
                }
                return self.diagnose(&uri);
            }
            "textDocument/didClose" => {
                self.documents.remove(&uri);
                let files = self.reported.remove(&uri).unwrap_or_default();
                return files.iter().map(|file| publish(file, Vec::new())).collect();
            }
            "textDocument/completion" => self.complete(&uri, params.get("position")),
            "textDocument/definition" => self.definition(&uri, params.get("position")),
            "textDocument/hover" => self.hover(&uri, params.get("position")),
            "textDocument/formatting" => self.formatting(&uri),
            _ if id == Json::Null => return Vec::new(), // a notification we do not need
            _ => {
                return vec![Json::object([
                    ("jsonrpc", Json::str("2.0")),
                    ("id", id),
                    (
                        "error",
                        Json::object([
                            ("code", Json::Number(-32601.0)),
                            ("message", Json::str(format!("unknown method {method}"))),
                        ]),
                    ),
                ])]
            }
        };
        if id == Json::Null {
            return Vec::new();
        }
        vec![Json::object([
            ("jsonrpc", Json::str("2.0")),
            ("id", id),
            ("result", result),
        ])]
    }

    fn text(&self, uri: &str) -> &str {
        self.documents.get(uri).map_or("", String::as_str)
    }

    /// Checks a document (and the files it loads) and reports the errors.
    fn diagnose(&mut self, uri: &str) -> Vec<Json> {
        let text = self.text(uri).to_string();
        let path = uri_to_path(uri);
        let (sources, result) = crate::compile_program(&path, &text);
        let mut by_file: HashMap<String, Vec<Json>> = HashMap::new();
        by_file.insert(uri.to_string(), Vec::new());
        for error in result.err().unwrap_or_default() {
            let (file_uri, file_text) = match error.span.file {
                0 => (uri.to_string(), text.as_str()),
                n => match sources.files.get(n) {
                    Some(file) => (path_to_uri(&file.path), file.text.as_str()),
                    None => continue,
                },
            };
            let diagnostic = Json::object([
                ("range", word_range(file_text, error.span)),
                ("severity", Json::int(1)),
                ("source", Json::str("kza")),
                (
                    "message",
                    Json::str(format!("{}: {}", error.kind.title(), error.message)),
                ),
            ]);
            by_file.entry(file_uri).or_default().push(diagnostic);
        }
        // Files that had errors before and have none now get an empty list.
        let previous = self.reported.remove(uri).unwrap_or_default();
        for file in previous {
            by_file.entry(file).or_default();
        }
        let now: HashSet<String> = by_file.keys().cloned().collect();
        self.reported.insert(uri.to_string(), now);
        let mut files: Vec<(String, Vec<Json>)> = by_file.into_iter().collect();
        files.sort_by(|a, b| a.0.cmp(&b.0));
        files
            .into_iter()
            .map(|(file, diagnostics)| publish(&file, diagnostics))
            .collect()
    }

    fn complete(&self, uri: &str, position: &Json) -> Json {
        let text = self.text(uri);
        let (line, column) = position_to_chars(text, position);
        let line_text: Vec<char> = text.lines().nth(line).unwrap_or("").chars().collect();
        let before: String = line_text[..column.min(line_text.len())].iter().collect();
        let after_dot = before
            .trim_end_matches(|c: char| c.is_alphanumeric() || c == '_')
            .ends_with('.');
        let mut items = Vec::new();
        let mut seen = HashSet::new();
        let mut add = |label: &str, kind: usize, detail: &str| {
            if seen.insert(label.to_string()) {
                items.push(Json::object([
                    ("label", Json::str(label)),
                    ("kind", Json::int(kind)),
                    ("detail", Json::str(detail)),
                ]));
            }
        };
        let program = crate::parse(text).ok().unwrap_or_default();
        let declarations = declarations(&program);
        let modules = modules(uri, text);
        // `есеп.`: the names of the module (0.9).
        let owner = after_dot.then(|| {
            let rest = before.trim_end_matches(is_word_char).trim_end_matches('.');
            let start = rest.trim_end_matches(is_word_char).len();
            rest[start..].to_string()
        });
        if let Some(module) = owner.as_ref().and_then(|o| modules.get(o)) {
            for declaration in &module.declarations {
                add(&declaration.name, declaration.kind, &declaration.detail);
            }
        } else if after_dot {
            for (name, detail) in BUILTIN_METHODS {
                add(name, KIND_METHOD, detail);
            }
            for declaration in &declarations {
                if matches!(declaration.kind, KIND_FIELD | KIND_METHOD) {
                    add(&declaration.name, declaration.kind, &declaration.detail);
                }
            }
        } else {
            for (keyword, meaning) in KEYWORDS {
                add(keyword, KIND_KEYWORD, meaning);
            }
            for builtin in Builtin::ALL {
                add(builtin.name(), KIND_FUNCTION, builtin_doc(builtin));
            }
            for declaration in &declarations {
                if !matches!(declaration.kind, KIND_FIELD | KIND_METHOD) {
                    add(&declaration.name, declaration.kind, &declaration.detail);
                }
            }
            for (alias, module) in &modules {
                add(alias, KIND_MODULE, &format!("модуль: {}", module.path));
            }
        }
        Json::Array(items)
    }

    fn definition(&self, uri: &str, position: &Json) -> Json {
        let text = self.text(uri);
        let Some((word, owner)) = qualified_word_at(text, position) else {
            return Json::Null;
        };
        // `есеп.қос` goes to `қос` in the module's file; `есеп` to the file itself. A library
        // built into kzrunb has no file to go to.
        let modules = modules(uri, text);
        if let Some(module) = owner.as_ref().and_then(|o| modules.get(o)) {
            let found = module.declarations.iter().find(|d| d.name == word);
            return match (found, &module.uri) {
                (Some(found), Some(file_uri)) => Json::object([
                    ("uri", Json::str(file_uri)),
                    ("range", name_range(&module.text, found.span, &found.name)),
                ]),
                _ => Json::Null,
            };
        }
        if let (None, Some(module)) = (&owner, modules.get(&word)) {
            return match &module.uri {
                Some(file_uri) => Json::object([
                    ("uri", Json::str(file_uri)),
                    (
                        "range",
                        Json::object([
                            ("start", self::position(0, 0)),
                            ("end", self::position(0, 0)),
                        ]),
                    ),
                ]),
                None => Json::Null,
            };
        }
        let (sources, _) = crate::load(&uri_to_path(uri), text);
        for (i, file) in sources.files.iter().enumerate() {
            let file_text = if i == 0 { text } else { file.text.as_str() };
            let Ok(program) = crate::parse(file_text) else {
                continue;
            };
            if let Some(found) = declarations(&program).into_iter().find(|d| d.name == word) {
                let file_uri = if i == 0 {
                    uri.to_string()
                } else {
                    path_to_uri(&file.path)
                };
                return Json::object([
                    ("uri", Json::str(file_uri)),
                    ("range", name_range(file_text, found.span, &found.name)),
                ]);
            }
        }
        Json::Null
    }

    fn hover(&self, uri: &str, position: &Json) -> Json {
        let text = self.text(uri);
        let Some((word, owner)) = qualified_word_at(text, position) else {
            return Json::Null;
        };
        let modules = modules(uri, text);
        let member = owner
            .as_ref()
            .and_then(|o| modules.get(o).map(|m| (o, m)))
            .and_then(|(o, m)| {
                let found = m.declarations.iter().find(|d| d.name == word)?;
                Some(format!(
                    "```kza\n{}\n```\n{o} модулі: `{}`",
                    found.detail, m.path
                ))
            });
        let info = if let Some(member) = member {
            member
        } else if let (None, Some(module)) = (&owner, modules.get(&word)) {
            format!("**{word}** — модуль: `{}`", module.path)
        } else if word == "ретінде" {
            "**ретінде** — модуль атауы: `жүкте \"файл.kza\" ретінде атау;` / as (a module's name)"
                .to_string()
        } else if let Some((keyword, meaning)) = KEYWORDS.iter().find(|(k, _)| *k == word) {
            format!("**{keyword}** — {meaning}")
        } else if let Some(builtin) = Builtin::ALL.iter().find(|b| b.name() == word) {
            format!("**{word}** — {}", builtin_doc(*builtin))
        } else {
            let program = crate::parse(text).ok().unwrap_or_default();
            match declarations(&program).into_iter().find(|d| d.name == word) {
                Some(declaration) => format!("```kza\n{}\n```", declaration.detail),
                None => return Json::Null,
            }
        };
        Json::object([(
            "contents",
            Json::object([("kind", Json::str("markdown")), ("value", Json::str(info))]),
        )])
    }

    fn formatting(&self, uri: &str) -> Json {
        let text = self.text(uri);
        let formatted = crate::format::format(text);
        if formatted == text {
            return Json::Array(Vec::new());
        }
        let lines = text.split('\n').count();
        let range = Json::object([("start", position(0, 0)), ("end", position(lines, 0))]);
        Json::Array(vec![Json::object([
            ("range", range),
            ("newText", Json::str(formatted)),
        ])])
    }
}

fn capabilities() -> Json {
    Json::object([
        (
            "capabilities",
            Json::object([
                ("textDocumentSync", Json::int(1)),
                (
                    "completionProvider",
                    Json::object([("triggerCharacters", Json::Array(vec![Json::str(".")]))]),
                ),
                ("definitionProvider", Json::Bool(true)),
                ("hoverProvider", Json::Bool(true)),
                ("documentFormattingProvider", Json::Bool(true)),
            ]),
        ),
        (
            "serverInfo",
            Json::object([
                ("name", Json::str("kzrunb")),
                ("version", Json::str(crate::VERSION)),
            ]),
        ),
    ])
}

fn publish(uri: &str, diagnostics: Vec<Json>) -> Json {
    Json::object([
        ("jsonrpc", Json::str("2.0")),
        ("method", Json::str("textDocument/publishDiagnostics")),
        (
            "params",
            Json::object([
                ("uri", Json::str(uri)),
                ("diagnostics", Json::Array(diagnostics)),
            ]),
        ),
    ])
}

// ------------------------------------------------------------------ positions

/// LSP counts characters in UTF-16 code units; KZA spans count characters.
fn utf16_column(line: &str, chars: usize) -> usize {
    line.chars().take(chars).map(char::len_utf16).sum()
}

fn position(line: usize, character: usize) -> Json {
    Json::object([
        ("line", Json::int(line)),
        ("character", Json::int(character)),
    ])
}

/// An LSP position as (line, character index), both from 0.
fn position_to_chars(text: &str, position: &Json) -> (usize, usize) {
    let line = position.get("line").as_i64().unwrap_or(0).max(0) as usize;
    let units = position.get("character").as_i64().unwrap_or(0).max(0) as usize;
    let mut count = 0;
    let mut chars = 0;
    for c in text.lines().nth(line).unwrap_or("").chars() {
        if count >= units {
            break;
        }
        count += c.len_utf16();
        chars += 1;
    }
    (line, chars)
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The range of an error: the word that starts at `span`, or one character.
fn word_range(text: &str, span: Span) -> Json {
    let line_index = span.line.saturating_sub(1);
    let line = text.lines().nth(line_index).unwrap_or("");
    let start = span.col.saturating_sub(1);
    let word = line
        .chars()
        .skip(start)
        .take_while(|c| is_word_char(*c))
        .count();
    let end = start + word.max(1);
    Json::object([
        ("start", position(line_index, utf16_column(line, start))),
        ("end", position(line_index, utf16_column(line, end))),
    ])
}

/// The range of `name` on the line of `span`, at or after its column.
fn name_range(text: &str, span: Span, name: &str) -> Json {
    let line_index = span.line.saturating_sub(1);
    let line = text.lines().nth(line_index).unwrap_or("");
    let chars: Vec<char> = line.chars().collect();
    let name: Vec<char> = name.chars().collect();
    let from = span.col.saturating_sub(1);
    let start = (from..chars.len())
        .find(|&i| chars[i..].starts_with(&name))
        .unwrap_or(from);
    let end = start + name.len();
    Json::object([
        ("start", position(line_index, utf16_column(line, start))),
        ("end", position(line_index, utf16_column(line, end))),
    ])
}

/// The identifier under the cursor.
/// The word at a position and, when it follows `атау.`, that name: (`қос`, `Some("есеп")`).
fn qualified_word_at(text: &str, position: &Json) -> Option<(String, Option<String>)> {
    let (line, column) = position_to_chars(text, position);
    let chars: Vec<char> = text.lines().nth(line)?.chars().collect();
    let mut start = column.min(chars.len());
    while start > 0 && is_word_char(chars[start - 1]) {
        start -= 1;
    }
    let mut end = column.min(chars.len());
    while end < chars.len() && is_word_char(chars[end]) {
        end += 1;
    }
    if start >= end {
        return None;
    }
    let word = chars[start..end].iter().collect();
    let mut owner = None;
    if start > 0 && chars[start - 1] == '.' {
        let mut first = start - 1;
        while first > 0 && is_word_char(chars[first - 1]) {
            first -= 1;
        }
        if first < start - 1 {
            owner = Some(chars[first..start - 1].iter().collect());
        }
    }
    Some((word, owner))
}

// ------------------------------------------------------------------ paths

fn uri_to_path(uri: &str) -> String {
    let Some(rest) = uri.strip_prefix("file://") else {
        return "main.kza".to_string();
    };
    let decoded = percent_decode(rest);
    // file:///C:/x on Windows
    match decoded.strip_prefix('/') {
        Some(path) if path.chars().nth(1) == Some(':') => path.to_string(),
        _ => decoded,
    }
}

fn path_to_uri(path: &str) -> String {
    let absolute = std::fs::canonicalize(path)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| path.to_string())
        .replace('\\', "/");
    let absolute = absolute.trim_start_matches(r"//?/");
    let mut uri = String::from("file://");
    if !absolute.starts_with('/') {
        uri.push('/');
    }
    for byte in absolute.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~:".contains(&byte) {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(high * 16 + low);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ------------------------------------------------------------------ declarations

const KIND_METHOD: usize = 2;
const KIND_FUNCTION: usize = 3;
const KIND_FIELD: usize = 5;
const KIND_VARIABLE: usize = 6;
const KIND_CLASS: usize = 7;
const KIND_INTERFACE: usize = 8;
const KIND_MODULE: usize = 9;
const KIND_KEYWORD: usize = 14;

/// Something a program declares, as completion and "go to definition" see it.
struct Declaration {
    name: String,
    kind: usize,
    span: Span,
    /// How it is declared, for hover and completion.
    detail: String,
}

fn signature(keyword: &str, decl: &FnDecl) -> String {
    let params: Vec<String> = decl
        .params
        .iter()
        .map(|p| format!("{}: {}", p.name, p.ty))
        .collect();
    let ret = decl
        .ret
        .as_ref()
        .map(|t| format!(": {t}"))
        .unwrap_or_default();
    format!("{keyword}{}({}){ret}", decl.name, params.join(", "))
}

/// A module a document loads (`жүкте "…" ретінде атау;`, 0.9): its path as written, its file
/// (`None` for a library built into kzrunb), text and public top-level declarations.
struct ModuleView {
    path: String,
    uri: Option<String>,
    text: String,
    declarations: Vec<Declaration>,
}

/// The modules a document loads, by the names it gives them.
fn modules(uri: &str, text: &str) -> HashMap<String, ModuleView> {
    let mut out = HashMap::new();
    let Ok(program) = crate::parse(text) else {
        return out;
    };
    let path = uri_to_path(uri);
    let dir = std::path::Path::new(&path)
        .parent()
        .unwrap_or(std::path::Path::new(""))
        .to_path_buf();
    for stmt in &program {
        let StmtKind::Use {
            path: name,
            alias: Some(alias),
        } = &stmt.kind
        else {
            continue;
        };
        let (file_uri, file_text) = if name.starts_with('@') {
            match crate::library(name) {
                Some(library) => (None, library.to_string()),
                None => continue,
            }
        } else {
            let file = dir.join(name);
            match std::fs::read_to_string(&file) {
                Ok(file_text) => (Some(path_to_uri(&file.display().to_string())), file_text),
                Err(_) => continue,
            }
        };
        let Ok(tokens) = crate::lexer::tokenize(&file_text) else {
            continue;
        };
        let mut parser = crate::parser::Parser::new(tokens);
        let Ok(module) = parser.parse_program() else {
            continue;
        };
        let private = parser.private_names().to_vec();
        let declarations = top_declarations(&module)
            .into_iter()
            .filter(|d| !private.contains(&d.name))
            .collect();
        out.insert(
            alias.clone(),
            ModuleView {
                path: name.clone(),
                uri: file_uri,
                text: file_text,
                declarations,
            },
        );
    }
    out
}

/// A file's top-level declarations (not their members, parameters or locals).
fn top_declarations(program: &[Stmt]) -> Vec<Declaration> {
    program
        .iter()
        .filter(|s| {
            matches!(
                s.kind,
                StmtKind::Var { .. } | StmtKind::Function(_) | StmtKind::Class(_)
            )
        })
        .filter_map(|s| {
            let mut out = Vec::new();
            collect(std::slice::from_ref(s), &mut out);
            out.into_iter().next()
        })
        .collect()
}

/// Every declaration of a program, in source order.
fn declarations(program: &[Stmt]) -> Vec<Declaration> {
    let mut out = Vec::new();
    collect(program, &mut out);
    out
}

fn collect(stmts: &[Stmt], out: &mut Vec<Declaration>) {
    for stmt in stmts {
        match &stmt.kind {
            StmtKind::Var {
                name, ty, mutable, ..
            } => {
                let keyword = if *mutable {
                    "айнымалы"
                } else {
                    "тұрақты"
                };
                let detail = match ty {
                    Some(ty) => format!("{keyword} {name}: {ty}"),
                    None => format!("{keyword} {name}"),
                };
                out.push(Declaration {
                    name: name.clone(),
                    kind: KIND_VARIABLE,
                    span: stmt.span,
                    detail,
                });
            }
            StmtKind::Function(decl) => function(decl, "функция ", KIND_FUNCTION, out),
            StmtKind::Class(class) => class_members(class, out),
            StmtKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                collect(then_branch, out);
                collect(else_branch.as_deref().unwrap_or_default(), out);
            }
            StmtKind::While { body, .. } | StmtKind::Block(body) => collect(body, out),
            StmtKind::For { var, body, .. } => {
                out.push(Declaration {
                    name: var.clone(),
                    kind: KIND_VARIABLE,
                    span: stmt.span,
                    detail: format!("үшін {var}"),
                });
                collect(body, out);
            }
            StmtKind::Try { body, handler, .. } => {
                collect(body, out);
                collect(handler, out);
            }
            _ => {}
        }
    }
}

fn function(decl: &Rc<FnDecl>, keyword: &str, kind: usize, out: &mut Vec<Declaration>) {
    out.push(Declaration {
        name: decl.name.clone(),
        kind,
        span: decl.span,
        detail: signature(keyword, decl),
    });
    for param in &decl.params {
        out.push(Declaration {
            name: param.name.clone(),
            kind: KIND_VARIABLE,
            span: param.span,
            detail: format!("{}: {}", param.name, param.ty),
        });
    }
    collect(&decl.body, out);
}

fn class_members(class: &Rc<ClassDecl>, out: &mut Vec<Declaration>) {
    let keyword = if class.is_interface {
        "интерфейс"
    } else {
        "класс"
    };
    let parents: Vec<&str> = class.parents.iter().map(|(p, _)| p.as_str()).collect();
    let detail = if parents.is_empty() {
        format!("{keyword} {}", class.name)
    } else {
        format!("{keyword} {}: {}", class.name, parents.join(", "))
    };
    out.push(Declaration {
        name: class.name.clone(),
        kind: if class.is_interface {
            KIND_INTERFACE
        } else {
            KIND_CLASS
        },
        span: class.span,
        detail,
    });
    for field in &class.fields {
        out.push(Declaration {
            name: field.name.clone(),
            kind: KIND_FIELD,
            span: field.span,
            detail: format!("{}.{}: {}", class.name, field.name, field.ty),
        });
    }
    for method in &class.methods {
        function(method, &format!("{}.", class.name), KIND_METHOD, out);
    }
    for method in &class.statics {
        function(
            method,
            &format!("ортақ {}.", class.name),
            KIND_FUNCTION,
            out,
        );
    }
    if let Some(ctor) = &class.constructor {
        for param in &ctor.params {
            out.push(Declaration {
                name: param.name.clone(),
                kind: KIND_VARIABLE,
                span: param.span,
                detail: format!("{}: {}", param.name, param.ty),
            });
        }
        collect(&ctor.body, out);
    }
}

// ------------------------------------------------------------------ built-ins

fn builtin_doc(builtin: Builtin) -> &'static str {
    match builtin {
        Builtin::Print => "жаз(a, b, ...): мәндерді шығарады / print",
        Builtin::Read => "оқы(сұрақ?): мәтін — бір жолды оқиды / read a line",
        Builtin::Len => "ұзындық(x): бүтін — мәтін, тізім не сөздік ұзындығы / length",
        Builtin::ToStr => "мәтінге(x): мәтін / to text",
        Builtin::ToInt => "бүтінге(x): бүтін / to integer",
        Builtin::ToFloat => "бөлшекке(x): бөлшек / to float",
        Builtin::TypeOf => "түрі(x): мәтін — мәннің түрі / type name",
        Builtin::IsInt => "бүтін_бе(м): логикалық — бүтін сан ба? / is an integer",
        Builtin::IsFloat => "бөлшек_пе(м): логикалық — бөлшек сан ба? / is a float",
        Builtin::Random => "кездейсоқ(а, б): бүтін — а..б аралығында / random integer",
        Builtin::Time => "уақыт(): бүтін — миллисекунд / milliseconds since 1970",
        Builtin::Sleep => "күт(мс) — күту / sleep",
        Builtin::Sqrt => "түбір(x): бөлшек / square root",
        Builtin::Pow => "дәреже(а, б) / power",
        Builtin::Abs => "модуль(x) / absolute value",
        Builtin::Min => "ең_кіші(а, б) / minimum",
        Builtin::Max => "ең_үлкен(а, б) / maximum",
        Builtin::Round => "дөңгелекте(x): бүтін / round",
        Builtin::ReadFile => "файл_оқы(жол): мәтін / read a file",
        Builtin::WriteFile => "файл_жаз(жол, мәтін) / write a file",
        Builtin::AppendFile => "файл_қос(жол, мәтін) / append to a file",
        Builtin::DataDir => "деректер_бумасы(атауы): мәтін — бағдарламаның өз деректер бумасы (жоқ болса жасалады) / the app's data folder",
        Builtin::MakeDir => "бума_жаса(жол) — бума жасайды (жоғарғыларын да) / make a folder",
        Builtin::ListDir => "бума_тізімі(жол): тізім<мәтін> — бумадағы аттар, ретімен / names in a folder",
        Builtin::IsDir => "бума_ма(жол): логикалық — бума ма / is a folder",
        Builtin::RemoveFile => "файл_жой(жол) — файлды не бос буманы жояды / delete a file or an empty folder",
        Builtin::RenameFile => "файл_атын_өзгерт(ескі, жаңа) — атын өзгертеді не жылжытады / rename or move",
        Builtin::FileSize => "файл_өлшемі(жол): бүтін — байтпен / size in bytes",
        Builtin::JoinPath => "жол_біріктір(а, б): мәтін — жолдарды жүйенің бөлгішімен біріктіреді / join paths",
        Builtin::ProgramDir => "бағдарлама_бумасы(): мәтін — бағдарлама тұрған бума / the program's folder",
        Builtin::OpenDialog => "файл_ашу_терезесі(сүзгі): мәтін — «Ашу» терезесі: таңдалған файлдың жолы, бас тартса \"\" (сүзгі: \"txt md\" не \"\") / open dialog",
        Builtin::SaveDialog => "файл_сақтау_терезесі(атауы): мәтін — «Сақтау» терезесі: жолы, бас тартса \"\" / save dialog",
        Builtin::FolderDialog => "бума_таңдау_терезесі(): мәтін — бума таңдау терезесі: жолы, бас тартса \"\" / choose a folder",
        Builtin::FileExists => "файл_бар_ма(жол): логикалық / file exists",
        Builtin::UiOpen => "терезе(ені, биіктігі, атауы) — терезе ашады / open a window",
        Builtin::UiClip => "қию(х, у, ені, биіктігі) — бұдан кейін тек осы тіктөртбұрыштың ішіне салынады (қиюды_тоқтат()-қа дейін не кадр соңына дейін) / clip drawing",
        Builtin::UiUnclip => "қиюды_тоқтат() — алдыңғы қиюға қайтады / undo the last clip",
        Builtin::UiImage => "сурет_сал(жол, х, у, ені?, биіктігі?) — PNG суретін салады (өлшемі берілмесе — өз өлшемі) / draw a PNG picture",
        Builtin::UiImageWidth => "сурет_ені(жол): бүтін — PNG суретінің ені, нүктемен / a picture's width",
        Builtin::UiImageHeight => "сурет_биіктігі(жол): бүтін — PNG суретінің биіктігі / a picture's height",
        Builtin::NetStart => "желі_бастау(әдіс, адрес, тақырыптар, дене, күту_мс?): бүтін — сұрауды фонда бастайды, нөмірін береді / start a request in the background",
        Builtin::NetDone => "желі_дайын_ба(нөмір): логикалық — фондағы сұрау бітті ме / whether it has finished",
        Builtin::NetResult => "желі_нәтиже(нөмір): сөздік<мәтін, мәтін> — фондағы сұраудың жауабы (керек болса күтеді) / its answer",
        Builtin::UrlEncode => "адрес_кодта(мәтін): мәтін — адрестің бөлігін %XX етіп кодтайды / percent-encode",
        Builtin::JsonTokens => "json_бөлшектер(мәтін): тізім<мәтін> — JSON лексемалары мен орындары (@json үшін) / JSON tokens",
        Builtin::System => "жүйе(): мәтін — бағдарлама қай жүйеде: \"macos\", \"windows\", \"linux\", \"unix\" не \"веб\" / the system",
        Builtin::ClipboardRead => "буферден_оқы(): мәтін — алмасу буферіндегі мәтін (мәтін болмаса \"\") / the clipboard's text",
        Builtin::ClipboardWrite => "буферге_жаз(мәтін) — мәтінді алмасу буферіне салады / put text on the clipboard",
        Builtin::Battery => "батарея_деңгейі(): бүтін — батареяның заряды 0–100, батарея жоқ болса -1 / battery level",
        Builtin::OnPower => "қуатқа_қосулы_ма(): логикалық — компьютер желіден (қуаттан) жұмыс істей ме / on mains power",
        Builtin::Online => "желі_бар_ма(): логикалық — желіге қосылу бар ма (серверге сұрамайды) / is there a network connection",
        Builtin::OsVersion => "жүйе_нұсқасы(): мәтін — «macOS 26.4.1», «Windows 11 (26100)», «Ubuntu 24.04» / the system's version",
        Builtin::Language => "жүйе_тілі(): мәтін — жүйенің тілі: kk-KZ, ru-RU, en-US / the system's language",
        Builtin::ComputerName => "компьютер_аты(): мәтін — компьютердің аты / the computer's name",
        Builtin::UserName => "пайдаланушы_аты(): мәтін — пайдаланушының аты / the user's name",
        Builtin::ScreenWidth => "экран_ені(): бүтін — негізгі экранның ені (нүкте), экран жоқ болса 0 / the main screen's width in points",
        Builtin::ScreenHeight => "экран_биіктігі(): бүтін — негізгі экранның биіктігі (нүкте), экран жоқ болса 0 / the main screen's height in points",
        Builtin::Cpus => "процессор_саны(): бүтін — процессор (ядро) саны / the number of processors",
        Builtin::Memory => "жад_көлемі(): бүтін — жад көлемі, МБ; белгісіз болса -1 / the memory, MB",
        Builtin::FreeSpace => "бос_орын(жол): бүтін — жол тұрған дискідегі бос орын, МБ; белгісіз болса -1 / free disk space, MB",
        Builtin::Args => "аргументтер(): тізім<мәтін> — бағдарламаның аргументтері (kzrunb run main.kza а б) / the program's arguments",
        Builtin::Env => "орта_айнымалысы(атау): мәтін — орта айнымалысы, жоқ болса \"\" / an environment variable",
        Builtin::Open => "жүйеде_аш(адрес_не_жол) — http(s) адресті браузерде, файлды не буманы өз бағдарламасында ашады / open with the system",
        Builtin::UiTitle => "терезе_атауы(мәтін) — терезенің атауын өзгертеді / set the window's title",
        Builtin::UiMinimize => "терезе_кішірейт() — терезені жасырады (тапсырмалар жолағына) / minimize",
        Builtin::UiMaximize => "терезе_үлкейт() — терезені бүкіл экранға жаяды не қайтарады / maximize or restore",
        Builtin::UiDrag => "терезе_сүйре() — басулы тінтуірмен терезені жылжыта бастайды (өз тақырыбы үшін) / start moving the window",
        Builtin::UiDark => "терезе_қараңғы(логикалық) — жүйе салатын жақтау мен тақырыпты қараңғы етеді / dark window frame",
        Builtin::Cameras => "камералар(): тізім<мәтін> — камералардың атаулары / the cameras' names",
        Builtin::CameraOn => "камера_қос(нөмір = 0): мәтін — камераны қосады, оның суретінің атауы \"камера:0\" (сурет_сал) / turns a camera on",
        Builtin::CameraOff => "камера_тоқтат(камера) — камераны өшіреді / turns a camera off",
        Builtin::Record => "микрофон_жазу(жол) — микрофонды WAV файлына жаза бастайды / records the microphone into a WAV file",
        Builtin::StopRecording => "жазуды_тоқтат() — жазуды тоқтатып, файлын аяқтайды / stops the recording",
        Builtin::IsRecording => "жазып_жатыр_ма(): логикалық — жазу жүріп жатыр ма / whether a recording runs",
        Builtin::SoundLevel => "дыбыс_деңгейі(): бүтін — жазу кезіндегі дыбыстың қаттылығы, 0–100 / the microphone's level",
        Builtin::PlaySound => "дыбыс_ойнат(жол) — WAV файлын ойнатады (бағдарлама күтпейді) / plays a WAV file",
        Builtin::StopSound => "дыбысты_тоқтат() — ойнап тұрған дыбысты тоқтатады / stops the sound playing",
        Builtin::RecordVideo => "бейне_жазу(камера, жол) — камераны (микрофон болса — дыбысымен) .mov файлына жаза бастайды; жазуды_тоқтат() аяқтайды / records a camera into a .mov",
        Builtin::CameraSnapshot => "суретке_түсір(камера, жол) — камераның соңғы кадрын PNG етіп сақтайды / saves a camera's frame as PNG",
        Builtin::UiSavePicture => "терезе_суретін_сақта(жол) — таңдалған терезенің суретін PNG файлына сақтайды / saves the window's picture as PNG",
        Builtin::UiNewWindow => "терезе_аш(ені, биіктігі, атауы, иесі?): бүтін — тағы бір терезе ашады, нөмірін береді; иесі жабылса, бұл да жабылады / open another window",
        Builtin::UiSelect => "терезені_таңда(нөмір) — сурет пен оқиғалар осы терезеге / draw into and read that window",
        Builtin::UiCurrent => "таңдалған_терезе(): бүтін — таңдалған терезенің нөмірі / the selected window",
        Builtin::UiFocused => "белсенді_терезе(): бүтін — пернетақта кімде (0 — ешқайсы) / the window with the keyboard",
        Builtin::UiFrameless => "терезе_жақтаусыз() — терезе() алдында: жүйенің тақырып жолағы жоқ, қосымша өзі салады / no system title bar",
        Builtin::JsonQuote => "json_тырнақта(мәтін): мәтін — мәтінді JSON жолы етеді / the text as a JSON string",
        Builtin::NetRequest => "желі_сұрау(әдіс, адрес, тақырыптар, дене, күту_мс?): сөздік<мәтін, мәтін> — HTTP сұрау: мәртебе, тақырыптар, дене / an HTTP request",
        Builtin::UiIsOpen => {
            "терезе_ашық_па(нөмір?): логикалық — терезе әлі ашық па (нөмірсіз — таңдалғаны) / is the window open"
        }
        Builtin::UiFrame => {
            "кадр() — суретті көрсетіп, келесі кадрды күтеді (60/с) / show the frame"
        }
        Builtin::UiWait => {
            "оқиға_күт(мс?) — суретті көрсетіп, оқиғаны күтеді; мс берілсе — ең көбі мс миллисекунд / show and wait for input, at most мс ms"
        }
        Builtin::UiClose => "терезе_жап(нөмір?) — терезені жабады (нөмірсіз — таңдалғаны) / close the window",
        Builtin::UiWidth => "терезе_ені(): бүтін / window width in points",
        Builtin::UiHeight => "терезе_биіктігі(): бүтін / window height in points",
        Builtin::UiClear => "фон(түс) — бүкіл терезені бояйды / fill the window",
        Builtin::UiRect => "тіктөртбұрыш(х, у, ені, биіктігі, түс, радиус?) / filled rectangle",
        Builtin::UiOutline => {
            "жиек(х, у, ені, биіктігі, қалыңдық, түс, радиус?) / rectangle outline"
        }
        Builtin::UiCircle => "шеңбер(х, у, радиус, түс) / filled circle",
        Builtin::UiLine => "сызық(х1, у1, х2, у2, қалыңдық, түс) / line",
        Builtin::UiText => "мәтін_сал(мәтін, х, у, өлшем, түс, қалың?) / draw text",
        Builtin::UiTextWidth => "мәтін_ені(мәтін, өлшем, қалың?): бөлшек / text width",
        Builtin::UiColor => "түс(қызыл, жасыл, көк, мөлдірлік?): мәтін — \"#rrggbb\" / a colour",
        Builtin::UiMouseX => "тінтуір_х(): бөлшек / mouse x",
        Builtin::UiMouseY => "тінтуір_у(): бөлшек / mouse y",
        Builtin::UiMouseDown => "тінтуір_басулы(): логикалық — батырма басулы / button held",
        Builtin::UiRightPressed => "тінтуір_оң_басылды(): логикалық — оң батырма осы кадрда басылды (мәзір үшін) / right button pressed",
        Builtin::UiMousePressed => "тінтуір_басылды(): логикалық — осы кадрда басылды / pressed",
        Builtin::UiMouseReleased => {
            "тінтуір_жіберілді(): логикалық — осы кадрда жіберілді / released"
        }
        Builtin::UiScroll => "айналдыру(): бөлшек — дөңгелек / scroll",
        Builtin::UiKeyDown => "перне_басулы(перне): логикалық / key held",
        Builtin::UiKeyPressed => "перне_басылды(перне): логикалық — осы кадрда / key pressed",
        Builtin::UiTypedText => "енгізілген_мәтін(): мәтін — осы кадрда терілген / typed text",
    }
}

/// Methods of lists, strings and dictionaries (shown after a `.`).
const BUILTIN_METHODS: [(&str, &str); 20] = [
    ("қосу", "тізім.қосу(x) / push"),
    ("ұзындық", "ұзындық() / length"),
    ("жой", "тізім.жой(i), сөздік.жой(к) / remove"),
    ("кірістір", "тізім.кірістір(i, x) / insert"),
    ("сұрыпта", "тізім.сұрыпта() / sort"),
    ("кері", "тізім.кері() / reverse"),
    ("кесінді", "кесінді(басы, соңы) / slice"),
    ("бар_ма", "бар_ма(x) / contains"),
    ("орны", "орны(x) / index of"),
    ("біріктір", "тізім.біріктір(бөлгіш) / join"),
    ("бөл", "мәтін.бөл(бөлгіш?) / split"),
    ("ауыстыр", "мәтін.ауыстыр(ескі, жаңа) / replace"),
    ("басталады", "мәтін.басталады(б) / starts with"),
    ("аяқталады", "мәтін.аяқталады(б) / ends with"),
    ("бас_әріп", "мәтін.бас_әріп() / upper case"),
    ("кіші_әріп", "мәтін.кіші_әріп() / lower case"),
    ("тазала", "мәтін.тазала() / trim"),
    ("кілттер", "сөздік.кілттер() / keys"),
    ("мәндер", "сөздік.мәндер() / values"),
    ("алу", "сөздік.алу(кілт, әдепкі) / get or default"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uris_and_columns() {
        assert_eq!(uri_to_path("file:///tmp/%D3%99.kza"), "/tmp/ә.kza");
        assert_eq!(uri_to_path("file:///C%3A/x/a.kza"), "C:/x/a.kza");
        assert_eq!(utf16_column("😀а", 2), 3);
        assert_eq!(
            position_to_chars(
                "😀а",
                &Json::object([("line", Json::int(0)), ("character", Json::int(2))])
            ),
            (0, 1)
        );
    }
}
