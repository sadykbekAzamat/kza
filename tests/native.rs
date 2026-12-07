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
    let interpreted = outcome_with_input(kzrunb().arg("run").arg(path), input);
    let Some(exe) = build(path, name) else {
        return;
    };
    let native = outcome_with_input(&mut native(&exe), input);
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

#[test]
fn examples() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    for name in ["hello", "fibonacci", "tizim", "adam", "bank", "funksiyalar"] {
        same_behaviour_at(&dir.join(format!("{name}.kza")), name, "");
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
