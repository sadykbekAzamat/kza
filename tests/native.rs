//! Differential tests: a program must behave the same when interpreted (`kzrunb run`) and
//! when compiled to a native executable (`kzrunb build`): the same output, the same error
//! messages, the same exit code.
//!
//! These tests need a C compiler. Without one they are skipped, unless the environment
//! variable `KZA_REQUIRE_CC` is set (CI sets it, so the tests cannot pass silently there).

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Exit code of `kzrunb build` when no C compiler is installed.
const NO_C_COMPILER: i32 = 3;

#[derive(Debug, PartialEq)]
struct Outcome {
    stdout: String,
    stderr: String,
    code: Option<i32>,
}

fn outcome(command: &mut Command) -> Outcome {
    let output = command
        .env("NO_COLOR", "1")
        .output()
        .expect("start process");
    Outcome {
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        code: output.status.code(),
    }
}

fn kzrunb() -> Command {
    Command::new(env!("CARGO_BIN_EXE_kzrunb"))
}

fn work_dir() -> PathBuf {
    let dir = env::temp_dir().join("kza-native-tests");
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Compiles `source_path`. `None` when no C compiler is installed.
fn build(source_path: &Path, name: &str) -> Option<PathBuf> {
    let exe = work_dir().join(if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    });
    let result = outcome(kzrunb().arg("build").arg(source_path).arg("-o").arg(&exe));
    if result.code == Some(NO_C_COMPILER) {
        assert!(
            env::var_os("KZA_REQUIRE_CC").is_none(),
            "no C compiler found:\n{}",
            result.stderr
        );
        eprintln!("skipped: no C compiler");
        return None;
    }
    assert_eq!(
        result.code,
        Some(0),
        "build failed:\n{}{}",
        result.stdout,
        result.stderr
    );
    Some(exe)
}

/// Runs the program at `path` both ways and compares the results.
fn same_behaviour_at(path: &Path, name: &str) {
    let interpreted = outcome(kzrunb().arg("run").arg(path));
    let Some(exe) = build(path, name) else {
        return;
    };
    let native = outcome(&mut Command::new(&exe));
    assert_eq!(
        native, interpreted,
        "{name}: native and interpreted runs differ"
    );
}

fn same_behaviour(name: &str, source: &str) {
    let path = work_dir().join(format!("{name}.kza"));
    fs::write(&path, source).unwrap();
    same_behaviour_at(&path, name);
}

#[test]
fn examples() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    for name in ["hello", "fibonacci"] {
        same_behaviour_at(&dir.join(format!("{name}.kza")), name);
    }
}

#[test]
fn arithmetic_and_number_formatting() {
    same_behaviour(
        "arithmetic",
        r#"
жаз(1 + 2 * 3, 7 / 2, 7 % 3, -7 / 2, -7 % 3, 7 / -2, 7 % -2);
жаз(2.5 * 2, 0.1 + 0.2, 1.0 / 3, 10.0 / 4, -0.0, 5.5 % 2, 2 * 1.5);
жаз(1.0 / 0, -1.0 / 0, 0.0 / 0);
жаз(1000000.0 * 1000000.0 * 1000000.0 * 1000.0, 1.0 / 1024 / 1024 / 1024 / 1024);
жаз(123456789.125, 0.000001, 100.0, 1.5 * 0 + 3.25);
жаз(9223372036854775807, -9223372036854775807 - 1);
жаз(3 > 2, 2.5 <= 2, 1 == 1.0, 2 != 2.0, 3 >= 3, -1 < -2);
"#,
    );
}

#[test]
fn text() {
    same_behaviour(
        "text",
        r#"
тұрақты есім = "Әлем";
жаз("Сәлем, " + есім + "!", "сан: " + 42, "бөлшек: " + 2.5, "ақиқат? " + ақиқат, "бос: " + бос);
жаз("" + 1 + 2, 1 + 2 + "");
айнымалы с = "а";
с += "б";
с += 1;
жаз(с, "қазақ" > "орыс", "abc" < "abd", "ab" < "abc", "" == "", "а" != "ә");
жаз("тырнақша \" және \\ белгілері\tтабуляция");
жаз();
"#,
    );
}

