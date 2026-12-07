//! End-to-end tests: run KZA source and compare what it prints.

use std::thread;

use kza::{ErrorKind, KzaError};

/// Runs on a thread with a large stack, like the `kzrunb` binary does.
fn execute(source: &str) -> (String, Result<(), KzaError>) {
    let source = source.to_string();
    thread::Builder::new()
        .stack_size(512 * 1024 * 1024)
        .spawn(move || {
            let mut out = Vec::new();
            let result = kza::run_source(&source, &mut out);
            (String::from_utf8(out).unwrap(), result)
        })
        .unwrap()
        .join()
        .unwrap()
}

fn run(source: &str) -> String {
    let (out, result) = execute(source);
    if let Err(e) = result {
        panic!("unexpected error:\n{}", e.render(source, "test.kza", false));
    }
    out
}

fn run_err(source: &str) -> KzaError {
    match execute(source) {
        (_, Err(e)) => e,
        (out, Ok(())) => panic!("expected an error, program printed:\n{out}"),
    }
}

#[test]
fn arithmetic_and_precedence() {
    assert_eq!(run("жаз(1 + 2 * 3, (1 + 2) * 3, -2 * 3);"), "7 9 -6\n");
    assert_eq!(
        run("жаз(10 / 3, 10 % 3, 10.0 / 4, 7 / 2.0);"),
        "3 1 2.5 3.5\n"
    );
    assert_eq!(run("жаз(2.0 * 3);"), "6.0\n");
}

