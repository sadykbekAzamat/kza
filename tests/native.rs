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
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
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

#[test]
fn examples() {
    let programs = programs_in("examples");
    assert!(programs.len() >= 10);
    let no_window = no_window();
    for (name, path) in programs {
        same_behaviour_in(&path, &name, "", &[("KZA_UI_HEADLESS", &no_window)]);
    }
}

/// The tutorial's examples, with input for the lessons that read some.
#[test]
fn tutorial_examples() {
    let programs = programs_in("docs/oqulyq/examples");
    assert!(programs.len() >= 17);
    let no_window = no_window();
    for (name, path) in programs {
        let exe_name = format!("oqulyq-{name}");
        same_behaviour_in(
            &path,
            &exe_name,
            "Айгерім\n14\n",
            &[("KZA_SEED", "7"), ("KZA_UI_HEADLESS", &no_window)],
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
    ] {
        let path = root.join(file);
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let script_path = dir.join(format!("{name}.txt"));
        fs::write(&script_path, script).unwrap();
        let script_path = script_path.to_str().unwrap();
        let env = [
            ("KZA_UI_HEADLESS", script_path),
            ("KZA_UI_TRACE", "1"),
            ("KZA_SEED", "7"),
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
сынып Нүкте {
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

сынып Түйін {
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

сынып Есеп {
    атау: мәтін = "есеп-" + бүтінге("7");
    жазбалар: тізім<мәтін> = [];
    саны: бүтін = ұзындық(бұл.атау);
    бос_сынып: Есеп;
}
тұрақты е = жаңа Есеп();
е.жазбалар.қосу("бір");
жаз(е.атау, е.саны, е.жазбалар, е.бос_сынып, түрі(е), түрі(тізбек.келесі.келесі.келесі));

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

#[test]
fn object_errors() {
    let cases = [
        (
            "null_field",
            "сынып А { x: бүтін; }\nтұрақты а: А = бос;\nжаз(а.x);",
        ),
        (
            "null_method",
            "сынып А { әдіс(n: бүтін) { } }\nфункция белгі(): бүтін {\n    жаз(\"аргумент\");\n    қайтар 1;\n}\nтұрақты а: А = бос;\nа.әдіс(белгі());",
        ),
        (
            "null_field_write",
            "сынып А { x: бүтін; }\nтұрақты а: А = бос;\nа.x = 5;",
        ),
        (
            "null_field_update",
            "сынып А { x: бүтін; }\nтұрақты а: А = бос;\nа.x += 1;",
        ),
        (
            "method_recursion",
            "сынып А {\n    f(n: бүтін): бүтін { қайтар бұл.f(n + 1); }\n}\nжаз(жаңа А().f(0));",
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
    сынып Қадам {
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

сынып Тізімші {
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
сынып Санауыш {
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
сынып Бос { }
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
            "сынып А { ә() { } }\nтұрақты а: А = бос;\nтұрақты ф = а.ә;",
        ),
        (
            "field_function_null",
            "сынып А { ф: функция(); }\nжаңа А().ф();",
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
сынып Қойма { заттар: сөздік<мәтін, бүтін>; }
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

#[test]
fn inheritance_and_interfaces() {
    same_behaviour(
        "inheritance",
        r#"
интерфейс Дыбысты {
    дыбыс(): мәтін;
}

сынып Жануар: Дыбысты {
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

сынып Ит: Жануар {
    тұқым: мәтін = "дала";
    дыбыс(): мәтін {
        қайтар "Ау-ау";
    }
}

сынып Күшік: Ит {
    конструктор(аты: мәтін) {
        негіз(аты + " (кіші)");
        бұл.тұқым = "тазы";
    }
    дыбыс(): мәтін {
        қайтар негіз.дыбыс() + "!";
    }
}

сынып Мысық: Жануар {
    дыбыс(): мәтін {
        қайтар "Мяу";
    }
}

сынып Робот: Дыбысты {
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
            "интерфейс И { f(): бүтін; }\nсынып А: И { f(): бүтін { қайтар 1; } }\nайнымалы и: И = бос;\nжаз(и.f());",
        ),
        (
            "parent_null_method_value",
            "сынып А { f(): бүтін { қайтар 1; } }\nсынып Б: А { f(): бүтін { қайтар 2; } }\nайнымалы а: А = бос;\nтұрақты ф = а.f;",
        ),
        (
            "inherited_field_error",
            "сынып А { т: тізім<бүтін>; }\nсынып Б: А { }\nжаз(жаңа Б().т[3]);",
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
сынып А {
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
сынып Ата { x: бүтін = бұл.санау(); санау(): бүтін { қайтар 1; } }
сынып Бала: Ата { сөздер: тізім<мәтін> = ["а"]; санау(): бүтін { қайтар ұзындық(бұл.сөздер) + 10; } }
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
сынып Жазба {
    аты: мәтін;
    сандар: тізім<бүтін>;
    конструктор(аты: мәтін, n: бүтін) {
        бұл.аты = аты;
        бұл.сандар = [n, n + 1];
    }
}
сынып Түйін {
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
        result.stderr.contains("белгіше (.ico) файлы емес"),
        "{}",
        result.stderr
    );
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
    let script = script.to_str().unwrap();
    for (name, source) in [("ui_button", button), ("ui_shapes", shapes)] {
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

сынып Батырма {
    жазу: мәтін;
    басқанда: функция();
    конструктор(жазу: мәтін, басқанда: функция()) { бұл.жазу = жазу; бұл.басқанда = басқанда; }
    бас() { бұл.басқанда(); }
}
сынып Терезе {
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
