//! Fuzzing, with a fixed seed so that a failure can be repeated.
//!
//! - Broken programs (examples with random damage) never make the front end, the C code
//!   generator or the formatter panic: they get errors.
//! - Random well-typed programs behave the same interpreted and compiled.
//!
//! `KZA_FUZZ=<n>` runs n cases instead of the few that CI runs; `KZA_FUZZ_SEED=<n>` starts
//! somewhere else.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::io::Write;
use std::panic;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// xorshift64*: small, and the same on every machine.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }

    fn int(&mut self) -> i64 {
        match self.below(6) {
            0 => self.below(3) as i64,
            1 => -(self.below(20) as i64),
            2 => 1 << self.below(62),
            _ => self.below(100) as i64,
        }
    }
}

fn cases(default: usize) -> usize {
    env::var("KZA_FUZZ")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(default)
}

fn seed() -> u64 {
    env::var("KZA_FUZZ_SEED")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0x5EED_1234)
}

fn example_sources() -> Vec<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut sources = Vec::new();
    for dir in ["examples", "docs/oqulyq/examples"] {
        for entry in fs::read_dir(root.join(dir)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "kza") {
                sources.push(fs::read_to_string(path).unwrap());
            }
        }
    }
    sources.sort();
    sources
}

// ------------------------------------------------------------------ broken programs

const PIECES: &[&str] = &[
    "{",
    "}",
    "(",
    ")",
    "[",
    "]",
    ";",
    ",",
    ".",
    ":",
    "..",
    "=",
    "==",
    "+",
    "-",
    "*",
    "/",
    "\"",
    "/*",
    "*/",
    "//",
    "\n",
    " ",
    "0",
    "9223372036854775807",
    "1.5e",
    "айнымалы",
    "тұрақты",
    "функция",
    "қайтар",
    "егер",
    "әйтпесе",
    "әзірге",
    "үшін",
    "ішінде",
    "тоқта",
    "сынып",
    "интерфейс",
    "негіз",
    "бұл",
    "жаңа",
    "бос",
    "байқа",
    "ұста",
    "лақтыр",
    "жүкте",
    "тізім<",
    "сөздік<",
    ">",
    "жеке",
    "ортақ",
    "x",
    "жаз",
    "ә",
];

fn damage(source: &str, rng: &mut Rng) -> String {
    let mut chars: Vec<char> = source.chars().collect();
    for _ in 0..1 + rng.below(4) {
        if chars.is_empty() {
            break;
        }
        let at = rng.below(chars.len());
        match rng.below(4) {
            0 => {
                let end = (at + 1 + rng.below(8)).min(chars.len());
                chars.drain(at..end);
            }
            1 => {
                let piece: Vec<char> = rng.pick(PIECES).chars().collect();
                chars.splice(at..at, piece);
            }
            2 => {
                let other = rng.below(chars.len());
                chars.swap(at, other);
            }
            _ => {
                let end = (at + 1 + rng.below(30)).min(chars.len());
                let copy: Vec<char> = chars[at..end].to_vec();
                let to = rng.below(chars.len());
                chars.splice(to..to, copy);
            }
        }
    }
    chars.into_iter().collect()
}

#[test]
fn broken_programs_get_errors_not_crashes() {
    let sources = example_sources();
    let mut rng = Rng(seed());
    let mut checked = 0;
    for case in 0..cases(1500) {
        let source = damage(&sources[case % sources.len()], &mut rng);
        let result = panic::catch_unwind(|| {
            let _ = kza::format::format(&source);
            if let Ok(compiled) = kza::compile(&source) {
                let sources = kza::Sources::single("fuzz.kza", &source);
                let _ = kza::codegen_c::generate(&compiled.module, &sources);
                return true;
            }
            false
        });
        match result {
            Ok(passed) => checked += usize::from(passed),
            Err(_) => panic!("case {case} panicked on:\n{source}"),
        }
    }
    eprintln!("{checked} damaged programs still passed the checks");
}

// ------------------------------------------------------------------ random programs

/// Writes a random program that the checker accepts. It may fail while running (overflow,
/// division by zero, an index out of range, ...): both runs must fail the same way.
struct Generator {
    rng: Rng,
    out: String,
    indent: usize,
    /// Integer variables in scope: name, and whether it may be assigned to.
    ints: Vec<(String, bool)>,
    names: usize,
}

impl Generator {
    fn line(&mut self, text: &str) {
        writeln!(self.out, "{}{text}", "    ".repeat(self.indent)).unwrap();
    }

    fn fresh(&mut self) -> String {
        self.names += 1;
        format!("а{}", self.names)
    }

    fn int_expr(&mut self, depth: usize) -> String {
        if depth == 0 || self.rng.chance(30) {
            return if !self.ints.is_empty() && self.rng.chance(60) {
                let i = self.rng.below(self.ints.len());
                self.ints[i].0.clone()
            } else {
                let n = self.rng.int();
                if n < 0 {
                    format!("({n})")
                } else {
                    n.to_string()
                }
            };
        }
        let a = self.int_expr(depth - 1);
        let b = self.int_expr(depth - 1);
        match self.rng.below(12) {
            0..=2 => format!("({a} + {b})"),
            3..=4 => format!("({a} - {b})"),
            5 => format!("({a} * {b})"),
            6 => format!("({a} / {b})"),
            7 => format!("({a} % {b})"),
            8 => format!("-{a}"),
            9 => format!("ұзындық(мәтінге({a}))"),
            10 => format!("дөңгелекте(бөлшекке({a}) / 3.0)"),
            _ => format!("ең_үлкен({a}, {b})"),
        }
    }

