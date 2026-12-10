//! The language server (`kzrunb lsp`) talks to an editor: errors while typing, completion,
//! go to definition, hover and formatting.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use kza::json::{self, Json};

struct Client {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    next_id: i64,
}

impl Client {
    fn start() -> Client {
        let mut child = Command::new(env!("CARGO_BIN_EXE_kzrunb"))
            .arg("lsp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("start kzrunb lsp");
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Client {
            child,
            input,
            output,
            next_id: 1,
        }
    }

    fn send(&mut self, message: &str) {
        write!(
            self.input,
            "Content-Length: {}\r\n\r\n{message}",
            message.len()
        )
        .unwrap();
        self.input.flush().unwrap();
    }

    fn receive(&mut self) -> Json {
        let mut length = 0;
        loop {
            let mut line = String::new();
            self.output.read_line(&mut line).unwrap();
            let line = line.trim_end();
            if line.is_empty() {
                break;
            }
            if let Some(value) = line.strip_prefix("Content-Length:") {
                length = value.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; length];
        self.output.read_exact(&mut body).unwrap();
        json::parse(&String::from_utf8(body).unwrap()).expect("valid JSON from the server")
    }

    fn request(&mut self, method: &str, params: &str) -> Json {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&format!(
            r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}","params":{params}}}"#
        ));
        loop {
            let message = self.receive();
            if message.get("id").as_i64() == Some(id) {
                return message.get("result").clone();
            }
        }
    }

    fn notify(&mut self, method: &str, params: &str) {
        self.send(&format!(
            r#"{{"jsonrpc":"2.0","method":"{method}","params":{params}}}"#
        ));
    }

    fn diagnostics(&mut self) -> Json {
        loop {
            let message = self.receive();
            if message.get("method").as_str() == Some("textDocument/publishDiagnostics") {
                return message.get("params").clone();
            }
        }
    }
}

fn escape(text: &str) -> String {
    Json::str(text).to_string()
}

const URI: &str = "file:///tmp/kza-lsp-test/%D0%B1%D0%B0%D1%81.kza";

fn at(line: usize, character: usize) -> String {
    format!(
        r#"{{"textDocument":{{"uri":"{URI}"}},"position":{{"line":{line},"character":{character}}}}}"#
    )
}