#[test]
fn strings_and_concatenation() {
    assert_eq!(run(r#"жаз("Сәлем, " + "әлем" + "!");"#), "Сәлем, әлем!\n");
    assert_eq!(
        run(r#"жаз("жас: " + 18, "ақиқат? " + ақиқат);"#),
        "жас: 18 ақиқат? ақиқат\n"
    );
    assert_eq!(
        run(r#"жаз(ұзындық("сәлем"), "қазақ".ұзындық(), "абв"[1]);"#),
        "5 5 б\n"
    );
}

#[test]
fn comparison_and_logic() {
    let src = r#"
        жаз(1 < 2, 2 <= 2, 3 > 4, 1 == 1.0, "а" != "б");
        жаз(ақиқат және жалған, ақиқат немесе жалған, емес ақиқат, !жалған);
        жаз(1 < 2 && 2 < 3, жалған || ақиқат);
    "#;
    assert_eq!(
        run(src),
        "ақиқат ақиқат жалған ақиқат ақиқат\nжалған ақиқат жалған ақиқат\nақиқат ақиқат\n"
    );
}

#[test]
fn logic_short_circuits() {
    // The right side would fail with a division by zero if it were evaluated.
    assert_eq!(
        run("жаз(жалған және 1 / 0 == 0, ақиқат немесе 1 / 0 == 0);"),
        "жалған ақиқат\n"
    );
}

#[test]
fn variables_and_scopes() {
    let src = "
        айнымалы x = 1;
        {
            айнымалы x = 2;
            жаз(x);
        }
        жаз(x);
        x += 10;
        x *= 2;
        жаз(x);
    ";
    assert_eq!(run(src), "2\n1\n22\n");
}

#[test]
fn typed_declarations_get_defaults_and_widen_ints() {
    let src = "
        айнымалы а: бүтін;
        айнымалы б: мәтін;
        айнымалы в: бөлшек = 3;
        жаз(а, \"[\" + б + \"]\", в);
    ";
    assert_eq!(run(src), "0 [] 3.0\n");
}

#[test]
fn if_else_chain() {
    let src = "
        функция баға(ұпай: бүтін): мәтін {
            егер ұпай >= 90 { қайтар \"өте жақсы\"; }
            әйтпесе егер ұпай >= 70 { қайтар \"жақсы\"; }
            әйтпесе { қайтар \"қанағаттанарлық\"; }
        }
        жаз(баға(95));
        жаз(баға(75));
        жаз(баға(10));
    ";
    assert_eq!(run(src), "өте жақсы\nжақсы\nқанағаттанарлық\n");
}

#[test]
fn while_with_break_and_continue() {
    let src = "
        айнымалы i = 0;
        айнымалы нәтиже = [];
        әзірге ақиқат {
            i += 1;
            егер i % 2 == 0 { жалғастыр; }
            егер i > 7 { тоқта; }
            нәтиже.қосу(i);
        }
        жаз(нәтиже);
    ";
    assert_eq!(run(src), "[1, 3, 5, 7]\n");
}

#[test]
fn for_over_range_list_and_string() {
    let src = r#"
        айнымалы қосынды = 0;
        үшін i ішінде 1..5 { қосынды += i; }
        жаз(қосынды);
        үшін (x ішінде [10, 20]) { жаз(x); }
        үшін ә ішінде "әб" { жаз(ә); }
        жаз(0..3);
    "#;
    assert_eq!(run(src), "10\n10\n20\nә\nб\n[0, 1, 2]\n");
}

#[test]
fn functions_recursion_and_hoisting() {
    let src = "
        жаз(факториал(10));
        функция факториал(n: бүтін): бүтін {
            егер n <= 1 { қайтар 1; }
            қайтар n * факториал(n - 1);
        }
    ";
    assert_eq!(run(src), "3628800\n");
}

#[test]
fn closures_capture_their_environment() {
    let src = "
        айнымалы саны = 0;
        функция келесі(): бүтін {
            саны += 1;
            қайтар саны;
        }
        келесі();
        келесі();
        жаз(келесі(), саны);
    ";
    assert_eq!(run(src), "3 3\n");
}

#[test]
fn deep_recursion_works() {
    let src = "
        функция тереңдік(n: бүтін): бүтін {
            егер n == 0 { қайтар 0; }
            қайтар 1 + тереңдік(n - 1);
        }
        жаз(тереңдік(2500));
    ";
    assert_eq!(run(src), "2500\n");
}

#[test]
fn infinite_recursion_is_an_error_not_a_crash() {
    let err = run_err("функция f(): бүтін { қайтар f(); }\nf();");
    assert_eq!(err.kind, ErrorKind::Runtime);
    assert!(err.message.contains("рекурсия"), "{}", err.message);
}

#[test]
fn classes_from_the_spec() {
    let src = r#"
        сынып Адам {
            атау: мәтін;
            жас: бүтін;

            конструктор(атау: мәтін, жас: бүтін) {
                бұл.атау = атау;
                бұл.жас = жас;
            }

            сәлемБер() {
                жаз("Сәлем, " + бұл.атау);
            }
        }

        тұрақты адам = жаңа Адам("Қазақстан", 18);

        адам.сәлемБер();
    "#;
    assert_eq!(run(src), "Сәлем, Қазақстан\n");
}

#[test]
fn objects_are_references() {
    let src = "
        сынып Нүкте {
            x: бүтін = 0;
            y: бүтін = 0;
            жылжыт(dx: бүтін) { бұл.x += dx; }
        }
        тұрақты а = жаңа Нүкте();
        тұрақты б = а;
        б.жылжыт(5);
        жаз(а.x, а == б, а == жаңа Нүкте());
        жаз(а);
    ";
    assert_eq!(run(src), "5 ақиқат жалған\n<Нүкте нысаны>\n");
}

#[test]
fn objects_as_typed_fields_and_params() {
    let src = r#"
        сынып Түйін {
            мән: бүтін;
            келесі: Түйін;
            конструктор(мән: бүтін, келесі: Түйін) {
                бұл.мән = мән;
                бұл.келесі = келесі;
            }
        }
        айнымалы тізбек = жаңа Түйін(1, жаңа Түйін(2, жаңа Түйін(3, бос)));
        айнымалы қосынды = 0;
        айнымалы ағымдағы = тізбек;
        әзірге ағымдағы != бос {
            қосынды += ағымдағы.мән;
            ағымдағы = ағымдағы.келесі;
        }
        жаз(қосынды);
    "#;
    assert_eq!(run(src), "6\n");
}

#[test]
fn lists() {
    let src = "
        айнымалы т = [1, 2, 3];
        т[0] = 10;
        т[1] += 5;
        т.қосу([4, \"бес\"]);
        жаз(т, т.ұзындық(), ұзындық(т));
        жаз([1, 2] + [3], [1, [2]] == [1, [2]]);
    ";
    assert_eq!(run(src), "[10, 7, 3, [4, \"бес\"]] 4 4\n[1, 2, 3] ақиқат\n");
}

#[test]
fn builtin_conversions() {
    let src = r#"
        жаз(бүтінге("42") + 1, бүтінге(3.9), бөлшекке("2.5") * 2, мәтінге(7) + "!");
        жаз(түрі(1), түрі(1.5), түрі("а"), түрі(ақиқат), түрі(бос), түрі([]), түрі(жаз));
    "#;
    assert_eq!(
        run(src),
        "43 3 5.0 7!\nбүтін бөлшек мәтін логикалық бос тізім функция\n"
    );
}

#[test]
fn builtins_can_be_shadowed() {
    assert_eq!(run("айнымалы ұзындық = 3;\nжаз(ұзындық);"), "3\n");
}

#[test]
fn comments_are_ignored() {
    assert_eq!(run("// бір жол\n/* көп\nжол */ жаз(1); // соңы"), "1\n");
}

// ------------------------------------------------------------------ errors

#[test]
fn missing_semicolon_points_at_end_of_line() {
    let err = run_err("айнымалы x = 5\nжаз(x);");
    assert_eq!(err.kind, ErrorKind::Syntax);
    assert_eq!((err.span.line, err.span.col), (1, 15));
}

#[test]
fn type_errors() {
    let cases = [
        "айнымалы x: бүтін = \"а\";",
        "айнымалы x = 5; x = \"а\";",
        "жаз(\"а\" - 1);",
        "егер 1 { }",
        "функция f(n: бүтін) { } f(\"а\");",
        "функция f(): бүтін { қайтар \"а\"; } f();",
        "функция f() { қайтар 1; } f();",
        "функция f(): бүтін { } f();",
        "айнымалы x: Белгісіз = бос;",
        "сынып А { x: бүтін; } тұрақты а = жаңа А(); а.x = \"а\";",
    ];
    for src in cases {
        assert_eq!(run_err(src).kind, ErrorKind::Type, "{src}");
    }
}

#[test]
fn runtime_errors() {
    let cases = [
        "жаз(белгісіз);",
        "тұрақты x = 1; x = 2;",
        "жаз(1 / 0);",
        "жаз(5 % 0);",
        "жаз([1, 2][5]);",
        "жаз(9223372036854775807 + 1);",
        "функция f(а: бүтін) { } f();",
        "сынып А { } жаңа А().жоқ();",
        "сынып А { } жаз(жаңа А().жоқ);",
        "жаз(бүтінге(\"сан емес\"));",
        "айнымалы x = 1; айнымалы x = 2;",
    ];
    for src in cases {
        assert_eq!(run_err(src).kind, ErrorKind::Runtime, "{src}");
    }
}

#[test]
fn syntax_errors() {
    let cases = [
        "айнымалы = 5;",
        "тұрақты x;",
        "тоқта;",
        "қайтар 1;",
        "жаз(бұл);",
        "1 = 2;",
        "жаз(\"жабылмаған);",
        "егер ақиқат { жаз(1);",
        "функция f(а: бүтін, а: бүтін) { }",
        "сынып А { x: бүтін; x: бүтін; }",
        "жаз(1 & 2);",
    ];
    for src in cases {
        assert_eq!(run_err(src).kind, ErrorKind::Syntax, "{src}");
    }
}

#[test]
fn render_shows_source_line_and_caret() {
    let src = "жаз(1);\nжаз(1 / 0);";
    let rendered = run_err(src).render(src, "main.kza", false);
    assert_eq!(
        rendered,
        "Орындау қатесі: нөлге бөлуге болмайды\n --> main.kza:2:7\n  |\n2 | жаз(1 / 0);\n  |       ^\n"
    );
}

// ---------------------------------------------------------------- examples

#[test]
fn all_examples_run() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/examples");
    let mut count = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "kza") {
            let source = std::fs::read_to_string(&path).unwrap();
            let (_, result) = execute(&source);
            if let Err(e) = result {
                panic!("{}", e.render(&source, &path.display().to_string(), false));
            }
            count += 1;
        }
    }
    assert!(count >= 5, "expected example programs in {dir}");
}