    fn float_expr(&mut self, depth: usize) -> String {
        let a = self.int_expr(depth);
        match self.rng.below(4) {
            0 => format!("(бөлшекке({a}) / 7.0)"),
            1 => format!("түбір(модуль(бөлшекке({a})))"),
            2 => format!("(бөлшекке({a}) * 0.1)"),
            _ => format!("дәреже(1.5, бөлшекке({a} % 20))"),
        }
    }

    fn str_expr(&mut self, depth: usize) -> String {
        let a = self.int_expr(depth);
        match self.rng.below(7) {
            0 => format!("\"сан: \" + {a}"),
            1 => format!("мәтінге({a}).бас_әріп()"),
            2 => format!("\"Қазақстан\".кесінді(0, {a} % 10)"),
            3 => "\"бір,екі,,үш\".бөл(\",\").біріктір(\"-\")".to_string(),
            4 => format!("\"сәлем әлем\".ауыстыр(\"ә\", мәтінге({a}))"),
            5 => format!("[\"в\", \"а\", мәтінге({a})].біріктір(\"/\")"),
            _ => format!("мәтінге({}) + \"!\"", self.float_expr(depth)),
        }
    }

    fn bool_expr(&mut self, depth: usize) -> String {
        let a = self.int_expr(depth);
        let b = self.int_expr(depth);
        match self.rng.below(5) {
            0 => format!("{a} < {b}"),
            1 => format!("{a} == {b} немесе {a} > 0"),
            2 => format!("емес ({a} >= {b})"),
            3 => format!("бүтін_бе(мәтінге({a}))"),
            _ => format!("\"{a}\" < \"{b}\""),
        }
    }

    fn statement(&mut self, depth: usize) {
        let e = 2 + self.rng.below(2);
        match self.rng.below(16) {
            0..=2 => {
                let name = self.fresh();
                let value = self.int_expr(e);
                self.line(&format!("айнымалы {name} = {value};"));
                self.ints.push((name, true));
            }
            3..=4 if self.ints.iter().any(|(_, mutable)| *mutable) => {
                let mutable: Vec<String> = self
                    .ints
                    .iter()
                    .filter(|(_, m)| *m)
                    .map(|(n, _)| n.clone())
                    .collect();
                let name = mutable[self.rng.below(mutable.len())].clone();
                let value = self.int_expr(e);
                let op = self.rng.pick(&["=", "+=", "-=", "*="]);
                self.line(&format!("{name} {op} {value};"));
            }
            5 => {
                let value = self.str_expr(e);
                self.line(&format!("жаз({value});"));
            }
            6 => {
                let value = self.float_expr(e);
                let other = self.bool_expr(e);
                self.line(&format!("жаз({value}, {other});"));
            }
            7 if depth > 0 => {
                let cond = self.bool_expr(e);
                self.line(&format!("егер {cond} {{"));
                self.block(depth - 1);
                self.line("} әйтпесе {");
                self.block(depth - 1);
                self.line("}");
            }
            8 if depth > 0 => {
                let var = self.fresh();
                let n = self.rng.below(5);
                self.line(&format!("үшін {var} ішінде 0..{n} {{"));
                // The loop variable is a constant.
                self.ints.push((var.clone(), false));
                self.block(depth - 1);
                self.ints.retain(|(v, _)| *v != var);
                self.line("}");
            }
            9 => {
                let list = self.fresh();
                let (a, b, c) = (self.int_expr(1), self.int_expr(1), self.int_expr(e));
                self.line(&format!("айнымалы {list}: тізім<бүтін> = [{a}, {b}];"));
                self.line(&format!("{list}.қосу({c});"));
                self.line(&format!("{list}.сұрыпта();"));
                let index = self.int_expr(1);
                self.line(&format!(
                    "жаз({list}, {list}.орны({a}), {list}.бар_ма({b}), {list}[{index} % 4]);"
                ));
            }
            10 => {
                let dict = self.fresh();
                let (a, b) = (self.int_expr(e), self.int_expr(1));
                self.line(&format!(
                    "айнымалы {dict}: сөздік<мәтін, бүтін> = {{\"а\": {a}}};"
                ));
                self.line(&format!("{dict}[мәтінге({b})] = {a};"));
                self.line(&format!(
                    "жаз({dict}, {dict}.алу(\"жоқ\", 0), {dict}.кілттер(), ұзындық({dict}));"
                ));
            }
            11 if depth > 0 => {
                self.line("байқа {");
                self.block(depth - 1);
                let value = self.int_expr(e);
                self.line(&format!("    жаз({value});"));
                self.line("} ұста (қате) {");
                self.line("    жаз(\"ұсталды:\", қате);");
                self.line("}");
            }
            12 => {
                let (a, b) = (self.int_expr(e), self.int_expr(1));
                self.line(&format!("жаз(f({a}), g({b}));"));
            }
            13 => {
                let a = self.int_expr(e);
                let name = self.fresh();
                self.line(&format!("тұрақты {name} = жаңа Бала({a});"));
                self.line(&format!("жаз({name}.сипат(), {name}, түрі({name}));"));
            }
            14 if depth > 0 => {
                let counter = self.fresh();
                let n = self.rng.below(4);
                self.line(&format!("айнымалы {counter} = 0;"));
                self.line(&format!("әзірге {counter} < {n} {{"));
                self.line(&format!("    {counter} += 1;"));
                // Read only: the loop must end.
                self.ints.push((counter.clone(), false));
                self.block(depth - 1);
                self.ints.retain(|(v, _)| *v != counter);
                self.line("}");
            }
            _ => {
                let value = self.int_expr(e);
                self.line(&format!("жаз({value});"));
            }
        }
    }

