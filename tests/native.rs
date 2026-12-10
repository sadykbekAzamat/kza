//! Differential tests: a program must behave the same when interpreted (`kzrunb run`) and
//! when compiled to a native executable (`kzrunb build`): the same output, the same error
//! messages, the same exit code.
//!
//! Native programs run with `KZA_GC_STRESS=1`, which makes the garbage collector run before
//! every allocation: a block freed while still in use shows up as a wrong result.
//!
//! These tests need a C compiler. Without one they are skipped, unless the environment
//! variable `KZA_REQUIRE_CC` is set (CI sets it, so the tests cannot pass silently there).

use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Exit code of `kzrunb build` when no C compiler is installed.
const NO_C_COMPILER: i32 = 3;

#[derive(Debug, PartialEq)]
struct Outcome {
    stdout: String,
    stderr: String,
    code: Option<i32>,
}

fn outcome(command: &mut Command) -> Outcome {
    outcome_with_input(command, "")
}

/// Runs `command` with `input` as its standard input.
fn outcome_with_input(command: &mut Command, input: &str) -> Outcome {
    let mut child = command
        .env("NO_COLOR", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start process");
    // A program that does not read its input may end before it is all written: that is how
    // it behaves, not a failure (a broken pipe, sometimes, on a fast machine).
    if let Err(error) = child.stdin.take().unwrap().write_all(input.as_bytes()) {
        assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe, "{error}");
    }
    let output = child.wait_with_output().expect("wait for process");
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

/// Runs a native program, collecting garbage before every allocation.
fn native(exe: &Path) -> Command {
    let mut command = Command::new(exe);
    command.env("KZA_GC_STRESS", "1");
    command
}

/// Runs the program at `path` both ways and compares the results.
fn same_behaviour_at(path: &Path, name: &str, input: &str) {
    same_behaviour_in(path, name, input, &[]);
}

/// Like `same_behaviour_at`, with these environment variables for both runs.
fn same_behaviour_in(path: &Path, name: &str, input: &str, env: &[(&str, &str)]) {
    let interpreted = outcome_with_input(
        kzrunb().arg("run").arg(path).envs(env.iter().copied()),
        input,
    );
    let Some(exe) = build(path, name) else {
        return;
    };
    let native = outcome_with_input(native(&exe).envs(env.iter().copied()), input);
    assert_eq!(
        native, interpreted,
        "{name}: native and interpreted runs differ"
    );
}

fn same_behaviour(name: &str, source: &str) {
    same_behaviour_with_input(name, source, "");
}

fn same_behaviour_with_input(name: &str, source: &str, input: &str) {
    let path = work_dir().join(format!("{name}.kza"));
    fs::write(&path, source).unwrap();
    same_behaviour_at(&path, name, input);
}

/// The `.kza` files in a directory of this repository, by name.
fn programs_in(dir: &str) -> Vec<(String, PathBuf)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(dir);
    let mut programs: Vec<(String, PathBuf)> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "kza"))
        .map(|p| (p.file_stem().unwrap().to_string_lossy().into_owned(), p))
        .collect();
    programs.sort();
    programs
}

/// A script with no events: a program that draws gets an invisible window that closes after
/// the first frame, instead of a real one that waits for the user.
fn no_window() -> String {
    let path = work_dir().join("no-window.txt");
    fs::write(&path, "").unwrap();
    path.to_str().unwrap().to_string()
}

/// A data folder for the examples' own files (`деректер_бумасы`): not the user's.
fn test_data() -> String {
    work_dir().join("data").to_str().unwrap().to_string()
}

/// A curl that is not there: programs that go to the internet get their clear error instead
/// (tests never use the internet; tests/net.rs has a server of its own).
fn no_curl() -> String {
    work_dir()
        .join("no-such-curl")
        .to_str()
        .unwrap()
        .to_string()
}

#[test]
fn examples() {
    let programs = programs_in("examples");
    assert!(programs.len() >= 10);
    let (no_window, no_curl, data) = (no_window(), no_curl(), test_data());
    for (name, path) in programs {
        let env = [
            ("KZA_UI_HEADLESS", no_window.as_str()),
            ("KZA_CURL", no_curl.as_str()),
            ("KZA_DATA_HOME", data.as_str()),
        ];
        same_behaviour_in(&path, &name, "", &env);
    }
}

/// The tutorial's examples, with input for the lessons that read some.
/// A program that never reads its input ends while the test still writes it — always so with
/// more than a pipe holds: the broken pipe is not a failure (CI, Ubuntu, 10 December 2026).
#[test]
fn input_a_program_does_not_read() {
    same_behaviour_with_input("unread_input", "жаз(\"бітті\");\n", &"х\n".repeat(300_000));
}

#[test]
fn tutorial_examples() {
    let programs = programs_in("docs/oqulyq/examples");
    assert!(programs.len() >= 18);
    let (no_window, no_curl, data) = (no_window(), no_curl(), test_data());
    for (name, path) in programs {
        let exe_name = format!("oqulyq-{name}");
        same_behaviour_in(
            &path,
            &exe_name,
            "Айгерім\n14\n",
            &[
                ("KZA_SEED", "7"),
                ("KZA_UI_HEADLESS", &no_window),
                ("KZA_CURL", &no_curl),
                ("KZA_DATA_HOME", &data),
            ],
        );
    }
}