#[test]
fn the_language_server_helps_while_typing() {
    let mut client = Client::start();
    let init = client.request("initialize", r#"{"capabilities":{}}"#);
    let capabilities = init.get("capabilities");
    assert_eq!(capabilities.get("definitionProvider"), &Json::Bool(true));
    client.notify("initialized", "{}");

    // An error: shown with its position (in UTF-16 units) and Kazakh message.
    let text = "функция қос(а: бүтін, б: бүтін): бүтін {\n    қайтар а + б;\n}\nайнымалы сан = қос(1, 2);\nжас(сан);\n";
    client.notify(
        "textDocument/didOpen",
        &format!(
            r#"{{"textDocument":{{"uri":"{URI}","languageId":"kza","version":1,"text":{}}}}}"#,
            escape(text)
        ),
    );
    let published = client.diagnostics();
    assert_eq!(published.get("uri").as_str(), Some(URI));
    let diagnostics = published.get("diagnostics").as_array();
    assert_eq!(diagnostics.len(), 1);
    let message = diagnostics[0].get("message").as_str().unwrap();
    assert!(
        message.contains("белгісіз атау 'жас'") && message.contains("'жаз'"),
        "{message}"
    );
    let start = diagnostics[0].get("range").get("start");
    assert_eq!(
        (start.get("line").as_i64(), start.get("character").as_i64()),
        (Some(4), Some(0))
    );
    let end = diagnostics[0].get("range").get("end");
    assert_eq!(end.get("character").as_i64(), Some(3));

    // Fixed: no errors.
    let fixed = text.replace("жас(", "жаз(");
    client.notify(
        "textDocument/didChange",
        &format!(
            r#"{{"textDocument":{{"uri":"{URI}","version":2}},"contentChanges":[{{"text":{}}}]}}"#,
            escape(&fixed)
        ),
    );
    assert!(client
        .diagnostics()
        .get("diagnostics")
        .as_array()
        .is_empty());

    // Completion: keywords, built-ins and the program's own names.
    let items = client.request("textDocument/completion", &at(4, 0));
    let labels: Vec<&str> = items
        .as_array()
        .iter()
        .filter_map(|i| i.get("label").as_str())
        .collect();
    for wanted in ["егер", "класс", "сынып", "жаз", "кездейсоқ", "қос", "сан"]
    {
        assert!(labels.contains(&wanted), "{wanted} not in {labels:?}");
    }

    // Go to definition of `қос` (line 3, inside the call).
    let location = client.request("textDocument/definition", &at(3, 16));
    assert_eq!(location.get("uri").as_str(), Some(URI));
    let start = location.get("range").get("start");
    assert_eq!(
        (start.get("line").as_i64(), start.get("character").as_i64()),
        (Some(0), Some(8))
    );

    // Hover: a keyword's meaning, a function's signature.
    let hover = client.request("textDocument/hover", &at(3, 2));
    let shown = hover.get("contents").get("value").as_str().unwrap();
    assert!(
        shown.contains("айнымалы") && shown.contains("let"),
        "{shown}"
    );
    let hover = client.request("textDocument/hover", &at(3, 16));
    let shown = hover.get("contents").get("value").as_str().unwrap();
    assert!(
        shown.contains("функция қос(а: бүтін, б: бүтін): бүтін"),
        "{shown}"
    );

    // Formatting.
    let messy = "егер ақиқат {\nжаз(1);   \n}";
    client.notify(
        "textDocument/didChange",
        &format!(
            r#"{{"textDocument":{{"uri":"{URI}","version":3}},"contentChanges":[{{"text":{}}}]}}"#,
            escape(messy)
        ),
    );
    client.diagnostics();
    let edits = client.request(
        "textDocument/formatting",
        &format!(
            r#"{{"textDocument":{{"uri":"{URI}"}},"options":{{"tabSize":4,"insertSpaces":true}}}}"#
        ),
    );
    assert_eq!(
        edits.as_array()[0].get("newText").as_str(),
        Some("егер ақиқат {\n    жаз(1);\n}\n")
    );

    client.request("shutdown", "null");
    client.notify("exit", "null");
    assert!(client.child.wait().unwrap().success());
}

/// Modules (0.9): after `есеп.` the module's names (not its `жеке` ones), `есеп.қос` goes to
/// `қос` in the module's file, hovering shows its signature and module, an unknown name is an
/// error with a hint.
#[test]
fn the_language_server_knows_modules() {
    let dir = std::env::temp_dir().join("kza-lsp-modules");
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    std::fs::write(
        dir.join("lib/esep.kza"),
        "тұрақты ЕҢ_КӨП = 100;\nжеке функция тексер(х: бүтін): бүтін { қайтар х; }\nфункция қос(а: бүтін, б: бүтін): бүтін {\n    қайтар тексер(а + б);\n}\nкласс Санауыш { сан: бүтін; }\n",
    )
    .unwrap();
    let main = dir.join("main.kza");
    std::fs::write(&main, "").unwrap();
    let uri = format!(
        "file://{}",
        std::fs::canonicalize(&main)
            .unwrap()
            .display()
            .to_string()
            .replace('\\', "/")
    );
    let uri = if uri.starts_with("file:///") {
        uri
    } else {
        uri.replacen("file://", "file:///", 1)
    };
    let uri: String = uri
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"/-_.~:".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    let at = |line: usize, character: usize| {
        format!(
            r#"{{"textDocument":{{"uri":"{uri}"}},"position":{{"line":{line},"character":{character}}}}}"#
        )
    };
    let mut client = Client::start();
    client.request("initialize", r#"{"capabilities":{}}"#);
    client.notify("initialized", "{}");
    let text =
        "жүкте \"lib/esep.kza\" ретінде есеп;\nжаз(есеп.қос(1, 2));\nесеп.\nжаз(есеп.қс(1, 2));\n";
    client.notify(
        "textDocument/didOpen",
        &format!(
            r#"{{"textDocument":{{"uri":"{uri}","languageId":"kza","version":1,"text":{}}}}}"#,
            escape(text)
        ),
    );
    let published = client.diagnostics();
    let messages: Vec<&str> = published
        .get("diagnostics")
        .as_array()
        .iter()
        .filter_map(|d| d.get("message").as_str())
        .collect();
    assert!(
        messages
            .iter()
            .any(|m| m.contains("'есеп' модулінде 'қс' жоқ ('қос' деп жазғыңыз келді ме?)")),
        "{messages:?}"
    );

    // After `есеп.` (line 2): the module's names.
    let items = client.request("textDocument/completion", &at(2, 5));
    let labels: Vec<&str> = items
        .as_array()
        .iter()
        .filter_map(|i| i.get("label").as_str())
        .collect();
    for wanted in ["ЕҢ_КӨП", "қос", "Санауыш"] {
        assert!(labels.contains(&wanted), "{wanted} not in {labels:?}");
    }
    assert!(!labels.contains(&"тексер"), "{labels:?}");
    assert!(!labels.contains(&"егер"), "{labels:?}");
    // Elsewhere the module's own name is offered.
    let items = client.request("textDocument/completion", &at(1, 0));
    assert!(items
        .as_array()
        .iter()
        .any(|i| i.get("label").as_str() == Some("есеп")));

    // `есеп.қос` (line 1) goes to `қос` in lib/esep.kza, line 2.
    let location = client.request("textDocument/definition", &at(1, 10));
    let target = location.get("uri").as_str().unwrap();
    assert!(target.ends_with("lib/esep.kza"), "{target}");
    let start = location.get("range").get("start");
    assert_eq!(
        (start.get("line").as_i64(), start.get("character").as_i64()),
        (Some(2), Some(8))
    );
    let hover = client.request("textDocument/hover", &at(1, 10));
    let shown = hover.get("contents").get("value").as_str().unwrap();
    assert!(
        shown.contains("функция қос(а: бүтін, б: бүтін): бүтін") && shown.contains("lib/esep.kza"),
        "{shown}"
    );
    let hover = client.request("textDocument/hover", &at(0, 22));
    let shown = hover.get("contents").get("value").as_str().unwrap();
    assert!(shown.contains("ретінде"), "{shown}");

    client.request("shutdown", "null");
    client.notify("exit", "null");
    assert!(client.child.wait().unwrap().success());
}
