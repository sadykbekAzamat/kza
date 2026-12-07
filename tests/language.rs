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

/// Errors found before running (syntax, names, types).
fn compile_errors(source: &str) -> Vec<KzaError> {
    match kza::compile(source) {
        Err(errors) => errors,
        Ok(_) => panic!("expected errors before running:\n{source}"),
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
        айнымалы нәтиже: тізім<бүтін> = [];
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
        т.қосу(4);
        жаз(т, т.ұзындық(), ұзындық(т));
        жаз([1, 2] + [3], [[1], [2]] == [[1], [2]], т + [] == т);
        айнымалы сөздер: тізім<мәтін> = [];
        сөздер.қосу(\"сәлем\");
        жаз(сөздер, [[1], []]);
    ";
    assert_eq!(
        run(src),
        "[10, 7, 3, 4] 4 4\n[1, 2, 3] ақиқат ақиқат\n[\"сәлем\"] [[1], []]\n"
    );
}

#[test]
fn builtin_conversions() {
    let src = r#"
        жаз(бүтінге("42") + 1, бүтінге(3.9), бөлшекке("2.5") * 2, мәтінге(7) + "!");
        жаз(түрі(1), түрі(1.5), түрі("а"), түрі(ақиқат), түрі(бос), түрі([1]), түрі(жаз));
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
        "сынып А { x: бүтін; } тұрақты а = жаңа А(); а.x = \"а\";",
        "тұрақты x = 1; x = 2;",
        "функция f(а: бүтін) { } f();",
        "сынып А { } жаңа А().жоқ();",
        "сынып А { } жаз(жаңа А().жоқ);",
        "сынып А { } жаңа А(1);",
        "сынып А { } А();",
        "жаз(ұзындық(5));",
        "айнымалы т = [1]; т.жоқ();",
        "үшін x ішінде 5 { }",
        "үшін x ішінде 0..\"он\" { }",
    ];
    for src in cases {
        let errors = compile_errors(src);
        assert_eq!(errors[0].kind, ErrorKind::Type, "{src}");
    }
}

#[test]
fn name_errors() {
    let cases = [
        "жаз(белгісіз);",
        "белгісіз = 1;",
        "айнымалы x: Белгісіз = бос;",
        "функция f(а: Белгісіз) { }",
        "жаңа Белгісіз();",
        "айнымалы x = 1; айнымалы x = 2;",
        "функция f() { } функция f() { }",
    ];
    for src in cases {
        let errors = compile_errors(src);
        assert_eq!(errors[0].kind, ErrorKind::Name, "{src}");
    }
}

#[test]
fn runtime_errors() {
    let cases = [
        "жаз(1 / 0);",
        "жаз(5 % 0);",
        "жаз([1, 2][5]);",
        "жаз(9223372036854775807 + 1);",
        "жаз(бүтінге(\"сан емес\"));",
    ];
    for src in cases {
        assert!(kza::compile(src).is_ok(), "{src} should pass the checker");
        assert_eq!(run_err(src).kind, ErrorKind::Runtime, "{src}");
    }
}

// ------------------------------------------------------------ static checks

#[test]
fn errors_are_found_before_the_program_runs() {
    let (out, result) = execute("жаз(\"бастау\");\nайнымалы x: бүтін = \"а\";");
    assert_eq!(out, "", "nothing may run when the program has a type error");
    let err = result.unwrap_err();
    assert_eq!((err.kind, err.span.line), (ErrorKind::Type, 2));
}

#[test]
fn errors_in_functions_that_are_never_called_are_found() {
    assert_eq!(
        compile_errors("функция f() { жаз(\"а\" - 1); }")[0].kind,
        ErrorKind::Type
    );
    let src = "сынып А { әдіс() { жаз(бұл.жоқ); } }";
    assert_eq!(compile_errors(src)[0].kind, ErrorKind::Type);
}

#[test]
fn all_errors_are_reported_in_source_order() {
    let src = "жаз(а);\nайнымалы x: бүтін = \"а\";\nфункция f() { жаз(б); }\nжаз(1 + ақиқат);";
    let lines: Vec<usize> = compile_errors(src).iter().map(|e| e.span.line).collect();
    assert_eq!(lines, [1, 2, 3, 4]);
}

#[test]
fn missing_return_is_found() {
    let src = "функция f(x: бүтін): бүтін { егер x > 0 { қайтар 1; } }";
    assert_eq!(compile_errors(src)[0].kind, ErrorKind::Type);

    let ok = "
        функция а(x: бүтін): бүтін { егер x > 0 { қайтар 1; } әйтпесе { қайтар 2; } }
        функция б(): бүтін { әзірге ақиқат { қайтар 1; } }
        функция в(): бүтін { { қайтар 1; } }
        жаз(а(1), б(), в());
    ";
    assert_eq!(run(ok), "1 1 1\n");

    // A loop that can be left with `тоқта` may finish without returning.
    let src = "функция f(): бүтін { әзірге ақиқат { тоқта; } }";
    assert_eq!(compile_errors(src)[0].kind, ErrorKind::Type);
}

#[test]
fn functions_may_use_variables_declared_later() {
    let src = "
        функция көрсет() { жаз(хабар); }
        айнымалы хабар = \"сәлем\";
        көрсет();
    ";
    assert_eq!(run(src), "сәлем\n");
}

#[test]
fn typed_lists() {
    let src = "
        айнымалы т = [1, 2];
        жаз(т[0] + 1);
        функция бос_тізім(): тізім<мәтін> { қайтар []; }
        функция ұзын(т: тізім<бүтін>): бүтін { қайтар ұзындық(т); }
        сынып Себет { заттар: тізім<мәтін> = []; }
        жаз(бос_тізім(), ұзын([]), жаңа Себет().заттар);
        сынып А { }
        тұрақты нысандар = [бос, жаңа А()];
        жаз(ұзындық(нысандар));
        айнымалы жабық: тізім<бүтін>= [];
        жабық.қосу(1);
        жаз(жабық);
    ";
    assert_eq!(run(src), "2\n[] 0 []\n2\n[1]\n");
}

#[test]
fn list_type_errors() {
    let cases = [
        "айнымалы т = [1, \"а\"];",
        "айнымалы т = [];",
        "айнымалы т = [бос];",
        "айнымалы т = [\"а\"]; жаз(т[0] - 1);",
        "айнымалы т = [1]; т.қосу(\"а\");",
        "айнымалы т: тізім<бөлшек> = [1];",
        "айнымалы т = [1]; т[0] = 2.5;",
        "айнымалы а: тізім<бүтін> = [1]; айнымалы б: тізім<бөлшек> = а;",
        "үшін x ішінде [\"а\"] { жаз(x * 2); }",
        "айнымалы x = бос;",
    ];
    for src in cases {
        assert_eq!(compile_errors(src)[0].kind, ErrorKind::Type, "{src}");
    }
}

#[test]
fn function_types() {
    let src = "
        функция қолдан(ф: функция(бүтін): бүтін, x: бүтін): бүтін { қайтар ф(x); }
        функция қос_бір(x: бүтін): бүтін { қайтар x + 1; }
        жаз(қолдан(қос_бір, 41));
        айнымалы ф: функция(бүтін): бүтін = қос_бір;
        жаз(ф(1));
        сынып Санауыш {
            саны: бүтін = 0;
            арттыр(): бүтін { бұл.саны += 1; қайтар бұл.саны; }
        }
        тұрақты с = жаңа Санауыш();
        тұрақты келесі: функция(): бүтін = с.арттыр;
        келесі();
        жаз(келесі());
        айнымалы бос_ф: функция() = бос;
        жаз(бос_ф == бос);
        жаз(с.арттыр == с.арттыр, қос_бір == қос_бір, с.арттыр == жаңа Санауыш().арттыр);
    ";
    assert_eq!(run(src), "42\n2\n2\nақиқат\nақиқат ақиқат жалған\n");
}

#[test]
fn function_type_errors() {
    let f = "функция қос(а: бүтін, б: бүтін): бүтін { қайтар а + б; }\n";
    let cases = [
        "тұрақты ф = қос;\nф(1);",
        "айнымалы ф: функция(мәтін): бүтін = қос;",
        "айнымалы ф = қос;\nф = 5;",
        "функция қолдан(ф: функция(бүтін): бүтін) { }\nқолдан(қос);",
        "функция қолдан(ф: функция(бүтін): бүтін) { ф(\"а\"); }",
    ];
    for case in cases {
        let src = format!("{f}{case}");
        assert_eq!(compile_errors(&src)[0].kind, ErrorKind::Type, "{src}");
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
        "айнымалы т: тізім = [];",
        "айнымалы т: тізім<бүтін = [];",
        "функция f(ф: функция(бүтін) { }",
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