#[test]
fn control_flow() {
    same_behaviour(
        "control_flow",
        r#"
айнымалы i = 0;
айнымалы қосынды = 0;
әзірге ақиқат {
    i += 1;
    егер i % 2 == 0 { жалғастыр; }
    егер i > 9 { тоқта; }
    қосынды += i;
}
жаз(i, қосынды);
үшін j ішінде 0..3 {
    үшін k ішінде j..3 {
        егер k == 2 { жалғастыр; }
        жаз(j, k);
    }
}
үшін j ішінде 5..2 { жаз("болмайды"); }
функция белгі(хабар: мәтін): логикалық {
    жаз(хабар);
    қайтар ақиқат;
}
жаз(жалған және белгі("а"), ақиқат немесе белгі("б"), ақиқат және белгі("в"), жалған немесе белгі("г"));
жаз(емес жалған, !(1 > 2));
егер 1 > 2 { жаз("x"); } әйтпесе егер 2 > 1 { жаз("y"); } әйтпесе { жаз("z"); }
{
    айнымалы i = 100;
    жаз(i);
}
жаз(i);
"#,
    );
}

#[test]
fn functions_and_evaluation_order() {
    same_behaviour(
        "functions",
        r#"
айнымалы есептегіш = 0;
функция арттыр(): бүтін {
    есептегіш += 1;
    қайтар есептегіш;
}
жаз(есептегіш + арттыр(), арттыр() + есептегіш);
функция факториал(n: бүтін): бүтін {
    егер n <= 1 { қайтар 1; }
    қайтар n * факториал(n - 1);
}
жаз(факториал(20));
функция орта(а: бүтін, б: бөлшек): бөлшек {
    қайтар (а + б) / 2;
}
жаз(орта(1, 2));
функция ештеңе() {
    жаз("ештеңе");
    қайтар;
}
жаз(ештеңе());
функция сыртқы(): бүтін {
    функция көмекші(x: бүтін): бүтін { қайтар x * 2; }
    қайтар көмекші(21);
}
жаз(сыртқы());
айнымалы x: бөлшек = 1;
x += 1;
x *= 2.5;
x /= 2;
жаз(x);
айнымалы а = 5;
жаз(а + (а = 10), а);
функция кейін() { жаз(хабар); }
айнымалы хабар = "кейін жарияланған";
кейін();
функция шексіз(): бүтін {
    әзірге ақиқат { қайтар 7; }
}
жаз(шексіз());
"#,
    );
}

#[test]
fn runtime_errors() {
    let cases = [
        ("div_zero", "жаз(\"бастау\");\nжаз(1 / 0);"),
        ("rem_zero", "жаз(5 % 0);"),
        ("add_overflow", "жаз(9223372036854775807 + 1);"),
        ("mul_overflow", "айнымалы x = 9223372036854775807;\nx *= 2;"),
        (
            "neg_overflow",
            "айнымалы x = -9223372036854775807 - 1;\nжаз(-x);",
        ),
        (
            "div_overflow",
            "айнымалы x = -9223372036854775807 - 1;\nжаз(x / -1);",
        ),
        (
            "recursion",
            "функция f(n: бүтін): бүтін {\n    қайтар f(n + 1);\n}\nжаз(f(0));",
        ),
        (
            "global_read_too_early",
            "функция көрсет() { жаз(хабар); }\nкөрсет();\nайнымалы хабар = \"сәлем\";",
        ),
        (
            "global_write_too_early",
            "функция орнат() {\n\tхабар = \"x\";\n}\nорнат();\nайнымалы хабар = \"сәлем\";",
        ),
    ];
    for (name, source) in cases {
        same_behaviour(name, source);
    }
}

#[test]
fn unsupported_features_are_reported() {
    let path = work_dir().join("unsupported.kza");
    fs::write(&path, "айнымалы т = [1, 2];\nжаз(т);").unwrap();
    let result = outcome(kzrunb().arg("build").arg(&path));
    assert_eq!(result.code, Some(1));
    assert!(
        result.stderr.contains("Компиляция шектеуі"),
        "{}",
        result.stderr
    );
    assert!(result.stderr.contains("тізімдер"), "{}", result.stderr);
}

#[test]
fn emit_c_writes_the_c_program() {
    let dir = work_dir();
    let source = dir.join("emit.kza");
    let c_file = dir.join("emit.c");
    fs::write(&source, "жаз(\"сәлем\");").unwrap();
    let result = outcome(
        kzrunb()
            .arg("build")
            .arg(&source)
            .args(["--emit", "c", "-o"])
            .arg(&c_file),
    );
    assert_eq!(result.code, Some(0), "{}", result.stderr);
    let code = fs::read_to_string(&c_file).unwrap();
    assert!(code.contains("int main(void)"));
    // Kazakh text appears only in comments; strings are escaped.
    let outside_comments = code.lines().filter(|l| !l.trim_start().starts_with("/*"));
    assert!(outside_comments
        .clone()
        .all(|l| l.is_ascii() || l.contains("/*")));
}