/// The examples and lessons that draw, driven by scripts: the same output and frames both
/// ways, and what the user did arrives.
#[test]
fn drawing_examples_behave_the_same_without_a_window() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = work_dir().join("drawing-examples");
    fs::create_dir_all(&dir).unwrap();
    for (file, script, expected) in [
        (
            "examples/suret.kza",
            "# қызыл түс, бір із, қалыңырақ екінші із, болдырмау\n\
             2 тінтуір 70 28\n2 басу\n3 жіберу\n\
             4 тінтуір 100 200\n4 басу\n5 тінтуір 150 220\n6 тінтуір 300 260\n7 жіберу\n\
             8 айналдыру 10\n9 тінтуір 400 300\n9 басу\n10 тінтуір 500 400\n11 жіберу\n\
             12 перне z\n",
            "Іздер саны: 1\n",
        ),
        (
            "examples/zhylan.kza",
            "# жоғары, оңға — жемді жейді; қабырғаға соғылады; қайта бастау\n\
             2 перне жоғары\n18 перне оң\n300 перне бос орын\n302 перне төмен\n310 перне оң\n",
            "Ұпай: 0 рекорд: 1\n",
        ),
        (
            "docs/oqulyq/examples/15-tereze.kza",
            "300 тінтуір 0 0\n",
            "Доп 4 рет соқтықты\n",
        ),
        (
            "docs/oqulyq/examples/16-oqigalar.kza",
            "2 перне_басу оң\n12 перне_жіберу оң\n13 перне_басу төмен\n18 перне_жіберу төмен\n\
             20 тінтуір 100 100\n20 басу\n21 жіберу\n22 тінтуір 400 300\n22 басу\n23 жіберу\n\
             24 мәтін Сәлем!\n25 перне өшіру\n",
            "Нүктелер: 2 жазу: Сәлем\n",
        ),
        (
            "docs/oqulyq/examples/17-qosymsha.kza",
            "# өріс, Enter; тағы біреуі «Қосу» батырмасымен; «Сүт» таңдап, өшіру\n\
             2 тінтуір 100 78\n2 басу\n3 жіберу\n4 мәтін Қант\n5 перне енгізу\n\
             6 мәтін Ет\n7 тінтуір 310 78\n7 басу\n8 жіберу\n\
             9 тінтуір 60 157\n9 басу\n10 жіберу\n11 тінтуір 300 405\n11 басу\n12 жіберу\n",
            "Нан, Алма, Қант, Ет\n",
        ),
        (
            "docs/oqulyq/examples/21-terezeler.kza",
            "# палитрадан «көк»; «Баптаулар...» — модаль терезе: мәтін, жүгірткі, «Сақтау»\n\
             2 @2 тінтуір 80 130\n2 @2 басу\n3 @2 жіберу\n\
             4 тінтуір 185 92\n4 басу\n5 жіберу\n\
             7 @3 тінтуір 150 35\n7 @3 басу\n8 @3 жіберу\n9 @3 перне өшіру\n10 @3 мәтін , әлем!\n\
             11 @3 тінтуір 270 75\n11 @3 басу\n12 @3 жіберу\n\
             13 @3 тінтуір 58 119\n13 @3 басу\n14 @3 жіберу\n16 жабу\n",
            "Палитра жабылды\nСоңғы сәлем: Сәлем, әлем! 48.0\n",
        ),
        (
            "examples/forma.kza",
            "# аты, ауыстырғыш (оң), қала (тізімнен), мәтін алаңы (Enter, Shift+сол, мәзірден бәрін\n\
             # белгілеу), қараңғы тақырып, кеңес, «Жіберу» → «Иә», Анықтама, Файл → Шығу → Esc, қайта → Иә\n\
             2 тінтуір 200 150\n\
             2 басу\n\
             3 жіберу\n\
             4 мәтін Айгүл Сәрсен\n\
             5 перне tab\n\
             6 перне оң\n\
             7 тінтуір 260 296\n\
             7 басу\n\
             8 жіберу\n\
             9 тінтуір 200 424\n\
             9 басу\n\
             10 жіберу\n\
             11 тінтуір 260 420\n\
             11 басу\n\
             12 жіберу\n\
             13 мәтін Сәлем\n\
             14 перне енгізу\n\
             15 мәтін KZA тілі\n\
             16 перне_басу shift\n\
             16 перне сол\n\
             17 перне сол\n\
             18 перне сол\n\
             19 перне_жіберу shift\n\
             20 мәтін ІЛІ\n\
             21 тінтуір 260 420\n\
             21 оң_басу\n\
             22 тінтуір 300 436\n\
             22 басу\n\
             23 жіберу\n\
             24 мәтін Жаңа мәтін\n\
             25 тінтуір 170 65\n\
             25 басу\n\
             26 жіберу\n\
             27 тінтуір 100 145\n\
             27 басу\n\
             28 жіберу\n\
             29 тінтуір 65 65\n\
             29 басу\n\
             30 жіберу\n\
             31 тінтуір 260 565\n\
             70 басу\n\
             71 жіберу\n\
             73 перне енгізу\n\
             75 тінтуір 113 17\n\
             75 басу\n\
             76 жіберу\n\
             77 тінтуір 150 50\n\
             77 басу\n\
             78 жіберу\n\
             80 перне шығу\n\
             82 тінтуір 38 17\n\
             82 басу\n\
             83 жіберу\n\
             84 тінтуір 60 92\n\
             84 басу\n\
             85 жіберу\n\
             87 перне шығу\n\
             89 тінтуір 38 17\n\
             89 басу\n\
             90 жіберу\n\
             91 перне төмен\n\
             92 перне жоғары\n\
             93 перне енгізу\n\
             95 перне енгізу\n\
             100 жабу\n",
            "Жіберілді: Айгүл Сәрсен 1 3 Жаңа мәтін\nСау болыңыз!\n",
        ),
        (
            // The system's answers come from KZA_SYSTEM below: the same frames everywhere.
            "examples/zhuie.kza",
            "3 жабу\n",
            "Жүйе туралы: терезе жабылды\n",
        ),
    ] {
        let path = root.join(file);
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let script_path = dir.join(format!("{name}.txt"));
        fs::write(&script_path, script).unwrap();
        let script_path = script_path.to_str().unwrap();
        let data = test_data();
        let fakes = dir.join("system.txt");
        fs::write(
            &fakes,
            "батарея_деңгейі = 18\nқуатқа_қосулы_ма = жалған\nжелі_бар_ма = жалған\nжүйе_нұсқасы = Ubuntu 24.04.1 LTS\nжүйе_тілі = kk-KZ\nкомпьютер_аты = сынақ\nпайдаланушы_аты = \nэкран_ені = 1920\nэкран_биіктігі = 1080\nпроцессор_саны = 4\nжад_көлемі = 900\nбос_орын = -1\n",
        )
        .unwrap();
        let env = [
            ("KZA_UI_HEADLESS", script_path),
            ("KZA_UI_TRACE", "1"),
            ("KZA_SEED", "7"),
            ("KZA_DATA_HOME", data.as_str()),
            ("KZA_SYSTEM", fakes.to_str().unwrap()),
        ];
        same_behaviour_in(&path, &format!("drawing-{name}"), "", &env);
        let out = outcome(kzrunb().arg("run").arg(&path).envs(env));
        assert_eq!(out.code, Some(0), "{}", out.stderr);
        assert_eq!(out.stdout, expected, "{file}");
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
жаз(бөлшекке(11303666728315620) / 7.0, -1614809532616517.25, 562951127790347.25, 999999999999999.75);
үшін і ішінде 0..24 {
    тұрақты х = бөлшекке(1125899906842624 + і * 104729) + бөлшекке(і % 4) / 4.0;
    жаз(х, -х, х / 2.0, х * 2.0);
}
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
fn lists() {
    same_behaviour(
        "lists",
        r#"
айнымалы т = [3, 1, 2];
т.қосу(5);
т[0] = 10;
т[1] += 4;
жаз(т, т.ұзындық(), ұзындық(т), т[3]);
жаз(т + [7], т == [10, 5, 2, 5], т != т, [1.5, 2.0] == [1.5, 2.0]);
айнымалы сөздер: тізім<мәтін> = [];
сөздер.қосу("сәлем");
сөздер.қосу("тырнақша \" және \\ мен \n жол\tтаб \0");
жаз(сөздер, сөздер[0]);
айнымалы кесте: тізім<тізім<бүтін>> = [[1, 2], []];
кесте[1].қосу(3);
жаз(кесте, кесте[0][1], кесте == [[1, 2], [3]]);
жаз([ақиқат, жалған], [0.1 + 0.2], 0..5, [[[["терең"]]]]);
тұрақты nan = [0.0 / 0];
жаз(nan == nan, [0.0 / 0] == [0.0 / 0]);
айнымалы өсетін = [1, 2];
үшін x ішінде өсетін {
    өсетін.қосу(x * 10);
}
жаз(өсетін);
функция қосынды(сандар: тізім<бүтін>): бүтін {
    айнымалы s = 0;
    үшін сан ішінде сандар { s += сан; }
    қайтар s;
}
жаз(қосынды(0..101), қосынды([]));
функция бос_тізім(): тізім<мәтін> { қайтар []; }
жаз(бос_тізім(), ұзындық(бос_тізім()));
"#,
    );
}

#[test]
fn text_by_character() {
    same_behaviour(
        "characters",
        r#"
тұрақты сөз = "Қазақстан";
жаз(ұзындық(сөз), сөз.ұзындық(), сөз[0], сөз[8], "abc"[1]);
үшін әріп ішінде "Сәлем!" {
    егер әріп == "л" { жалғастыр; }
    жаз(әріп);
}
айнымалы кері = "";
үшін ә ішінде сөз { кері = ә + кері; }
жаз(кері, ұзындық(""));
"#,
    );
}

#[test]
fn conversions_and_type_names() {
    same_behaviour(
        "conversions",
        r#"
жаз(бүтінге("42"), бүтінге("  -7 "), бүтінге("+5"), бүтінге(3.99), бүтінге(-3.99), бүтінге(ақиқат), бүтінге(5));
жаз(бөлшекке("2.5"), бөлшекке("1e3"), бөлшекке(".5"), бөлшекке("5."), бөлшекке(" -0.25 "), бөлшекке(3));
жаз(бөлшекке("inf"), бөлшекке("-Infinity"), бөлшекке("NaN"), бөлшекке("1e400"));
жаз(мәтінге(12) + мәтінге(2.5) + мәтінге(ақиқат) + мәтінге([1, 2]) + мәтінге(бос));
жаз(бүтінге("-9223372036854775808"), бүтінге("9223372036854775807"));
жаз(түрі(1), түрі(1.5), түрі("а"), түрі(ақиқат), түрі(бос), түрі([1]), түрі(жаз));
"#,
    );
}

#[test]
fn reading_input() {
    same_behaviour_with_input(
        "input",
        r#"
айнымалы есім = оқы("Атыңыз: ");
жаз("Сәлем, " + есім + "!");
тұрақты жас = бүтінге(оқы());
жаз("Келесі жылы:", жас + 1);
жаз("[" + оқы() + "]", "[" + оқы() + "]");
"#,
        "Айгүл\r\n  17 \n",
    );
}

#[test]
fn list_and_conversion_errors() {
    let cases = [
        ("index_read", "айнымалы т = [1, 2];\nжаз(т[2]);"),
        ("index_negative", "жаз([1][-1]);"),
        ("index_write", "айнымалы т = [1];\nт[5] = 2;"),
        (
            "index_write_order",
            "айнымалы т = [1];\nт[7] += бүтінге(\"x\");",
        ),
        ("string_index", "жаз(\"сәлем\"[5]);"),
        ("range_too_large", "жаз(ұзындық(0..20000000));"),
        ("text_to_int", "жаз(бүтінге(\"12 3\"));"),
        (
            "text_to_int_overflow",
            "жаз(бүтінге(\"9223372036854775808\"));",
        ),
        ("float_to_int", "жаз(бүтінге(1.0 / 0));"),
        ("text_to_float", "жаз(бөлшекке(\"1e\"));"),
    ];
    for (name, source) in cases {
        same_behaviour(name, source);
    }
}

#[test]
fn classes() {
    same_behaviour(
        "classes",
        r#"
класс Нүкте {
    x: бүтін = 0;
    y: бүтін = 0;
    конструктор(x: бүтін, y: бүтін) {
        бұл.x = x;
        бұл.y = y;
    }
    қашықтық2(басқа: Нүкте): бүтін {
        тұрақты dx = бұл.x - басқа.x;
        тұрақты dy = бұл.y - басқа.y;
        қайтар dx * dx + dy * dy;
    }
    жылжыт(dx: бүтін, dy: бүтін): Нүкте {
        бұл.x += dx;
        бұл.y += dy;
        қайтар бұл;
    }
}
тұрақты а = жаңа Нүкте(1, 2);
тұрақты б = жаңа Нүкте(4, 6);
жаз(а.қашықтық2(б), а == б, а == а, а != бос, а);
а.жылжыт(1, 1).жылжыт(2, 2);
жаз(а.x, а.y);

класс Түйін {
    мән: бүтін;
    келесі: Түйін;
    конструктор(мән: бүтін, келесі: Түйін) {
        бұл.мән = мән;
        бұл.келесі = келесі;
    }
}
функция ұзындығы(т: Түйін): бүтін {
    егер т == бос { қайтар 0; }
    қайтар 1 + ұзындығы(т.келесі);
}
тұрақты тізбек = жаңа Түйін(1, жаңа Түйін(2, жаңа Түйін(3, бос)));
жаз(ұзындығы(тізбек), тізбек.келесі.мән, тізбек.келесі.келесі.келесі);

класс Есеп {
    атау: мәтін = "есеп-" + бүтінге("7");
    жазбалар: тізім<мәтін> = [];
    саны: бүтін = ұзындық(бұл.атау);
    бос_класс: Есеп;
}
тұрақты е = жаңа Есеп();
е.жазбалар.қосу("бір");
жаз(е.атау, е.саны, е.жазбалар, е.бос_класс, түрі(е), түрі(тізбек.келесі.келесі.келесі));

тұрақты нүктелер = [а, б, бос];
жаз(нүктелер, нүктелер == [а, б, бос], нүктелер == [б, а, бос], "мәтін: " + б);
айнымалы қосынды = 0;
үшін н ішінде [а, б] {
    қосынды += н.x;
}
жаз(қосынды);
"#,
    );
}

/// 0.10.1: `класс`, and `сынып`, the earlier word, in one program: a parent of one and a child
/// of the other, `түрі` and a class printed — the same both ways.
#[test]
fn both_words_for_a_class() {
    same_behaviour(
        "class_words",
        r#"
сынып Жануар {
    аты: мәтін;
    конструктор(аты: мәтін) { бұл.аты = аты; }
    дыбыс(): мәтін { қайтар "..."; }
}
класс Ит: Жануар {
    дыбыс(): мәтін { қайтар "Ау-ау"; }
}
тұрақты а: Жануар = жаңа Ит("Бөрік");
жаз(а.аты, а.дыбыс(), түрі(Ит), түрі(а), Жануар);
"#,
    );
}

#[test]
fn object_errors() {
    let cases = [
        (
            "null_field",
            "класс А { x: бүтін; }\nтұрақты а: А = бос;\nжаз(а.x);",
        ),
        (
            "null_method",
            "класс А { әдіс(n: бүтін) { } }\nфункция белгі(): бүтін {\n    жаз(\"аргумент\");\n    қайтар 1;\n}\nтұрақты а: А = бос;\nа.әдіс(белгі());",
        ),
        (
            "null_field_write",
            "класс А { x: бүтін; }\nтұрақты а: А = бос;\nа.x = 5;",
        ),
        (
            "null_field_update",
            "класс А { x: бүтін; }\nтұрақты а: А = бос;\nа.x += 1;",
        ),
        (
            "method_recursion",
            "класс А {\n    f(n: бүтін): бүтін { қайтар бұл.f(n + 1); }\n}\nжаз(жаңа А().f(0));",
        ),
    ];
    for (name, source) in cases {
        same_behaviour(name, source);
    }
}

#[test]
fn closures() {
    same_behaviour(
        "closures",
        r#"
функция санауыш(): функция(): бүтін {
    айнымалы саны = 0;
    функция келесі(): бүтін {
        саны += 1;
        қайтар саны;
    }
    қайтар келесі;
}
тұрақты а = санауыш();
тұрақты б = санауыш();
жаз(а(), а(), б(), а(), а == б, а == а);

айнымалы функциялар: тізім<функция(): бүтін> = [];
үшін i ішінде 0..3 {
    тұрақты квадрат = i * i;
    функция көрсет(): бүтін { қайтар квадрат + i; }
    функциялар.қосу(көрсет);
}
үшін ф ішінде функциялар { жаз(ф()); }
жаз(функциялар[0] == функциялар[1], функциялар);

функция сыртқы(): бүтін {
    айнымалы x = 1;
    функция орта(): бүтін {
        функция ішкі(): бүтін {
            x *= 10;
            қайтар x;
        }
        қайтар ішкі() + 1;
    }
    тұрақты нәтиже = орта();
    қайтар нәтиже + x;
}
жаз(сыртқы());

функция сынақ(қадам: бүтін) {
    класс Қадам {
        мән: бүтін = қадам;
        келесі(): бүтін {
            бұл.мән += қадам;
            қайтар бұл.мән;
        }
    }
    тұрақты қ = жаңа Қадам();
    жаз(қ.келесі(), қ.келесі());
}
сынақ(5);
сынақ(7);

класс Тізімші {
    элементтер: тізім<бүтін> = [];
    барлығына(ф: функция(бүтін)) {
        үшін э ішінде бұл.элементтер { ф(э); }
    }
    қосынды(): бүтін {
        айнымалы s = 0;
        функция қос(x: бүтін) { s += x + ұзындық(бұл.элементтер); }
        бұл.барлығына(қос);
        қайтар s;
    }
}
тұрақты т = жаңа Тізімші();
т.элементтер.қосу(3);
т.элементтер.қосу(4);
жаз(т.қосынды());

функция факториал(n: бүтін): бүтін {
    тұрақты өзі = факториал;
    егер n <= 1 { қайтар 1; }
    қайтар n * өзі(n - 1);
}
жаз(факториал(10));
"#,
    );
}

#[test]
fn function_values() {
    same_behaviour(
        "function_values",
        r#"
класс Санауыш {
    саны: бүтін = 0;
    өңдеуші: функция(бүтін): бүтін;
    арттыр(): бүтін {
        бұл.саны += 1;
        қайтар бұл.саны;
    }
}
тұрақты с = жаңа Санауыш();
тұрақты ф = с.арттыр;
ф();
ф();
жаз(с.саны, ф == с.арттыр, ф == жаңа Санауыш().арттыр, ф, түрі(ф));
функция екі_есе(x: бүтін): бүтін { қайтар x * 2; }
с.өңдеуші = екі_есе;
жаз(с.өңдеуші(21), с.өңдеуші == екі_есе);
айнымалы бос_ф: функция() = бос;
жаз(бос_ф, бос_ф == бос, түрі(бос_ф));
тұрақты ж = жаз;
ж("жаз арқылы");
жаз(ж, түрі(ж), ж == жаз, [жаз, жаз]);
класс Бос { }
жаз(Бос, түрі(Бос), "мәтін: " + екі_есе);
"#,
    );
}

#[test]
fn closure_errors() {
    let cases = [
        ("call_null", "айнымалы ф: функция() = бос;\nф();"),
        (
            "closure_reads_too_early",
            "функция сыртқы() {\n    функция ерте() { жаз(кейін); }\n    ерте();\n    айнымалы кейін = 1;\n}\nсыртқы();",
        ),
        (
            "closure_writes_too_early",
            "функция сыртқы() {\n    функция ерте() { кейін = 2; }\n    ерте();\n    айнымалы кейін = 1;\n}\nсыртқы();",
        ),
        (
            "method_of_null",
            "класс А { ә() { } }\nтұрақты а: А = бос;\nтұрақты ф = а.ә;",
        ),
        (
            "field_function_null",
            "класс А { ф: функция(); }\nжаңа А().ф();",
        ),
        (
            "recursion_through_value",
            "функция f(n: бүтін): бүтін {\n    тұрақты g = f;\n    қайтар g(n + 1);\n}\nжаз(f(0));",
        ),
    ];
    for (name, source) in cases {
        same_behaviour(name, source);
    }
}

#[test]
fn standard_library() {
    let path = work_dir().join("stdlib.kza");
    let source = r#"
жаз(бүтін_бе(" 42 "), бүтін_бе("4.2"), бүтін_бе("99999999999999999999"), бөлшек_пе("4.2"));
жаз(бөлшек_пе("inf"), бөлшек_пе("-NaN"), бөлшек_пе("1e5"), бөлшек_пе("1e"), бөлшек_пе(""));
жаз(түбір(16), түбір(2), түбір(-1), дәреже(2, 10), дәреже(2, 0.5), дәреже(2.0, 3));
жаз(дәреже(-1, 99999999999), дәреже(0, 0), дәреже(-2, 63), дәреже(1.5, -2));
жаз(модуль(-5), модуль(-2.5), модуль(-0.0), ең_кіші(3, 7), ең_үлкен(3, 7));
жаз(ең_кіші(1, 2.5), ең_үлкен(2.5, 1), ең_кіші(0.0 / 0, 1.0), ең_үлкен(1.0, 0.0 / 0));
жаз(дөңгелекте(2.5), дөңгелекте(-2.5), дөңгелекте(2.4), дөңгелекте(7), дөңгелекте(-0.4));
айнымалы зар: тізім<бүтін> = [];
үшін i ішінде 0..20 { зар.қосу(кездейсоқ(1, 6)); }
жаз(зар, кездейсоқ(-9223372036854775807 - 1, 9223372036854775807), кездейсоқ(5, 5));

тұрақты м = "  Сәлем, Әлем! Қазақстан  ";
жаз(м.тазала(), м.бас_әріп(), м.кіші_әріп());
жаз("а,б,,в".бөл(","), "бір  екі\tүш ".бөл(), "әбв".бөл(""), "".бөл(","), "".бөл(""), "ааа".бөл("аа"));
жаз("ааа".ауыстыр("а", "бб"), "сәлем".ауыстыр("", "x"), "ааа".ауыстыр("аа", "б"));
жаз("сәлем".бар_ма("лем"), "сәлем".бар_ма(""), "сәлем".басталады("сә"), "сәлем".аяқталады("ем"));
жаз("сәлем".басталады("сәлемдер"), "".аяқталады(""));
жаз("сәлем".кесінді(1, 3), "сәлем".кесінді(5, 5), "сәлем".орны("лем"), "сәлем".орны("x"), "".орны(""));

айнымалы т = [5, 3, 9, 1];
т.сұрыпта();
жаз(т);
т.кері();
жаз(т, т.кесінді(1, 3), т.кесінді(0, 0), т.бар_ма(3), т.орны(1), т.орны(42));
т.кірістір(0, 100);
т.кірістір(5, 200);
жаз(т, т.жой(1), т);
айнымалы б = [2.5, -0.0, 0.0, -1.0 / 0, 0.0 / 0, 1.0, -7.25, -(0.0 / 0)];
б.сұрыпта();
жаз(б, б.бар_ма(0.0 / 0), б.орны(-0.0));
айнымалы сөздер = ["алма", "Алма", "әже", "бала", ""];
сөздер.сұрыпта();
жаз(сөздер, сөздер.біріктір(", "), сөздер.кесінді(1, 3).біріктір(""));
айнымалы бос_тізім: тізім<мәтін> = [];
бос_тізім.сұрыпта();
бос_тізім.кері();
жаз(бос_тізім.біріктір("-"), бос_тізім.бар_ма("а"));
айнымалы кесте = [[1], [2, 3]];
жаз(кесте.бар_ма([2, 3]), кесте.орны([1]), кесте.жой(0), кесте);
тұрақты ф = түбір;
жаз(ф(9.0), ф, түрі(ф));
"#;
    fs::write(&path, source).unwrap();
    same_behaviour_in(&path, "stdlib", "", &[("KZA_SEED", "2026")]);
}

/// `бас_әріп` and `кіші_әріп` follow one table in Rust and in C: every character up to
/// U+0600 goes through both.
#[test]
fn letter_case_of_every_alphabet() {
    let text: String = (0x20u32..0x600)
        .filter_map(char::from_u32)
        .filter(|c| !c.is_control() && *c != '"' && *c != '\\')
        .collect();
    let source = format!(
        "тұрақты м = \"{text}\";\nжаз(м.бас_әріп());\nжаз(м.кіші_әріп());\nжаз(м.бас_әріп().кіші_әріп() == м.кіші_әріп());"
    );
    same_behaviour("letter_case", &source);
}

#[test]
fn library_errors() {
    let dir = work_dir().join("library-errors");
    fs::create_dir_all(&dir).unwrap();
    let not_utf8 = dir.join("not-utf8.txt");
    fs::write(&not_utf8, [b'a', 0xff, 0xfe]).unwrap();
    let slashes = |p: &Path| p.display().to_string().replace('\\', "/");
    let (dir, not_utf8) = (slashes(&dir), slashes(&not_utf8));
    let cases = [
        ("random_range", "кездейсоқ(5, 1);".to_string()),
        ("pow_negative", "жаз(дәреже(2, -1));".to_string()),
        ("pow_overflow", "жаз(дәреже(10, 19));".to_string()),
        (
            "abs_overflow",
            "жаз(модуль(-9223372036854775807 - 1));".to_string(),
        ),
        ("round_nan", "жаз(дөңгелекте(0.0 / 0));".to_string()),
        (
            "round_huge",
            "жаз(дөңгелекте(1e300 * 10.0));".replace("1e300 * 10.0", "1000000000000000000000.0"),
        ),
        ("str_slice", "жаз(\"сәлем\".кесінді(2, 9));".to_string()),
        (
            "str_slice_back",
            "жаз(\"сәлем\".кесінді(3, 1));".to_string(),
        ),
        ("list_slice", "жаз([1, 2].кесінді(-1, 1));".to_string()),
        (
            "list_remove",
            "айнымалы т = [1, 2];\nжаз(т.жой(2));".to_string(),
        ),
        (
            "list_insert",
            "айнымалы т = [1, 2];\nт.кірістір(3, 0);".to_string(),
        ),
        ("read_missing", format!("жаз(файл_оқы(\"{dir}/жоқ.txt\"));")),
        ("read_not_utf8", format!("жаз(файл_оқы(\"{not_utf8}\"));")),
        ("read_directory", format!("жаз(файл_оқы(\"{dir}\"));")),
        ("write_directory", format!("файл_жаз(\"{dir}\", \"x\");")),
    ];
    for (name, source) in cases {
        same_behaviour(name, &source);
    }
}

#[test]
fn files_and_time() {
    let file = work_dir().join("файл-тест.txt");
    let file = file.display().to_string().replace('\\', "/");
    let source = format!(
        r#"
жаз(файл_бар_ма("{file}.жоқ"));
файл_жаз("{file}", "бірінші жол\n");
файл_қос("{file}", "екінші жол\n");
жаз(файл_бар_ма("{file}"), файл_бар_ма(""), файл_оқы("{file}").бөл("\n"));
файл_жаз("{file}", "");
жаз(ұзындық(файл_оқы("{file}")));
тұрақты басы = уақыт();
күт(20);
жаз(уақыт() - басы >= 20, басы > 1700000000000);
"#
    );
    same_behaviour("files_time", &source);
}

#[test]
fn dictionaries() {
    same_behaviour(
        "dictionaries",
        r#"
айнымалы бағалар = {"Айгерім": 5, "Арман": 4};
бағалар["Дәулет"] = 3;
бағалар["Арман"] += 1;
жаз(бағалар, ұзындық(бағалар), бағалар["Арман"], бағалар.бар_ма("Әсем"));
үшін аты ішінде бағалар {
    жаз(аты, "—", бағалар[аты]);
}
жаз(бағалар.кілттер(), бағалар.мәндер(), бағалар.алу("Әсем", 0));
жаз(бағалар.жой("Айгерім"), бағалар);
айнымалы с: сөздік<бүтін, тізім<мәтін>> = {};
с[1] = ["а"];
с[1].қосу("б");
жаз(с, с == {1: ["а", "б"]}, {1: 2, 3: 4} == {3: 4, 1: 2}, түрі(с));
жаз(бағалар["жоқ"]);
айнымалы бос_сөздік: сөздік<логикалық, бөлшек> = {};
бос_сөздік[жалған] = 0.5;
жаз(бос_сөздік, {1: {2: "екі"}}, [{1: 1}] == [{1: 1}], бос_сөздік.алу(ақиқат, -1.0));
айнымалы үлкен: сөздік<бүтін, бүтін> = {};
үшін i ішінде 0..2000 { үлкен[i * 7919 % 2003] = i; }
үшін i ішінде 0..1000 { үлкен.жой(i * 3 % 2003); }
айнымалы қосынды = 0;
үшін к ішінде үлкен { қосынды += к * үлкен[к]; }
жаз(ұзындық(үлкен), қосынды, үлкен.кілттер()[0], үлкен.мәндер()[5]);
класс Қойма { заттар: сөздік<мәтін, бүтін>; }
тұрақты қ = жаңа Қойма();
қ.заттар["алма"] = 3;
жаз(қ.заттар, түрі(қ.заттар));
"#,
    );
    let cases = [
        ("dict_missing", "айнымалы с = {\"а\": 1};\nжаз(с[\"б\"]);"),
        ("dict_missing_int", "айнымалы с = {1: 1};\nс[2] += 1;"),
        (
            "dict_remove_missing",
            "айнымалы с = {ақиқат: 1};\nжаз(с.жой(жалған));",
        ),
    ];
    for (name, source) in cases {
        same_behaviour(name, source);
    }
}

#[test]
fn catching_errors() {
    same_behaviour(
        "catching",
        r#"
функция бөл(а: бүтін, б: бүтін): бүтін {
    егер б == 0 {
        лақтыр "нөлге бөлуге болмайды: " + а + " / 0";
    }
    қайтар а / б;
}

байқа {
    жаз(бөл(10, 2));
    жаз(бөл(1, 0));
    жаз("бұл жол шықпайды");
} ұста (қате) {
    жаз("Ұсталды:", қате);
}

айнымалы санауыш = 0;
байқа {
    санауыш = 5;
    жаз([1, 2][7]);
} ұста (қ) {
    жаз("Ұсталды:", қ, "| санауыш:", санауыш);
}

функция терең(n: бүтін): бүтін {
    қайтар терең(n + 1) + 1;
}
байқа {
    терең(0);
} ұста (қ) {
    жаз("Рекурсия:", қ);
}
жаз("Тағы шақыруға болады:", бөл(9, 3));

функция табу(т: тізім<бүтін>, і: бүтін): бүтін {
    байқа {
        қайтар т[і];
    } ұста {
        қайтар -1;
    }
}
жаз(табу([5, 6], 1), табу([5, 6], 9));

үшін i ішінде 0..6 {
    байқа {
        егер i == 1 { жалғастыр; }
        егер i == 4 { тоқта; }
        егер i % 2 == 0 { лақтыр "жұп: " + i; }
        жаз("тақ", i);
    } ұста (қ) {
        жаз(қ);
    }
}

байқа {
    байқа {
        лақтыр "ішкі";
    } ұста (қ) {
        жаз("ішкі ұстады:", қ);
        лақтыр "сыртқа: " + қ;
    }
} ұста (қ) {
    жаз("сыртқы ұстады:", қ);
}
айнымалы с = {"а": 1};
байқа { жаз(с["б"]); } ұста (қ) { жаз(қ); }
байқа { бүтінге("он"); } ұста (қ) { жаз(қ); }
лақтыр "соңғы қате";
"#,
    );
}

/// A program of several files: the native program shows an error in the file it is in.
#[test]
fn programs_of_several_files() {
    let dir = work_dir().join("modules");
    fs::create_dir_all(dir.join("lib")).unwrap();
    fs::write(
        dir.join("lib/util.kza"),
        "тұрақты ПИ = 3.0;\nфункция квадрат(x: бөлшек): бөлшек { қайтар x * x; }\n",
    )
    .unwrap();
    fs::write(
        dir.join("lib/geometry.kza"),
        "жүкте \"util.kza\";\nфункция аудан(р: бөлшек): бөлшек {\n    қайтар ПИ * квадрат(р);\n}\nфункция тексер(т: тізім<бүтін>): бүтін {\n    қайтар т[5];\n}\n",
    )
    .unwrap();
    let main = dir.join("main.kza");
    fs::write(
        &main,
        "жүкте \"lib/geometry.kza\";\nжүкте \"lib/util.kza\";\nжаз(аудан(2.0), квадрат(3.0));\nжаз(тексер([1, 2]));\n",
    )
    .unwrap();
    same_behaviour_at(&main, "modules_program", "");
}

/// Modules (0.9): two with a name in common, `жеке`, a module's class as a type, a parent
/// and with `жаңа`, a static method, a module's variable, `@json` as a module, and a
/// run-time error shown in the module's file — the same compiled.
#[test]
fn modules_behave_the_same_compiled() {
    let dir = work_dir().join("named-modules");
    fs::create_dir_all(dir.join("lib")).unwrap();
    fs::write(
        dir.join("lib/esep.kza"),
        "тұрақты ЕҢ_КӨП = 100;\nайнымалы шақырулар = 0;\nжеке функция тексер(х: бүтін): бүтін {\n    қайтар ең_кіші(х, ЕҢ_КӨП);\n}\nфункция қос(а: бүтін, б: бүтін): бүтін {\n    шақырулар = шақырулар + 1;\n    қайтар тексер(а + б);\n}\nкласс Санауыш {\n    сан: бүтін;\n    арттыр(): Санауыш {\n        бұл.сан = қос(бұл.сан, 1);\n        қайтар бұл;\n    }\n    ортақ жаса(бастау: бүтін): Санауыш {\n        тұрақты с = жаңа Санауыш();\n        с.сан = бастау;\n        қайтар с;\n    }\n}\nфункция бөл(а: бүтін, б: бүтін): бүтін {\n    қайтар а / б;\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("lib/matin.kza"),
        "функция қос(а: мәтін, б: мәтін): мәтін { қайтар а + \" \" + б; }\n",
    )
    .unwrap();
    let main = dir.join("main.kza");
    fs::write(
        &main,
        "жүкте \"lib/esep.kza\" ретінде есеп;\nжүкте \"lib/matin.kza\" ретінде мәтіндер;\nжүкте \"@json\" ретінде json;\nфункция қос(а: бүтін): бүтін { қайтар а * 2; }\nжаз(есеп.қос(2, 3), есеп.қос(90, 50), мәтіндер.қос(\"сәлем\", \"әлем\"), қос(21));\nтұрақты с: есеп.Санауыш = есеп.Санауыш.жаса(7);\nс.арттыр().арттыр();\nкласс Менікі: есеп.Санауыш { }\nжаз(с.сан, жаңа Менікі().арттыр().сан, есеп.шақырулар, түрі(с), с);\nжаз(json.json_жаз(json.json_талда(\"[1, {\\\"а\\\": true}]\")));\nжаз(есеп.бөл(1, 0));\n",
    )
    .unwrap();
    same_behaviour_at(&main, "named_modules", "");
    let out = outcome(kzrunb().arg("run").arg(&main));
    assert_eq!(
        out.stdout,
        "5 100 сәлем әлем 42\n9 1 5 есеп.Санауыш <есеп.Санауыш нысаны>\n[1,{\"а\":true}]\n"
    );
    assert!(out.stderr.contains("esep.kza:23:"), "{}", out.stderr);
}

/// Modules in modules (0.9): one loaded by two files under two names (one variable), a
/// class whose parent and interface come from another module, a closure over a module's
/// variable, a file loaded into a module with a `жеке` helper, the order modules run in; and
/// `@терезе` as a module, without a window — the same compiled.
#[test]
fn nested_modules_behave_the_same_compiled() {
    let dir = work_dir().join("nested-modules");
    fs::create_dir_all(dir.join("lib")).unwrap();
    for (name, text) in [
        (
            "lib/b.kza",
            "жаз(\"B жүктелді\");\nайнымалы санауыш = 0;\nинтерфейс Атты {\n    аты(): мәтін;\n}\nкласс Негіз: Атты {\n    аты(): мәтін { қайтар \"негіз\"; }\n    толық(): мәтін { қайтар \"[\" + бұл.аты() + \"]\"; }\n}\nфункция жасау(): функция(): бүтін {\n    қайтар функция(): бүтін {\n        санауыш = санауыш + 1;\n        қайтар санауыш;\n    };\n}\n",
        ),
        (
            "lib/a_helper.kza",
            "жеке функция ішкі(х: бүтін): бүтін { қайтар х * 100; }\nфункция көмек(х: бүтін): бүтін { қайтар ішкі(х) + 1; }\n",
        ),
        (
            "lib/a.kza",
            "жүкте \"b.kza\" ретінде б;\nжүкте \"a_helper.kza\";\nжаз(\"A жүктелді\");\nкласс Бала: б.Негіз {\n    аты(): мәтін { қайтар \"бала\"; }\n}\nфункция жаңасы(): б.Негіз { қайтар жаңа Бала(); }\nфункция атын_ал(х: б.Атты): мәтін { қайтар х.аты(); }\n",
        ),
        (
            "main.kza",
            "жүкте \"lib/a.kza\" ретінде а;\nжүкте \"lib/b.kza\" ретінде бб;\nжаз(\"main\");\nтұрақты н: бб.Негіз = а.жаңасы();\nжаз(н.толық(), а.атын_ал(н), түрі(н), а.көмек(2));\nтұрақты ф = бб.жасау();\nжаз(ф(), ф(), бб.санауыш);\nтұрақты тізбе: тізім<бб.Атты> = [н, жаңа бб.Негіз()];\nүшін т ішінде тізбе {\n    жаз(т.аты());\n}\n",
        ),
        (
            "window.kza",
            "жүкте \"@терезе\" ретінде т;\nтұрақты қ = жаңа т.Қосымша(\"Модуль\", 200, 100);\nтұрақты ө = жаңа т.Өріс(\"атыңыз\");\nө.өзгергенде = функция(м: мәтін) { жаз(\"өріс:\", м); };\nқ.қос(ө);\nқ.іске_қос();\nжаз(\"бітті\", түрі(ө));\n",
        ),
    ] {
        fs::write(dir.join(name), text).unwrap();
    }
    let main = dir.join("main.kza");
    same_behaviour_at(&main, "nested_modules", "");
    let out = outcome(kzrunb().arg("run").arg(&main));
    assert_eq!(
        out.stdout, "B жүктелді\nA жүктелді\nmain\n[бала] бала а.Бала 201\n1 2 2\nбала\nнегіз\n",
        "{}",
        out.stderr
    );
    let script = dir.join("script.txt");
    fs::write(
        &script,
        "2 тінтуір 100 34\n2 басу\n3 жіберу\n4 мәтін Сәлем\n",
    )
    .unwrap();
    let window = dir.join("window.kza");
    let env = [
        ("KZA_UI_HEADLESS", script.to_str().unwrap()),
        ("KZA_UI_TRACE", "1"),
    ];
    same_behaviour_in(&window, "module_window", "", &env);
    let out = outcome(kzrunb().arg("run").arg(&window).envs(env));
    assert_eq!(out.stdout, "өріс: Сәлем\nбітті т.Өріс\n", "{}", out.stderr);
}

/// The example project of several files (`examples/dukan`, 0.9): modules, a module that
/// loads another, `жеке` helpers, an error thrown in a module and caught in `main.kza`.
#[test]
fn shop_example_runs_the_same_compiled() {
    let main = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/dukan/main.kza");
    same_behaviour_at(&main, "dukan", "");
    let out = outcome(kzrunb().arg("run").arg(&main));
    assert_eq!(
        out.stdout,
        "--------- ЧЕК ---------\nНан x2 .......... 500\nСүт x1 .......... 480\nАлма x10 ....... 1200\nЖеңілдік ....... -218\nТөлеу .......... 1962\nТауар түрі: 3 · төлем: 1962 теңге\nҚате: тауардың бағасы мен саны теріс болмайды\n",
        "{}",
        out.stderr
    );
}

#[test]
fn inheritance_and_interfaces() {
    same_behaviour(
        "inheritance",
        r#"
интерфейс Дыбысты {
    дыбыс(): мәтін;
}

класс Жануар: Дыбысты {
    аты: мәтін;
    жеке жасы: бүтін = 1;
    конструктор(аты: мәтін) {
        бұл.аты = аты;
    }
    дыбыс(): мәтін {
        қайтар "...";
    }
    таныстыр(): мәтін {
        қайтар бұл.аты + " дейді: " + бұл.дыбыс();
    }
    үлкейт() {
        бұл.жасы += 1;
    }
    жас(): бүтін {
        қайтар бұл.жасы;
    }
    ортақ жаса(аты: мәтін): Жануар {
        қайтар жаңа Жануар(аты);
    }
}

класс Ит: Жануар {
    тұқым: мәтін = "дала";
    дыбыс(): мәтін {
        қайтар "Ау-ау";
    }
}

класс Күшік: Ит {
    конструктор(аты: мәтін) {
        негіз(аты + " (кіші)");
        бұл.тұқым = "тазы";
    }
    дыбыс(): мәтін {
        қайтар негіз.дыбыс() + "!";
    }
}

класс Мысық: Жануар {
    дыбыс(): мәтін {
        қайтар "Мяу";
    }
}

класс Робот: Дыбысты {
    дыбыс(): мәтін { қайтар "Бип"; }
}

тұрақты жануарлар = [жаңа Ит("Бобик"), жаңа Мысық("Мурка"), жаңа Күшік("Тобик"), Жануар.жаса("Бір нәрсе")];
үшін ж ішінде жануарлар {
    жаз(ж.таныстыр(), "|", түрі(ж), ж);
}
айнымалы дыбыстылар: тізім<Дыбысты> = [жаңа Робот(), жаңа Ит("Шарик")];
дыбыстылар.қосу(жаңа Күшік("Ақтөс"));
үшін д ішінде дыбыстылар {
    жаз(д.дыбыс(), түрі(д));
}
тұрақты к = жаңа Күшік("Барс");
к.үлкейт();
жаз(к.тұқым, к.аты, к.жас(), к == жануарлар[2], к.дыбыс, түрі(к.дыбыс));
тұрақты ф = к.дыбыс;
жаз(ф());
айнымалы ж: Жануар = к;
жаз(ж.дыбыс(), ж == к);
тұрақты жасау = Жануар.жаса;
жаз(жасау("Тақ").таныстыр());
"#,
    );
    let cases = [
        (
            "interface_null",
            "интерфейс И { f(): бүтін; }\nкласс А: И { f(): бүтін { қайтар 1; } }\nайнымалы и: И = бос;\nжаз(и.f());",
        ),
        (
            "parent_null_method_value",
            "класс А { f(): бүтін { қайтар 1; } }\nкласс Б: А { f(): бүтін { қайтар 2; } }\nайнымалы а: А = бос;\nтұрақты ф = а.f;",
        ),
        (
            "inherited_field_error",
            "класс А { т: тізім<бүтін>; }\nкласс Б: А { }\nжаз(жаңа Б().т[3]);",
        ),
    ];
    for (name, source) in cases {
        same_behaviour(name, source);
    }
}

/// Once two places where the runs differed: a field initializer that reads a later field
/// (it gets the default value), and rare characters in strings shown inside lists.
#[test]
fn field_defaults_and_quoted_strings() {
    // Characters that are hard to see are put in by name.
    let source = r#"
класс А {
    а: бүтін = бұл.б + 1;
    т: тізім<мәтін> = бұл.у;
    б: бүтін = 5;
    м: мәтін = бұл.н + "!";
    н: мәтін = "кейін";
    у: тізім<мәтін> = ["у"];
    с: сөздік<мәтін, бүтін> = {};
}
тұрақты а = жаңа А();
жаз(а.а, а.т, а.б, а.м, а.н, а.у);
класс Ата { x: бүтін = бұл.санау(); санау(): бүтін { қайтар 1; } }
класс Бала: Ата { сөздер: тізім<мәтін> = ["а"]; санау(): бүтін { қайтар ұзындық(бұл.сөздер) + 10; } }
жаз(жаңа Бала().x);
жаз(["тырнақ \" мен \\ ", "жаңа\nжол", "\t", "a"], ["комбинация: е́", "C1:{NEL}{APC}, ZWSP:{ZWSP}, BOM:{BOM}, бос:{BEL}"]);
"#
    .replace("{ZWSP}", "\u{200b}")
    .replace("{BOM}", "\u{feff}")
    .replace("{NEL}", "\u{85}")
    .replace("{APC}", "\u{9f}")
    .replace("{BEL}", "\u{7}");
    same_behaviour("field_defaults_quotes", &source);
}

/// How many iterations `garbage_is_collected` runs.
const GC_LOOPS: u64 = 2_000_000;

/// A long loop makes new strings, lists, objects and closures every iteration, while a chain
/// of objects grows on the side. Collected properly, the program allocates hundreds of
/// megabytes but its heap stays small, and the chain survives every collection intact.
#[test]
fn garbage_is_collected() {
    let path = work_dir().join("garbage.kza");
    let source = r#"
класс Жазба {
    аты: мәтін;
    сандар: тізім<бүтін>;
    конструктор(аты: мәтін, n: бүтін) {
        бұл.аты = аты;
        бұл.сандар = [n, n + 1];
    }
}
класс Түйін {
    мән: бүтін;
    келесі: Түйін;
    конструктор(мән: бүтін, келесі: Түйін) {
        бұл.мән = мән;
        бұл.келесі = келесі;
    }
}
функция қосқыш(n: бүтін): функция(бүтін): бүтін {
    функция қос(x: бүтін): бүтін { қайтар x + n; }
    қайтар қос;
}
айнымалы жалпы = 0;
айнымалы тізбек: Түйін = бос;
үшін i ішінде 0..LOOPS {
    тұрақты жол = "жол " + i;
    тұрақты жазба = жаңа Жазба(жол, i);
    тұрақты ф = қосқыш(i);
    жалпы = жалпы + ұзындық(жазба.аты) + жазба.сандар[1] + ф(1);
    егер i % 1000 == 0 {
        тізбек = жаңа Түйін(i, тізбек);
    }
}
айнымалы тізбек_қосындысы = 0;
айнымалы т = тізбек;
әзірге т != бос {
    тізбек_қосындысы = тізбек_қосындысы + т.мән;
    т = т.келесі;
}
жаз(жалпы, тізбек_қосындысы);
"#
    .replace("LOOPS", &GC_LOOPS.to_string());
    fs::write(&path, source).unwrap();
    let Some(exe) = build(&path, "garbage") else {
        return;
    };
    let result = outcome(Command::new(&exe).env("KZA_GC_STATS", "1"));
    assert_eq!(result.code, Some(0), "{}", result.stderr);

    // Each iteration adds the length of "жол <i>" (4 characters and the digits of i), i + 1
    // from the list and i + 1 from the closure.
    let total: u64 = (0..GC_LOOPS)
        .map(|i| 4 + i.to_string().len() as u64 + 2 * (i + 1))
        .sum();
    let chain: u64 = (0..GC_LOOPS).step_by(1000).sum();
    assert_eq!(result.stdout, format!("{total} {chain}\n"));

    // "kza gc: collections N, allocated A bytes, peak heap P bytes"
    let numbers: Vec<u64> = result
        .stderr
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|word| word.parse().ok())
        .collect();
    let [collections, allocated, peak] = numbers[..] else {
        panic!("unexpected statistics: {}", result.stderr);
    };
    assert!(collections > 10, "{}", result.stderr);
    assert!(allocated > 300 << 20, "{}", result.stderr);
    assert!(peak < 64 << 20, "{}", result.stderr);
}

