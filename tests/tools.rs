//! The command-line tools: `kzrunb repl` and `kzrunb fmt`.

use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};

fn kzrunb(args: &[&str], input: &str) -> (String, String, i32) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_kzrunb"))
        .args(args)
        .env("NO_COLOR", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // `kzrunb` may end before reading all its input (an error): a broken pipe is not a failure.
    if let Err(error) = child.stdin.take().unwrap().write_all(input.as_bytes()) {
        assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe, "{error}");
    }
    let output = child.wait_with_output().unwrap();
    (
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
        output.status.code().unwrap_or(-1),
    )
}

#[test]
fn the_repl_remembers_and_shows_values() {
    let input = "2 + 3\nайнымалы x = 10\nx * 2\nфункция f(n: бүтін): бүтін {\n    қайтар n + x;\n}\nf(5)\n\
                 \"сәлем\".бас_әріп()\nжас(1)\nx = x + 1\nжаз(x)\n:тазала\nx\n1 / 0\n:шығу\nжаз(\"болмайды\")\n";
    let (out, err, code) = kzrunb(&["repl"], input);
    assert_eq!(code, 0);
    assert_eq!(out, "5\n20\n15\n\"СӘЛЕМ\"\n11\n✓ басынан бастадық\n");
    assert!(
        err.contains("белгісіз атау 'жас' ('жаз' деп жазғыңыз келді ме?)"),
        "{err}"
    );
    assert!(err.contains("<repl>:1:1"), "{err}");
    assert!(err.contains("белгісіз атау 'x'"), "{err}");
    assert!(err.contains("нөлге бөлуге болмайды"), "{err}");
    assert!(!out.contains("болмайды"), "nothing runs after :шығу");
}

#[test]
fn fmt_rewrites_and_checks_files() {
    let dir = std::env::temp_dir().join("kza-fmt-test");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("messy.kza");
    fs::write(&file, "егер ақиқат {\nжаз(1);   \n}").unwrap();
    let path = file.to_str().unwrap();

    let (out, _, code) = kzrunb(&["fmt", "--check", path], "");
    assert_eq!(code, 1);
    assert!(out.contains("пішімдеу керек"), "{out}");

    let (out, _, code) = kzrunb(&["fmt", path], "");
    assert_eq!(code, 0);
    assert!(out.contains("пішімделді"), "{out}");
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "егер ақиқат {\n    жаз(1);\n}\n"
    );

    let (out, _, code) = kzrunb(&["fmt", "--check", path], "");
    assert_eq!((out.as_str(), code), ("", 0));
}

/// The font programs draw text with is under the SIL Open Font License, which must travel
/// with it: `kzrunb licenses` prints it after KZA's own licence.
#[test]
fn licenses_include_the_font() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_kzrunb"))
        .arg("licenses")
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.starts_with("MIT License"), "{text}");
    assert!(text.contains("The Noto Project Authors"));
    assert!(text.contains("SIL OPEN FONT LICENSE Version 1.1"));
}