    fn block(&mut self, depth: usize) {
        self.indent += 1;
        let saved = self.ints.len();
        for _ in 0..1 + self.rng.below(3) {
            self.statement(depth);
        }
        self.ints.truncate(saved);
        self.indent -= 1;
    }

    fn program(seed: u64) -> String {
        let mut g = Generator {
            rng: Rng(seed | 1),
            out: String::new(),
            indent: 0,
            ints: Vec::new(),
            names: 0,
        };
        // Functions and classes the statements may use.
        let (a, b) = (g.rng.int(), g.rng.below(5) + 1);
        g.out.push_str(&format!(
            "функция f(n: бүтін): бүтін {{\n    егер n % 3 == 0 {{ қайтар n / {b}; }}\n    қайтар n * 2 - {a};\n}}\n\
             функция g(n: бүтін): бүтін {{\n    егер n <= 0 {{ қайтар 0; }}\n    қайтар n % 10 + g(n / 10);\n}}\n\
             сынып Ата {{\n    сан: бүтін;\n    конструктор(сан: бүтін) {{ бұл.сан = сан; }}\n    \
             сипат(): мәтін {{ қайтар \"ата \" + бұл.сан; }}\n}}\n\
             сынып Бала: Ата {{\n    сипат(): мәтін {{ қайтар негіз.сипат() + \" / бала \" + (бұл.сан * {b}); }}\n}}\n"
        ));
        for _ in 0..4 + g.rng.below(8) {
            g.statement(2);
        }
        g.out
    }
}

/// stdout, stderr and the exit code.
type Outcome = (String, String, Option<i32>);

fn run(command: &mut Command) -> Outcome {
    let output = command
        .env("NO_COLOR", "1")
        .env("KZA_GC_STRESS", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
        output.status.code(),
    )
}