/// The start of an executable for each system: Windows (`MZ`), Linux (ELF), macOS (64-bit
/// Mach-O, little-endian).
const MAGIC: [(&str, &[u8]); 3] = [
    ("windows", b"MZ"),
    ("linux", b"\x7fELF"),
    ("macos", &[0xcf, 0xfa, 0xed, 0xfe]),
];

/// `None` when Zig is not installed: `--target` needs it (`kzrunb setup`).
fn cross_build(source: &Path, target: &str, exe: &Path) -> Option<()> {
    let result = outcome(
        kzrunb()
            .arg("build")
            .arg(source)
            .args(["--target", target, "-o"])
            .arg(exe),
    );
    if result.code == Some(NO_C_COMPILER) {
        assert!(
            env::var_os("KZA_REQUIRE_ZIG").is_none(),
            "Zig not found:\n{}",
            result.stderr
        );
        eprintln!("skipped: Zig is not installed (kzrunb setup)");
        return None;
    }
    assert_eq!(
        result.code,
        Some(0),
        "{target}:\n{}{}",
        result.stdout,
        result.stderr
    );
    Some(())
}

#[test]
fn cross_compilation_makes_executables_for_every_system() {
    let source = work_dir().join("cross.kza");
    fs::write(&source, "жаз(\"сәлем\", 1 + 2);").unwrap();
    for (target, magic) in MAGIC {
        let exe = work_dir().join(format!("cross-{target}"));
        if cross_build(&source, target, &exe).is_none() {
            return;
        }
        let exe = if target == "windows" {
            exe.with_extension("exe")
        } else {
            exe
        };
        let bytes = fs::read(&exe).unwrap();
        assert!(
            bytes.starts_with(magic),
            "{target}: not an executable for that system"
        );
    }
}

#[test]
fn cross_compiled_for_this_machine_behaves_the_same() {
    let Some(host) = kza::native::host_target() else {
        return;
    };
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/funksiyalar.kza");
    let exe = work_dir().join(if host.windows {
        "zig-host.exe"
    } else {
        "zig-host"
    });
    if cross_build(&source, host.name, &exe).is_none() {
        return;
    }
    let interpreted = outcome(kzrunb().arg("run").arg(&source));
    assert_eq!(outcome(&mut native(&exe)), interpreted);
}