fn work_dir() -> PathBuf {
    let dir = env::temp_dir().join("kza-fuzz");
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn random_programs_behave_the_same_compiled() {
    let kzrunb = env!("CARGO_BIN_EXE_kzrunb");
    let dir = work_dir();
    let mut rng = Rng(seed());
    let mut errors = 0;
    for case in 0..cases(12) {
        let program = Generator::program(rng.next());
        let path = dir.join(format!("case{case}.kza"));
        fs::write(&path, &program).unwrap();
        if let Err(errors) = kza::compile(&program) {
            panic!(
                "case {case}: the generator wrote a program with errors:\n{}\n{program}",
                errors[0].render(&program, "case.kza", false)
            );
        }
        let interpreted = run(Command::new(kzrunb).arg("run").arg(&path));
        let exe = dir.join(if cfg!(windows) { "case.exe" } else { "case" });
        let built = run(Command::new(kzrunb)
            .arg("build")
            .arg(&path)
            .arg("-o")
            .arg(&exe));
        if built.2 == Some(3) {
            assert!(env::var_os("KZA_REQUIRE_CC").is_none(), "no C compiler");
            eprintln!("skipped: no C compiler");
            return;
        }
        assert_eq!(built.2, Some(0), "case {case}: build failed:\n{}", built.1);
        let native = run(&mut Command::new(&exe));
        errors += usize::from(interpreted.2 != Some(0));
        assert_eq!(
            native, interpreted,
            "case {case}: native and interpreted runs differ:\n{program}"
        );
        let _ = std::io::stderr().flush();
    }
    eprintln!("random programs: {errors} stopped with a run-time error, the same both ways");
}

/// Runs a program of files in this process (a big stack, as `kzrunb run`): what it printed,
/// and whether it ended well.
fn interpret(main: &Path) -> (String, bool) {
    let main = main.to_path_buf();
    std::thread::Builder::new()
        .stack_size(512 * 1024 * 1024)
        .spawn(move || {
            let text = fs::read_to_string(&main).unwrap();
            let (sources, compiled) = kza::compile_program(&main.display().to_string(), &text);
            let compiled = compiled.unwrap_or_else(|errors| {
                panic!("{}", sources.render(&errors[0], false));
            });
            let mut out = Vec::new();
            let mut input: &[u8] = &[];
            let ended = kza::interpreter::Interpreter::with_input(&mut out, &mut input)
                .run(&compiled.program)
                .is_ok();
            (String::from_utf8(out).unwrap(), ended)
        })
        .unwrap()
        .join()
        .unwrap()
}

/// Modules (0.9): a random program loaded as a module (`жүкте "m.kza" ретінде м;`) — all its
/// names renamed to `м.…` where nothing local hides them — prints the same and ends the same
/// as itself (but for its classes' names, `м.Бала`).
#[test]
fn random_programs_run_the_same_as_modules() {
    let dir = work_dir().join("as-module");
    fs::create_dir_all(&dir).unwrap();
    let mut rng = Rng(seed() ^ 0x6d6f_6475_6c65);
    for case in 0..cases(40) {
        let program = Generator::program(rng.next());
        let alone = dir.join("alone.kza");
        fs::write(&alone, &program).unwrap();
        fs::write(dir.join("m.kza"), &program).unwrap();
        let main = dir.join("main.kza");
        fs::write(&main, "жүкте \"m.kza\" ретінде м;\n").unwrap();
        let by_itself = interpret(&alone);
        let (printed, ended) = interpret(&main);
        // A module's classes are `м.Бала` (printed objects, `түрі`): the only difference.
        let as_module = (printed.replace("м.", ""), ended);
        assert_eq!(
            as_module, by_itself,
            "case {case}: as a module it runs otherwise:\n{program}"
        );
    }
    // The examples and the tutorial's programs: real programs, with locals that hide
    // globals, closures, classes. Not those that draw, use the network, read input, or
    // print random numbers and the time.
    let mut tried = 0;
    for program in example_sources() {
        let skip = [
            "терезе",
            "@желі",
            "желі_",
            "оқы(",
            "кездейсоқ",
            "уақыт",
            "жүкте",
        ];
        if skip.iter().any(|word| program.contains(word)) {
            continue;
        }
        fs::write(dir.join("alone.kza"), &program).unwrap();
        fs::write(dir.join("m.kza"), &program).unwrap();
        fs::write(dir.join("main.kza"), "жүкте \"m.kza\" ретінде м;\n").unwrap();
        let by_itself = interpret(&dir.join("alone.kza"));
        let (printed, ended) = interpret(&dir.join("main.kza"));
        assert_eq!(
            (printed.replace("м.", ""), ended),
            by_itself,
            "as a module this runs otherwise:\n{program}"
        );
        tried += 1;
    }
    assert!(tried >= 10, "only {tried} examples");
    eprintln!("as modules: the random programs and {tried} examples run the same");
}

// ------------------------------------------------------------------ random drawings

/// A random program that draws: shapes and text with odd numbers (negative, huge, tiny,
/// `NaN`, infinite), odd sizes and colours, at the mouse too. Four frames without a window.
fn drawing(seed: u64) -> String {
    let mut rng = Rng(seed);
    let number = |rng: &mut Rng| -> String {
        rng.pick(&[
            "0",
            "1",
            "-3",
            "7",
            "12.5",
            "40",
            "99.75",
            "150",
            "-40.25",
            "0.001",
            "-0.5",
            "300",
            "100000",
            "-100000",
            "1000000000.0",
            "(0.0 / 0)",
            "(1.0 / 0)",
            "(-1.0 / 0)",
            "тінтуір_х()",
            "тінтуір_у()",
            "(к * 13.5)",
            "терезе_ені() / 2",
        ])
        .to_string()
    };
    let colour = |rng: &mut Rng| -> String {
        match rng.below(4) {
            0 => format!(
                "\"{}\"",
                rng.pick(&["қара", "ақ", "қызыл", "көк", "мөлдір", "қызғылт сары"])
            ),
            1 => format!("\"#{:06x}\"", rng.next() & 0xff_ffff),
            2 => format!("\"#{:08x}\"", rng.next() & 0xffff_ffff),
            _ => format!(
                "түс({}, {}, {}, {})",
                rng.int() % 300,
                rng.below(256),
                rng.below(256),
                rng.below(300)
            ),
        }
    };
    let text = |rng: &mut Rng| -> String {
        rng.pick(&[
            "\"\"",
            "\"Сәлем, әлем!\"",
            "\"ӘҒҚҢӨҰҮҺІ әғқңөұүһі\"",
            "\"a\\nb\\n\\nc\"",
            "\"\\tтаб\"",
            "\"🙂 ☃ 中\"",
            "\"WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW\"",
            "мәтінге(к)",
        ])
        .to_string()
    };
    let bold = |rng: &mut Rng| {
        if rng.chance(50) {
            "ақиқат"
        } else {
            "жалған"
        }
    };
    let (w, h) = (1 + rng.below(300), 1 + rng.below(200));
    let mut p =
        format!("терезе({w}, {h}, \"фузз\");\nайнымалы к = 0;\nәзірге терезе_ашық_па() {{\n");
    p += &format!("    фон({});\n", colour(&mut rng));
    for _ in 0..3 + rng.below(10) {
        let (a, b, c, d) = (
            number(&mut rng),
            number(&mut rng),
            number(&mut rng),
            number(&mut rng),
        );
        let line = match rng.below(10) {
            0 => format!(
                "тіктөртбұрыш({a}, {b}, {c}, {d}, {}, {})",
                colour(&mut rng),
                number(&mut rng)
            ),
            1 => format!(
                "жиек({a}, {b}, {c}, {d}, {}, {}, {})",
                number(&mut rng),
                colour(&mut rng),
                number(&mut rng)
            ),
            2 => format!("шеңбер({a}, {b}, {c}, {})", colour(&mut rng)),
            3 => format!(
                "сызық({a}, {b}, {c}, {d}, {}, {})",
                number(&mut rng),
                colour(&mut rng)
            ),
            4 => format!(
                "мәтін_сал({}, {a}, {b}, {c}, {}, {})",
                text(&mut rng),
                colour(&mut rng),
                bold(&mut rng)
            ),
            5 => format!(
                "жаз(мәтін_ені({}, {a}, {}))",
                text(&mut rng),
                bold(&mut rng)
            ),
            // Clips (nested; one too many undone is nothing) and pictures at odd sizes.
            6 => format!("қию({a}, {b}, {c}, {d})"),
            7 => "қиюды_тоқтат()".to_string(),
            8 => format!("фон({})", colour(&mut rng)),
            _ => {
                let picture = rng.pick(&["kza64", "rgba8", "pal4-trns", "one"]);
                let size = match rng.below(3) {
                    0 => String::new(),
                    1 => format!(", {c}"),
                    _ => format!(", {c}, {d}"),
                };
                format!(
                    "сурет_сал({:?}, {a}, {b}{size})",
                    Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join(format!("tests/images/{picture}.png"))
                        .display()
                        .to_string()
                )
            }
        };
        p += &format!("    {line};\n");
    }
    // 0.10: the window's picture as PNG, compared byte for byte.
    p += "    к = к + 1;\n    жаз(к, терезе_ені(), терезе_биіктігі());\n    терезе_суретін_сақта(\"кадр\" + мәтінге(к) + \".png\");\n    кадр();\n}\n";
    p
}

#[test]
fn random_drawings_look_the_same_compiled() {
    let kzrunb = env!("CARGO_BIN_EXE_kzrunb");
    let dir = work_dir();
    let script = dir.join("drawing-script.txt");
    fs::write(
        &script,
        "1 тінтуір 12.5 7\n2 тінтуір -30 400\n3 тінтуір 99 99\n",
    )
    .unwrap();
    let mut rng = Rng(seed() ^ 0xD8A3);
    let mut failed = 0;
    for case in 0..cases(6) {
        let program = drawing(rng.next());
        let path = dir.join(format!("drawing{case}.kza"));
        fs::write(&path, &program).unwrap();
        let scale = ["1", "1.5", "2"][case % 3];
        let window = |command: &mut Command| {
            command
                .env("KZA_UI_HEADLESS", &script)
                .env("KZA_UI_TRACE", "1")
                .env("KZA_UI_SCALE", scale);
        };
        let pictures = |side: &str| {
            let place = dir.join(format!("drawing{case}-{side}"));
            let _ = fs::remove_dir_all(&place);
            fs::create_dir_all(&place).unwrap();
            place
        };
        let (here, there) = (pictures("run"), pictures("exe"));
        let mut interpreter = Command::new(kzrunb);
        window(interpreter.arg("run").arg(&path).current_dir(&here));
        let interpreted = run(&mut interpreter);
        let exe = dir.join(if cfg!(windows) {
            "drawing.exe"
        } else {
            "drawing"
        });
        let built = run(Command::new(kzrunb)
            .arg("build")
            .arg(&path)
            .arg("-o")
            .arg(&exe));
        if built.2 == Some(3) {
            assert!(env::var_os("KZA_REQUIRE_CC").is_none(), "no C compiler");
            eprintln!("skipped: no C compiler");
            return;
        }
        assert_eq!(built.2, Some(0), "case {case}: build failed:\n{}", built.1);
        let mut native = Command::new(&exe);
        window(native.current_dir(&there));
        let native = run(&mut native);
        failed += usize::from(interpreted.2 != Some(0));
        assert_eq!(
            native, interpreted,
            "case {case} (scale {scale}): native and interpreted drawings differ:\n{program}"
        );
        let mut names: Vec<_> = fs::read_dir(&here)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names.sort();
        let theirs = fs::read_dir(&there).unwrap().count();
        assert!(!names.is_empty(), "case {case}: no pictures");
        assert_eq!(names.len(), theirs, "case {case}: other pictures compiled");
        for name in names {
            let (a, b) = (
                fs::read(here.join(&name)).unwrap(),
                fs::read(there.join(&name)),
            );
            assert!(
                b.is_ok_and(|b| b == a),
                "case {case}: {name:?} differs compiled:\n{program}"
            );
        }
    }
    eprintln!("random drawings: {failed} stopped with a run-time error, the same both ways");
}

/// PNG written by KZA (0.10): random pictures — noise, runs, gradients, odd sizes — read back
/// by KZA's own decoder give their pixels (opaque).
#[test]
fn written_pngs_read_back() {
    let mut rng = Rng(seed() ^ 0x9E37);
    for case in 0..cases(200) {
        let (w, h) = (1 + rng.below(180), 1 + rng.below(120));
        let kind = rng.below(4);
        let base = rng.next() as u32;
        let pixels: Vec<u32> = (0..w * h)
            .map(|i| match kind {
                0 => rng.next() as u32,
                1 if rng.chance(90) => base,
                1 => rng.next() as u32,
                2 => base.wrapping_add((i % w) as u32 * 0x010203 + (i / w) as u32 * 0x030201),
                _ => [base, base ^ 0x00ff_ffff][(i / (1 + rng.below(7))) % 2],
            })
            .collect();
        let png = kza::ui::image::encode_png(w, h, &pixels);
        let image = kza::ui::image::decode(&png).unwrap_or_else(|e| panic!("case {case}: {e}"));
        assert_eq!((image.width, image.height), (w, h), "case {case}");
        assert!(
            image
                .pixels
                .iter()
                .zip(&pixels)
                .all(|(&got, &want)| got == want | 0xff00_0000),
            "case {case}: {w}×{h}, kind {kind}"
        );
    }
}

/// Video (0.10): random pictures — noise, runs, gradients, odd sizes — through the stand-in
/// camera (`KZA_CAMERA_FAKE=<png>`) into `.mov`: the same bytes from `kzrunb run` and the
/// compiled program (the JPEG encoder and the QuickTime writer of Rust and C); and the JPEG
/// encoder alone on many more, its markers and byte stuffing whole.
#[test]
fn random_videos_are_the_same_compiled() {
    let kzrunb = env!("CARGO_BIN_EXE_kzrunb");
    let dir = work_dir().join("videos");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let mut rng = Rng(seed() ^ 0x71DE);
    let picture = |rng: &mut Rng| {
        let (w, h) = (1 + rng.below(90), 1 + rng.below(70));
        let kind = rng.below(4);
        let base = rng.next() as u32;
        let pixels: Vec<u32> = (0..w * h)
            .map(|i| match kind {
                0 => rng.next() as u32,
                1 if rng.chance(85) => base,
                1 => rng.next() as u32,
                2 => base.wrapping_add((i % w) as u32 * 0x030201 + (i / w) as u32 * 0x010305),
                _ => [base, !base][(i / (1 + rng.below(9))) % 2],
            })
            .map(|p| p | 0xff00_0000)
            .collect();
        (w, h, pixels)
    };
    for case in 0..cases(300) {
        let (w, h, pixels) = picture(&mut rng);
        let jpeg = kza::media::video::encode_jpeg(w, h, &pixels);
        assert_eq!(&jpeg[..2], &[0xff, 0xd8], "case {case}");
        assert_eq!(&jpeg[jpeg.len() - 2..], &[0xff, 0xd9], "case {case}");
        let sos = jpeg.windows(2).position(|p| p == [0xff, 0xda]).unwrap();
        let data = &jpeg[sos + 14..jpeg.len() - 2];
        assert!(
            data.windows(2).all(|p| p[0] != 0xff || p[1] == 0),
            "case {case}: stuffing"
        );
    }
    let program = dir.join("video.kza");
    fs::write(
        &program,
        "тұрақты к = камера_қос();\nтерезе(64, 64, \"в\");\nбейне_жазу(к, \"в.mov\");\nкадр();\nкадр();\nжазуды_тоқтат();\nжаз(файл_өлшемі(\"в.mov\") > 0);\n",
    )
    .unwrap();
    let script = dir.join("script.txt");
    fs::write(&script, "4 жабу\n").unwrap();
    let exe = dir.join(if cfg!(windows) { "video.exe" } else { "video" });
    let built = run(Command::new(kzrunb)
        .arg("build")
        .arg(&program)
        .arg("-o")
        .arg(&exe));
    if built.2 == Some(3) {
        assert!(env::var_os("KZA_REQUIRE_CC").is_none(), "no C compiler");
        eprintln!("skipped: no C compiler");
        return;
    }
    assert_eq!(built.2, Some(0), "{}", built.1);
    for case in 0..cases(6) {
        let (w, h, pixels) = picture(&mut rng);
        let png = dir.join(format!("camera{case}.png"));
        fs::write(&png, kza::ui::image::encode_png(w, h, &pixels)).unwrap();
        let side = |name: &str| {
            let place = dir.join(format!("{name}{case}"));
            fs::create_dir_all(&place).unwrap();
            place
        };
        let (here, there) = (side("run"), side("exe"));
        let with = |command: &mut Command| {
            command
                .env("KZA_CAMERA_FAKE", &png)
                .env("KZA_UI_HEADLESS", &script)
                .env_remove("KZA_MIC_FAKE");
        };
        let mut interpreter = Command::new(kzrunb);
        with(interpreter.arg("run").arg(&program).current_dir(&here));
        let interpreted = run(&mut interpreter);
        let mut native = Command::new(&exe);
        with(native.current_dir(&there));
        let native = run(&mut native);
        assert_eq!(native, interpreted, "case {case} ({w}×{h})");
        assert_eq!(interpreted.0, "ақиқат\n", "case {case}: {}", interpreted.1);
        assert_eq!(
            fs::read(here.join("в.mov")).unwrap(),
            fs::read(there.join("в.mov")).unwrap(),
            "case {case} ({w}×{h}): the video differs compiled"
        );
    }
}

// ------------------------------------------------------------------ random JSON

/// A random JSON value as text: nested objects and lists, Kazakh text and escapes (a
/// surrogate pair, a lone surrogate), numbers of every shape, odd whitespace.
fn json_value(rng: &mut Rng, depth: usize, out: &mut String) {
    let space = |rng: &mut Rng, out: &mut String| {
        out.push_str(rng.pick(&["", "", " ", "\n  ", "\t", "\r\n"]));
    };
    match if depth > 3 {
        2 + rng.below(4)
    } else {
        rng.below(6)
    } {
        0 => {
            out.push('{');
            for i in 0..rng.below(4) {
                if i > 0 {
                    out.push(',');
                }
                space(rng, out);
                out.push_str(rng.pick(&["\"а\"", "\"кілт\"", "\"x\"", "\"\\u04d9\"", "\"\""]));
                space(rng, out);
                out.push(':');
                json_value(rng, depth + 1, out);
            }
            out.push('}');
        }
        1 => {
            out.push('[');
            for i in 0..rng.below(5) {
                if i > 0 {
                    out.push(',');
                }
                json_value(rng, depth + 1, out);
            }
            space(rng, out);
            out.push(']');
        }
        2 => {
            out.push('"');
            for _ in 0..rng.below(6) {
                out.push_str(rng.pick(&[
                    "сәлем",
                    "a",
                    " ",
                    "\\n",
                    "\\\"",
                    "\\\\",
                    "\\/",
                    "\\u0430",
                    "\\ud83d\\ude00",
                    "\\ud800",
                    "\\t",
                    "😀",
                    "ә",
                ]));
            }
            out.push('"');
        }
        3 => out.push_str(rng.pick(&[
            "0",
            "-0",
            "7",
            "-12",
            "3.25",
            "-0.5e-3",
            "1E+2",
            "9007199254740993",
            "123456789012345678901234567890",
            "1e400",
        ])),
        4 => out.push_str(rng.pick(&["true", "false", "null"])),
        _ => out.push_str(rng.pick(&["1", "\"\"", "[]", "{}"])),
    }
    space(rng, out);
}

/// Random JSON, some of it damaged, read and written again by `@json`: the same answers (or
/// the same errors) interpreted and compiled; the tokenizer never panics.
#[test]
fn random_json_reads_the_same_compiled() {
    let kzrunb = env!("CARGO_BIN_EXE_kzrunb");
    let dir = work_dir().join("json");
    fs::create_dir_all(&dir).unwrap();
    let mut rng = Rng(seed() ^ 0x15_0A);
    let count = cases(40);
    for case in 0..count {
        let mut text = String::new();
        json_value(&mut rng, 0, &mut text);
        if rng.chance(40) {
            // Damage: delete, insert or replace a character.
            let mut chars: Vec<char> = text.chars().collect();
            let at = rng.below(chars.len() + 1);
            let piece = rng.pick(&[
                ",", ":", "{", "}", "[", "]", "\"", "\\", "0", "-", "e", ".", "\n", "x",
            ]);
            match rng.below(3) {
                0 if at < chars.len() => {
                    chars.remove(at);
                }
                1 if at < chars.len() => chars[at] = piece.chars().next().unwrap(),
                _ => chars.insert(at, piece.chars().next().unwrap()),
            }
            text = chars.into_iter().collect();
        }
        let _ = kza::json::tokens(&text);
        fs::write(dir.join(format!("case{case}.json")), &text).unwrap();
    }
    let program = format!(
        "жүкте \"@json\";\nүшін і ішінде 0..{count} {{\n    байқа {{\n        жаз(json_жаз(json_талда(файл_оқы({:?} + мәтінге(і) + \".json\"))));\n    }} ұста (е) {{\n        жаз(е);\n    }}\n}}\n",
        format!("{}/case", dir.display())
    );
    let path = dir.join("read.kza");
    fs::write(&path, &program).unwrap();
    let interpreted = run(Command::new(kzrunb).arg("run").arg(&path));
    assert_eq!(interpreted.2, Some(0), "{}", interpreted.1);
    let exe = dir.join(if cfg!(windows) { "read.exe" } else { "read" });
    let built = run(Command::new(kzrunb)
        .arg("build")
        .arg(&path)
        .arg("-o")
        .arg(&exe));
    if built.2 == Some(3) {
        assert!(env::var_os("KZA_REQUIRE_CC").is_none(), "no C compiler");
        return;
    }
    assert_eq!(built.2, Some(0), "{}", built.1);
    let native = run(&mut Command::new(&exe));
    assert_eq!(native, interpreted, "@json reads differently compiled");
    let errors = interpreted
        .0
        .lines()
        .filter(|l| l.starts_with("JSON"))
        .count();
    eprintln!("random JSON: {count} texts, {errors} with errors, the same both ways");
}

/// Random text (quotes, backslashes, broken `\u` escapes, control characters, Kazakh letters,
/// emoji) for the JSON tokenizer, address encoding and request checks: no panic; tokens end
/// with `$` and each has its place; every error says where.
#[test]
fn json_tokens_and_requests_never_panic() {
    let mut rng = Rng(seed() ^ 0x70_4E);
    let pieces = [
        "{", "}", "[", "]", ":", ",", "\"", "\\", "\\u", "\\ud83d", "\\ude00", "u12", "0", "-",
        "1.5e-3", ".", "e", "true", "nul", " ", "\n", "\t", "\u{1}", "ә", "😀", "a", "/", "%",
    ];
    for _ in 0..cases(3000) {
        let text: String = (0..rng.below(20)).map(|_| rng.pick(&pieces)).collect();
        match kza::json::tokens(&text) {
            Ok(tokens) => {
                assert_eq!(tokens.len() % 2, 0, "{text:?}");
                assert_eq!(tokens[tokens.len() - 2], "$", "{text:?}");
                for place in tokens.iter().skip(1).step_by(2) {
                    let (line, col) = place.split_once(':').expect("line:column");
                    assert!(line.parse::<usize>().is_ok() && col.parse::<usize>().is_ok());
                }
            }
            Err(message) => assert!(message.starts_with(kza::json::JSON_ERROR), "{message}"),
        }
        let quoted = kza::json::quote(&text);
        let back = kza::json::tokens(&quoted).expect("a quoted text reads back");
        assert_eq!(back[0], format!("\"{text}"), "{text:?}");
        let encoded = kza::net::encode(&text);
        assert!(encoded
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~%".contains(&b)));
        let headers = [(text.clone(), text.clone())];
        let request = kza::net::Request {
            method: rng.pick(&["GET", "post", "HEAD", ""]),
            url: &format!(
                "{}{text}",
                rng.pick(&["http://", "https://a.kz/", "ftp://", ""])
            ),
            headers: &headers,
            body: &text,
            timeout_ms: rng.int(),
        };
        if let Ok(method) = kza::net::check(&request) {
            let files = kza::net::Files {
                body: "b",
                headers: "h",
                output: "o",
                errors: "e",
            };
            let config = kza::net::curl_config(&request, &method, &files);
            // Every value stays on its own line: nothing can add an option.
            assert_eq!(config.lines().count(), config.matches('\n').count());
            assert!(config
                .lines()
                .all(|l| !l.starts_with("data-binary") || l.contains("\"@b\"")));
        }
    }
}

// ------------------------------------------------------------------ PNG pictures

/// A test picture (tests/images) with random damage: bytes changed, cut short, a piece
/// repeated or the header's size, bit depth, colour type or interlacing changed.
fn damaged_png(rng: &mut Rng, pictures: &[Vec<u8>]) -> Vec<u8> {
    let mut png = pictures[rng.below(pictures.len())].clone();
    for _ in 0..1 + rng.below(3) {
        let n = png.len();
        if n == 0 {
            break;
        }
        match rng.below(7) {
            0 => {
                let at = rng.below(n);
                png[at] = rng.next() as u8;
            }
            1 => {
                let at = rng.below(n);
                png[at] ^= 1 << rng.below(8);
            }
            2 => png.truncate(rng.below(n + 1)),
            3 => {
                let (a, b) = (rng.below(n), rng.below(n));
                let piece = png[a.min(b)..a.max(b)].to_vec();
                let at = rng.below(png.len() + 1);
                png.splice(at..at, piece);
            }
            // IHDR: width, height (big ones too), bit depth, colour type, interlacing.
            4 if n > 28 => {
                let at = 16 + 4 * rng.below(2);
                let value: u32 = match rng.below(4) {
                    0 => rng.below(70) as u32,
                    1 => 8192 + rng.below(3) as u32,
                    2 => 1 << rng.below(32),
                    _ => rng.next() as u32,
                };
                png[at..at + 4].copy_from_slice(&value.to_be_bytes());
            }
            5 if n > 28 => png[24 + rng.below(5)] = [0, 1, 2, 3, 4, 6, 8, 16, 255][rng.below(9)],
            // Inside the image data, past its zlib header.
            _ if n > 60 => {
                let at = 45 + rng.below(n - 45);
                png[at] = png[at].wrapping_add(1 + rng.below(255) as u8);
            }
            _ => {}
        }
    }
    png
}

/// The PNG decoder never panics on damaged pictures, and the interpreter and an executable
/// read and draw them the same: the same sizes, the same errors, the same pixels.
#[test]
fn damaged_pictures_read_the_same_compiled() {
    let kzrunb = env!("CARGO_BIN_EXE_kzrunb");
    let images = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/images");
    let mut pictures: Vec<Vec<u8>> = fs::read_dir(&images)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "png"))
        .map(|p| fs::read(p).unwrap())
        .collect();
    pictures.sort();
    let mut rng = Rng(seed() ^ 0x0B_1A6E);
    // In the process: many pictures, quickly.
    let mut broken = 0;
    for _ in 0..cases(40) * 50 {
        let png = damaged_png(&mut rng, &pictures);
        let result = panic::catch_unwind(|| kza::ui::image::decode(&png).map(|i| i.pixels.len()));
        match result {
            Ok(Ok(_)) => {}
            Ok(Err(_)) => broken += 1,
            Err(_) => {
                let path = work_dir().join("panic.png");
                fs::write(&path, &png).unwrap();
                panic!("the decoder panicked on {}", path.display());
            }
        }
    }
    // Both ways: a program that reads and draws each picture, at scale 1.5.
    let dir = work_dir().join("png");
    fs::create_dir_all(&dir).unwrap();
    let count = cases(40);
    for case in 0..count {
        let png = if case < pictures.len() {
            pictures[case].clone()
        } else {
            damaged_png(&mut rng, &pictures)
        };
        fs::write(dir.join(format!("case{case}.png")), png).unwrap();
    }
    let program = format!(
        "терезе(40, 30, \"сурет\");\nүшін і ішінде 0..{count} {{\n    байқа {{\n        тұрақты ж = {:?} + мәтінге(і) + \".png\";\n        жаз(і, сурет_ені(ж), сурет_биіктігі(ж));\n        фон(\"#336699\");\n        сурет_сал(ж, -3.5, 2.25, 37, 21.5);\n        сурет_сал(ж, 20, 10);\n        кадр();\n    }} ұста (е) {{\n        жаз(е);\n    }}\n}}\n",
        format!("{}/case", dir.display())
    );
    let path = dir.join("pictures.kza");
    fs::write(&path, &program).unwrap();
    let script = dir.join("script.txt");
    fs::write(&script, "100000 жабу\n").unwrap();
    let window = |command: &mut Command| {
        command
            .env("KZA_UI_HEADLESS", &script)
            .env("KZA_UI_TRACE", "1")
            .env("KZA_UI_SCALE", "1.5");
    };
    let mut interpreter = Command::new(kzrunb);
    window(interpreter.arg("run").arg(&path));
    let interpreted = run(&mut interpreter);
    assert_eq!(interpreted.2, Some(0), "{}", interpreted.1);
    let exe = dir.join(if cfg!(windows) {
        "pictures.exe"
    } else {
        "pictures"
    });
    let built = run(Command::new(kzrunb)
        .arg("build")
        .arg(&path)
        .arg("-o")
        .arg(&exe));
    if built.2 == Some(3) {
        assert!(env::var_os("KZA_REQUIRE_CC").is_none(), "no C compiler");
        return;
    }
    assert_eq!(built.2, Some(0), "{}", built.1);
    let mut native = Command::new(&exe);
    window(&mut native);
    let native = run(&mut native);
    assert_eq!(native, interpreted, "pictures read differently compiled");
    let errors = interpreted
        .0
        .lines()
        .filter(|l| l.starts_with("сурет:"))
        .count();
    eprintln!(
        "damaged PNG: {} in the process ({broken} broken), {count} both ways ({errors} with errors)",
        cases(40) * 50
    );
}