/// A 16×16 `.ico` of one colour (`rgba`): an uncompressed 32-bit bitmap and its mask.
fn one_colour_icon(rgba: [u8; 4]) -> Vec<u8> {
    let pixels = 16 * 16 * 4;
    let mask = 16 * 4; // 1 bit per pixel, rows padded to 4 bytes
    let size = (40 + pixels + mask) as u32;
    let mut ico = vec![0, 0, 1, 0, 1, 0]; // an icon file with one image
    ico.extend([16, 16, 0, 0, 1, 0, 32, 0]); // 16×16, planes 1, 32 bits per pixel
    ico.extend(size.to_le_bytes());
    ico.extend(22u32.to_le_bytes()); // where the image starts
    ico.extend(40u32.to_le_bytes()); // BITMAPINFOHEADER; the height counts the mask too
    ico.extend(16i32.to_le_bytes());
    ico.extend(32i32.to_le_bytes());
    ico.extend(1u16.to_le_bytes());
    ico.extend(32u16.to_le_bytes());
    ico.extend(0u32.to_le_bytes());
    ico.extend(((pixels + mask) as u32).to_le_bytes());
    ico.extend([0; 16]);
    let [r, g, b, a] = rgba;
    for _ in 0..16 * 16 {
        ico.extend([b, g, r, a]);
    }
    ico.extend(vec![0; mask]);
    ico
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

#[test]
fn windows_programs_carry_an_icon_and_version_information() {
    let source = work_dir().join("сәлем.kza");
    fs::write(&source, "жаз(\"сәлем\");").unwrap();
    let exe = work_dir().join("resources.exe");
    if cross_build(&source, "windows", &exe).is_none() {
        return;
    }
    let bytes = fs::read(&exe).unwrap();
    // The version information names the program and the file, in UTF-16.
    assert!(contains(&bytes, &utf16("сәлем")));
    assert!(contains(&bytes, &utf16("resources.exe")));
    assert!(contains(&bytes, &utf16("KZA тілінде жазылған")));
    // The KZA icon: its largest image is the last part of the .ico file.
    let icon = kza::native::KZA_ICON;
    assert!(contains(&bytes, &icon[icon.len() - 512..]));

    // --icon puts another icon in its place.
    let custom = work_dir().join("custom.ico");
    fs::write(&custom, one_colour_icon([0x12, 0x34, 0x56, 0xff])).unwrap();
    let result = outcome(
        kzrunb()
            .arg("build")
            .arg(&source)
            .args(["--target", "windows", "--icon"])
            .arg(&custom)
            .arg("-o")
            .arg(&exe),
    );
    assert_eq!(result.code, Some(0), "{}", result.stderr);
    let bytes = fs::read(&exe).unwrap();
    assert!(contains(&bytes, &[0x56, 0x34, 0x12, 0xff].repeat(16)));
    assert!(!contains(&bytes, &icon[icon.len() - 512..]));
}

/// An `.ico` or a PNG; a file with only PNG's first bytes is neither.
#[test]
fn build_refuses_an_icon_that_is_not_an_ico_file() {
    let source = work_dir().join("bad_icon.kza");
    fs::write(&source, "жаз(1);").unwrap();
    let not_icon = work_dir().join("not_icon.png");
    fs::write(&not_icon, b"\x89PNG\r\n\x1a\n").unwrap();
    let result = outcome(
        kzrunb()
            .arg("build")
            .arg(&source)
            .arg("--icon")
            .arg(&not_icon),
    );
    assert_eq!(result.code, Some(2));
    assert!(
        result.stderr.contains("белгіше (.ico не .png) файлы емес"),
        "{}",
        result.stderr
    );
}

#[test]
fn emit_c_writes_the_c_program() {
    let dir = work_dir();
    // The second program brings in the window, picture, camera and sound runtime too.
    let programs = [
        ("emit", "жаз(\"сәлем\");"),
        (
            "emit-media",
            "терезе(10, 10, \"т\");\nжаз(камералар(), дыбыс_деңгейі(), бөлшекке(1) / 3.0);\n",
        ),
    ];
    for (name, program) in programs {
        let source = dir.join(format!("{name}.kza"));
        let c_file = dir.join(format!("{name}.c"));
        fs::write(&source, program).unwrap();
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
        // Kazakh text appears only on lines that open a comment; strings are escaped.
        let other = code
            .lines()
            .enumerate()
            .find(|(_, l)| !l.is_ascii() && !l.contains("/*"));
        assert!(other.is_none(), "{name}.c: not ASCII: {other:?}");
    }
}

/// The font has two readers, `src/ui/font.rs` and `runtime/kza_font.c`: every glyph's outline
/// and width, the map of characters and the width of text must come out the same.
#[test]
fn the_font_reads_the_same_in_rust_and_c() {
    use kza::ui::font::{self, font};

    const FNV: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0100_0000_01b3;
    let mix = |h: u64, v: u64| (h ^ v).wrapping_mul(PRIME);
    let texts = [
        "Сәлем, әлем!",
        "ӘәҒғҚқҢңӨөҰұҮүҺһІі",
        "KZA 0.7 — «тіл»\tжәне\nекінші жол",
        "",
        "→ жоқ таңба",
    ];
    let sizes = [13.0, 16.5, 32.0, 0.1];

    let mut expected = String::new();
    for bold in [false, true] {
        let f = font().face(bold);
        expected += &format!(
            "face {} {} {} {} {} {}\n",
            f.units_per_em,
            f.ascender,
            f.descender,
            f.line_gap,
            f.glyph_count(),
            bold as u8
        );
        for g in 0..f.glyph_count() as u16 {
            let outline = f.outline(g);
            let mut h = FNV;
            let mut end = 0;
            for p in outline.iter().flatten() {
                h = mix(
                    mix(mix(h, p.x as u32 as u64), p.y as u32 as u64),
                    p.on as u64,
                );
            }
            for c in &outline {
                end += c.len();
                h = mix(h, (end - 1) as u64);
            }
            let points: usize = outline.iter().map(Vec::len).sum();
            expected += &format!("{g} {} {} {points} {h:016x}\n", f.advance(g), outline.len());
        }
        let mut map = FNV;
        for c in 0..0x2200u32 {
            map = mix(map, char::from_u32(c).map_or(0, |c| f.glyph(c)) as u64);
        }
        expected += &format!("map {map:016x}\n");
        expected += &format!("line {:.17e}\n", f.line_height(16.5));
    }
    for text in texts {
        for size in sizes {
            expected += &format!(
                "{:.17e} {:.17e}\n",
                font::text_width(text, size, false),
                font::text_width(text, size, true)
            );
        }
    }
    expected += &format!("notice {}\n", font().notice.len());

    let c_string = |text: &str| -> String {
        let escaped: String = text.bytes().map(|b| format!("\\{b:03o}")).collect();
        format!("\"{escaped}\", {}", text.len())
    };
    let mut main = String::from(
        "int main(void) {\n  int b, g, i;\n  for (b = 0; b < 2; b++) {\n\
         const kza_face *f = kza_font_face(b);\n  uint64_t map = FNV;\n  uint32_t c;\n\
         printf(\"face %d %d %d %d %d %d\\n\", f->units_per_em, f->ascender, f->descender,\n\
           f->line_gap, f->glyph_count, b);\n\
         for (g = 0; g < f->glyph_count; g++) {\n\
           int nc, np;\n    uint64_t h = FNV;\n\
           kza_glyph_point *pts;\n    int *ends;\n\
           kza_font_outline_size(f, g, &nc, &np);\n\
           pts = malloc(sizeof *pts * (size_t)(np ? np : 1));\n\
           ends = malloc(sizeof *ends * (size_t)(nc ? nc : 1));\n\
           kza_font_outline(f, g, pts, ends);\n\
           for (i = 0; i < np; i++) h = MIX(MIX(MIX(h, (uint32_t)pts[i].x), (uint32_t)pts[i].y), (uint64_t)pts[i].on);\n\
           for (i = 0; i < nc; i++) h = MIX(h, (uint64_t)ends[i]);\n\
           printf(\"%d %d %d %d %016llx\\n\", g, kza_font_advance(f, g), nc, np, (unsigned long long)h);\n\
           free(pts);\n    free(ends);\n  }\n\
         for (c = 0; c < 0x2200; c++) map = MIX(map, (uint64_t)((c >= 0xD800 && c < 0xE000) ? 0 : kza_font_glyph(f, c)));\n\
         printf(\"map %016llx\\n\", (unsigned long long)map);\n\
         printf(\"line %.17e\\n\", kza_font_line_height(f, 16.5));\n  }\n",
    );
    for text in texts {
        for size in sizes {
            main += &format!(
                "  printf(\"%.17e %.17e\\n\", kza_text_width({t}, {size:?}, 0), kza_text_width({t}, {size:?}, 1));\n",
                t = c_string(text)
            );
        }
    }
    main += "  kza_font_init();\n  printf(\"notice %lld\\n\", (long long)kza_font_notice_len);\n  return 0;\n}\n";
    let program = format!(
        "#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n\
         #define FNV UINT64_C(0xcbf29ce484222325)\n\
         #define MIX(h, v) (((h) ^ (uint64_t)(v)) * UINT64_C(0x100000001b3))\n{}{}{}",
        font::c_array(),
        font::C_SOURCE,
        main
    );

    let Some(compiler) = kza::native::find_c_compiler() else {
        assert!(
            env::var_os("KZA_REQUIRE_CC").is_none(),
            "no C compiler found"
        );
        eprintln!("skipped: no C compiler");
        return;
    };
    let dir = work_dir().join("font");
    fs::create_dir_all(&dir).unwrap();
    let c_file = dir.join("font.c");
    fs::write(&c_file, program).unwrap();
    let exe = dir.join(if cfg!(windows) { "font.exe" } else { "font" });
    kza::native::compile_c(&compiler, &c_file, None, &exe, false).unwrap();
    let result = outcome(&mut Command::new(&exe));
    assert_eq!(result.code, Some(0), "{}", result.stderr);
    // C writes `2.2e+01` (`2.2e+001` on Windows), Rust `2.2e1`: compare the numbers as Rust
    // writes them, digit for digit.
    let normalise = |s: &str| -> String {
        s.lines()
            .map(|line| {
                line.split(' ')
                    .map(|word| match word.parse::<f64>() {
                        Ok(v) if word.contains('e') => format!("{v:.17e}"),
                        _ => word.to_string(),
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    for (n, (c_line, rust_line)) in normalise(&result.stdout)
        .lines()
        .zip(normalise(&expected).lines())
        .enumerate()
    {
        assert_eq!(c_line, rust_line, "line {}", n + 1);
    }
    assert_eq!(result.stdout.lines().count(), expected.lines().count());
}

/// The renderer has two implementations, `src/ui/render.rs` and `runtime/kza_render.c`:
/// after every drawing command, in every scene, the two pictures must be the same bytes.
#[test]
fn the_renderer_draws_the_same_in_rust_and_c() {
    use kza::ui::font;
    use kza::ui::render::{self, Canvas};

    enum Cmd {
        Clear(u32),
        Rect(f64, f64, f64, f64, f64, u32),
        Frame(f64, f64, f64, f64, f64, f64, u32),
        Circle(f64, f64, f64, u32),
        Line(f64, f64, f64, f64, f64, u32),
        Text(String, f64, f64, f64, u32, bool),
    }
    use Cmd::*;
    let col = |s: &str| render::parse_color(s).unwrap();
    let demo = || {
        vec![
            Clear(col("#f5f6f8")),
            Rect(20.0, 20.0, 380.0, 60.0, 12.0, col("#0b5370")),
            Text(
                "KZA — Қазақ тіліндегі UI".into(),
                36.0,
                36.0,
                24.0,
                col("ақ"),
                true,
            ),
            Rect(20.0, 100.0, 120.0, 44.0, 8.0, col("көк")),
            Frame(160.0, 100.0, 120.0, 44.0, 2.0, 8.0, col("#30363d")),
            Text(
                "Өріс: Әә Ғғ Ққ".into(),
                170.0,
                112.0,
                14.0,
                col("қара"),
                false,
            ),
            Circle(340.0, 122.0, 22.0, col("қызыл")),
            Circle(355.0, 135.0, 14.0, col("#43a04799")),
            Line(20.0, 170.0, 200.0, 230.0, 6.0, col("күлгін")),
            Line(220.0, 230.0, 400.0, 170.0, 1.0, col("қара")),
            Text(
                "Сәлем, әлем! №1 ₸500 «тырнақша»\tтаб\nекінші → жол".into(),
                20.0,
                250.0,
                13.0,
                col("#1f2328"),
                false,
            ),
        ]
    };
    let edges = vec![
        Clear(col("#ff000080")),
        Rect(-10.0, -10.0, 30.0, 30.0, 5.0, col("көк")),
        Rect(50.0, 5.0, -20.0, 10.0, 0.0, col("қара")),
        Rect(-100.0, 40.0, 1e9, 3.3, 99.0, col("#20202040")),
        Rect(60.25, 10.125, 0.5, 30.0, 0.0, col("қара")),
        Frame(10.0, 60.0, 40.0, 20.0, 30.0, 4.0, col("жасыл")),
        Frame(60.0, 60.0, 40.0, 20.0, 0.0, 0.0, col("қара")),
        Frame(110.0, 55.5, 41.3, 22.7, 1.5, 50.0, col("қызғылт")),
        Circle(20.0, 110.0, 0.0, col("қара")),
        Circle(30.0, 110.0, -4.0, col("қара")),
        Circle(-5.0, 120.0, 12.0, col("сары")),
        Circle(50.0, 110.0, 0.3, col("қара")),
        Line(70.0, 110.0, 70.0, 110.0, 8.0, col("қоңыр")),
        Line(90.0, 100.0, 90.0, 140.0, 3.0, col("көгілдір")),
        Line(100.0, 120.0, 180.0, 120.0, 0.0, col("қара")),
        Line(100.0, 130.0, 180.0, 133.0, 40.0, col("#8e24aa80")),
        Text("".into(), 5.0, 5.0, 12.0, col("қара"), false),
        Text("тым кіші".into(), 5.0, 150.0, 0.0, col("қара"), false),
        Text("5pt Ққ".into(), 5.0, 150.0, 5.0, col("қара"), false),
        Text("Үлкен Ә".into(), -20.0, 120.0, 72.5, col("#1e88e580"), true),
        Text("алыс".into(), 1e9, -1e9, 12.0, col("қара"), false),
    ];
    let mut every_char = String::new();
    for (i, c) in (0x20u32..0x7F)
        .chain(0xA0..0x180)
        .chain(0x400..0x500)
        .chain([0x2013, 0x2014, 0x2026, 0x20B8, 0x2116])
        .filter_map(char::from_u32)
        .enumerate()
    {
        every_char.push(c);
        if i % 48 == 47 {
            every_char.push('\n');
        }
    }
    let glyphs = vec![
        Clear(col("ақ")),
        Text(every_char.clone(), 4.0, 4.0, 11.0, col("қара"), false),
        Text(every_char.clone(), 4.0, 180.0, 13.5, col("қара"), true),
    ];
    let scenes: Vec<(f64, f64, f64, Vec<Cmd>)> = vec![
        (420.0, 300.0, 1.0, demo()),
        (420.0, 300.0, 1.5, demo()),
        (420.0, 300.0, 2.0, demo()),
        (200.0, 160.0, 1.25, edges),
        (480.0, 400.0, 1.0, glyphs),
    ];

    let c_text = |text: &str| -> String {
        let escaped: String = text.bytes().map(|b| format!("\\{b:03o}")).collect();
        format!("\"{escaped}\", {}", text.len())
    };
    let mut expected = String::new();
    let mut main = String::from("int main(void) {\n  kza_canvas c;\n  kza_color parsed;\n");
    for (w, h, scale, cmds) in &scenes {
        let mut canvas = Canvas::new(*w, *h, *scale);
        expected += &format!(
            "{}x{} {:016x}\n",
            canvas.width,
            canvas.height,
            canvas.hash()
        );
        main += &format!(
            "  kza_canvas_init(&c, {w:?}, {h:?}, {scale:?});\n\
             printf(\"%lldx%lld %016llx\\n\", (long long)c.width, (long long)c.height, (unsigned long long)kza_canvas_hash(&c));\n"
        );
        for cmd in cmds {
            let call = match cmd {
                Clear(k) => {
                    canvas.clear(*k);
                    format!("kza_canvas_clear(&c, {k}u)")
                }
                Rect(x, y, w, h, r, k) => {
                    canvas.rect(*x, *y, *w, *h, *r, *k);
                    format!("kza_canvas_rect(&c, {x:?}, {y:?}, {w:?}, {h:?}, {r:?}, {k}u)")
                }
                Frame(x, y, w, h, t, r, k) => {
                    canvas.frame(*x, *y, *w, *h, *t, *r, *k);
                    format!("kza_canvas_frame(&c, {x:?}, {y:?}, {w:?}, {h:?}, {t:?}, {r:?}, {k}u)")
                }
                Circle(x, y, r, k) => {
                    canvas.circle(*x, *y, *r, *k);
                    format!("kza_canvas_circle(&c, {x:?}, {y:?}, {r:?}, {k}u)")
                }
                Line(a, b, c2, d, t, k) => {
                    canvas.line(*a, *b, *c2, *d, *t, *k);
                    format!("kza_canvas_line(&c, {a:?}, {b:?}, {c2:?}, {d:?}, {t:?}, {k}u)")
                }
                Text(s, x, y, size, k, bold) => {
                    canvas.text(s, *x, *y, *size, *k, *bold);
                    format!(
                        "kza_canvas_text(&c, {}, {x:?}, {y:?}, {size:?}, {k}u, {})",
                        c_text(s),
                        *bold as u8
                    )
                }
            };
            expected += &format!("{:016x}\n", canvas.hash());
            main += &format!(
                "  {call};\n  printf(\"%016llx\\n\", (unsigned long long)kza_canvas_hash(&c));\n"
            );
        }
        main += "  free(c.pixels);\n";
    }
    for text in [
        "#12ab9F",
        "#12ab9F80",
        "қызғылт сары",
        "мөлдір",
        "red",
        "#12345",
        "#xyzxyz",
        "",
    ] {
        match render::parse_color(text) {
            Some(v) => expected += &format!("color {v:08x}\n"),
            None => expected += "color none\n",
        }
        main += &format!(
            "  if (kza_parse_color({}, &parsed)) printf(\"color %08x\\n\", (unsigned)parsed); else printf(\"color none\\n\");\n",
            c_text(text)
        );
    }
    main += "  return 0;\n}\n";
    let program = format!(
        "#include <math.h>\n#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n{}{}{}{}",
        font::c_array(),
        font::C_SOURCE,
        render::C_SOURCE,
        main
    );

    let Some(compiler) = kza::native::find_c_compiler() else {
        assert!(
            env::var_os("KZA_REQUIRE_CC").is_none(),
            "no C compiler found"
        );
        eprintln!("skipped: no C compiler");
        return;
    };
    let dir = work_dir().join("render");
    fs::create_dir_all(&dir).unwrap();
    let c_file = dir.join("render.c");
    fs::write(&c_file, program).unwrap();
    let exe = dir.join(if cfg!(windows) {
        "render.exe"
    } else {
        "render"
    });
    kza::native::compile_c(&compiler, &c_file, None, &exe, false).unwrap();
    let result = outcome(&mut Command::new(&exe));
    assert_eq!(result.code, Some(0), "{}", result.stderr);
    for (n, (c_line, rust_line)) in result.stdout.lines().zip(expected.lines()).enumerate() {
        assert_eq!(
            c_line,
            rust_line,
            "line {} of the output (a scene's size, then one hash per command)",
            n + 1
        );
    }
    assert_eq!(result.stdout.lines().count(), expected.lines().count());
}

/// Files and folders (`бума_жаса`, `бума_тізімі`, `файл_жой`, `файл_атын_өзгерт`,
/// `файл_өлшемі`, `деректер_бумасы` under `KZA_DATA_HOME`, `бағдарлама_бумасы`) and their
/// errors, interpreted and compiled: the same answers, the same messages; the program leaves
/// nothing behind. Then `@баптаулар` keeps settings from one run (interpreted) for the next
/// (compiled).
#[test]
fn files_and_folders_behave_the_same_compiled() {
    let dir = work_dir().join("files");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("files.kza");
    fs::write(&path, FILES_PROGRAM).unwrap();
    let root = dir.to_str().unwrap();
    let data = dir.join("сынақ").join("data");
    let env = [("KZA_DATA_HOME", data.to_str().unwrap())];
    same_behaviour_in(&path, "files-exe", &format!("{root}\n"), &env);
    let out = outcome_with_input(
        kzrunb().arg("run").arg(&path).envs(env),
        &format!("{root}\n"),
    );
    assert_eq!(out.code, Some(0), "{}", out.stderr);
    let text = out.stdout.replace(root, "R").replace('\\', "/");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], r#"["z.txt", "б", "хат.txt", "Ә.txt"]"#);
    assert_eq!(lines[1], "20 ақиқат жалған");
    assert_eq!(lines[2], r#"["z2.txt", "в"] z"#);
    assert_eq!(lines[3], "жою бос емес \"Т/а/б\" бумасы бос емес");
    assert_eq!(
        lines[6],
        "жазу бумасы жоқ \"Т/жоқ/x.txt\" — оның бумасы жоқ"
    );
    assert_eq!(lines[7], "тізім файл \"Т/а/хат.txt\" бума емес");
    assert_eq!(lines[9], "өлшем бума \"Т/а\" файл емес");
    assert_eq!(lines[12], "ат бумасы жоқ \"Т/жоқ/x\" — оның бумасы жоқ");
    assert!(
        lines[14].starts_with("атау \"а/б\" — бағдарламаның атауы емес"),
        "{}",
        lines[14]
    );
    assert_eq!(lines[15], "бос жол \"\" жоқ");
    assert_eq!(
        &lines[16..],
        [
            "[]",
            "Т/data/Менің қосымшам ақиқат",
            "ақиқат",
            "ақиқат",
            "жалған"
        ]
    );

    // The program's folder: the .kza file's when interpreted, the executable's when built.
    let path = dir.join("where.kza");
    fs::write(&path, "жаз(бағдарлама_бумасы());\n").unwrap();
    let same = |a: &str, b: &Path| fs::canonicalize(a.trim()).ok() == fs::canonicalize(b).ok();
    let interpreted = outcome(kzrunb().arg("run").arg(&path));
    assert!(same(&interpreted.stdout, &dir), "{}", interpreted.stdout);
    if let Some(exe) = build(&path, "where-exe") {
        let built = outcome(&mut native(&exe));
        assert!(
            same(&built.stdout, exe.parent().unwrap()),
            "{}",
            built.stdout
        );
    }

    let path = dir.join("settings.kza");
    fs::write(&path, SETTINGS_PROGRAM).unwrap();
    let env = [("KZA_DATA_HOME", dir.join("settings-data"))];
    let first = outcome(kzrunb().arg("run").arg(&path).envs(env.clone()));
    assert_eq!(
        first.stdout, "ақшыл 0 жалған 1.5 []\nмәтін емес жалған\n",
        "{}",
        first.stderr
    );
    let Some(exe) = build(&path, "settings-exe") else {
        return;
    };
    let second = outcome(native(&exe).envs(env));
    assert_eq!(
        second.stdout,
        "қараңғы 1 ақиқат 2.25 [\"тақырып\", \"ашылды\", \"үлкен\", \"өлшем\"]\nмәтін емес жалған\n"
    );
}

const FILES_PROGRAM: &str = r##"тұрақты түбір = жол_біріктір(оқы(), "сынақ");
бума_жаса(жол_біріктір(түбір, "а/б/в"));
бума_жаса(жол_біріктір(түбір, "а/б/в"));
файл_жаз(жол_біріктір(түбір, "а/хат.txt"), "Сәлем");
файл_қос(жол_біріктір(түбір, "а/хат.txt"), ", әлем");
файл_жаз(жол_біріктір(түбір, "а/Ә.txt"), "");
файл_жаз(жол_біріктір(түбір, "а/z.txt"), "z");
жаз(бума_тізімі(жол_біріктір(түбір, "а")));
жаз(файл_өлшемі(жол_біріктір(түбір, "а/хат.txt")), бума_ма(жол_біріктір(түбір, "а")), бума_ма(жол_біріктір(түбір, "а/хат.txt")));
файл_атын_өзгерт(жол_біріктір(түбір, "а/z.txt"), жол_біріктір(түбір, "а/б/z2.txt"));
жаз(бума_тізімі(жол_біріктір(түбір, "а/б")), файл_оқы(жол_біріктір(түбір, "а/б/z2.txt")));
функция байқап(ат: мәтін, ф: функция()) {
    байқа { ф(); жаз(ат, "ok"); } ұста (е) { жаз(ат, е.ауыстыр(түбір, "Т")); }
}
байқап("жою бос емес", функция() { файл_жой(жол_біріктір(түбір, "а/б")); });
байқап("жою жоқ", функция() { файл_жой(жол_біріктір(түбір, "жоқ")); });
байқап("оқу жоқ", функция() { жаз(файл_оқы(жол_біріктір(түбір, "жоқ.txt"))); });
байқап("жазу бумасы жоқ", функция() { файл_жаз(жол_біріктір(түбір, "жоқ/x.txt"), "x"); });
байқап("тізім файл", функция() { жаз(бума_тізімі(жол_біріктір(түбір, "а/хат.txt"))); });
байқап("тізім жоқ", функция() { жаз(бума_тізімі(жол_біріктір(түбір, "жоқ"))); });
байқап("өлшем бума", функция() { жаз(файл_өлшемі(жол_біріктір(түбір, "а"))); });
байқап("өлшем жоқ", функция() { жаз(файл_өлшемі(жол_біріктір(түбір, "жоқ"))); });
байқап("ат жоқ", функция() { файл_атын_өзгерт(жол_біріктір(түбір, "жоқ"), жол_біріктір(түбір, "x")); });
байқап("ат бумасы жоқ", функция() { файл_атын_өзгерт(жол_біріктір(түбір, "а/Ә.txt"), жол_біріктір(түбір, "жоқ/x")); });
байқап("бума файл", функция() { бума_жаса(жол_біріктір(түбір, "а/хат.txt/ішкі")); });
байқап("атау", функция() { жаз(деректер_бумасы("а/б")); });
байқап("бос жол", функция() { жаз(файл_оқы("")); });
файл_жой(жол_біріктір(түбір, "а/б/z2.txt"));
файл_жой(жол_біріктір(түбір, "а/б/в"));
жаз(бума_тізімі(жол_біріктір(түбір, "а/б")));
тұрақты д = деректер_бумасы("Менің қосымшам");
жаз(д.ауыстыр(түбір, "Т"), бума_ма(д));
жаз(бума_ма(бағдарлама_бумасы()));
жаз(жүйе() != "");
файл_жой(жол_біріктір(түбір, "а/б"));
файл_жой(жол_біріктір(түбір, "а/хат.txt"));
файл_жой(жол_біріктір(түбір, "а/Ә.txt"));
файл_жой(жол_біріктір(түбір, "а"));
файл_жой(д);
файл_жой(жол_біріктір(түбір, "data"));
файл_жой(түбір);
жаз(файл_бар_ма(түбір));
"##;

const SETTINGS_PROGRAM: &str = r##"жүкте "@баптаулар";
тұрақты б = жаңа Баптаулар("Сынақ баптаулары");
жаз(б.ал("тақырып", "ақшыл"), б.бүтін_ал("ашылды", 0), б.логикалық_ал("үлкен", жалған), б.бөлшек_ал("өлшем", 1.5), б.кілттер());
б.орнат("тақырып", "қараңғы");
б.бүтін_орнат("ашылды", б.бүтін_ал("ашылды", 0) + 1);
б.логикалық_орнат("үлкен", ақиқат);
б.бөлшек_орнат("өлшем", 2.25);
б.орнат("уақытша", "x");
б.жой("уақытша");
жаз(б.ал("ашылды", "мәтін емес"), б.бар_ма("уақытша"));
"##;

/// The window's requests without a window (`KZA_UI_TRACE` prints them): a frameless window,
/// its title, a dark frame, a move that ends the press, maximize, minimize, and
/// `терезе_жақтаусыз()` once the window is open; then `ТерезеТақырыбы` — a drag and a double
/// click on it, its minimize button, a button of the program's on it, its close button.
/// Interpreter = executable.
#[test]
fn window_requests_behave_the_same_without_a_window() {
    let dir = work_dir().join("window-requests");
    fs::create_dir_all(&dir).unwrap();
    let script = dir.join("script.txt");
    fs::write(&script, "1 тінтуір 10 10\n1 басу\n5 жабу\n").unwrap();
    let path = dir.join("requests.kza");
    fs::write(&path, WINDOW_REQUESTS).unwrap();
    let env = [
        ("KZA_UI_HEADLESS", script.to_str().unwrap()),
        ("KZA_UI_TRACE", "1"),
    ];
    same_behaviour_in(&path, "window-requests-exe", "", &env);
    let out = outcome(kzrunb().arg("run").arg(&path).envs(env));
    assert_eq!(out.code, Some(1));
    assert_eq!(
        out.stdout,
        format!("{}\nжалған ақиқат\n", kza::ui::system_name())
    );
    let actions: Vec<&str> = out
        .stderr
        .lines()
        .filter(|l| l.starts_with("терезе "))
        .collect();
    assert_eq!(
        actions,
        [
            "терезе жақтаусыз",
            "терезе атауы Екінші ә",
            "терезе қараңғы ақиқат",
            "терезе сүйре",
            "терезе үлкейт",
            "терезе кішірейт"
        ]
    );
    assert!(
        out.stderr.contains("терезе ашылмай тұрып"),
        "{}",
        out.stderr
    );

    let script = dir.join("title-bar.txt");
    fs::write(&script, TITLE_BAR_SCRIPT).unwrap();
    let path = dir.join("title-bar.kza");
    fs::write(&path, TITLE_BAR).unwrap();
    let env = [
        ("KZA_UI_HEADLESS", script.to_str().unwrap()),
        ("KZA_UI_TRACE", "1"),
    ];
    same_behaviour_in(&path, "title-bar-exe", "", &env);
    let out = outcome(kzrunb().arg("run").arg(&path).envs(env));
    assert_eq!(out.code, Some(0), "{}", out.stderr);
    assert_eq!(out.stdout, "анықтама\nсоңы\n");
    let actions: Vec<&str> = out
        .stderr
        .lines()
        .filter(|l| l.starts_with("терезе "))
        .collect();
    assert_eq!(
        actions,
        [
            "терезе жақтаусыз",
            "терезе сүйре",
            "терезе үлкейт",
            "терезе кішірейт",
            "терезе атауы Жаңа атау"
        ]
    );
}

const WINDOW_REQUESTS: &str = r##"терезе_жақтаусыз();
терезе(200, 100, "Бірінші");
жаз(жүйе());
терезе_атауы("Екінші ә");
терезе_қараңғы(ақиқат);
фон("көк");
кадр();
терезе_сүйре();
терезе_үлкейт();
терезе_кішірейт();
кадр();
жаз(тінтуір_басулы(), тінтуір_жіберілді());
терезе_жақтаусыз();
"##;

const TITLE_BAR: &str = r##"жүкте "@терезе";
тұрақты қ = жаңа Қосымша("Тақырып", 360, 200);
тұрақты т = қ.өз_тақырыбы();
т.mac = жалған;   // Windows пен Linux батырмалары, кез келген жүйеде бірдей
т.қос(жаңа Батырма("?", функция() { жаз("анықтама"); қ.атауын_өзгерт("Жаңа атау"); }));
қ.мәзір_жолағын_қой(жаңа МәзірЖолағы().қос("Файл", жаңа Мәзір().қос("Шығу", функция() { қ.жап(); })));
қ.қос(жаңа Жазу("Мазмұны"));
қ.іске_қос();
жаз("соңы");
"##;

const TITLE_BAR_SCRIPT: &str = "\
2 тінтуір 100 17\n\
2 басу\n\
3 жіберу\n\
4 басу\n\
5 жіберу\n\
6 тінтуір 245 17\n\
6 басу\n\
7 жіберу\n\
8 тінтуір 196 17\n\
8 басу\n\
9 жіберу\n\
10 тінтуір 337 17\n\
11 басу\n\
12 жіберу\n\
";

/// The notes example (`examples/zhazbalar.kza`) without a window: a new note from its own
/// title bar (Tab, Enter), its title and text typed, «save as» and «open from a file» through
/// the menu with dialog answers, a note deleted after the question, the dark theme; then the
/// modal «Баптаулар» window (0.10) from the menu: the light theme again and a bigger font. The
/// interpreter and the executable see, draw and keep the same; started again, the notes, the
/// settings and the last note come back from the data folder.
#[test]
fn notes_example_keeps_its_notes() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/zhazbalar.kza");
    let dir = work_dir().join("notes");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("out")).unwrap();
    fs::write(
        dir.join("imported.txt"),
        "Сыртқы файлдағы мәтін\nекінші жол\n",
    )
    .unwrap();
    let script = dir.join("script.txt");
    fs::write(&script, NOTES_SCRIPT).unwrap();
    let saved = dir.join("out").join("сақталған.txt");
    let answers = dir.join("answers.txt");
    let imported = dir.join("imported.txt");
    fs::write(
        &answers,
        format!("{}\n{}\n", saved.display(), imported.display()),
    )
    .unwrap();
    let run_with = |data: &str, command: &mut Command| -> Outcome {
        outcome(
            command
                .env("KZA_DATA_HOME", dir.join(data))
                .env("KZA_DIALOG_ANSWERS", &answers)
                .env("KZA_UI_HEADLESS", &script)
                .env("KZA_UI_TRACE", "1"),
        )
    };
    let interpreted = run_with("data-run", kzrunb().arg("run").arg(&path));
    assert_eq!(interpreted.code, Some(0), "{}", interpreted.stderr);
    assert_eq!(interpreted.stdout, "Жазбалар: 2\n");
    let traced: Vec<&str> = interpreted
        .stderr
        .lines()
        .filter(|l| !l.starts_with("кадр "))
        .collect();
    assert_eq!(
        traced,
        [
            "терезе жақтаусыз",
            "диалог сақтау Жаңа жазба — сатып алу.txt",
            "диалог ашу txt md",
            "терезе қараңғы ақиқат",
            "терезе @2 ашу Баптаулар",
            "терезе @2 қараңғы ақиқат",
            "терезе қараңғы жалған"
        ]
    );
    let settings = fs::read_to_string(dir.join("data-run/Жазбалар/баптаулар.json")).unwrap();
    assert!(
        settings.contains("\"қараңғы\": false") && settings.contains("\"әріп\": 24"),
        "{settings}"
    );
    let notes = fs::read_to_string(dir.join("data-run/Жазбалар/жазбалар.json")).unwrap();
    assert!(
        notes.contains("\"атауы\": \"Жаңа жазба — сатып алу\""),
        "{notes}"
    );
    assert!(notes.contains("\"мәтіні\": \"Нан\\nСүт\""), "{notes}");
    assert!(!notes.contains("imported"), "{notes}");
    assert_eq!(fs::read_to_string(&saved).unwrap(), "Нан\nСүт");
    let Some(exe) = build(&path, "notes-exe") else {
        return;
    };
    let compiled = run_with("data-exe", &mut native(&exe));
    assert_eq!(compiled, interpreted, "the notes example differs compiled");
    let again = outcome(
        native(&exe)
            .env("KZA_DATA_HOME", dir.join("data-exe"))
            .env("KZA_UI_HEADLESS", no_window())
            .env("KZA_UI_TRACE", "1"),
    );
    assert_eq!(again.stdout, "Жазбалар: 2\n", "{}", again.stderr);
    assert!(
        !again.stderr.contains("терезе қараңғы ақиқат"),
        "{}",
        again.stderr
    );
}

const NOTES_SCRIPT: &str = "\
2 перне tab\n\
3 перне енгізу\n\
4 перне tab\n\
5 перне tab\n\
6 мәтін  — сатып алу\n\
7 перне tab\n\
8 мәтін Нан\n\
9 перне енгізу\n\
10 мәтін Сүт\n\
11 тінтуір 30 50\n\
11 басу\n\
12 жіберу\n\
13 тінтуір 100 145\n\
13 басу\n\
14 жіберу\n\
15 тінтуір 30 50\n\
15 басу\n\
16 жіберу\n\
17 тінтуір 100 115\n\
17 басу\n\
18 жіберу\n\
19 тінтуір 30 50\n\
19 басу\n\
20 жіберу\n\
21 тінтуір 100 185\n\
21 басу\n\
22 жіберу\n\
24 перне енгізу\n\
25 тінтуір 85 50\n\
25 басу\n\
26 жіберу\n\
27 тінтуір 120 115\n\
27 басу\n\
28 жіберу\n\
29 тінтуір 85 50\n\
29 басу\n\
30 жіберу\n\
31 тінтуір 120 152\n\
31 басу\n\
32 жіберу\n\
34 @2 тінтуір 30 30\n\
34 @2 басу\n\
35 @2 жіберу\n\
36 @2 тінтуір 316 101\n\
36 @2 басу\n\
37 @2 жіберу\n\
38 @2 тінтуір 58 145\n\
38 @2 басу\n\
39 @2 жіберу\n\
41 жабу\n\
";

/// The widgets of 0.8 in `@терезе`, by the keyboard and the mouse, without a window:
/// `МәтінАлаңы` (Home, Backspace joining lines, Enter splitting one, Ctrl+Home, a selection
/// over two lines replaced by typing, Delete, End, ⌘/Ctrl+A), `Ауыстырғыш` (Space, ↑ and ↓
/// round the group), `ТүсетінТізім` (↓, Enter opening it, ↓ and Enter choosing, Esc), `Қойындылар`
/// (→, ←), a context menu (Esc, a click outside, an item) and a question (Esc, Tab to «Жоқ»,
/// «Иә»). Interpreter = executable.
#[test]
fn widgets_behave_the_same_without_a_window() {
    let dir = work_dir().join("widgets-08");
    fs::create_dir_all(&dir).unwrap();
    let script = dir.join("script.txt");
    fs::write(&script, WIDGETS_SCRIPT).unwrap();
    let path = dir.join("widgets.kza");
    fs::write(&path, WIDGETS_PROGRAM).unwrap();
    let script = script.to_str().unwrap();
    same_behaviour_in(
        &path,
        "widgets-08-exe",
        "",
        &[("KZA_UI_HEADLESS", script), ("KZA_UI_TRACE", "1")],
    );
    let out = outcome(
        kzrunb()
            .arg("run")
            .arg(&path)
            .env("KZA_UI_HEADLESS", script),
    );
    assert_eq!(out.code, Some(0), "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "\
мәтін: бір|екіүш\n\
мәтін: бір|екі|үш\n\
мәтін: Жкі|үш\n\
мәтін: Жі|үш\n\
мәтін: Жіүш\n\
мәтін: \n\
мәтін: сәлем\n\
ауыстырғыш 0\n\
ауыстырғыш 2\n\
ауыстырғыш 0\n\
тізім 0\n\
тізім 1\n\
қойынды 1\n\
қойынды 0\n\
мәзір: тазалау\n\
мәтін: KZA\n\
жауап жалған\n\
жауап жалған\n\
жауап ақиқат\n\
соңы KZA 0 1 0 ZA\n"
    );
}

const WIDGETS_PROGRAM: &str = r##"жүкте "@терезе";
тұрақты қ = жаңа Қосымша("Элементтер", 400, 460);
тұрақты алаң = жаңа МәтінАлаңы();
алаң.орнат("бір\nекі\nүш");
алаң.өзгергенде = функция(м: мәтін) { жаз("мәтін:", м.ауыстыр("\n", "|")); };
алаң.мәзірі = жаңа Мәзір()
    .қос("Тазалау", функция() { жаз("мәзір: тазалау"); алаң.орнат(""); })
    .бөлгіш()
    .қос("Сұрақ", функция() { жаз("жауап", қ.сұрақ_қой("Сұрақ", "Иә ма?")); });
тұрақты топ = жаңа АуыстырғышТобы();
топ.өзгергенде = функция(і: бүтін) { жаз("ауыстырғыш", і); };
тұрақты қатар = жаңа Қатар();
үшін ат ішінде ["А", "Ә", "Б"] { қатар.қос(жаңа Ауыстырғыш(ат, топ)); }
тұрақты тізім = жаңа ТүсетінТізім(["а", "ә", "б"]);
тізім.таңдалғанда = функция(і: бүтін) { жаз("тізім", і); };
тұрақты қойынды = жаңа Қойындылар().қос("Бір", жаңа Жазу("бірінші")).қос("Екі", жаңа Жазу("екінші"));
қойынды.ауысқанда = функция(і: бүтін) { жаз("қойынды", і); };
тұрақты үдеріс = жаңа Үдеріс();
үдеріс.мәні = 0.4;
қ.қос(алаң).қос(қатар).қос(тізім).қос(қойынды).қос(үдеріс);
қ.іске_қос();
жаз("соңы", алаң.мәтіні().ауыстыр("\n", "|"), топ.таңдалғаны, тізім.таңдалғаны, қойынды.таңдалғаны, алаң.белгіленгені());
"##;

const WIDGETS_SCRIPT: &str = "\
2 перне tab\n\
3 перне басы\n\
4 перне өшіру\n\
5 перне енгізу\n\
6 перне_басу ctrl\n\
6 перне басы\n\
7 перне_жіберу ctrl\n\
8 перне_басу shift\n\
8 перне төмен\n\
9 перне оң\n\
10 перне_жіберу shift\n\
11 мәтін Ж\n\
12 перне жою\n\
13 перне соңы\n\
14 перне жою\n\
15 перне_басу пәрмен\n\
15 перне a\n\
16 перне_жіберу пәрмен\n\
17 перне өшіру\n\
18 мәтін сәлем\n\
19 перне tab\n\
20 перне бос орын\n\
21 перне жоғары\n\
22 перне төмен\n\
23 перне tab\n\
24 перне tab\n\
25 перне tab\n\
26 перне төмен\n\
27 перне енгізу\n\
28 перне төмен\n\
29 перне енгізу\n\
30 перне бос орын\n\
31 перне шығу\n\
32 перне tab\n\
33 перне оң\n\
34 перне сол\n\
35 тінтуір 100 60\n\
35 оң_басу\n\
36 перне шығу\n\
37 оң_басу\n\
38 тінтуір 395 455\n\
38 басу\n\
39 жіберу\n\
40 тінтуір 100 60\n\
40 оң_басу\n\
41 тінтуір 150 80\n\
41 басу\n\
42 жіберу\n\
43 мәтін KZA\n\
44 перне_басу shift\n\
44 перне сол\n\
45 перне сол\n\
46 перне_жіберу shift\n\
47 тінтуір 100 60\n\
47 оң_басу\n\
48 тінтуір 150 110\n\
48 басу\n\
49 жіберу\n\
50 перне шығу\n\
52 тінтуір 100 60\n\
52 оң_басу\n\
53 тінтуір 150 110\n\
53 басу\n\
54 жіберу\n\
55 перне tab\n\
56 перне енгізу\n\
58 тінтуір 100 60\n\
58 оң_басу\n\
59 тінтуір 150 110\n\
59 басу\n\
60 жіберу\n\
61 перне енгізу\n\
63 жабу\n\
";

/// Scrolling in `@терезе` (`АйналмаАймақ`, `АйналдыруЖолағы`, `ТаңдауТізімі` with its bar),
/// without a window: the wheel, a click inside the scrolled column, Tab bringing a button into
/// view, Enter, keys on the area (End, Home, Page Down, Space), dragging the thumb past the
/// end and back, the list's wheel, keys and bar. Interpreter = executable at scales 1 and 2.
#[test]
fn scrolling_widgets_behave_the_same_without_a_window() {
    let dir = work_dir().join("scroll-widgets");
    fs::create_dir_all(&dir).unwrap();
    let script = dir.join("script.txt");
    fs::write(&script, SCROLL_SCRIPT).unwrap();
    let path = dir.join("scrolling.kza");
    fs::write(&path, SCROLL_PROGRAM).unwrap();
    let script = script.to_str().unwrap();
    for scale in ["1", "2"] {
        same_behaviour_in(
            &path,
            "scrolling",
            "",
            &[
                ("KZA_UI_HEADLESS", script),
                ("KZA_UI_TRACE", "1"),
                ("KZA_UI_SCALE", scale),
            ],
        );
    }
    let out = outcome(
        kzrunb()
            .arg("run")
            .arg(&path)
            .env("KZA_UI_HEADLESS", script),
    );
    assert_eq!(out.code, Some(0), "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "айналды 80\nайналды 140\nбасылды 5\nайналды 171\nбасылды 7\nайналды 778\n\
         айналды 0\nайналды 158\nайналды 316\nайналды 778\nайналды 138\n\
         таңдалды 4 3\nтаңдалды 8 5\nтаңдалды 29 26\nсоңы 138 22 29\n"
    );
}

const SCROLL_PROGRAM: &str = r##"жүкте "@терезе";
тұрақты қ = жаңа Қосымша("Айналдыру", 360, 340);
тұрақты баған = жаңа Баған();
баған.шегініс = 8;
үшін і ішінде 1..21 {
    тұрақты н = і;
    баған.қос(жаңа Батырма("Батырма " + мәтінге(і), функция() { жаз("басылды", н); }));
}
тұрақты аймақ = жаңа АйналмаАймақ(баған);
аймақ.көрінетін_биіктігі = 160;
аймақ.тік.өзгергенде = функция(м: бөлшек) { жаз("айналды", дөңгелекте(м)); };
қ.қос(аймақ);
айнымалы аттар: тізім<мәтін> = [];
үшін і ішінде 0..30 { аттар.қосу("Жол " + мәтінге(і)); }
тұрақты тізім1 = жаңа ТаңдауТізімі(аттар);
тізім1.көрінетін = 4;
тізім1.таңдалғанда = функция(і: бүтін) { жаз("таңдалды", і, тізім1.айналым); };
қ.қос(тізім1);
қ.іске_қос();
жаз("соңы", дөңгелекте(аймақ.тік.мәні), тізім1.айналым, тізім1.таңдалғаны);
"##;

const SCROLL_SCRIPT: &str = "\
2 тінтуір 100 100\n\
3 айналдыру -2\n\
4 айналдыру -1.5\n\
5 тінтуір 100 90\n\
5 басу\n\
6 жіберу\n\
7 перне tab\n\
8 перне tab\n\
9 перне енгізу\n\
10 тінтуір 100 174\n\
10 басу\n\
11 жіберу\n\
12 перне соңы\n\
13 перне басы\n\
14 перне бет төмен\n\
15 перне бос орын\n\
16 тінтуір 337 80\n\
16 басу\n\
17 тінтуір 337 200\n\
18 тінтуір 337 50\n\
19 жіберу\n\
20 тінтуір 150 250\n\
20 айналдыру -3\n\
21 тінтуір 150 230\n\
21 басу\n\
22 жіберу\n\
23 перне бет төмен\n\
24 перне соңы\n\
25 тінтуір 337 200\n\
25 басу\n\
26 жіберу\n\
27 жабу\n\
";

/// A program that draws, run without a window (`KZA_UI_HEADLESS`): a script of input by
/// frame, the hash of every frame (`KZA_UI_TRACE`), at two scales. The interpreter and the
/// executable must print, draw and fail the same.
#[test]
fn drawing_programs_behave_the_same_without_a_window() {
    let dir = work_dir().join("ui");
    fs::create_dir_all(&dir).unwrap();
    let script = dir.join("script.txt");
    fs::write(
        &script,
        "2 тінтуір 150 140\n3 басу\n4 жіберу\n5 басу\n5 жіберу\n6 мәтін Сәлем әлем\n\
         7 перне енгізу\n8 тінтуір 10 10   # сыртында\n9 перне_басу сол\n9 айналдыру -2.5\n\
         11 перне_жіберу сол\n12 жабу\n",
    )
    .unwrap();
    let button = r##"
терезе(320, 200, "Санауыш");
айнымалы сан = 0;
әзірге терезе_ашық_па() {
    фон("#f5f6f8");
    тұрақты үстінде = тінтуір_х() >= 100 және тінтуір_х() <= 220 және тінтуір_у() >= 120 және тінтуір_у() <= 164;
    егер үстінде және тінтуір_жіберілді() { сан = сан + 1; }
    тіктөртбұрыш(100, 120, 120, 44, "көк", 10);
    жиек(100, 120, 120, 44, 2, "#0b5370", 10);
    мәтін_сал("Басу", 140, 132, 16, "ақ", ақиқат);
    мәтін_сал("Саны: " + мәтінге(сан) + "\nекінші жол", 20, 30, 20, "қара");
    егер перне_басылды("енгізу") { сан = 0; }
    жаз(сан, тінтуір_басулы(), перне_басулы("сол"), айналдыру(), енгізілген_мәтін());
    оқиға_күт();
}
жаз("соңы:", сан, терезе_ені(), терезе_биіктігі(), түс(10, 20, 30, 40));
"##;
    let shapes = r##"
терезе(200, 150, "Пішіндер");
үшін i ішінде 0..30 {
    фон(түс(240, 240, 255 - i));
    шеңбер(20 + i * 5, 75, 15, "#e5393580");
    сызық(0, 0, i * 6, 150, 1 + i / 10, "күлгін");
    тіктөртбұрыш(150, 10, 40, 40, "сары");
    мәтін_сал("Ә " + мәтінге(i), 120, 100, 12.5, "қара", i % 2 == 0);
    егер i == 20 { терезе_жап(); }
    кадр();
}
жаз(терезе_ашық_па());
"##;
    // Pictures (tests/images): every kind of PNG, own size, scaled, in proportion, cut by the
    // window's edges; the `Сурет` widget; a missing file caught, then one that is not a PNG.
    let images = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/images");
    let pictures = format!(
        r##"тұрақты бума = {images:?} + "/";
тұрақты аттар = ["rgba8", "rgb8-trns", "rgb16", "rgba16-adam7", "gray1", "gray2", "gray4-trns", "gray8-adam7", "gray16-trns", "ga8", "ga16", "pal1", "pal2-adam7", "pal4-trns", "pal8-trns", "rgb8-stored", "one", "gray8-adam7-small", "rgb8-big", "kza64"];
терезе(300, 200, "Суреттер");
үшін к ішінде 0..3 {{
    фон("#203040");
    айнымалы і = 0;
    үшін а ішінде аттар {{
        тұрақты ж = бума + а + ".png";
        егер к == 0 {{ сурет_сал(ж, (і % 5) * 60 + 0.3, (і / 5) * 50 - 2.7); }}
        егер к == 1 {{ сурет_сал(ж, (і % 5) * 60, (і / 5) * 50, 37.5); }}
        егер к == 2 {{ сурет_сал(ж, (і % 5) * 60 - 10, (і / 5) * 50 + 0.5, 70.25, 13); }}
        і += 1;
    }}
    сурет_сал(бума + "kza64.png", 250, 150, -1, 120);
    жаз(к, сурет_ені(бума + "rgb8-big.png"), сурет_биіктігі(бума + "rgb8-big.png"));
    кадр();
}}
байқа {{
    сурет_сал(бума + "жоқ.png", 0, 0);
}} ұста (е) {{
    жаз(е.ауыстыр(бума, ""));
}}
сурет_сал(бума + "../native.rs", 0, 0);
"##
    );
    // Clips: nested, undone once too often, of no size, with NaN; every kind of drawing in one.
    let clips = r##"терезе(200, 150, "Қию");
үшін к ішінде 0..4 {
    фон("#eeeeee");
    қию(10.3, 10.6, 120 + к, 80.5);
    фон("#88aacc80");
    шеңбер(60, 50, 70, "қызыл");
    қию(40, 30, 100, 100);
    мәтін_сал("Сәлем әлем, қию!", 20, 35, 22, "қара", ақиқат);
    тіктөртбұрыш(0, 0, 200, 150, "#00ff0040");
    қиюды_тоқтат();
    сызық(0, 0, 200, 150, 5, "көк");
    қиюды_тоқтат();
    қиюды_тоқтат();
    жиек(5, 5, 190, 140, 2, "күлгін", 8);
    қию(150, 100, -20, 30);
    фон("қара");
    егер к == 3 { қию(0 / 0.0, 5, 5, 5); фон("сары"); }
    кадр();
}
"##;
    let picture_widget = format!(
        r##"жүкте "@терезе";
тұрақты бума = {images:?} + "/";
тұрақты қ = жаңа Қосымша("Сурет", 320, 260);
тұрақты үлкен = жаңа Сурет(бума + "rgb8-big.png");
үлкен.масштабы = 3.0;
қ.қос(жаңа Қатар().қос(жаңа Сурет(бума + "kza64.png")).қос(жаңа Жазу("KZA")).қос(үлкен));
тұрақты тор = жаңа Тор(4);
үшін а ішінде ["rgba8", "pal4-trns", "ga16", "gray1"] {{
    тұрақты с = жаңа Сурет(бума + а + ".png");
    с.масштабы = 8.0;
    тор.қос(с);
}}
қ.қос(тор);
қ.іске_қос();
жаз("соңы");
"##
    );
    let script = script.to_str().unwrap();
    for (name, source) in [
        ("ui_button", button),
        ("ui_shapes", shapes),
        ("ui_pictures", pictures.as_str()),
        ("ui_picture_widget", picture_widget.as_str()),
        ("ui_clips", clips),
    ] {
        let path = dir.join(format!("{name}.kza"));
        fs::write(&path, source).unwrap();
        for scale in ["1", "2"] {
            same_behaviour_in(
                &path,
                name,
                "",
                &[
                    ("KZA_UI_HEADLESS", script),
                    ("KZA_UI_TRACE", "1"),
                    ("KZA_UI_SCALE", scale),
                ],
            );
        }
    }
    // What the button program saw: the clicks counted, the text typed, Enter starting over.
    let out = outcome(
        kzrunb()
            .arg("run")
            .arg(dir.join("ui_button.kza"))
            .env("KZA_UI_HEADLESS", script)
            .env("KZA_UI_TRACE", "1"),
    );
    assert_eq!(out.code, Some(0), "{}", out.stderr);
    let lines: Vec<&str> = out.stdout.lines().collect();
    assert_eq!(lines[4], "1 жалған жалған 0.0 ");
    assert_eq!(lines[5], "2 жалған жалған 0.0 ");
    assert_eq!(lines[6], "2 жалған жалған 0.0 Сәлем әлем");
    assert_eq!(lines[7], "0 жалған жалған 0.0 ");
    assert_eq!(lines[9], "0 жалған ақиқат -2.5 ");
    assert_eq!(lines.last(), Some(&"соңы: 0 320 200 #0a141e28"));
    assert_eq!(
        out.stderr
            .lines()
            .filter(|l| l.starts_with("кадр "))
            .count(),
        12
    );
}

/// The drawing built-ins' errors, the same both ways.
#[test]
fn drawing_errors_are_the_same() {
    let dir = work_dir().join("ui");
    fs::create_dir_all(&dir).unwrap();
    let script = dir.join("empty-script.txt");
    fs::write(&script, "# бос\n").unwrap();
    let bad_script = dir.join("bad-script.txt");
    fs::write(&bad_script, "1 басу\n2 ұшу\n").unwrap();
    let cases = [
        ("ui_no_window", "кадр();", "алдымен терезе ашыңыз"),
        (
            "ui_bad_color",
            "терезе(10, 10, \"а\");\nфон(\"жоқ\");",
            "\"жоқ\" — түс емес",
        ),
        (
            "ui_bad_key",
            "терезе(10, 10, \"а\");\nжаз(перне_басулы(\"ә\"));",
            "\"ә\" — белгісіз перне",
        ),
        (
            "ui_twice",
            "терезе(10, 10, \"а\");\nтерезе(10, 10, \"б\");",
            "терезе бір-ақ рет",
        ),
        (
            "ui_bad_size",
            "терезе(0, 10, \"а\");",
            "1-ден 8192-ге дейін",
        ),
    ];
    for (name, source, words) in cases {
        let path = dir.join(format!("{name}.kza"));
        fs::write(&path, source).unwrap();
        same_behaviour_in(
            &path,
            name,
            "",
            &[("KZA_UI_HEADLESS", script.to_str().unwrap())],
        );
        let out = outcome(
            kzrunb()
                .arg("run")
                .arg(&path)
                .env("KZA_UI_HEADLESS", &script),
        );
        assert_eq!(out.code, Some(1));
        assert!(out.stderr.contains(words), "{name}: {}", out.stderr);
    }
    let path = dir.join("ui_open.kza");
    fs::write(&path, "терезе(10, 10, \"а\");\nжаз(1);").unwrap();
    same_behaviour_in(
        &path,
        "ui_open",
        "",
        &[("KZA_UI_HEADLESS", bad_script.to_str().unwrap())],
    );
    let out = outcome(
        kzrunb()
            .arg("run")
            .arg(&path)
            .env("KZA_UI_HEADLESS", &bad_script),
    );
    assert!(
        out.stderr
            .contains("bad-script.txt:2: сценарийдің бұл жолы түсініксіз"),
        "{}",
        out.stderr
    );
    // No headless script: a real window where there is one (macOS, Windows; KZA_UI_FRAMES
    // closes it at once, with no wait for the user), an error elsewhere.
    let out = outcome(
        kzrunb()
            .arg("run")
            .arg(&path)
            .env_remove("KZA_UI_HEADLESS")
            .env("KZA_UI_FRAMES", "1"),
    );
    // Also on a machine without a desktop.
    let no_window = out.code == Some(1) && out.stderr.contains("терезе әлі ашылмайды");
    if cfg!(any(target_os = "macos", windows)) {
        assert!(out.code == Some(0) || no_window, "{}", out.stderr);
    } else {
        assert!(no_window, "{}", out.stderr);
    }
}

const DIALOG_PROGRAM: &str = r#"тұрақты ашылған = файл_ашу_терезесі("*.txt; md");
жаз("ашылды:", ашылған);
тұрақты сақталған = файл_сақтау_терезесі("есеп ә.txt");
жаз("сақталды:", сақталған == "", сақталған);
жаз("бума:", бума_таңдау_терезесі());
жаз("тағы:", файл_ашу_терезесі(""));
"#;

/// File dialogs without a dialog: answers from `KZA_DIALOG_ANSWERS` (an empty line: cancelled,
/// none left: cancelled), each dialog in `KZA_UI_TRACE`; on Unix also through a stand-in
/// `zenity` and `kdialog` (their arguments, a cancel, an answer) and with none at all.
/// Interpreter = executable.
#[test]
fn file_dialogs_behave_the_same_compiled() {
    let dir = work_dir().join("dialogs");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("dialogs.kza");
    fs::write(&path, DIALOG_PROGRAM).unwrap();
    let answers = dir.join("answers.txt");
    fs::write(&answers, "/home/а/хат.txt\n\n/home/а\n").unwrap();
    let env = [
        ("KZA_DIALOG_ANSWERS", answers.to_str().unwrap()),
        ("KZA_UI_TRACE", "1"),
    ];
    same_behaviour_in(&path, "dialogs-exe", "", &env);
    let out = outcome(kzrunb().arg("run").arg(&path).envs(env));
    assert_eq!(
        out.stdout, "ашылды: /home/а/хат.txt\nсақталды: ақиқат \nбума: /home/а\nтағы: \n",
        "{}",
        out.stderr
    );
    assert_eq!(
        out.stderr,
        "диалог ашу txt md\nдиалог сақтау есеп ә.txt\nдиалог бума\nдиалог ашу \n"
    );
    #[cfg(unix)]
    for program in ["zenity", "kdialog"] {
        use std::os::unix::fs::PermissionsExt;
        let bin = dir.join(program);
        fs::create_dir_all(&bin).unwrap();
        let fake = bin.join(program);
        fs::write(
            &fake,
            "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\" >> \"$DIALOG_LOG\"; done\necho -- >> \"$DIALOG_LOG\"\ncase \"$*\" in\n  *save*) exit 1 ;;\n  *directory*) echo /папка ;;\n  *) printf '/файл ә.txt\\n' ;;\nesac\n",
        )
        .unwrap();
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
        let log = dir.join(format!("{program}.log"));
        let _ = fs::remove_file(&log);
        let env = [
            ("KZA_DIALOG_PROGRAM", fake.to_str().unwrap()),
            ("DIALOG_LOG", log.to_str().unwrap()),
        ];
        same_behaviour_in(&path, &format!("dialogs-{program}-exe"), "", &env);
        let out = outcome(kzrunb().arg("run").arg(&path).envs(env));
        assert_eq!(
            out.stdout, "ашылды: /файл ә.txt\nсақталды: ақиқат \nбума: /папка\nтағы: /файл ә.txt\n",
            "{program}: {}",
            out.stderr
        );
        let args = fs::read_to_string(&log).unwrap().replace('\n', "|");
        let once = if program == "zenity" {
            "--file-selection|--file-filter=*.txt *.md|--|--file-selection|--save|--confirm-overwrite|--filename=есеп ә.txt|--|--file-selection|--directory|--|--file-selection|--|"
        } else {
            "--getopenfilename|.|*.txt *.md|--|--getsavefilename|есеп ә.txt|--|--getexistingdirectory|.|--|--getopenfilename|.|--|"
        };
        // Both runs (interpreted, compiled) asked the same, then the checked one.
        assert_eq!(args, once.repeat(3), "{program}");
    }
    #[cfg(unix)]
    {
        let none = outcome(
            kzrunb()
                .arg("run")
                .arg(&path)
                .env("KZA_DIALOG_PROGRAM", dir.join("no-such-program")),
        );
        assert_eq!(none.code, Some(1));
        assert!(
            none.stderr.contains("файл терезесі ашылмады"),
            "{}",
            none.stderr
        );
    }
}

/// The clipboard (0.9): text with line breaks, `\\` and NUL, a caught error, then a window
/// whose script copies text in «another program» (`буфер`).
const CLIPBOARD_PROGRAM: &str = r#"жаз("[" + буферден_оқы() + "]");
буферге_жаз("бір\nекі\\үш");
жаз(буферден_оқы());
буферге_жаз("нөл\0бар");
жаз(ұзындық(буферден_оқы()));
байқа {
    буферге_жаз(мәтінге(42));
    жаз(буферден_оқы() + "!");
} ұста (қате) {
    жаз("қате:", қате);
}
терезе(120, 40, "Буфер");
айнымалы кадрлар = 0;
әзірге терезе_ашық_па() {
    кадр();
    кадрлар = кадрлар + 1;
    тұрақты м = буферден_оқы();
    егер м != "42" {
        жаз(кадрлар, м);
        буферге_жаз("42");
    }
}
"#;

/// The clipboard without a window: the program's own (tests never touch the user's), the same
/// interpreted and compiled, with `KZA_UI_TRACE` showing each write.
#[test]
fn clipboard_behaves_the_same_compiled() {
    let dir = work_dir().join("clipboard");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("clipboard.kza");
    fs::write(&path, CLIPBOARD_PROGRAM).unwrap();
    let script = dir.join("script.txt");
    fs::write(
        &script,
        "2 буфер Сәлем\\nәлем 🙂\n3 буфер 42\n5 буфер  # nothing: a picture was copied\n",
    )
    .unwrap();
    let env = [
        ("KZA_UI_HEADLESS", script.to_str().unwrap()),
        ("KZA_UI_TRACE", "1"),
        // Should anything miss the program's own clipboard on macOS: not the user's.
        ("KZA_CLIPBOARD_NAME", "kz.kza.test"),
    ];
    same_behaviour_in(&path, "clipboard-exe", "", &env);
    let out = outcome(kzrunb().arg("run").arg(&path).envs(env));
    assert_eq!(
        out.stdout, "[]\nбір\nекі\\үш\n6\n42!\n2 Сәлем\nәлем 🙂\n5 \n",
        "{}",
        out.stderr
    );
    let writes: Vec<&str> = out
        .stderr
        .lines()
        .filter(|l| l.starts_with("буфер "))
        .collect();
    assert_eq!(
        writes,
        [
            "буфер бір\\nекі\\\\үш",
            "буфер нөлбар",
            "буфер 42",
            "буфер 42",
            "буфер 42"
        ]
    );
    // Linux without an X server: an error that `байқа` catches.
    #[cfg(target_os = "linux")]
    {
        let source = dir.join("unavailable.kza");
        fs::write(
            &source,
            "байқа { буферге_жаз(\"а\"); } ұста (қ) { жаз(қ); }\nбайқа { жаз(буферден_оқы()); } ұста (қ) { жаз(қ); }\n",
        )
        .unwrap();
        let nobody = work_dir().join("nobody:0");
        let env = [("DISPLAY", nobody.to_str().unwrap())];
        same_behaviour_in(&source, "clipboard-unavailable-exe", "", &env);
        let out = outcome(kzrunb().arg("run").arg(&source).envs(env));
        assert_eq!(
            out.stdout,
            "алмасу буфері ашылмады: X сервері жоқ (DISPLAY)\n".repeat(2)
        );
    }
}

/// `@терезе` with the clipboard (0.9): ⌘/Ctrl (`"пәрмен"`) + A, C, X, V, Z in `Өріс` and
/// `МәтінАлаңы`, text another program copied, the right-click menu («Қою» into an `Өріс`
/// joins the lines).
const WIDGET_CLIPBOARD_PROGRAM: &str = r#"жүкте "@терезе";

тұрақты қ = жаңа Қосымша("Буфер", 400, 300);
тұрақты ө = жаңа Өріс("Атыңыз");
тұрақты а = жаңа МәтінАлаңы();
а.көрінетін = 4;
ө.өзгергенде = функция(м: мәтін) { жаз("өріс:", м); };
а.өзгергенде = функция(м: мәтін) { жаз("алаң:", м.бөл("\n").біріктір("|")); };
қ.қос(ө).қос(а);
қ.іске_қос();
жаз("соңы:", ө.мәтіні, "/", а.мәтіні().бөл("\n").біріктір("|"));
"#;

/// The script: the field is at (16, 16), the text area at (16, 62).
const WIDGET_CLIPBOARD_SCRIPT: &str = "2 тінтуір 100 34\n2 басу\n3 жіберу\n4 мәтін Сәлем әлем
5 перне_басу пәрмен\n5 перне a\n6 перне c\n7 перне_жіберу пәрмен
8 тінтуір 100 110\n8 басу\n9 жіберу\n10 мәтін бір\n11 перне енгізу
12 перне_басу пәрмен\n12 перне v\n13 перне_жіберу пәрмен
14 буфер екі\\nжол\n14 перне_басу пәрмен\n14 перне v\n15 перне z\n16 перне_жіберу пәрмен
17 тінтуір 100 34\n17 оң_басу\n18 перне төмен\n19 перне төмен\n20 перне төмен\n21 перне енгізу
22 перне_басу пәрмен\n22 перне z\n23 перне_жіберу пәрмен
24 тінтуір 100 110\n24 басу\n25 жіберу
26 перне_басу пәрмен\n26 перне a\n27 перне x\n28 перне_жіберу пәрмен
29 перне_басу пәрмен\n29 перне z\n30 перне_жіберу пәрмен\n";

#[test]
fn widgets_use_the_clipboard_the_same_compiled() {
    let dir = work_dir().join("widget-clipboard");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("widgets.kza");
    fs::write(&path, WIDGET_CLIPBOARD_PROGRAM).unwrap();
    let script = dir.join("script.txt");
    fs::write(&script, WIDGET_CLIPBOARD_SCRIPT).unwrap();
    let env = [
        ("KZA_UI_HEADLESS", script.to_str().unwrap()),
        ("KZA_UI_TRACE", "1"),
        ("KZA_CLIPBOARD_NAME", "kz.kza.test"),
    ];
    same_behaviour_in(&path, "widget-clipboard-exe", "", &env);
    let out = outcome(kzrunb().arg("run").arg(&path).envs(env));
    assert_eq!(
        out.stdout,
        "өріс: Сәлем әлем\nалаң: бір\nалаң: бір|\nалаң: бір|Сәлем әлем\nалаң: бір|Сәлем әлемекі|жол\nалаң: бір|Сәлем әлем\nөріс: екі жол\nөріс: Сәлем әлем\nалаң: \nалаң: бір|Сәлем әлем\nсоңы: Сәлем әлем / бір|Сәлем әлем\n",
        "{}",
        out.stderr
    );
    let writes: Vec<&str> = out
        .stderr
        .lines()
        .filter(|l| l.starts_with("буфер "))
        .collect();
    assert_eq!(writes, ["буфер Сәлем әлем", "буфер бір\\nСәлем әлем"]);
}

/// The system (0.9): answers given by `KZA_SYSTEM` (tests), a file with a bad line or value
/// (the same errors), and this computer's own answers — the same interpreted and compiled.
#[test]
fn system_facts_behave_the_same_compiled() {
    let dir = work_dir().join("system");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("system.kza");
    fs::write(
        &path,
        "жаз(батарея_деңгейі(), қуатқа_қосулы_ма(), желі_бар_ма());\nжаз(жүйе_нұсқасы(), \"/\", жүйе_тілі());\nжаз(компьютер_аты(), \"/\", пайдаланушы_аты());\nжаз(экран_ені(), экран_биіктігі(), процессор_саны(), жад_көлемі(), бос_орын(\".\"));\nбайқа { жаз(бос_орын(\"жоқ-бума/жоқ\")); } ұста (қ) { жаз(қ); }\n",
    )
    .unwrap();
    let fakes = dir.join("fakes.txt");
    fs::write(
        &fakes,
        "# сынақ\nбатарея_деңгейі = 57\nқуатқа_қосулы_ма = жалған\nжелі_бар_ма=ақиқат\nжүйе_нұсқасы = Ubuntu 24.04.1 LTS # түсініктеме\nжүйе_тілі = kk-KZ\nбатарея_деңгейі = 58\nкомпьютер_аты = Сынақ-ПК\nпайдаланушы_аты = Әлия\nэкран_ені = 1440\nэкран_биіктігі = 900\nпроцессор_саны = 8\nжад_көлемі = 16384\nбос_орын = 51200\n",
    )
    .unwrap();
    let env = [("KZA_SYSTEM", fakes.to_str().unwrap())];
    same_behaviour_in(&path, "system-exe", "", &env);
    let out = outcome(kzrunb().arg("run").arg(&path).envs(env));
    assert_eq!(
        out.stdout,
        "58 жалған ақиқат\nUbuntu 24.04.1 LTS / kk-KZ\nСынақ-ПК / Әлия\n1440 900 8 16384 51200\n\"жоқ-бума/жоқ\" жоқ\n",
        "{}",
        out.stderr
    );

    for (text, words) in [
        (
            "батарея = 5\n",
            "KZA_SYSTEM 1: жол «атауы = мәні» емес не атауы белгісіз",
        ),
        (
            "\nбатарея_деңгейі = көп\n",
            "KZA_SYSTEM: батарея_деңгейі — бүтін сан керек",
        ),
        (
            "қуатқа_қосулы_ма = иә\nбатарея_деңгейі = 1\n",
            "KZA_SYSTEM: қуатқа_қосулы_ма — ақиқат не жалған керек",
        ),
        (
            // Everything before the bad line is given too: a real battery may change between
            // the two runs.
            "экран_ені = кең\nкомпьютер_аты = ПК\nбатарея_деңгейі = 5\nқуатқа_қосулы_ма = ақиқат\nжелі_бар_ма = ақиқат\nжүйе_нұсқасы = X\nжүйе_тілі = kk\nпайдаланушы_аты = а\n",
            "KZA_SYSTEM: экран_ені — бүтін сан керек",
        ),
    ] {
        let bad = dir.join("bad.txt");
        fs::write(&bad, text).unwrap();
        let env = [("KZA_SYSTEM", bad.to_str().unwrap())];
        same_behaviour_in(&path, "system-bad-exe", "", &env);
        let out = outcome(kzrunb().arg("run").arg(&path).envs(env));
        assert!(out.stderr.contains(words), "{text}: {}", out.stderr);
    }
    let missing = dir.join("no-such-file.txt");
    let env = [("KZA_SYSTEM", missing.to_str().unwrap())];
    same_behaviour_in(&path, "system-missing-exe", "", &env);

    // This computer's answers: the same both ways (the battery only within its range: it may
    // change between the runs).
    let real = dir.join("real.kza");
    fs::write(
        &real,
        "тұрақты б = батарея_деңгейі();\nжаз(б >= -1 және б <= 100, желі_бар_ма() == желі_бар_ма());\nжаз(жүйе_нұсқасы(), \"/\", жүйе_тілі());\nжаз(экран_ені() >= 0, экран_биіктігі() >= 0, процессор_саны() >= 1, жад_көлемі() > 0, бос_орын(\".\") >= 0);\nжаз(компьютер_аты(), \"/\", пайдаланушы_аты(), \"/\", экран_ені(), экран_биіктігі(), процессор_саны(), жад_көлемі());\n",
    )
    .unwrap();
    same_behaviour_at(&real, "system-real-exe", "");
    let out = outcome(kzrunb().arg("run").arg(&real));
    let lines: Vec<&str> = out.stdout.lines().collect();
    assert_eq!(lines[0], "ақиқат ақиқат", "{}", out.stderr);
    assert_eq!(
        lines[2], "ақиқат ақиқат ақиқат ақиқат ақиқат",
        "{}",
        out.stderr
    );
    let facts: Vec<&str> = lines[3].split(" / ").collect();
    assert_eq!(facts.len(), 3, "{}", lines[3]);
    assert!(!facts[1].is_empty(), "the user's name");
    if cfg!(target_os = "macos") {
        // The logical processors, as std counts them here.
        let cpus = std::thread::available_parallelism().unwrap().get();
        assert!(
            facts[2].split(' ').nth(2) == Some(&cpus.to_string()),
            "{}",
            facts[2]
        );
    }
    // The free space, which other programs change between the runs: within 256 MB.
    let free = dir.join("free.kza");
    fs::write(&free, "жаз(бос_орын(\".\"));\n").unwrap();
    if let Some(exe) = build(&free, "system-free-exe") {
        let mb = |out: Outcome| -> i64 { out.stdout.trim().parse().expect(&out.stderr) };
        let interpreted = mb(outcome(kzrunb().arg("run").arg(&free)));
        let compiled = mb(outcome(&mut native(&exe)));
        assert!(
            interpreted >= 0 && (interpreted - compiled).abs() <= 256,
            "{interpreted} {compiled}"
        );
    }
    let expected = if cfg!(target_os = "macos") {
        "macOS"
    } else if cfg!(windows) {
        "Windows"
    } else {
        ""
    };
    assert!(
        lines[1].starts_with(expected) && !lines[1].starts_with(" /"),
        "{}",
        lines[1]
    );
}

/// `аргументтер()`, `орта_айнымалысы`, `жүйеде_аш` (0.9): the same interpreted
/// (`kzrunb run p.kza а б`) and compiled (`./p а б`); opening checks what it opens, never
/// opens anything without a window (`KZA_UI_HEADLESS`, traced), and opens with
/// `KZA_OPEN_PROGRAM` when it is set.
#[test]
fn arguments_variables_and_opening_behave_the_same_compiled() {
    let dir = work_dir().join("arguments");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("args.kza");
    fs::write(dir.join("бағдарлама.exe"), "").unwrap();
    fs::write(dir.join("хат.txt"), "сәлем").unwrap();
    let d = dir.to_str().unwrap().replace('\\', "/");
    fs::write(
        &path,
        format!(
            "жаз(аргументтер(), ұзындық(аргументтер()));\nжаз(\"[\" + орта_айнымалысы(\"KZA_TEST_VAR\") + \"]\", \"[\" + орта_айнымалысы(\"KZA_ЖОҚ_АЙНЫМАЛЫ\") + \"]\", \"[\" + орта_айнымалысы(\"a=b\") + \"]\");\nжүйеде_аш(\"https://kza.kz/сабақ?а=1\");\nжүйеде_аш(\"{d}/хат.txt\");\nжүйеде_аш(\"{d}\");\nүшін нәрсе ішінде [\"{d}/жоқ.txt\", \"ftp://kza.kz\", \"{d}/бағдарлама.exe\"] {{\n    байқа {{ жүйеде_аш(нәрсе); }} ұста (қ) {{ жаз(қ); }}\n}}\n"
        ),
    )
    .unwrap();
    let script = dir.join("none.txt");
    fs::write(&script, "").unwrap();
    let args = ["бір", "екі үш", "--төрт"];
    let env = [
        ("KZA_TEST_VAR", "сәлем, әлем"),
        ("KZA_UI_HEADLESS", script.to_str().unwrap()),
        ("KZA_UI_TRACE", "1"),
    ];
    let interpreted = outcome(kzrunb().arg("run").arg(&path).args(args).envs(env));
    let expected = format!(
        "[\"бір\", \"екі үш\", \"--төрт\"] 3\n[сәлем, әлем] [] []\n'{d}/жоқ.txt' ашылмады: тек http:// не https:// адрес, бар файл не бума ашылады\n'ftp://kza.kz' ашылмады: тек http:// не https:// адрес, бар файл не бума ашылады\n'{d}/бағдарлама.exe' ашылмады: бағдарламаны іске қосуға болмайды\n"
    );
    assert_eq!(interpreted.stdout, expected, "{}", interpreted.stderr);
    assert_eq!(
        interpreted.stderr,
        format!("ашу https://kza.kz/сабақ?а=1\nашу {d}/хат.txt\nашу {d}\n")
    );
    let Some(exe) = build(&path, "args-exe") else {
        return;
    };
    let native = outcome(native(&exe).args(args).envs(env));
    assert_eq!(native, interpreted);

    // Opening with a program of the tests' own: what it was given, both ways.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let opener = dir.join("opener.sh");
        fs::write(
            &opener,
            "#!/bin/sh\nprintf '%s\\n' \"$1\" >> \"$OPEN_LOG\"\ncase \"$1\" in *.txt) exit 0 ;; https*) exit 0 ;; *) exit 3 ;; esac\n",
        )
        .unwrap();
        fs::set_permissions(&opener, fs::Permissions::from_mode(0o755)).unwrap();
        let log = dir.join("open.log");
        let _ = fs::remove_file(&log);
        let program = dir.join("open.kza");
        fs::write(
            &program,
            format!("жүйеде_аш(\"https://kza.kz\");\nжүйеде_аш(\"{d}/хат.txt\");\nбайқа {{ жүйеде_аш(\"{d}\"); }} ұста (қ) {{ жаз(қ); }}\n"),
        )
        .unwrap();
        let env = [
            ("KZA_OPEN_PROGRAM", opener.to_str().unwrap()),
            ("OPEN_LOG", log.to_str().unwrap()),
        ];
        same_behaviour_in(&program, "open-exe", "", &env);
        let out = outcome(kzrunb().arg("run").arg(&program).envs(env));
        assert_eq!(out.stdout, format!("'{d}' ашылмады\n"));
        let opened = fs::read_to_string(&log).unwrap();
        // Three runs: interpreted and compiled by same_behaviour_in, then the checked one.
        let once = format!("https://kza.kz\n{d}/хат.txt\n{d}\n");
        assert_eq!(opened, once.repeat(3));
    }
}

/// The system's clipboard on macOS, for `KZA_UI_REAL=1`: a pasteboard of the test's own
/// (`KZA_CLIPBOARD_NAME`), so the user's stays as it was; interpreted (the window's thread
/// reads it) and compiled.
#[test]
fn real_clipboard_behaves_the_same_compiled() {
    if !cfg!(target_os = "macos") || env::var_os("KZA_UI_REAL").is_none() {
        eprintln!("skipped: the real clipboard needs KZA_UI_REAL=1 on macOS");
        return;
    }
    let dir = work_dir().join("real-clipboard");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("clipboard.kza");
    fs::write(
        &path,
        "буферге_жаз(\"Сәлем,\\nәлем! 🙂\\r\\nсоңы\");\nжаз(буферден_оқы());\nбуферге_жаз(\"\");\nжаз(\"[\" + буферден_оқы() + \"]\");\n",
    )
    .unwrap();
    let env = [("KZA_CLIPBOARD_NAME", "kz.kza.test")];
    same_behaviour_in(&path, "real-clipboard-exe", "", &env);
    let out = outcome(kzrunb().arg("run").arg(&path).envs(env));
    assert_eq!(out.stdout, "Сәлем,\nәлем! 🙂\nсоңы\n[]\n", "{}", out.stderr);
}

/// Real file dialogs on macOS, for `KZA_UI_REAL=1`: each panel opens, closes by itself
/// (`KZA_DIALOG_CLOSE_AFTER`) without taking the focus, and counts as cancelled — interpreted
/// and compiled.
#[test]
fn real_file_dialogs_close_by_themselves() {
    if !cfg!(target_os = "macos") || env::var_os("KZA_UI_REAL").is_none() {
        eprintln!("skipped: real dialogs need KZA_UI_REAL=1 on macOS");
        return;
    }
    let dir = work_dir().join("real-dialogs");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("dialogs.kza");
    fs::write(&path, DIALOG_PROGRAM).unwrap();
    let expected = "ашылды: \nсақталды: ақиқат \nбума: \nтағы: \n";
    let started = std::time::Instant::now();
    let out = outcome(
        kzrunb()
            .arg("run")
            .arg(&path)
            .env("KZA_DIALOG_CLOSE_AFTER", "300"),
    );
    assert_eq!(out.stdout, expected, "{}", out.stderr);
    // Four panels, each open until it closed itself.
    assert!(
        started.elapsed().as_secs_f64() > 1.1,
        "{:?}",
        started.elapsed()
    );
    if let Some(exe) = build(&path, "real-dialogs-exe") {
        let started = std::time::Instant::now();
        let out = outcome(native(&exe).env("KZA_DIALOG_CLOSE_AFTER", "300"));
        assert_eq!(out.stdout, expected, "{}", out.stderr);
        assert!(
            started.elapsed().as_secs_f64() > 1.1,
            "{:?}",
            started.elapsed()
        );
    }
}

/// Real windows on macOS and Windows, for `KZA_UI_REAL=1` (a machine with a screen): the
/// window opens without taking the focus, shows 30 frames and closes by itself
/// (`KZA_UI_FRAMES`); the interpreter's frames are the executable's. `оқиға_күт()` does not
/// wait in a test window.
#[test]
fn real_windows() {
    if !cfg!(any(unix, windows)) || env::var_os("KZA_UI_REAL").is_none() {
        eprintln!("skipped: real windows need KZA_UI_REAL=1 (and on Linux an X server)");
        return;
    }
    let dir = work_dir().join("ui");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("ui_real.kza");
    fs::write(
        &path,
        "терезе(320, 200, \"KZA сынақ терезесі\");\n\
         айнымалы х = 0.0;\n\
         әзірге терезе_ашық_па() {\n\
             фон(\"#0d1117\");\n\
             шеңбер(х, 100, 25, \"қызыл\");\n\
             мәтін_сал(\"Сәлем, терезе!\", 12, 12, 18, \"ақ\", ақиқат);\n\
             х = х + 5;\n\
             егер х > 160 { оқиға_күт(); } әйтпесе { кадр(); }\n\
         }\n\
         жаз(терезе_ені(), терезе_биіктігі());\n",
    )
    .unwrap();
    let vars = [("KZA_UI_FRAMES", "30"), ("KZA_UI_TRACE", "1")];
    same_behaviour_in(&path, "ui_real", "", &vars);
    let out = outcome(
        kzrunb()
            .arg("run")
            .arg(&path)
            .env_remove("KZA_UI_HEADLESS")
            .envs(vars),
    );
    assert_eq!(out.code, Some(0), "{}", out.stderr);
    assert_eq!(out.stdout, "320 200\n");
    assert_eq!(
        out.stderr
            .lines()
            .filter(|l| l.starts_with("кадр "))
            .count(),
        30
    );

    // `оқиға_күт(мс)` (0.10): a test window does not wait for input, but its limit holds.
    let timer = dir.join("ui_real_timer.kza");
    fs::write(
        &timer,
        "терезе(240, 100, \"KZA таймер сынағы\");\nтұрақты басы = уақыт();\nайнымалы н = 0;\nәзірге терезе_ашық_па() {\n    фон(\"#0d1117\");\n    мәтін_сал(мәтінге(н), 12, 12, 18, \"ақ\");\n    н = н + 1;\n    оқиға_күт(60);\n}\nжаз(н, уақыт() - басы >= 200);\n",
    )
    .unwrap();
    let vars = [("KZA_UI_FRAMES", "8")];
    same_behaviour_in(&timer, "ui_real_timer", "", &vars);
    let out = outcome(
        kzrunb()
            .arg("run")
            .arg(&timer)
            .env_remove("KZA_UI_HEADLESS")
            .envs(vars),
    );
    assert_eq!(out.code, Some(0), "{}", out.stderr);
    assert_eq!(out.stdout, "8 ақиқат\n");

    // Several windows (0.10): a palette owned by the main window, each with its frames.
    let two = dir.join("ui_real_two.kza");
    fs::write(
        &two,
        "терезе(240, 120, \"KZA: негізгі\");\nтұрақты екі = терезе_аш(160, 90, \"KZA: палитра\", 1);\nайнымалы н = 0;\nәзірге терезе_ашық_па(1) {\n    терезені_таңда(1);\n    фон(\"#0d1117\");\n    мәтін_сал(\"Негізгі \" + мәтінге(н), 12, 12, 18, \"ақ\");\n    терезені_таңда(екі);\n    фон(\"#2f8fb5\");\n    мәтін_сал(\"Палитра\", 12, 12, 16, \"ақ\");\n    н = н + 1;\n    оқиға_күт(30);\n}\nтерезені_таңда(екі);\nжаз(н, терезе_ені(), терезе_биіктігі());\n",
    )
    .unwrap();
    let vars = [("KZA_UI_FRAMES", "10"), ("KZA_UI_TRACE", "1")];
    same_behaviour_in(&two, "ui_real_two", "", &vars);
    let out = outcome(
        kzrunb()
            .arg("run")
            .arg(&two)
            .env_remove("KZA_UI_HEADLESS")
            .envs(vars),
    );
    // Several windows on the screen: macOS, Windows and X11.
    assert_eq!(out.code, Some(0), "{}", out.stderr);
    assert_eq!(out.stdout, "10 160 90\n");
    let palette = |l: &&str| l.starts_with("кадр ") && l.contains(" @2 ");
    assert_eq!(out.stderr.lines().filter(palette).count(), 10);

    // `@терезе` (0.10): a palette and a modal window that timers open and close.
    let app = dir.join("ui_real_app.kza");
    fs::write(
        &app,
        "жүкте \"@терезе\";\nтұрақты қ = жаңа Қосымша(\"KZA: қосымша\", 260, 140);\nқ.қос(жаңа Жазу(\"Негізгі терезе\"));\nтұрақты палитра = жаңа Терезе(\"KZA: палитра\", 160, 100);\nпалитра.қос(жаңа Жазу(\"Палитра\"));\nпалитра.көрсет();\nтұрақты баптаулар = жаңа Терезе(\"KZA: баптаулар\", 200, 100);\nбаптаулар.қос(жаңа Жазу(\"Модаль\"));\nайнымалы рет = 0;\nайнымалы бірінші: Таймер = бос;\nбірінші = қ.таймер_қос(100, функция() {\n    бірінші.тоқтат();\n    қ.модаль_көрсет(баптаулар);\n    жаз(\"модаль жабылды\", рет);\n    қ.жап();\n});\nқ.таймер_қос(50, функция() {\n    егер баптаулар.ашық_па() {\n        рет = рет + 1;\n        егер рет == 3 {\n            баптаулар.жап();\n        }\n    }\n});\nқ.іске_қос();\nжаз(\"бітті\", палитра.ашық_па(), баптаулар.ашық_па());\n",
    )
    .unwrap();
    let vars = [("KZA_UI_FRAMES", "200")];
    same_behaviour_in(&app, "ui_real_app", "", &vars);
    let out = outcome(
        kzrunb()
            .arg("run")
            .arg(&app)
            .env_remove("KZA_UI_HEADLESS")
            .env("KZA_UI_TRACE", "1")
            .envs(vars),
    );
    assert_eq!(out.code, Some(0), "{}", out.stderr);
    assert_eq!(out.stdout, "модаль жабылды 3\nбітті жалған жалған\n");
    // Each frame calls a timer once: the modal window draws before the second and the third
    // tick (the third closes it), however slowly the windows open.
    let modal = |l: &&str| l.starts_with("кадр ") && l.contains(" @3 ");
    assert!(
        out.stderr.lines().filter(modal).count() >= 2,
        "{}",
        out.stderr
    );
}

/// `оқиға_күт(мс)` (0.10) without a window: the frames with nothing in the script sleep their
/// limit, a frame with input does not; a limit below 0 is an error — the same both ways.
#[test]
fn waiting_with_a_limit_behaves_the_same_compiled() {
    let dir = work_dir().join("wait-limit");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("wait.kza");
    fs::write(
        &path,
        "терезе(100, 80, \"т\");\nтұрақты басы = уақыт();\nайнымалы кадрлар = 0;\nәзірге терезе_ашық_па() {\n    оқиға_күт(200);\n    кадрлар += 1;\n}\nтұрақты өтті = уақыт() - басы;\nжаз(кадрлар, өтті >= 580, өтті < 3000);\nбайқа { оқиға_күт(-1); } ұста (қ) { жаз(қ); }\nоқиға_күт(-5);\n",
    )
    .unwrap();
    let script = dir.join("script.txt");
    fs::write(&script, "3 тінтуір 5 5\n5 жабу\n").unwrap();
    let env = [("KZA_UI_HEADLESS", script.to_str().unwrap())];
    same_behaviour_in(&path, "wait-limit-exe", "", &env);
    let out = outcome(kzrunb().arg("run").arg(&path).envs(env));
    // Frames 1, 2 and 4 sleep (3 has input, 5 closes): 600 ms at least.
    assert_eq!(
        out.stdout,
        format!("5 ақиқат ақиқат\n{}\n", kza::ui::session::BAD_WAIT)
    );
    assert!(
        out.stderr.contains(kza::ui::session::BAD_WAIT),
        "{}",
        out.stderr
    );
    assert_eq!(out.code, Some(1));
}

/// Timers in `@терезе` (0.10): a window nobody touches still ticks — three ticks of 100 ms
/// change a label and close the window, a timer stops itself; a timer that opens a message
/// is not called again inside it, while the others go on. The same both ways (the frames
/// depend on the clock: only what the program prints is compared).
#[test]
fn timers_behave_the_same_compiled() {
    let dir = work_dir().join("timers");
    fs::create_dir_all(&dir).unwrap();
    let script = dir.join("script.txt");
    fs::write(&script, "1000 жабу\n").unwrap();
    let env = [("KZA_UI_HEADLESS", script.to_str().unwrap())];
    for (name, program, expected) in [
        (
            "ticks",
            "жүкте \"@терезе\";\nтұрақты жазу = жаңа Жазу(\"0\");\nайнымалы рет = 0;\nайнымалы бір_рет = 0;\nтұрақты қ = жаңа Қосымша(\"Таймер\", 200, 100);\nқ.қос(жазу);\nтұрақты т = қ.таймер_қос(100, функция() {\n    рет = рет + 1;\n    жазу.мәтіні = мәтінге(рет);\n    егер рет == 3 {\n        қ.жап();\n    }\n});\nайнымалы екінші: Таймер = бос;\nекінші = қ.таймер_қос(50, функция() {\n    бір_рет = бір_рет + 1;\n    екінші.тоқтат();\n});\nтұрақты басы = уақыт();\nқ.іске_қос();\nтұрақты өтті = уақыт() - басы;\nжаз(рет, бір_рет, жазу.мәтіні, т.тоқтатылды, екінші.тоқтатылды, өтті >= 280, өтті < 5000);\n",
            "3 1 3 жалған ақиқат ақиқат ақиқат\n",
        ),
        (
            "message",
            "жүкте \"@терезе\";\nайнымалы рет = 0;\nайнымалы хабар = 0;\nтұрақты қ = жаңа Қосымша(\"Таймер\", 300, 200);\nқ.қос(жаңа Жазу(\"...\"));\nқ.таймер_қос(100, функция() {\n    рет = рет + 1;\n    егер рет == 3 {\n        қ.жап();\n    }\n});\nқ.таймер_қос(30, функция() {\n    хабар = хабар + 1;\n    қ.хабар_көрсет(\"Хабар\", \"Таймерлер жүріп тұр\");\n});\nқ.іске_қос();\nжаз(рет, хабар);\n",
            "3 1\n",
        ),
    ] {
        let path = dir.join(format!("{name}.kza"));
        fs::write(&path, program).unwrap();
        let interpreted = outcome(kzrunb().arg("run").arg(&path).envs(env));
        assert_eq!(interpreted.stdout, expected, "{name}: {}", interpreted.stderr);
        assert_eq!(interpreted.code, Some(0), "{name}");
        if let Some(exe) = build(&path, &format!("timers-{name}")) {
            let native = outcome(native(&exe).envs(env));
            assert_eq!(native.stdout, expected, "{name} (exe): {}", native.stderr);
        }
    }
}

/// Cameras (0.10) with the stand-in (`KZA_CAMERA_FAKE`): the list, turning on (twice is
/// once), the frames drawn every frame and at a size, a snapshot at the third frame, turning
/// off, and every error — the same output, frames and PNG bytes from `kzrunb run` and the
/// compiled program. Without the stand-in and without a window there is no camera at all
/// (tests never turn on a real one). A program with a camera but no window works too; built
/// with `--app`, its `Info.plist` says why it wants the camera.
#[test]
fn cameras_behave_the_same_compiled() {
    let dir = work_dir().join("cameras");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("camera.kza");
    fs::write(&path, include_str!("camera.kza")).unwrap();
    let script = dir.join("script.txt");
    fs::write(&script, "6 жабу\n").unwrap();
    let (here, there) = (dir.join("run"), dir.join("exe"));
    fs::create_dir_all(&here).unwrap();
    fs::create_dir_all(&there).unwrap();
    let env = [
        ("KZA_CAMERA_FAKE", "1"),
        ("KZA_UI_HEADLESS", script.to_str().unwrap()),
        ("KZA_UI_TRACE", "1"),
    ];
    let interpreted = outcome(kzrunb().arg("run").arg(&path).current_dir(&here).envs(env));
    assert_eq!(
        interpreted.stdout,
        "[\"KZA сынақ камерасы\"]\nкамера:0 320 240 камера:0\n\"камера:0\" — камера қосылмаған\n5 нөмірлі камера жоқ\n\"сурет.png\" — камера емес: камера_қос(...) берген атау керек\n\"камера:01\" — камера емес: камера_қос(...) берген атау керек\n\"камера:7\" — камера қосылмаған\n320 240\n",
        "{}",
        interpreted.stderr
    );
    // The stand-in's frame 2 (the third frame): bars moved two places, the number in squares.
    let snapshot = kza::ui::image::decode(&fs::read(here.join("сурет.png")).unwrap()).unwrap();
    assert_eq!(snapshot.pixels, kza::media::fake_frame(2));
    let frames: Vec<&str> = interpreted
        .stderr
        .lines()
        .filter(|l| l.starts_with("кадр "))
        .map(|l| l.rsplit(' ').next().unwrap())
        .collect();
    assert_eq!(frames.len(), 6);
    assert!(
        frames.windows(2).all(|w| w[0] != w[1]),
        "each frame shows the next"
    );
    if let Some(exe) = build(&path, "cameras-exe") {
        let native = outcome(native(&exe).current_dir(&there).envs(env));
        assert_eq!(native, interpreted);
        assert_eq!(
            fs::read(there.join("сурет.png")).unwrap(),
            fs::read(here.join("сурет.png")).unwrap()
        );
    }
    let nothing = "жаз(камералар());\nбайқа { камера_қос(); } ұста (қ) { жаз(қ); }\n";
    let empty = dir.join("empty.txt");
    fs::write(&empty, "").unwrap();
    let none = dir.join("none.kza");
    fs::write(&none, nothing).unwrap();
    same_behaviour_in(
        &none,
        "cameras_none",
        "",
        &[("KZA_UI_HEADLESS", empty.to_str().unwrap())],
    );
    let out = outcome(
        kzrunb()
            .arg("run")
            .arg(&none)
            .env("KZA_UI_HEADLESS", &empty),
    );
    assert_eq!(out.stdout, "[]\nкамера жоқ\n");
    let console = dir.join("console.kza");
    // In the test's folder: both runs start in the current one.
    let shot = dir
        .join("алғашқы.png")
        .display()
        .to_string()
        .replace('\\', "/");
    fs::write(
        &console,
        format!("тұрақты к = камера_қос();\nсуретке_түсір(к, \"{shot}\");\nжаз(файл_бар_ма(\"{shot}\"));\n"),
    )
    .unwrap();
    same_behaviour_in(&console, "cameras_console", "", &[("KZA_CAMERA_FAKE", "1")]);
    if cfg!(target_os = "macos") {
        let app = dir.join("Камера");
        let made = outcome(
            kzrunb()
                .arg("build")
                .arg(&path)
                .arg("--app")
                .arg("-o")
                .arg(&app),
        );
        assert_eq!(made.code, Some(0), "{}", made.stderr);
        let plist = fs::read_to_string(dir.join("Камера.app/Contents/Info.plist")).unwrap();
        assert!(
            plist.contains("<key>NSCameraUsageDescription</key>"),
            "{plist}"
        );
        assert!(!plist.contains("NSMicrophoneUsageDescription"), "{plist}");
    }
}

/// Sound (0.10) with the stand-in microphone (`KZA_MIC_FAKE`, a 440 Hz tone): a recording over
/// five frames and `күт(100)` — 5 × 735 + 4410 samples, the tone's first ones — its level
/// while it runs, a second recording refused, stopping twice, playing (silently: only
/// `KZA_UI_TRACE` tells), every error, and a recording the program leaves running, written
/// when it ends — the same output and WAV bytes from `kzrunb run` and the compiled program.
/// Without the stand-in and without a window there is no microphone. Built with `--app`, a
/// program that records says why in `Info.plist`.
#[test]
fn sounds_behave_the_same_compiled() {
    let dir = work_dir().join("sounds");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let tone: Vec<i16> = (0..22050)
        .map(|i| {
            (12000.0
                * (i as f64 / 22050.0)
                * (std::f64::consts::TAU * 440.0 * i as f64 / 44100.0).sin()) as i16
        })
        .collect();
    let fake = dir.join("fake.wav");
    fs::write(&fake, kza::media::sound::wav_bytes(&tone)).unwrap();
    let path = dir.join("sound.kza");
    fs::write(&path, include_str!("sound.kza")).unwrap();
    let script = dir.join("script.txt");
    fs::write(&script, "5 жабу\n").unwrap();
    let (here, there) = (dir.join("run"), dir.join("exe"));
    fs::create_dir_all(&here).unwrap();
    fs::create_dir_all(&there).unwrap();
    let env = [
        ("KZA_MIC_FAKE", fake.to_str().unwrap()),
        ("KZA_UI_HEADLESS", script.to_str().unwrap()),
        ("KZA_UI_TRACE", "1"),
    ];
    let interpreted = outcome(kzrunb().arg("run").arg(&path).current_dir(&here).envs(env));
    assert_eq!(
        interpreted.stdout,
        "жалған 0\nақиқат 44\nжазу жүріп жатыр: алдымен жазуды_тоқтат()\nдеңгей 2\nдеңгей 13\nжалған 16214\n\"жоқ.wav\" жоқ\n\"мәтін.wav\" — WAV емес\n\"жоқ_бума/а.wav\" — оның бумасы жоқ\nжалған\n",
        "{}",
        interpreted.stderr
    );
    assert!(
        interpreted.stderr.contains("\nдыбыс жазба.wav 183\n"),
        "{}",
        interpreted.stderr
    );
    let recorded = kza::media::sound::parse_wav(&fs::read(here.join("жазба.wav")).unwrap())
        .ok()
        .unwrap();
    assert_eq!(
        (recorded.channels, recorded.rate, recorded.bits),
        (1, 44_100, 16)
    );
    let samples: Vec<i16> = recorded
        .data
        .chunks(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect();
    assert_eq!(samples, tone[..8085]);
    // Left running: 20 ms of `күт`, written when the program ended.
    assert_eq!(fs::read(here.join("соңы.wav")).unwrap().len(), 44 + 882 * 2);
    if let Some(exe) = build(&path, "sounds-exe") {
        let native = outcome(native(&exe).current_dir(&there).envs(env));
        assert_eq!(native, interpreted);
        for name in ["жазба.wav", "соңы.wav"] {
            assert_eq!(
                fs::read(there.join(name)).unwrap(),
                fs::read(here.join(name)).unwrap(),
                "{name}"
            );
        }
    }
    let empty = dir.join("empty.txt");
    fs::write(&empty, "").unwrap();
    let none = dir.join("none.kza");
    fs::write(&none, "байқа { микрофон_жазу(\"а.wav\"); } ұста (қ) { жаз(қ); }\nжаз(жазып_жатыр_ма(), дыбыс_деңгейі());\n").unwrap();
    same_behaviour_in(
        &none,
        "sounds_none",
        "",
        &[("KZA_UI_HEADLESS", empty.to_str().unwrap())],
    );
    let out = outcome(
        kzrunb()
            .arg("run")
            .arg(&none)
            .env("KZA_UI_HEADLESS", &empty),
    );
    assert_eq!(out.stdout, "микрофон жоқ\nжалған 0\n");
    if cfg!(target_os = "macos") {
        let app = dir.join("Дыбыс");
        let made = outcome(
            kzrunb()
                .arg("build")
                .arg(&path)
                .arg("--app")
                .arg("-o")
                .arg(&app),
        );
        assert_eq!(made.code, Some(0), "{}", made.stderr);
        let plist = fs::read_to_string(dir.join("Дыбыс.app/Contents/Info.plist")).unwrap();
        assert!(
            plist.contains("<key>NSMicrophoneUsageDescription</key>"),
            "{plist}"
        );
        assert!(!plist.contains("NSCameraUsageDescription"), "{plist}");
    }
}

/// Video (0.10): the stand-in camera and microphone into `.mov` — a frame when recording
/// starts and one at each of 30 frames, the sound of those frames (30 × 735 samples); a second
/// recording refused — the same output and file bytes from `kzrunb run` and the compiled
/// program; the file's boxes in order (`ftyp`, `mdat` of the right size, `moov` with 31
/// frames and 22 050 samples). Without a microphone a video has no sound track; a camera
/// that is off is an error. Built with `--app`, it says why it wants both.
#[test]
fn videos_behave_the_same_compiled() {
    let dir = work_dir().join("videos");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let tone: Vec<i16> = (0..44100)
        .map(|i| ((i * 37) % 2000 - 1000) as i16)
        .collect();
    let fake = dir.join("fake.wav");
    fs::write(&fake, kza::media::sound::wav_bytes(&tone)).unwrap();
    let path = dir.join("video.kza");
    fs::write(&path, include_str!("video.kza")).unwrap();
    let script = dir.join("script.txt");
    fs::write(&script, "30 жабу\n").unwrap();
    let (here, there, silent) = (dir.join("run"), dir.join("exe"), dir.join("silent"));
    for d in [&here, &there, &silent] {
        fs::create_dir_all(d).unwrap();
    }
    let env = [
        ("KZA_CAMERA_FAKE", "1"),
        ("KZA_MIC_FAKE", fake.to_str().unwrap()),
        ("KZA_UI_HEADLESS", script.to_str().unwrap()),
        ("KZA_UI_TRACE", "1"),
    ];
    let interpreted = outcome(kzrunb().arg("run").arg(&path).current_dir(&here).envs(env));
    assert_eq!(
        interpreted.stdout, "ақиқат\nжазу жүріп жатыр: алдымен жазуды_тоқтат()\nжалған ақиқат\n",
        "{}",
        interpreted.stderr
    );
    let movie = fs::read(here.join("бейне.mov")).unwrap();
    // The boxes: ftyp, mdat (its 64-bit size), then moov to the end.
    assert_eq!(&movie[4..12], b"ftypqt  ");
    assert_eq!(&movie[24..28], b"mdat");
    let mdat = u64::from_be_bytes(movie[28..36].try_into().unwrap()) as usize;
    let moov = 20 + mdat;
    assert_eq!(&movie[moov + 4..moov + 8], b"moov");
    assert_eq!(
        u32::from_be_bytes(movie[moov..moov + 4].try_into().unwrap()) as usize,
        movie.len() - moov
    );
    let counts: Vec<u32> = movie
        .windows(4)
        .enumerate()
        .filter(|(_, w)| *w == b"stsz")
        .map(|(at, _)| u32::from_be_bytes(movie[at + 12..at + 16].try_into().unwrap()))
        .collect();
    assert_eq!(counts, [31, 30 * 735]);
    // The sound is the stand-in's first samples, right before moov.
    let sound = &movie[moov - 30 * 735 * 2..moov];
    assert_eq!(
        sound[..4],
        [tone[0].to_le_bytes(), tone[1].to_le_bytes()].concat()[..]
    );
    if let Some(exe) = build(&path, "videos-exe") {
        let native = outcome(native(&exe).current_dir(&there).envs(env));
        assert_eq!(native, interpreted);
        assert_eq!(fs::read(there.join("бейне.mov")).unwrap(), movie);
    }
    // No microphone: a video without sound.
    let quiet = outcome(
        kzrunb()
            .arg("run")
            .arg(&path)
            .current_dir(&silent)
            .env("KZA_CAMERA_FAKE", "1")
            .env("KZA_UI_HEADLESS", &script),
    );
    assert_eq!(quiet.code, Some(0), "{}", quiet.stderr);
    let movie = fs::read(silent.join("бейне.mov")).unwrap();
    assert_eq!(movie.windows(4).filter(|w| *w == b"trak").count(), 1);
    assert!(!movie.windows(4).any(|w| w == b"sowt"));
    let off = dir.join("off.kza");
    fs::write(
        &off,
        "тұрақты к = камера_қос();\nкамера_тоқтат(к);\nбайқа { бейне_жазу(к, \"а.mov\"); } ұста (қ) { жаз(қ); }\nбайқа { бейне_жазу(\"сурет.png\", \"а.mov\"); } ұста (қ) { жаз(қ); }\nжаз(жазып_жатыр_ма(), файл_бар_ма(\"а.mov\"));\n",
    )
    .unwrap();
    same_behaviour_in(&off, "videos_off", "", &[("KZA_CAMERA_FAKE", "1")]);
    let out = outcome(
        kzrunb()
            .arg("run")
            .arg(&off)
            .current_dir(&dir)
            .env("KZA_CAMERA_FAKE", "1"),
    );
    assert_eq!(
        out.stdout,
        "\"камера:0\" — камера қосылмаған\n\"сурет.png\" — камера емес: камера_қос(...) берген атау керек\nжалған жалған\n"
    );
    if cfg!(target_os = "macos") {
        let app = dir.join("Бейне");
        let made = outcome(
            kzrunb()
                .arg("build")
                .arg(&path)
                .arg("--app")
                .arg("-o")
                .arg(&app),
        );
        assert_eq!(made.code, Some(0), "{}", made.stderr);
        let plist = fs::read_to_string(dir.join("Бейне.app/Contents/Info.plist")).unwrap();
        assert!(
            plist.contains("NSCameraUsageDescription")
                && plist.contains("NSMicrophoneUsageDescription")
        );
    }
}

/// The camera example (`examples/kamera.kza`, 0.10) with the stand-in camera and microphone:
/// a snapshot, a sound recorded and stopped, a video recorded and stopped (the buttons' words
/// change), the snapshot chosen in the gallery (its picture shows), the sound chosen (it
/// plays) — the same output, frames and files (PNG, WAV, MOV) from `kzrunb run` and the
/// compiled program.
#[test]
fn camera_example_behaves_the_same_compiled() {
    let dir = work_dir().join("camera-example");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let tone: Vec<i16> = (0..44100)
        .map(|i| ((i * 53) % 3000 - 1500) as i16)
        .collect();
    let fake = dir.join("fake.wav");
    fs::write(&fake, kza::media::sound::wav_bytes(&tone)).unwrap();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/kamera.kza");
    let script = dir.join("script.txt");
    fs::write(&script, include_str!("kamera-script.txt")).unwrap();
    let data = dir.join("data");
    let env = [
        ("KZA_CAMERA_FAKE", "1"),
        ("KZA_MIC_FAKE", fake.to_str().unwrap()),
        ("KZA_UI_HEADLESS", script.to_str().unwrap()),
        ("KZA_UI_TRACE", "1"),
        ("KZA_DATA_HOME", data.to_str().unwrap()),
    ];
    let files = |data: &Path| -> Vec<(String, Vec<u8>)> {
        let folder = data.join("Камера");
        let mut names: Vec<String> = fs::read_dir(&folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
            .into_iter()
            .map(|n| (n.clone(), fs::read(folder.join(&n)).unwrap()))
            .collect()
    };
    let interpreted = outcome(kzrunb().arg("run").arg(&path).envs(env));
    assert_eq!(
        interpreted.stdout, "Камера: 3 файл\n",
        "{}",
        interpreted.stderr
    );
    let wav = data.join("Камера").join("дыбыс-1.wav");
    assert!(
        interpreted
            .stderr
            .contains(&format!("дыбыс {} ", wav.display())),
        "{}",
        interpreted.stderr
    );
    let made = files(&data);
    let names: Vec<&str> = made.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["бейне-1.mov", "дыбыс-1.wav", "сурет-1.png"]);
    assert_eq!(&made[0].1[4..12], b"ftypqt  ");
    if let Some(exe) = build(&path, "camera-example-exe") {
        fs::remove_dir_all(&data).unwrap();
        let native = outcome(native(&exe).envs(env));
        assert_eq!(native, interpreted);
        assert_eq!(files(&data), made, "the files differ compiled");
    }
    // Lesson 22: a snapshot, a voice recorded, stopped and played.
    let lesson = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/oqulyq/examples/22-kamera.kza");
    let script = dir.join("lesson.txt");
    fs::write(
        &script,
        "3 тінтуір 88 389\n3 басу\n4 жіберу\n6 тінтуір 230 389\n6 басу\n7 жіберу\n10 тінтуір 230 389\n10 басу\n11 жіберу\n14 жабу\n",
    )
    .unwrap();
    let env = [
        ("KZA_CAMERA_FAKE", "1"),
        ("KZA_MIC_FAKE", fake.to_str().unwrap()),
        ("KZA_UI_HEADLESS", script.to_str().unwrap()),
        ("KZA_UI_TRACE", "1"),
        ("KZA_DATA_HOME", data.to_str().unwrap()),
    ];
    let interpreted = outcome(kzrunb().arg("run").arg(&lesson).envs(env));
    assert_eq!(
        interpreted.stdout, "Суреттер: 1\n",
        "{}",
        interpreted.stderr
    );
    assert!(
        interpreted.stderr.contains("дауыс.wav 66\n"),
        "{}",
        interpreted.stderr
    );
    if let Some(exe) = build(&lesson, "camera-lesson-exe") {
        let native = outcome(native(&exe).envs(env));
        assert_eq!(native, interpreted);
    }
}

/// Runs a command, killed (and the test failed) if it is not done in 20 seconds: a sound
/// that does not stop must not hang the tests.
#[cfg(unix)]
fn outcome_in_time(command: &mut Command) -> Outcome {
    use std::process::Stdio;
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let started = std::time::Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed() > std::time::Duration::from_secs(20) {
            let _ = child.kill();
            panic!("still running after 20 s: {command:?}");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let output = child.wait_with_output().unwrap();
    Outcome {
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        code: output.status.code(),
    }
}

/// Sound through `arecord` and `aplay` (`media/commands.rs`; Linux without `libasound`: the
/// static `kzrunb`, `--target linux`), taken with `KZA_SOUND_COMMANDS=1` — on macOS too —
/// and stand-ins first on `PATH`: no real microphone or speaker, the stand-ins only print and
/// copy bytes. A recording (the stand-in's samples, its arguments), playing it (the bytes
/// `aplay` got), the errors `arecord` tells, no alsa-utils at all, and stopping a sound whose
/// player does not read — the same in `kzrunb run` and the compiled program.
#[cfg(unix)]
#[test]
fn sound_through_commands_behaves_the_same_compiled() {
    use std::os::unix::fs::PermissionsExt;
    let dir = work_dir().join("sound-commands");
    let _ = fs::remove_dir_all(&dir);
    // Each stand-in is run once first (`KZA_TEST_WARM`: it ends at once): macOS checks a new
    // program the first time it runs — about a second, more than five under the load of every
    // test at once — and the programs below wait for `arecord` at most five seconds.
    let script = |folder: &str, name: &str, text: &str| {
        let bin = dir.join(folder);
        fs::create_dir_all(&bin).unwrap();
        let path = bin.join(name);
        let text = text.replacen('\n', "\n[ -n \"$KZA_TEST_WARM\" ] && exit 0\n", 1);
        fs::write(&path, text).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        let warm = Command::new(&path).env("KZA_TEST_WARM", "1").status();
        assert!(
            warm.as_ref().is_ok_and(|s| s.success()),
            "{}: {warm:?}",
            path.display()
        );
    };
    // 4410 samples, ±12000 by turns of 21: the same level in any piece read.
    let raw: Vec<u8> = (0..4410)
        .flat_map(|i: i32| (if i / 21 % 2 == 0 { 12000i16 } else { -12000 }).to_le_bytes())
        .collect();
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::write(dir.join("bin/samples.raw"), &raw).unwrap();
    script(
        "bin",
        "arecord",
        "#!/bin/sh\necho \"arecord $*\" >> \"$KZA_TEST_LOG\"\ncat \"$(dirname \"$0\")/samples.raw\"\nexec sleep 30\n",
    );
    script(
        "bin",
        "aplay",
        "#!/bin/sh\necho \"aplay $*\" >> \"$KZA_TEST_LOG\"\nexec cat >> \"$KZA_TEST_PLAYED\"\n",
    );
    script(
        "denied",
        "arecord",
        "#!/bin/sh\necho 'arecord: main:831: audio open error: Permission denied' >&2\nexit 1\n",
    );
    script(
        "none",
        "arecord",
        "#!/bin/sh\necho 'arecord: main:831: audio open error: No such file or directory' >&2\nexit 1\n",
    );
    script("slow", "aplay", "#!/bin/sh\nexec sleep 30\n");
    fs::create_dir_all(dir.join("empty")).unwrap();
    // Two seconds of silence: a sound that is still playing when it is stopped.
    let mut long = Vec::new();
    let data = 2 * 44_100 * 2u32;
    for part in [&b"RIFF"[..], &(36 + data).to_le_bytes(), b"WAVEfmt "] {
        long.extend_from_slice(part);
    }
    for value in [16u32, 1 | 1 << 16, 44_100, 88_200, 2 | 16 << 16] {
        long.extend_from_slice(&value.to_le_bytes());
    }
    long.extend_from_slice(b"data");
    long.extend_from_slice(&data.to_le_bytes());
    long.resize(44 + data as usize, 0);
    fs::write(dir.join("long.wav"), &long).unwrap();

    let d = dir.display().to_string();
    let programs = [
        (
            "record",
            "bin",
            format!(
                "микрофон_жазу(\"{d}/дауыс.wav\");\nайнымалы н = 0;\nәзірге дыбыс_деңгейі() == 0 және н < 300 {{\n    күт(50);\n    н = н + 1;\n}}\nжаз(жазып_жатыр_ма(), дыбыс_деңгейі());\nжазуды_тоқтат();\nжаз(файл_өлшемі(\"{d}/дауыс.wav\"));\nдыбыс_ойнат(\"{d}/дауыс.wav\");\n"
            ),
        ),
        (
            "denied",
            "denied",
            format!("байқа {{ микрофон_жазу(\"{d}/а.wav\"); }} ұста (қ) {{ жаз(қ); }}\n"),
        ),
        (
            "none",
            "none",
            format!("байқа {{ микрофон_жазу(\"{d}/а.wav\"); }} ұста (қ) {{ жаз(қ); }}\n"),
        ),
        (
            "missing",
            "empty",
            format!("байқа {{ микрофон_жазу(\"{d}/а.wav\"); }} ұста (қ) {{ жаз(қ); }}\nбайқа {{ дыбыс_ойнат(\"{d}/long.wav\"); }} ұста (қ) {{ жаз(қ); }}\n"),
        ),
        (
            "stop",
            "slow",
            format!("дыбыс_ойнат(\"{d}/long.wav\");\nкүт(100);\nдыбысты_тоқтат();\nжаз(\"тоқтады\");\n"),
        ),
    ];
    let system_path = env::var("PATH").unwrap_or_default();
    for (name, bin, program) in programs {
        let path = dir.join(format!("{name}.kza"));
        fs::write(&path, program).unwrap();
        // Only the stand-ins (and sh, cat, sleep): no folder of the system's sound programs.
        let search = if bin == "empty" {
            dir.join(bin).display().to_string()
        } else {
            format!("{}:/bin:/usr/bin", dir.join(bin).display())
        };
        let _ = &system_path;
        let run = |command: &mut Command, way: &str| {
            let log = dir.join(format!("{name}-{way}.log"));
            let played = dir.join(format!("{name}-{way}.played"));
            let out = outcome_in_time(
                command
                    .env("KZA_SOUND_COMMANDS", "1")
                    .env("PATH", &search)
                    .env("KZA_TEST_LOG", &log)
                    .env("KZA_TEST_PLAYED", &played)
                    .env_remove("KZA_MIC_FAKE")
                    .env_remove("KZA_UI_HEADLESS"),
            );
            let log = fs::read_to_string(&log).unwrap_or_default();
            let played = fs::read(&played).unwrap_or_default();
            (out, log, played)
        };
        let interpreted = run(kzrunb().arg("run").arg(&path), "run");
        let expected = match name {
            "record" => "ақиқат 36\n8864\n",
            "denied" => "микрофонға рұқсат берілмеді\n",
            "none" => "микрофон жоқ\n",
            "missing" => "дыбыс үшін alsa-utils (arecord, aplay) орнату керек\nдыбыс үшін alsa-utils (arecord, aplay) орнату керек\n",
            _ => "тоқтады\n",
        };
        assert_eq!(
            interpreted.0.stdout, expected,
            "{name}: {}",
            interpreted.0.stderr
        );
        if name == "record" {
            assert_eq!(
                interpreted.1,
                "arecord -q -t raw -f S16_LE -c 1 -r 44100\naplay -q -t raw -f S16_LE -c 1 -r 44100\n"
            );
            assert_eq!(interpreted.2, raw, "aplay got the recording");
            assert_eq!(fs::read(dir.join("дауыс.wav")).unwrap()[44..], raw[..]);
        }
        if let Some(exe) = build(&path, &format!("sound-commands-{name}")) {
            let compiled = run(&mut native(&exe), "exe");
            assert_eq!(compiled, interpreted, "{name}");
        }
    }
}

/// A real microphone and speakers, by hand only (`KZA_MIC_REAL=1 cargo test --test native
/// real_microphone`): records two seconds (say something), shows the level, plays the
/// recording back — `kzrunb run` and the compiled program.
#[test]
fn real_microphone() {
    if env::var_os("KZA_MIC_REAL").is_none() {
        eprintln!("skipped: a real microphone only by hand (KZA_MIC_REAL=1)");
        return;
    }
    let dir = work_dir().join("real-microphone");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("real.kza");
    fs::write(
        &path,
        "жаз(\"2 секунд жазамын: бірдеңе айтыңыз\");\nмикрофон_жазу(\"дауыс.wav\");\nайнымалы ең = 0;\nүшін і ішінде 0..20 {\n    күт(100);\n    ең = ең_үлкен(ең, дыбыс_деңгейі());\n}\nжазуды_тоқтат();\nжаз(\"ең қатты:\", ең, \"өлшемі:\", файл_өлшемі(\"дауыс.wav\"));\nдыбыс_ойнат(\"дауыс.wav\");\n",
    )
    .unwrap();
    let out = outcome(kzrunb().arg("run").arg(&path).current_dir(&dir));
    eprintln!("{}{}", out.stdout, out.stderr);
    assert_eq!(out.code, Some(0));
    if let Some(exe) = build(&path, "real-microphone") {
        let out = outcome(native(&exe).current_dir(&dir));
        eprintln!("{}{}", out.stdout, out.stderr);
        assert_eq!(out.code, Some(0));
    }
}

/// A real camera, by hand only (`KZA_CAMERA_REAL=1 cargo test --test native real_cameras`):
/// the system asks for permission and the camera's light comes on, so tests never do this by
/// themselves. Lists the cameras, turns on the first, waits up to 5 s for a frame, shows it in
/// a window for a moment and saves it — `kzrunb run` and the compiled program.
#[test]
fn real_cameras() {
    if env::var_os("KZA_CAMERA_REAL").is_none() {
        eprintln!("skipped: a real camera only by hand (KZA_CAMERA_REAL=1)");
        return;
    }
    let dir = work_dir().join("real-camera");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("real.kza");
    fs::write(
        &path,
        "жаз(камералар());\nтұрақты к = камера_қос();\nтұрақты басы = уақыт();\nәзірге сурет_ені(к) == 0 және уақыт() - басы < 5000 {\n    күт(50);\n}\nжаз(сурет_ені(к) > 0, сурет_биіктігі(к) > 0);\nтерезе(640, 480, \"KZA: камера\");\nайнымалы н = 0;\nәзірге терезе_ашық_па() және н < 60 {\n    сурет_сал(к, 0, 0, 640);\n    н = н + 1;\n    кадр();\n}\nсуретке_түсір(к, \"камерадан.png\");\nкамера_тоқтат(к);\nжаз(\"сақталды\", сурет_ені(\"камерадан.png\") > 0);\n",
    )
    .unwrap();
    let out = outcome(
        kzrunb()
            .arg("run")
            .arg(&path)
            .current_dir(&dir)
            .env("KZA_UI_FRAMES", "120"),
    );
    eprintln!("{}{}", out.stdout, out.stderr);
    assert_eq!(out.code, Some(0));
    assert!(
        out.stdout.ends_with("ақиқат ақиқат\nсақталды ақиқат\n"),
        "{}",
        out.stdout
    );
    if let Some(exe) = build(&path, "real-camera") {
        let out = outcome(native(&exe).current_dir(&dir).env("KZA_UI_FRAMES", "120"));
        eprintln!("{}{}", out.stdout, out.stderr);
        assert!(
            out.stdout.ends_with("ақиқат ақиқат\nсақталды ақиқат\n"),
            "{}",
            out.stdout
        );
    }
}

/// `терезе_суретін_сақта` (0.10): the window's picture as a PNG file — shapes, text, a
/// gradient, random dots, at two scales — the same bytes from `kzrunb run` and the compiled
/// program; the file reads back as a picture of the window's pixel size; a missing folder is
/// the error of `файл_жаз`, no window the usual one.
#[test]
fn window_pictures_save_the_same_compiled() {
    let dir = work_dir().join("window-pictures");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("save.kza");
    fs::write(
        &path,
        "терезе(220, 140, \"Сурет\");\nфон(\"#f5f6f8\");\nүшін і ішінде 0..220 {\n    сызық(і, 100, і, 140, 1, түс(і, 255 - і, 128));\n}\nшеңбер(60, 50, 30, \"көк\");\nтіктөртбұрыш(110, 20, 90, 50, \"#e53935\", 10);\nмәтін_сал(\"Сәлем, KZA!\", 12, 104, 18, \"ақ\", ақиқат);\nүшін і ішінде 0..200 {\n    тіктөртбұрыш(кездейсоқ(0, 219), кездейсоқ(0, 99), 1, 1, түс(кездейсоқ(0, 255), кездейсоқ(0, 255), кездейсоқ(0, 255)));\n}\nтерезе_суретін_сақта(\"терезе.png\");\nкадр();\nбайқа { терезе_суретін_сақта(\"жоқ_бума/а.png\"); } ұста (қ) { жаз(қ); }\nжаз(сурет_ені(\"терезе.png\"), сурет_биіктігі(\"терезе.png\"));\n",
    )
    .unwrap();
    let script = dir.join("none.txt");
    fs::write(&script, "").unwrap();
    for scale in ["1", "2"] {
        let (here, there) = (
            dir.join(format!("run{scale}")),
            dir.join(format!("exe{scale}")),
        );
        fs::create_dir_all(&here).unwrap();
        fs::create_dir_all(&there).unwrap();
        let env = [
            ("KZA_SEED", "3"),
            ("KZA_UI_HEADLESS", script.to_str().unwrap()),
            ("KZA_UI_SCALE", scale),
        ];
        let interpreted = outcome(kzrunb().arg("run").arg(&path).current_dir(&here).envs(env));
        let size = if scale == "1" { "220 140" } else { "440 280" };
        assert_eq!(
            interpreted.stdout,
            format!("\"жоқ_бума/а.png\" — оның бумасы жоқ\n{size}\n"),
            "{}",
            interpreted.stderr
        );
        let png = fs::read(here.join("терезе.png")).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        let image = kza::ui::image::decode(&png).unwrap();
        assert_eq!(
            format!("{} {}", image.width, image.height),
            size,
            "the window's pixels"
        );
        if let Some(exe) = build(&path, &format!("window-pictures-{scale}")) {
            let native = outcome(native(&exe).current_dir(&there).envs(env));
            assert_eq!(native, interpreted);
            assert_eq!(
                fs::read(there.join("терезе.png")).unwrap(),
                png,
                "scale {scale}: other bytes compiled"
            );
        }
    }
    same_behaviour(
        "window_picture_no_window",
        "байқа { терезе_суретін_сақта(\"а.png\"); } ұста (қ) { жаз(қ); }\n",
    );
}

/// More windows in `@терезе` (0.10), without a window: a palette shown before `іске_қос` opens
/// with the application (window 2); a modal «Баптаулар» (`қ.модаль_көрсет`) takes the input
/// while it is open — a press in the main window is lost — and closes with its button, then,
/// shown again as window 4, with Esc; a message in the palette blocks the main window too;
/// `жабылғанда` runs when the program or the user closes a window; the dark theme is the
/// application's. A modal window before `іске_қос` (window 1) works too. The same output and
/// the frames of every window both ways.
#[test]
fn app_windows_behave_the_same_compiled() {
    let dir = work_dir().join("app-windows");
    fs::create_dir_all(&dir).unwrap();
    let early = "жүкте \"@терезе\";\nтұрақты қ = жаңа Қосымша(\"Негізгі\", 300, 200);\nтұрақты кіру = жаңа Терезе(\"Кіру\", 200, 100);\nкіру.қос(жаңа Батырма(\"Кіру\", функция() { кіру.жап(); }));\nқ.модаль_көрсет(кіру);\nжаз(\"кірді\", кіру.нөмірі, таңдалған_терезе());\nқ.іске_қос();\nжаз(\"бітті\", қ.нөмірі);\n";
    for (name, program, script, expected) in [
        (
            "app_windows",
            include_str!("app_windows.kza"),
            "2 @2 тінтуір 40 30\n2 @2 басу\n3 @2 жіберу\n4 тінтуір 40 65\n4 басу\n5 жіберу\n6 тінтуір 40 115\n6 басу\n7 жіберу\n9 тінтуір 40 65\n9 басу\n10 жіберу\n11 @3 перне tab\n12 @3 мәтін Айгерім\n13 @3 перне tab\n14 @3 перне енгізу\n16 тінтуір 40 65\n16 басу\n17 жіберу\n18 тінтуір 40 115\n18 басу\n19 жіберу\n21 @4 перне шығу\n23 @2 тінтуір 40 78\n23 @2 басу\n24 @2 жіберу\n26 тінтуір 40 65\n26 басу\n27 жіберу\n28 @2 перне енгізу\n30 @2 жабу\n32 жабу\n",
            "палитра 2 2 2\nмодаль ашылды 1\nбаптаулар жабылды Айгерім ақиқат\nмодаль жабылды 1 Айгерім 0 1\nмодаль ашылды 2\nбаптаулар жабылды Айгерім ақиқат\nмодаль жабылды 2 Айгерім 0 1\nхабар жабылды 2\nпалитра жабылды\nбітті 2 Айгерім 2 жалған жалған Сәлем, Айгерім\n",
        ),
        (
            "app_windows_early",
            early,
            "2 перне tab\n3 перне енгізу\n6 @2 жабу\n",
            "кірді 0 1\nбітті 0\n",
        ),
    ] {
        let path = dir.join(format!("{name}.kza"));
        fs::write(&path, program).unwrap();
        let script_path = dir.join(format!("{name}.txt"));
        fs::write(&script_path, script).unwrap();
        let script_path = script_path.to_str().unwrap();
        let out = outcome(
            kzrunb()
                .arg("run")
                .arg(&path)
                .env("KZA_UI_HEADLESS", script_path),
        );
        assert_eq!(out.code, Some(0), "{name}: {}", out.stderr);
        assert_eq!(out.stdout, expected, "{name}");
        same_behaviour_in(
            &path,
            name,
            "",
            &[
                ("KZA_UI_HEADLESS", script_path),
                ("KZA_UI_TRACE", "1"),
                ("KZA_GC_STRESS", "1"),
            ],
        );
    }
}

/// Several windows (0.10) without a window: `терезе_аш` opens a palette owned by the main
/// window; drawing and input go to the selected window; a script's `@2` lines are the
/// palette's; a press gives a window the keyboard; the user closes the palette, then the main
/// window, whose owned windows close with it; the trace has each window's frames — the same
/// in `kzrunb run` and the compiled program.
#[test]
fn several_windows_without_a_window() {
    let dir = work_dir().join("windows");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("two.kza");
    fs::write(
        &path,
        "терезе(200, 120, \"Негізгі\");\nтұрақты палитра = терезе_аш(120, 80, \"Палитра\", 1);\nтұрақты көмек = терезе_аш(100, 60, \"Көмек\", палитра);\nжаз(палитра, көмек, таңдалған_терезе(), белсенді_терезе());\nайнымалы түс = \"қызыл\";\nәзірге терезе_ашық_па(1) {\n    терезені_таңда(палитра);\n    егер терезе_ашық_па() {\n        фон(\"ақ\");\n        егер тінтуір_басылды() {\n            түс = \"көк\";\n            жаз(\"палитра\", тінтуір_х(), белсенді_терезе());\n        }\n    }\n    терезені_таңда(1);\n    фон(\"#f5f6f8\");\n    шеңбер(100, 60, 30, түс);\n    егер тінтуір_басылды() {\n        жаз(\"негізгі\", белсенді_терезе(), терезе_ашық_па(палитра), терезе_ашық_па(көмек));\n    }\n    оқиға_күт();\n}\nжаз(түс, терезе_ашық_па(палитра), терезе_ашық_па(көмек), терезе_ашық_па(9), белсенді_терезе());\nбайқа { терезені_таңда(9); } ұста (қ) { жаз(қ); }\nбайқа { терезе_жап(0 - 1); } ұста (қ) { жаз(қ); }\n",
    )
    .unwrap();
    let script = dir.join("script.txt");
    fs::write(
        &script,
        "2 @2 тінтуір 20 20\n2 @2 басу\n3 @2 жіберу\n4 тінтуір 100 60\n4 басу\n5 жіберу\n6 @2 жабу\n7 басу\n8 жіберу\n9 жабу\n",
    )
    .unwrap();
    let out = outcome(
        kzrunb()
            .arg("run")
            .arg(&path)
            .env("KZA_UI_HEADLESS", &script)
            .env("KZA_UI_TRACE", "1"),
    );
    assert_eq!(out.code, Some(0), "{}", out.stderr);
    assert_eq!(
        out.stdout,
        "2 3 1 3\nпалитра 20.0 2\nнегізгі 1 ақиқат ақиқат\nнегізгі 1 жалған жалған\nкөк жалған жалған жалған 0\n9 нөмірлі терезе жоқ\n-1 нөмірлі терезе жоқ\n"
    );
    let frames = |window: &str| {
        out.stderr
            .lines()
            .filter(|l| l.starts_with("кадр ") && l.split(' ').nth(2) == Some(window))
            .count()
    };
    // The palette until the user closes it (frames 1–6), its own window until then too.
    assert_eq!((frames("@2"), frames("@3")), (6, 6), "{}", out.stderr);
    assert!(out.stderr.contains("терезе @2 ашу Палитра"));

    // One window, compiled: window 1 is the window, @2 lines go nowhere, the same both ways.
    let one = dir.join("one.kza");
    fs::write(
        &one,
        "жаз(таңдалған_терезе(), белсенді_терезе(), терезе_ашық_па(1));\nбайқа { терезені_таңда(1); } ұста (қ) { жаз(қ); }\nтерезе(100, 80, \"Бір\");\nтерезені_таңда(1);\nжаз(таңдалған_терезе(), белсенді_терезе(), терезе_ашық_па(), терезе_ашық_па(1), терезе_ашық_па(2));\nайнымалы басу = 0;\nәзірге терезе_ашық_па(1) {\n    егер тінтуір_басылды() { басу += 1; }\n    оқиға_күт();\n}\nжаз(басу, белсенді_терезе(), терезе_ашық_па(0));\nбайқа { терезені_таңда(2); } ұста (қ) { жаз(қ); }\nбайқа { терезе_жап(2); } ұста (қ) { жаз(қ); }\nтерезе_жап(1);\n",
    )
    .unwrap();
    let one_script = dir.join("one.txt");
    fs::write(
        &one_script,
        "2 басу\n3 жіберу\n4 @2 басу\n5 @2 жіберу\n6 жабу\n",
    )
    .unwrap();
    let env = [("KZA_UI_HEADLESS", one_script.to_str().unwrap())];
    same_behaviour_in(&one, "windows-one-exe", "", &env);
    let out = outcome(kzrunb().arg("run").arg(&one).envs(env));
    assert_eq!(
        out.stdout,
        "0 0 жалған\nалдымен терезе ашыңыз: терезе(ені, биіктігі, атауы)\n1 1 ақиқат ақиқат жалған\n1 0 жалған\n2 нөмірлі терезе жоқ\n2 нөмірлі терезе жоқ\n",
        "{}",
        out.stderr
    );

    // Compiled: the same output and the same frames of every window (and the dumps).
    let env = [
        ("KZA_UI_HEADLESS", script.to_str().unwrap()),
        ("KZA_UI_TRACE", "1"),
    ];
    same_behaviour_in(&path, "windows-two-exe", "", &env);
}

/// Anonymous functions compiled: the same as the interpreter.
#[test]
fn anonymous_functions_compile() {
    same_behaviour(
        "anonymous_functions",
        r##"// Анонимді функциялар
тұрақты екі_есе = функция(х: бүтін): бүтін { қайтар х * 2; };
жаз(екі_есе(21));

функция қолдан(ф: функция(бүтін): бүтін, х: бүтін): бүтін { қайтар ф(х); }
жаз(қолдан(функция(х: бүтін): бүтін { қайтар х + 1; }, 41));

айнымалы батырмалар: тізім<функция()> = [];
үшін белгі ішінде ["7", "8", "+"] {
    батырмалар.қосу(функция() { жаз("басылды:", белгі); });
}
үшін б ішінде батырмалар { б(); }

айнымалы санауыш = 0;
тұрақты қос = функция() { санауыш = санауыш + 1; };
қос(); қос(); қос();
жаз(санауыш);

класс Батырма {
    жазу: мәтін;
    басқанда: функция();
    конструктор(жазу: мәтін, басқанда: функция()) { бұл.жазу = жазу; бұл.басқанда = басқанда; }
    бас() { бұл.басқанда(); }
}
класс Терезе {
    атау: мәтін = "Негізгі";
    батырма(): Батырма {
        қайтар жаңа Батырма("OK", функция() { жаз("терезе:", бұл.атау); });
    }
}
жаңа Терезе().батырма().бас();
тұрақты іште = функция(): функция(): мәтін { қайтар функция(): мәтін { қайтар "ішкі"; }; };
жаз(іште()());
"##,
    );
}

/// Programs built from the widget library (`жүкте "@терезе"`), without a window: a calculator
/// and a form with every kind of widget, driven by scripts; the same output and frames both
/// ways, and what the user did arrives.
#[test]
fn widget_programs_behave_the_same_without_a_window() {
    let dir = work_dir().join("widgets");
    fs::create_dir_all(&dir).unwrap();
    for (name, source, script, expected) in [
        (
            "widget_calc",
            include_str!("../examples/kalkulyator.kza"),
            r##"2 тінтуір 48 113
2 басу
3 жіберу
4 тінтуір 271 383
4 басу
5 жіберу
6 тінтуір 122 113
6 басу
7 жіберу
8 тінтуір 197 383
8 басу
9 жіберу
10 тінтуір 122 200
"##,
            "экранда: 15\n",
        ),
        (
            "widget_form",
            r##"жүкте "@терезе";

тұрақты сәлем = жаңа Жазу("Сәлем!");
сәлем.өлшемі = 20;
сәлем.қалың = ақиқат;
тұрақты есім = жаңа Өріс("Атыңыз");
есім.өзгергенде = функция(м: мәтін) { сәлем.мәтіні = "Сәлем, " + м + "!"; };
тұрақты қараңғы = жаңа Құсбелгі("Қараңғы тақырып", жалған);
тұрақты дыбыс = жаңа Жүгірткі(0, 100, 50);
дыбыс.қадам = 10;
тұрақты қала = жаңа ТаңдауТізімі(["Астана", "Алматы", "Шымкент", "Ақтөбе", "Қарағанды", "Тараз", "Павлодар"]);
қала.көрінетін = 4;
айнымалы таңдалған = "";
қала.таңдалғанда = функция(і: бүтін) { таңдалған = қала.элементтер[і]; };
тұрақты қосымша = жаңа Қосымша("Форма", 360, 420);
қараңғы.өзгергенде = функция(иә: логикалық) {
    егер иә { қосымша.қараңғы(); } әйтпесе { қосымша.тақырып = ақшыл_тақырып(); }
};
тұрақты жіберу = жаңа Батырма("Жіберу", функция() { қосымша.жап(); });
жіберу.негізгі = ақиқат;
қосымша.қос(сәлем).қос(есім).қос(қараңғы).қос(дыбыс).қос(қала)
    .қос(жаңа Қатар().қос(жіберу).қос(жаңа Жазу("Enter")));
қосымша.іске_қос();
жаз(сәлем.мәтіні, қараңғы.мәні, дыбыс.мәні, таңдалған, есім.курсор);
"##,
            r##"# Tab → өріс, мәтін, өшіру
2 перне tab
3 мәтін Айгер
4 мәтін імм
5 перне өшіру
# құсбелгіге басу (тінтуір)
6 тінтуір 40 116
6 басу
7 жіберу
# жүгірткіні сүйреу
8 тінтуір 30 154
8 басу
9 тінтуір 200 154
10 жіберу
# тізім: басу, төмен
11 тінтуір 100 210
11 басу
12 жіберу
13 перне төмен
14 перне төмен
# Tab → батырма, Enter
15 перне tab
16 перне енгізу
"##,
            "Сәлем, Айгерім! ақиқат 60.0 Шымкент 7\n",
        ),
    ] {
        let path = dir.join(format!("{name}.kza"));
        fs::write(&path, source).unwrap();
        let script_path = dir.join(format!("{name}.txt"));
        fs::write(&script_path, script).unwrap();
        let script_path = script_path.to_str().unwrap();
        same_behaviour_in(
            &path,
            name,
            "",
            &[("KZA_UI_HEADLESS", script_path), ("KZA_UI_TRACE", "1")],
        );
        let out = outcome(
            kzrunb()
                .arg("run")
                .arg(&path)
                .env("KZA_UI_HEADLESS", script_path),
        );
        assert_eq!(out.code, Some(0), "{}", out.stderr);
        assert_eq!(out.stdout, expected, "{name}");
    }
}

/// The `@json` library compiled (its tokenizer is in `runtime/kza_json.c`): the same as the
/// interpreter, and what tests/language.rs expects.
#[test]
fn the_json_library_compiles() {
    let path = work_dir().join("json_program.kza");
    fs::write(&path, include_str!("json_program.kza")).unwrap();
    same_behaviour_at(&path, "json_program", "");
    let out = outcome(kzrunb().arg("run").arg(&path));
    assert_eq!(out.stdout, include_str!("json_program.txt"));
}

/// `--icon` takes a PNG: a Windows program carries it; `--app` makes a macOS application with
/// it (Info.plist, the program, an `.icns`), which runs; a PNG of a size macOS does not know
/// and `--app` for another system are clear errors.
#[test]
fn cross_png_icons_and_mac_apps() {
    let dir = work_dir().join("icons");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let png = kza::icon::kza_png();
    let png_path = dir.join("icon.png");
    fs::write(&png_path, png).unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/kalkulyator.kza");
    let build = |extra: &[&str], out: &Path| {
        outcome(
            kzrunb()
                .arg("build")
                .arg(&source)
                .args(extra)
                .arg("--icon")
                .arg(&png_path)
                .arg("-o")
                .arg(out),
        )
    };

    let exe = dir.join("calc.exe");
    let result = build(&["--target", "windows"], &exe);
    if result.code == Some(NO_C_COMPILER) {
        assert!(
            env::var_os("KZA_REQUIRE_ZIG").is_none(),
            "{}",
            result.stderr
        );
        eprintln!("skipped: Zig is not installed (kzrunb setup)");
        return;
    }
    assert_eq!(result.code, Some(0), "{}", result.stderr);
    let bytes = fs::read(&exe).unwrap();
    assert!(
        bytes.windows(png.len()).any(|w| w == png),
        "the PNG icon is in the .exe"
    );

    let app = dir.join("Калькулятор");
    let target: &[&str] = if cfg!(target_os = "macos") {
        &["--app"]
    } else {
        &["--app", "--target", "macos"]
    };
    let result = build(target, &app);
    assert_eq!(result.code, Some(0), "{}", result.stderr);
    let contents = dir.join("Калькулятор.app/Contents");
    let plist = fs::read_to_string(contents.join("Info.plist")).unwrap();
    assert!(plist.contains("<string>Калькулятор</string>"), "{plist}");
    assert!(
        plist.contains("<string>kz.kza.app.kalkulyator</string>"),
        "{plist}"
    );
    assert!(!plist.contains("UsageDescription"), "{plist}");
    let icns = fs::read(contents.join("Resources/icon.icns")).unwrap();
    assert_eq!(&icns[..4], b"icns");
    assert!(icns.windows(png.len()).any(|w| w == png));
    let program = contents.join("MacOS/Калькулятор");
    assert_eq!(&fs::read(&program).unwrap()[..4], &[0xcf, 0xfa, 0xed, 0xfe]);
    if cfg!(target_os = "macos") {
        let empty = dir.join("no-window.txt");
        fs::write(&empty, "").unwrap();
        let out = outcome(Command::new(&program).env("KZA_UI_HEADLESS", &empty));
        assert_eq!(out.stdout, "экранда: 0\n", "{}", out.stderr);
    }

    let small = kza::icon::pngs_in_ico(kza::native::KZA_ICON)
        .into_iter()
        .find(|(size, _)| *size == 24)
        .unwrap()
        .1;
    fs::write(&png_path, small).unwrap();
    let wrong = build(target, &dir.join("wrong"));
    assert_eq!(wrong.code, Some(2));
    assert!(
        wrong.stderr.contains(kza::icon::BAD_ICON_SIZE),
        "{}",
        wrong.stderr
    );
    let windows_app = build(&["--app", "--target", "windows"], &dir.join("w"));
    assert_eq!(windows_app.code, Some(2));
    assert!(
        windows_app.stderr.contains("--app"),
        "{}",
        windows_app.stderr
    );
}
