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
        класс Адам {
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

/// 0.10.1: `класс` is the word for a class; `сынып`, the earlier one, still works and means the
/// same — in one program both may be used, and a class of one is the parent of the other's.
#[test]
fn the_earlier_word_for_a_class_still_works() {
    let src = r#"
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
    "#;
    assert_eq!(run(src), "Бөрік Ау-ау класс Ит <класс Жануар>\n");
    // Both are keywords, not names; a message tells the word as it is written.
    for word in ["класс", "сынып"] {
        let errors = compile_errors(&format!("айнымалы {word} = 9;"));
        assert_eq!(
            errors[0].message,
            format!("айнымалы атауы күтілді, бірақ '{word}' табылды")
        );
    }
    // A name that looks like the word is told with the new one.
    let e = run_err("жаз(клас);");
    assert!(
        e.message.contains("'класс' деп жазғыңыз келді ме?"),
        "{}",
        e.message
    );
    let e = compile_errors("класс А { } жаңа Б();");
    assert!(
        e[0].message.contains("белгісіз класс 'Б'"),
        "{}",
        e[0].message
    );
}

#[test]
fn objects_are_references() {
    let src = "
        класс Нүкте {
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
        класс Түйін {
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
        "класс А { x: бүтін; } тұрақты а = жаңа А(); а.x = \"а\";",
        "тұрақты x = 1; x = 2;",
        "функция f(а: бүтін) { } f();",
        "класс А { } жаңа А().жоқ();",
        "класс А { } жаз(жаңа А().жоқ);",
        "класс А { } жаңа А(1);",
        "класс А { } А();",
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

// -------------------------------------------------------- standard library

#[test]
fn numbers_library() {
    assert_eq!(
        run("жаз(түбір(16), дәреже(2, 10), дәреже(2, 0.5) == түбір(2), дәреже(-1, 999999999999));"),
        "4.0 1024 ақиқат -1\n"
    );
    assert_eq!(
        run("жаз(модуль(-5), модуль(-2.5), ең_кіші(3, 7), ең_үлкен(3, 7), ең_кіші(1, 2.5));"),
        "5 2.5 3 7 1.0\n"
    );
    assert_eq!(
        run("жаз(дөңгелекте(2.5), дөңгелекте(-2.5), дөңгелекте(2.4), дөңгелекте(7));"),
        "3 -3 2 7\n"
    );
    assert_eq!(
        run(r#"жаз(бүтін_бе(" 42 "), бүтін_бе("4.2"), бөлшек_пе("4.2"), бөлшек_пе("x"));"#),
        "ақиқат жалған ақиқат жалған\n"
    );
}

#[test]
fn random_numbers_stay_in_their_range() {
    let out = run("айнымалы ішінде_ме = ақиқат;\n\
         үшін i ішінде 0..1000 {\n\
             тұрақты x = кездейсоқ(-2, 2);\n\
             ішінде_ме = ішінде_ме және x >= -2 және x <= 2;\n\
         }\n\
         жаз(ішінде_ме, кездейсоқ(5, 5));");
    assert_eq!(out, "ақиқат 5\n");
}

#[test]
fn time_passes_while_waiting() {
    let out = run("тұрақты а = уақыт();\nкүт(30);\nжаз(уақыт() - а >= 30, а > 1700000000000);");
    assert_eq!(out, "ақиқат ақиқат\n");
}

#[test]
fn string_methods() {
    assert_eq!(
        run(r#"жаз("а,б,,в".бөл(","), " бір  екі ".бөл(), "әб".бөл(""));"#),
        "[\"а\", \"б\", \"\", \"в\"] [\"бір\", \"екі\"] [\"ә\", \"б\"]\n"
    );
    assert_eq!(
        run(r#"жаз("Сәлем, Әлем".бас_әріп(), "ҚАЗАҚ ТІЛІ".кіші_әріп());"#),
        "СӘЛЕМ, ӘЛЕМ қазақ тілі\n"
    );
    assert_eq!(
        run(
            r#"жаз("сәлем".кесінді(1, 3), "сәлем".орны("лем"), " а ".тазала(), "аа".ауыстыр("а", "ә"));"#
        ),
        "әл 2 а әә\n"
    );
    assert_eq!(
        run(r#"жаз("сәлем".бар_ма("әл"), "сәлем".басталады("сә"), "сәлем".аяқталады("х"));"#),
        "ақиқат ақиқат жалған\n"
    );
}

#[test]
fn list_methods() {
    let out = run("айнымалы т = [5, 3, 9, 1];\n\
         т.сұрыпта();\n\
         жаз(т);\n\
         т.кері();\n\
         т.кірістір(0, 100);\n\
         жаз(т, т.кесінді(1, 3), т.бар_ма(3), т.орны(1), т.орны(42));\n\
         жаз(т.жой(0), т);\n\
         айнымалы с = [\"в\", \"а\", \"б\"];\n\
         с.сұрыпта();\n\
         жаз(с.біріктір(\"-\"));");
    assert_eq!(
        out,
        "[1, 3, 5, 9]\n[100, 9, 5, 3, 1] [9, 5] ақиқат 4 -1\n100 [9, 5, 3, 1]\nа-б-в\n"
    );
}

/// Every NaN goes last, whatever its sign: `0.0 / 0` is a negative NaN on x86 and a positive
/// one on ARM, and `-` turns one into the other. `-0.0` comes before `0.0`.
#[test]
fn nan_sorts_last_whatever_its_sign() {
    let out = run("тұрақты н = 0.0 / 0;\n\
         айнымалы т = [н, 1.0, -н, 0.0, -1.0 / 0, -0.0, н];\n\
         т.сұрыпта();\n\
         жаз(т, т.орны(0.0));");
    assert_eq!(out, "[-inf, -0.0, 0.0, 1.0, NaN, NaN, NaN] 1\n");
}

#[test]
fn files() {
    let path = std::env::temp_dir().join("kza-language-files.txt");
    let path = path.display().to_string().replace('\\', "/");
    let out = run(&format!(
        "файл_жаз(\"{path}\", \"бір\\n\");\n\
         файл_қос(\"{path}\", \"екі\");\n\
         жаз(файл_бар_ма(\"{path}\"), файл_оқы(\"{path}\").бөл(\"\\n\"));"
    ));
    assert_eq!(out, "ақиқат [\"бір\", \"екі\"]\n");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn library_type_errors() {
    let cases = [
        "түбір(\"тоғыз\");",
        "кездейсоқ(1);",
        "кездейсоқ(1, 2.5);",
        "жаз(\"а\".бөл(1));",
        "жаз([1, 2].біріктір(\",\"));",
        "класс А { } айнымалы т = [жаңа А()]; т.сұрыпта();",
        "айнымалы т = [1]; т.кірістір(0, \"а\");",
        "жаз([1.5].бар_ма(1));",
        "жаз(\"а\".жоқ());",
        "файл_жаз(\"а.txt\", 5);",
    ];
    for src in cases {
        let errors = compile_errors(src);
        assert_eq!(errors[0].kind, ErrorKind::Type, "{src}");
    }
}

#[test]
fn library_runtime_errors() {
    let cases = [
        (
            "кездейсоқ(5, 1);",
            "кездейсоқ(5, 1): бірінші сан екіншісінен үлкен",
        ),
        ("дәреже(2, -1);", "бүтін санның дәрежесі теріс"),
        ("дәреже(10, 19);", "толып кетті"),
        ("модуль(-9223372036854775807 - 1);", "толып кетті"),
        (
            "\"сәлем\".кесінді(2, 9);",
            "2..9 аралығы шектен тыс (ұзындығы 5)",
        ),
        ("[1, 2].жой(2);", "2 индексі шектен тыс (ұзындығы 2)"),
        (
            "[1, 2].кірістір(3, 0);",
            "3 индексі шектен тыс (ұзындығы 2)",
        ),
        ("файл_оқы(\"жоқ-файл.txt\");", "\"жоқ-файл.txt\" жоқ"),
        (
            "файл_жаз(\"жоқ-бума/а.txt\", \"а\");",
            "\"жоқ-бума/а.txt\" — оның бумасы жоқ",
        ),
    ];
    for (src, message) in cases {
        assert!(kza::compile(src).is_ok(), "{src} should pass the checker");
        let err = run_err(src);
        assert_eq!(err.kind, ErrorKind::Runtime, "{src}");
        assert!(err.message.contains(message), "{src}: {}", err.message);
    }
    // Rounding something that is not a number is a type error, as in `бүтінге`.
    assert_eq!(run_err("дөңгелекте(0.0 / 0);").kind, ErrorKind::Type);
}

#[test]
fn library_functions_can_be_shadowed_and_used_as_values() {
    assert_eq!(
        run("айнымалы ең_үлкен = 3;\nтұрақты ф = түбір;\nжаз(ең_үлкен, ф(4), ф);"),
        "3 2.0 <кірістірілген функция түбір>\n"
    );
}

// ------------------------------------------------------ dictionaries, errors, files

#[test]
fn dictionaries() {
    let out = run("айнымалы с = {\"бір\": 1, \"екі\": 2};\n\
         с[\"үш\"] = 3;\n\
         с[\"бір\"] += 10;\n\
         жаз(с, ұзындық(с), с.ұзындық(), с[\"бір\"], түрі(с));\n\
         үшін к ішінде с { жаз(к, с[к]); }\n\
         жаз(с.бар_ма(\"екі\"), с.бар_ма(\"он\"), с.алу(\"он\", 0), с.кілттер(), с.мәндер());\n\
         жаз(с.жой(\"бір\"), с);\n\
         с[\"бір\"] = 1;\n\
         жаз(с, с == {\"бір\": 1, \"екі\": 2, \"үш\": 3}, {1: ақиқат} != {1: жалған});\n\
         айнымалы топ: сөздік<бүтін, тізім<мәтін>> = {};\n\
         топ[7] = [\"а\"];\n\
         топ[7].қосу(\"б\");\n\
         жаз(топ, {ақиқат: 1.5});");
    assert_eq!(
        out,
        "{\"бір\": 11, \"екі\": 2, \"үш\": 3} 3 3 11 сөздік\n\
         бір 11\nекі 2\nүш 3\n\
         ақиқат жалған 0 [\"бір\", \"екі\", \"үш\"] [11, 2, 3]\n\
         11 {\"екі\": 2, \"үш\": 3}\n\
         {\"екі\": 2, \"үш\": 3, \"бір\": 1} ақиқат ақиқат\n\
         {7: [\"а\", \"б\"]} {ақиқат: 1.5}\n"
    );
}

#[test]
fn dictionary_errors() {
    for src in [
        "айнымалы с: сөздік<бөлшек, бүтін> = {};",
        "айнымалы с = {};",
        "айнымалы с = {1: \"а\", \"б\": \"в\"};",
        "айнымалы с = {1: 2}; жаз(с[\"а\"]);",
        "айнымалы с = {1: 2}; с.жоқ();",
        "айнымалы с = {1: 2}; с[1] = \"а\";",
    ] {
        assert_eq!(compile_errors(src)[0].kind, ErrorKind::Type, "{src}");
    }
    let err = run_err("айнымалы с = {\"а\": 1};\nжаз(с[\"б\"]);");
    assert_eq!(
        (err.kind, err.message.as_str()),
        (ErrorKind::Runtime, "\"б\" кілті жоқ")
    );
    assert_eq!(
        run_err("айнымалы с = {1: 1};\nс[2] += 1;").message,
        "2 кілті жоқ"
    );
    assert_eq!(run_err("жаз({1: 1}.жой(5));").message, "5 кілті жоқ");
}

#[test]
fn catching_errors() {
    let out = run(
        "функция бөл(а: бүтін, б: бүтін): бүтін {\n\
             егер б == 0 { лақтыр \"нөлге бөлінбейді\"; }\n\
             қайтар а / б;\n\
         }\n\
         байқа { жаз(бөл(6, 3)); жаз(бөл(1, 0)); жаз(\"шықпайды\"); } ұста (қ) { жаз(\"қате:\", қ); }\n\
         байқа { жаз([1][9]); } ұста (қ) { жаз(қ); }\n\
         байқа { жаз(1 / 0); } ұста { жаз(\"бір нәрсе болды\"); }\n\
         функция шексіз(n: бүтін): бүтін { қайтар шексіз(n + 1); }\n\
         байқа { шексіз(0); } ұста (қ) { жаз(қ); }\n\
         жаз(бөл(8, 2));\n\
         функция таб(т: тізім<бүтін>, i: бүтін): бүтін {\n\
             байқа { қайтар т[i]; } ұста { қайтар -1; }\n\
         }\n\
         жаз(таб([4], 0), таб([4], 3));\n\
         үшін i ішінде 0..5 {\n\
             байқа {\n\
                 егер i == 1 { жалғастыр; }\n\
                 егер i == 3 { тоқта; }\n\
                 лақтыр \"i=\" + i;\n\
             } ұста (қ) { жаз(қ); }\n\
         }\n\
         байқа {\n\
             байқа { лақтыр \"ішкі\"; } ұста (қ) { лақтыр қ + \" → сыртқы\"; }\n\
         } ұста (қ) { жаз(қ); }",
    );
    assert_eq!(
        out,
        "2\nқате: нөлге бөлінбейді\n9 индексі шектен тыс (ұзындығы 1)\nбір нәрсе болды\n\
         шақырулар тым терең (3000-нан асты): шексіз рекурсия болуы мүмкін\n4\n4 -1\n\
         i=0\ni=2\nішкі → сыртқы\n"
    );
    let err = run_err("лақтыр \"өз қатем\";");
    assert_eq!(
        (err.kind, err.message.as_str()),
        (ErrorKind::Runtime, "өз қатем")
    );
    for src in [
        "лақтыр 5;",
        "байқа { } ұста (қ) { қ = \"а\"; }",
        "функция f(): бүтін { байқа { қайтар 1; } ұста { } }",
    ] {
        assert!(!compile_errors(src).is_empty(), "{src}");
    }
    // A function may end with `лақтыр` or with a `байқа` whose two parts both return.
    assert!(kza::compile("функция f(): бүтін { лақтыр \"жоқ\"; }").is_ok());
    assert!(kza::compile("функция f(): бүтін { байқа { қайтар 1; } ұста { қайтар 2; } }").is_ok());
}

/// Writes `files` (name, text) into a new directory and loads its `main.kza`.
fn load_files(
    dir_name: &str,
    files: &[(&str, &str)],
) -> (kza::Sources, Result<kza::Compiled, Vec<KzaError>>) {
    let dir = std::env::temp_dir().join(dir_name);
    let _ = std::fs::remove_dir_all(&dir);
    for (name, text) in files {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let main = dir.join("main.kza");
    let text = std::fs::read_to_string(&main).unwrap();
    kza::compile_program(&main.display().to_string(), &text)
}

#[test]
fn programs_of_several_files() {
    let (sources, compiled) = load_files(
        "kza-modules-ok",
        &[
            (
                "main.kza",
                "жүкте \"lib/geometry.kza\";\nжүкте \"lib/util.kza\";\nжаз(аудан(2.0), ЕСЕП);",
            ),
            (
                "lib/geometry.kza",
                "жүкте \"util.kza\";\nфункция аудан(р: бөлшек): бөлшек { қайтар ПИ * р * р; }",
            ),
            (
                "lib/util.kza",
                "тұрақты ПИ = 3.0;\nтұрақты ЕСЕП = \"util бір рет жүктелді\";",
            ),
        ],
    );
    let compiled = compiled.unwrap_or_else(|e| panic!("{}", sources.render(&e[0], false)));
    assert_eq!(sources.files.len(), 3);
    let mut out = Vec::new();
    kza::interpreter::Interpreter::new(&mut out)
        .run(&compiled.program)
        .unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "12.0 util бір рет жүктелді\n"
    );

    // An error is shown in the file it is in.
    let (sources, compiled) = load_files(
        "kza-modules-error",
        &[
            ("main.kza", "жүкте \"lib.kza\";\nf();"),
            ("lib.kza", "функция f() {\n    жаз(1 / 0);\n}"),
        ],
    );
    let mut out = Vec::new();
    let err = kza::interpreter::Interpreter::new(&mut out)
        .run(&compiled.ok().unwrap().program)
        .unwrap_err();
    let shown = sources.render(&err, false);
    assert!(shown.contains("lib.kza:2:11"), "{shown}");
    assert!(shown.contains("жаз(1 / 0);"), "{shown}");

    let (_, cycle) = load_files(
        "kza-modules-cycle",
        &[
            ("main.kza", "жүкте \"a.kza\";"),
            ("a.kza", "жүкте \"b.kza\";"),
            ("b.kza", "жүкте \"a.kza\";"),
        ],
    );
    let errors = cycle.err().unwrap();
    assert!(errors[0].message.contains("тұйық"), "{}", errors[0].message);
    let (_, missing) = load_files("kza-modules-missing", &[("main.kza", "жүкте \"жоқ.kza\";")]);
    assert!(missing.err().unwrap()[0].message.contains("табылмады"));
    let (_, nested) = load_files(
        "kza-modules-nested",
        &[
            ("main.kza", "функция f() { жүкте \"a.kza\"; }"),
            ("a.kza", ""),
        ],
    );
    assert_eq!(nested.err().unwrap()[0].kind, ErrorKind::Name);
    // Text that is not a file cannot load others.
    assert_eq!(compile_errors("жүкте \"a.kza\";")[0].kind, ErrorKind::Name);
}

/// Two modules with a name in common, `жеке` members, classes as types, parents and with
/// `жаңа`, a module's variable kept once (0.9).
const ESEP: &str = "тұрақты ЕҢ_КӨП = 100;
айнымалы шақырулар = 0;
жеке функция тексер(х: бүтін): бүтін {
    қайтар ең_кіші(х, ЕҢ_КӨП);
}
функция қос(а: бүтін, б: бүтін): бүтін {
    шақырулар = шақырулар + 1;
    қайтар тексер(а + б);
}
класс Санауыш {
    сан: бүтін;
    арттыр(): Санауыш {
        бұл.сан = қос(бұл.сан, 1);
        қайтар бұл;
    }
    ортақ жаса(бастау: бүтін): Санауыш {
        тұрақты с = жаңа Санауыш();
        с.сан = бастау;
        қайтар с;
    }
}
жаз(\"есеп жүктелді\");
";

#[test]
fn modules_with_names_of_their_own() {
    let main = "жүкте \"lib/esep.kza\" ретінде есеп;
жүкте \"lib/matin.kza\" ретінде мәтіндер;
жүкте \"lib/qolda.kza\";
функция қос(а: бүтін): бүтін { қайтар а * 2; }
жаз(есеп.қос(2, 3), есеп.қос(90, 50), мәтіндер.қос(\"сәлем\", \"әлем\"), қос(21));
тұрақты с: есеп.Санауыш = жаңа есеп.Санауыш();
с.арттыр().арттыр();
жаз(с.сан, есеп.Санауыш.жаса(7).арттыр().сан, есеп.ЕҢ_КӨП, есеп.шақырулар, қолдан());
тұрақты тізбе: тізім<есеп.Санауыш> = [с];
жаз(ұзындық(тізбе), түрі(с), с);
класс Менікі: есеп.Санауыш { }
жаз(жаңа Менікі().арттыр().сан);
функция жасыр(есеп: бүтін): бүтін { қайтар есеп + 1; }
жаз(жасыр(1));
";
    let (sources, compiled) = load_files(
        "kza-modules-named",
        &[
            ("main.kza", main),
            ("lib/esep.kza", ESEP),
            (
                "lib/matin.kza",
                "функция қос(а: мәтін, б: мәтін): мәтін { қайтар а + \" \" + б; }",
            ),
            // A file loaded into the program uses the module by a name of its own.
            (
                "lib/qolda.kza",
                "жүкте \"esep.kza\" ретінде е;\nфункция қолдан(): бүтін { қайтар е.қос(1, 1) + е.шақырулар; }",
            ),
        ],
    );
    let compiled = compiled.unwrap_or_else(|e| panic!("{}", sources.render(&e[0], false)));
    let mut out = Vec::new();
    kza::interpreter::Interpreter::new(&mut out)
        .run(&compiled.program)
        .unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "есеп жүктелді\n5 100 сәлем әлем 42\n2 8 100 5 8\n1 есеп.Санауыш <есеп.Санауыш нысаны>\n1\n2\n"
    );

    // Errors, each in the file it is in.
    let module_errors = |main: &str, lib: &str| {
        let (sources, compiled) = load_files(
            "kza-modules-wrong",
            &[
                ("main.kza", main),
                ("lib/esep.kza", ESEP),
                ("lib/bad.kza", lib),
            ],
        );
        let errors = compiled.err().expect("errors");
        errors
            .iter()
            .map(|e| {
                let file = &sources.files[e.span.file].path;
                let file = file.rsplit(['/', '\\']).next().unwrap().to_string();
                (file, e.message.clone())
            })
            .collect::<Vec<_>>()
    };
    let use_esep = "жүкте \"lib/esep.kza\" ретінде есеп;\n";
    for (main, lib, file, words) in [
        (
            format!("{use_esep}жаз(есеп.қс(1, 2));"),
            "",
            "main.kza",
            "'есеп' модулінде 'қс' жоқ ('қос' деп жазғыңыз келді ме?)",
        ),
        (
            format!("{use_esep}жаз(есеп.тексер(1));"),
            "",
            "main.kza",
            "'тексер' — жеке, ол тек өз файлында көрінеді",
        ),
        (
            format!("{use_esep}жаз(есеп);"),
            "",
            "main.kza",
            "'есеп' — модуль: оның ішіндегісін есеп.атау деп жазыңыз",
        ),
        (
            format!("{use_esep}есеп = 5;"),
            "",
            "main.kza",
            "'есеп' — модуль",
        ),
        (
            format!("{use_esep}жүкте \"lib/bad.kza\" ретінде есеп;"),
            "",
            "main.kza",
            "'есеп' деген модуль атауы бұл файлда бұрыннан бар",
        ),
        (
            format!("{use_esep}айнымалы есеп = 1;"),
            "",
            "main.kza",
            "'есеп' — бұл файлда әрі модуль, әрі өз атауы",
        ),
        (
            format!("{use_esep}айнымалы с: есеп.Жоқ = бос;"),
            "",
            "main.kza",
            "'есеп' модулінде 'Жоқ' жоқ",
        ),
        (
            format!("{use_esep}жүкте \"lib/bad.kza\" ретінде б;\nайнымалы с: а.Б = бос;"),
            "",
            "main.kza",
            "'а' — бұл файлда модуль емес",
        ),
        (
            format!("{use_esep}жүкте \"lib/esep.kza\";"),
            "",
            "main.kza",
            "әрі модуль ретінде, әрі онсыз жүктелді",
        ),
        // A module sees only its own names and the built-in functions.
        (
            "айнымалы ғаламдық = 5;\nжүкте \"lib/bad.kza\" ретінде жаман;".to_string(),
            "функция ф(): бүтін { қайтар ғаламдық; }",
            "bad.kza",
            "белгісіз атау 'ғаламдық': модуль тек өз атауларын және кірістірілген функцияларды көреді",
        ),
        (
            "класс Адам { }\nжүкте \"lib/bad.kza\" ретінде жаман;".to_string(),
            "класс К: Адам { }",
            "bad.kza",
            "белгісіз түр 'Адам'",
        ),
        // A file loaded into the program, then as a module: shown where it clashes.
        (
            "жүкте \"lib/bad.kza\";\nжүкте \"lib/esep.kza\" ретінде есеп;".to_string(),
            "жүкте \"esep.kza\";",
            "main.kza",
            "әрі модуль ретінде, әрі онсыз жүктелді",
        ),
    ] {
        let errors = module_errors(&main, lib);
        assert!(
            errors.iter().any(|(f, m)| f == file && m.contains(words)),
            "{main}: {errors:?}"
        );
    }

    // `ретінде` and `жеке` are ordinary names elsewhere; a top-level `жеке` outside a module
    // means nothing; inside a block it is an error.
    assert_eq!(
        run("айнымалы ретінде = 1;\nайнымалы жеке = 2;\nжеке = ретінде + жеке;\nжаз(жеке);\nжеке функция ф(): бүтін { қайтар 3; }\nжаз(ф());"),
        "3\n3\n"
    );
    let errors = compile_errors("функция ф() { жеке функция г() { } }");
    assert!(errors[0]
        .message
        .contains("'жеке' файлдың жоғарғы деңгейінде"));
}

// ------------------------------------------------------------ inheritance

#[test]
fn inheritance_interfaces_and_static_methods() {
    let out = run(r#"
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
"#);
    assert_eq!(out, "Бобик дейді: Ау-ау | Ит <Ит нысаны>\nМурка дейді: Мяу | Мысық <Мысық нысаны>\nТобик (кіші) дейді: Ау-ау! | Күшік <Күшік нысаны>\nБір нәрсе дейді: ... | Жануар <Жануар нысаны>\nБип Робот\nАу-ау Ит\nАу-ау! Күшік\nтазы Барс (кіші) 2 жалған <функция дыбыс> функция\nАу-ау!\nАу-ау! ақиқат\nТақ дейді: ...\n");
}

#[test]
fn inheritance_errors() {
    let type_errors = [
        "класс А { ортақ f(): бүтін { қайтар бұл.x; } x: бүтін; }",
        "класс А { жеке x: бүтін; } жаз(жаңа А().x);",
        "класс А { жеке x: бүтін = 1; } класс Б: А { f(): бүтін { қайтар бұл.x; } }",
        "класс А { жеке f() { } } жаңа А().f();",
        "класс А { f(): бүтін { қайтар 1; } } класс Б: А { f(): мәтін { қайтар \"а\"; } }",
        "интерфейс И { f(): бүтін; } класс А: И { }",
        "интерфейс И { f(): бүтін; } жаңа И();",
        "класс А: Б { } класс Б: А { }",
        "класс А { } класс Б { } класс В: А, Б { }",
        "класс А { f() { негіз(); } }",
        "класс А { } класс Б: А { f() { негіз(); } }",
        "класс А { } класс Б: А { } айнымалы б: Б = жаңа А();",
        "класс А { } класс Б: А { } жаз(жаңа Б().жоқ());",
    ];
    for src in type_errors {
        assert_eq!(compile_errors(src)[0].kind, ErrorKind::Type, "{src}");
    }
    for src in [
        "класс А: Жоқ { }",
        "класс А { x: бүтін; } класс Б: А { x: бүтін; }",
    ] {
        assert_eq!(compile_errors(src)[0].kind, ErrorKind::Name, "{src}");
    }
    // Inside its own class, a `жеке` member is fine; a subclass object fits a parent variable.
    assert!(kza::compile(
        "класс А { жеке x: бүтін = 1; f(): бүтін { қайтар бұл.x + бұл.g(); } жеке g(): бүтін { қайтар 2; } }\n\
         класс Б: А { }\nайнымалы а: А = жаңа Б();\nжаз(а.f(), [жаңа Б(), жаңа А()]);"
    )
    .is_ok());
}

#[test]
fn fields_have_default_values_until_set() {
    let out = run(
        "класс А {\n    а: бүтін = бұл.б + 1;\n    т: тізім<мәтін> = бұл.у;\n    б: бүтін = 5;\n    у: тізім<мәтін> = [\"у\"];\n}\nтұрақты а = жаңа А();\nжаз(а.а, а.т, а.б, а.у);",
    );
    assert_eq!(out, "1 [] 5 [\"у\"]\n");
    assert_eq!(
        run("жаз([\"т\\\"\\\\\", \"\\n\", \"\u{85}\u{200b}е\u{301}\"]);"),
        "[\"т\\\"\\\\\", \"\\n\", \"\\u{85}\u{200b}е\u{301}\"]\n"
    );
}

// ------------------------------------------------------------ tools

/// `kzrunb fmt`: every example is in the standard layout already, and with all its
/// indentation taken away and trailing spaces added, it comes back exactly; the program
/// (its tokens) never changes.
#[test]
fn formatting_restores_the_layout_of_every_example() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut count = 0;
    for dir in ["examples", "docs/oqulyq/examples", "lib"] {
        for entry in std::fs::read_dir(root.join(dir)).unwrap() {
            let path = entry.unwrap().path();
            if !path.extension().is_some_and(|e| e == "kza") {
                continue;
            }
            count += 1;
            let source = std::fs::read_to_string(&path).unwrap();
            assert_eq!(kza::format::format(&source), source, "{}", path.display());
            let messy: String = source
                .lines()
                .map(|line| format!("{}  \n\n", line.trim_start()))
                .collect();
            let formatted = kza::format::format(&messy);
            let tokens = |text: &str| -> Vec<kza::token::TokenKind> {
                kza::lexer::tokenize(text)
                    .unwrap()
                    .into_iter()
                    .map(|t| t.kind)
                    .collect()
            };
            assert_eq!(tokens(&formatted), tokens(&source), "{}", path.display());
            assert_eq!(
                kza::format::format(&formatted),
                formatted,
                "{}",
                path.display()
            );
        }
    }
    assert!(count >= 20);
}

#[test]
fn typos_get_a_hint() {
    let message = |src: &str| compile_errors(src)[0].message.clone();
    assert!(message("айнымалы санау = 0;\nжаз(санаy);").contains("'санау' деп жазғыңыз келді ме?"));
    assert!(message("жас(1);").contains("'жаз' деп"));
    assert!(message("айнымалы т = [1];\nт.косу(2);").contains("'қосу' деп"));
    assert!(message("класс А { аты: мәтін; }\nжаз(жаңа А().атй);").contains("'аты' деп"));
    assert!(message("айнымалы x: бүтн = 1;").contains("'бүтін' деп"));
    assert!(!message("жаз(мүлдембасқа);").contains("деп жазғыңыз"));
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
    let src = "класс А { әдіс() { жаз(бұл.жоқ); } }";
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
        класс Себет { заттар: тізім<мәтін> = []; }
        жаз(бос_тізім(), ұзын([]), жаңа Себет().заттар);
        класс А { }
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
        класс Санауыш {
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
        "класс А { x: бүтін; x: бүтін; }",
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

/// The tutorial (`docs/oqulyq`): every lesson's example runs, every code block passes the
/// checks, and the example shown in a lesson is the example file itself.
#[test]
fn tutorial_examples_and_code_blocks() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/oqulyq");
    let mut lessons = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        if !path.extension().is_some_and(|e| e == "md") || name == "README" {
            continue;
        }
        lessons += 1;
        let text = std::fs::read_to_string(&path).unwrap();
        let blocks: Vec<&str> = text
            .split("```kza\n")
            .skip(1)
            .map(|rest| rest.split("```").next().unwrap())
            .collect();
        assert!(!blocks.is_empty(), "{name}: no code");
        for block in &blocks {
            let (sources, compiled) = kza::compile_program("main.kza", block);
            if let Err(errors) = compiled {
                panic!("{name}:\n{}", sources.render(&errors[0], false));
            }
        }
        let example = std::fs::read_to_string(dir.join("examples").join(format!("{name}.kza")))
            .unwrap_or_else(|_| panic!("{name}: no example file"));
        assert_eq!(
            blocks[0], example,
            "{name}: the lesson shows another program"
        );
        // Lessons that draw or go to the internet run in tests/native.rs.
        if draws(&example) {
            continue;
        }
        // `оқы` gets the end of input at once, not this process's standard input. Loaded like a
        // file, so that built-in libraries (`жүкте "@json" ретінде json;`) load.
        let source = example.clone();
        let result = std::thread::Builder::new()
            .stack_size(512 * 1024 * 1024)
            .spawn(move || {
                let (sources, compiled) = kza::compile_program("main.kza", &source);
                let compiled = compiled.map_err(|e| sources.render(&e[0], false))?;
                let mut out = Vec::new();
                let mut input: &[u8] = b"";
                kza::interpreter::Interpreter::with_input(&mut out, &mut input)
                    .run(&compiled.program)
                    .map_err(|e| sources.render(&e, false))
            })
            .unwrap()
            .join()
            .unwrap();
        if let Err(shown) = result {
            panic!("{name}:\n{shown}");
        }
    }
    assert!(lessons >= 12, "expected the lessons in {}", dir.display());
}

#[test]
fn all_examples_run() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/examples");
    let mut count = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "kza") {
            let source = std::fs::read_to_string(&path).unwrap();
            let (sources, compiled) = kza::compile_program(&path.display().to_string(), &source);
            if let Err(errors) = compiled {
                panic!("{}", sources.render(&errors[0], false));
            }
            // Programs that draw or go to the internet run in tests/native.rs.
            if !draws(&source) {
                let (_, result) = execute(&source);
                if let Err(e) = result {
                    panic!("{}", e.render(&source, &path.display().to_string(), false));
                }
            }
            count += 1;
        }
    }
    assert!(count >= 5, "expected example programs in {dir}");
}

/// Whether a program opens a window (here, in-process, it would open a real one) or goes to
/// the internet (tests never do): such programs run in tests/native.rs, without a window and
/// with `KZA_CURL` pointing at nothing.
fn draws(source: &str) -> bool {
    source.contains("терезе(")
        || source.contains("\"@терезе\"")
        || source.contains("\"@желі\"")
        || source.contains("желі_сұрау(")
        || source.contains("желі_бастау(")
        || source.contains("буферден_оқы(")
        || source.contains("буферге_жаз(")
}

/// Drawing built-ins: argument counts and types are checked before running; `түс` and
/// `мәтін_ені` need no window; the others need `терезе` first; names can be shadowed.
#[test]
fn drawing_built_ins() {
    assert_eq!(
        run("жаз(түс(255, 128, 0), түс(1, 2, 3, 300), түс(-5, 0, 16));"),
        "#ff8000 #010203ff #000010\n"
    );
    assert_eq!(
        run("жаз(мәтін_ені(\"\", 16) == 0.0, мәтін_ені(\"Сәлем\", 32) == 2 * мәтін_ені(\"Сәлем\", 16));"),
        "ақиқат ақиқат\n"
    );
    assert_eq!(run("жаз(терезе_ашық_па()); терезе_жап();"), "жалған\n");
    // `терезе_жақтаусыз()` before a window: nothing to see yet; `жүйе()` needs no window.
    assert_eq!(run("терезе_жақтаусыз(); жаз(жүйе() != \"\");"), "ақиқат\n");
    for source in [
        "фон(\"ақ\");",
        "қию(0, 0, 10, 10);",
        "қиюды_тоқтат();",
        "жаз(тінтуір_оң_басылды());",
        "терезе_атауы(\"а\");",
        "терезе_үлкейт();",
        "терезе_сүйре();",
        "терезе_қараңғы(ақиқат);",
    ] {
        let e = run_err(source);
        assert_eq!(e.kind, ErrorKind::Runtime);
        assert!(e.message.contains("алдымен терезе ашыңыз"), "{}", e.message);
    }
    // A program may still use these names for its own things.
    assert_eq!(
        run("функция шеңбер(р: бүтін): бүтін { қайтар р * 2; } айнымалы түс = \"көк\"; жаз(шеңбер(3), түс);"),
        "6 көк\n"
    );
    for (source, words) in [
        (
            "тіктөртбұрыш(1, 2, 3, 4);",
            "'тіктөртбұрыш' 5 не 6 аргумент күтеді, бірақ 4 берілді",
        ),
        (
            "түс(1, 2);",
            "'түс' 3 не 4 аргумент күтеді, бірақ 2 берілді",
        ),
        ("кадр(1);", "'кадр' 0 аргумент күтеді, бірақ 1 берілді"),
        (
            "шеңбер(\"а\", 1, 2, \"қара\");",
            "бөлшек күтілді, бірақ мәтін берілді",
        ),
        (
            "мәтін_сал(\"а\", 1, 2, 12, \"қара\", 1);",
            "логикалық күтілді, бірақ бүтін берілді",
        ),
        (
            "айнымалы х: бүтін = тінтуір_х();",
            "бүтін күтілді, бірақ бөлшек берілді",
        ),
        (
            "айнымалы т: мәтін = перне_басылды(\"a\");",
            "мәтін күтілді, бірақ логикалық берілді",
        ),
        ("қию(1, 2, 3);", "'қию' 4 аргумент күтеді, бірақ 3 берілді"),
        ("терезе_атауы(1);", "мәтін күтілді, бірақ бүтін берілді"),
        (
            "терезе_қараңғы(\"иә\");",
            "логикалық күтілді, бірақ мәтін берілді",
        ),
        (
            "терезе_кішірейт(1);",
            "'терезе_кішірейт' 0 аргумент күтеді, бірақ 1 берілді",
        ),
        ("жүйе(1);", "'жүйе' 0 аргумент күтеді, бірақ 1 берілді"),
        (
            "айнымалы ж: бүтін = жүйе();",
            "бүтін күтілді, бірақ мәтін берілді",
        ),
        (
            "тінтуір_оң_басылды(1);",
            "'тінтуір_оң_басылды' 0 аргумент күтеді, бірақ 1 берілді",
        ),
        (
            "айнымалы с: бүтін = тінтуір_оң_басылды();",
            "бүтін күтілді, бірақ логикалық берілді",
        ),
        (
            "қиюды_тоқтат(1);",
            "'қиюды_тоқтат' 0 аргумент күтеді, бірақ 1 берілді",
        ),
        (
            "қию(\"а\", 1, 2, 3);",
            "бөлшек күтілді, бірақ мәтін берілді",
        ),
    ] {
        let errors = compile_errors(source);
        assert!(
            errors.iter().any(|e| e.message.contains(words)),
            "{source}: {:?}",
            errors.iter().map(|e| &e.message).collect::<Vec<_>>()
        );
    }
}

/// The clipboard (0.9): arguments and types are checked before running; the names can be a
/// program's own. Running them is in tests/native.rs (here it would be the user's clipboard).
#[test]
fn clipboard_built_ins() {
    for (source, words) in [
        (
            "буферден_оқы(1);",
            "'буферден_оқы' 0 аргумент күтеді, бірақ 1 берілді",
        ),
        (
            "буферге_жаз();",
            "'буферге_жаз' 1 аргумент күтеді, бірақ 0 берілді",
        ),
        ("буферге_жаз(1);", "мәтін күтілді, бірақ бүтін берілді"),
        (
            "айнымалы с: бүтін = буферден_оқы();",
            "бүтін күтілді, бірақ мәтін берілді",
        ),
        (
            "айнымалы с: мәтін = буферге_жаз(\"а\");",
            "мәтін күтілді, бірақ бос берілді",
        ),
    ] {
        let errors = compile_errors(source);
        assert!(
            errors.iter().any(|e| e.message.contains(words)),
            "{source}: {:?}",
            errors.iter().map(|e| &e.message).collect::<Vec<_>>()
        );
    }
    assert_eq!(
        run("функция буферге_жаз(м: мәтін): бүтін { қайтар ұзындық(м); } айнымалы буферден_оқы = 2; жаз(буферге_жаз(\"абв\") + буферден_оқы);"),
        "5\n"
    );
}

/// The system (0.9): argument counts and types are checked before running.
#[test]
fn system_built_ins() {
    for (source, words) in [
        (
            "батарея_деңгейі(1);",
            "'батарея_деңгейі' 0 аргумент күтеді, бірақ 1 берілді",
        ),
        (
            "айнымалы б: мәтін = батарея_деңгейі();",
            "мәтін күтілді, бірақ бүтін берілді",
        ),
        (
            "айнымалы қ: бүтін = қуатқа_қосулы_ма();",
            "бүтін күтілді, бірақ логикалық берілді",
        ),
        (
            "айнымалы ж: мәтін = желі_бар_ма();",
            "мәтін күтілді, бірақ логикалық берілді",
        ),
        (
            "айнымалы н: бүтін = жүйе_нұсқасы();",
            "бүтін күтілді, бірақ мәтін берілді",
        ),
        (
            "жүйе_тілі(\"kk\");",
            "'жүйе_тілі' 0 аргумент күтеді, бірақ 1 берілді",
        ),
        (
            "айнымалы а: тізім<бүтін> = аргументтер();",
            "тізім<бүтін> күтілді, бірақ тізім<мәтін> берілді",
        ),
        ("орта_айнымалысы(1);", "мәтін күтілді, бірақ бүтін берілді"),
        (
            "жүйеде_аш();",
            "'жүйеде_аш' 1 аргумент күтеді, бірақ 0 берілді",
        ),
        (
            "айнымалы а: мәтін = жүйеде_аш(\"x\");",
            "мәтін күтілді, бірақ бос берілді",
        ),
        (
            "айнымалы к: бүтін = компьютер_аты();",
            "бүтін күтілді, бірақ мәтін берілді",
        ),
        (
            "айнымалы п: логикалық = пайдаланушы_аты();",
            "логикалық күтілді, бірақ мәтін берілді",
        ),
        (
            "айнымалы е: мәтін = экран_ені();",
            "мәтін күтілді, бірақ бүтін берілді",
        ),
        (
            "экран_биіктігі(0);",
            "'экран_биіктігі' 0 аргумент күтеді, бірақ 1 берілді",
        ),
        (
            "айнымалы п: логикалық = процессор_саны();",
            "логикалық күтілді, бірақ бүтін берілді",
        ),
        (
            "айнымалы ж: мәтін = жад_көлемі();",
            "мәтін күтілді, бірақ бүтін берілді",
        ),
        ("бос_орын(1);", "мәтін күтілді, бірақ бүтін берілді"),
        (
            "бос_орын();",
            "'бос_орын' 1 аргумент күтеді, бірақ 0 берілді",
        ),
        (
            "оқиға_күт(\"1\");",
            "'оқиға_күт' 1-аргументі: бүтін күтілді, бірақ мәтін берілді",
        ),
        (
            "оқиға_күт(1, 2);",
            "'оқиға_күт' 0 не 1 аргумент күтеді, бірақ 2 берілді",
        ),
        (
            "айнымалы т: мәтін = терезе_аш(10, 10, \"т\");",
            "мәтін күтілді, бірақ бүтін берілді",
        ),
        (
            "терезе_аш(10, 10);",
            "'терезе_аш' 3 не 4 аргумент күтеді, бірақ 2 берілді",
        ),
        (
            "терезені_таңда(\"1\");",
            "бүтін күтілді, бірақ мәтін берілді",
        ),
        (
            "айнымалы б: логикалық = белсенді_терезе();",
            "логикалық күтілді, бірақ бүтін берілді",
        ),
        ("терезе_жап(\"а\");", "бүтін күтілді, бірақ мәтін берілді"),
        (
            "терезе_суретін_сақта(1);",
            "мәтін күтілді, бірақ бүтін берілді",
        ),
        (
            "терезе_суретін_сақта();",
            "'терезе_суретін_сақта' 1 аргумент күтеді, бірақ 0 берілді",
        ),
        (
            "айнымалы к: бүтін = камера_қос();",
            "бүтін күтілді, бірақ мәтін берілді",
        ),
        ("камера_қос(\"0\");", "бүтін күтілді, бірақ мәтін берілді"),
        (
            "камера_қос(0, 1);",
            "'камера_қос' 0 не 1 аргумент күтеді, бірақ 2 берілді",
        ),
        (
            "айнымалы т: мәтін = камералар();",
            "мәтін күтілді, бірақ тізім<мәтін> берілді",
        ),
        ("камера_тоқтат(0);", "мәтін күтілді, бірақ бүтін берілді"),
        (
            "суретке_түсір(\"камера:0\");",
            "'суретке_түсір' 2 аргумент күтеді, бірақ 1 берілді",
        ),
        ("микрофон_жазу(1);", "мәтін күтілді, бірақ бүтін берілді"),
        (
            "жазуды_тоқтат(1);",
            "'жазуды_тоқтат' 0 аргумент күтеді, бірақ 1 берілді",
        ),
        (
            "айнымалы ж: бүтін = жазып_жатыр_ма();",
            "бүтін күтілді, бірақ логикалық берілді",
        ),
        (
            "айнымалы д: мәтін = дыбыс_деңгейі();",
            "мәтін күтілді, бірақ бүтін берілді",
        ),
        (
            "дыбыс_ойнат();",
            "'дыбыс_ойнат' 1 аргумент күтеді, бірақ 0 берілді",
        ),
        (
            "дыбысты_тоқтат(\"а\");",
            "'дыбысты_тоқтат' 0 аргумент күтеді, бірақ 1 берілді",
        ),
        (
            "бейне_жазу(\"камера:0\");",
            "'бейне_жазу' 2 аргумент күтеді, бірақ 1 берілді",
        ),
        (
            "бейне_жазу(0, \"а.mov\");",
            "мәтін күтілді, бірақ бүтін берілді",
        ),
    ] {
        let errors = compile_errors(source);
        assert!(
            errors.iter().any(|e| e.message.contains(words)),
            "{source}: {:?}",
            errors.iter().map(|e| &e.message).collect::<Vec<_>>()
        );
    }
}

/// Files and folders in the interpreter: making, listing (in order), sizes, renaming,
/// deleting; every error names the path and says why; paths join with the system's
/// separator; a data folder's name is checked.
#[test]
fn files_and_folders() {
    let dir = std::env::temp_dir().join(format!("kza-files-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let d = dir.to_str().unwrap().replace('\\', "/");
    let out = run(&format!(
        r#"тұрақты т = "{d}";
бума_жаса(т + "/а/б");
файл_жаз(т + "/а/2.txt", "екі");
файл_жаз(т + "/а/1.txt", "бір");
жаз(бума_тізімі(т + "/а"), файл_өлшемі(т + "/а/2.txt"), бума_ма(т + "/а/б"), файл_бар_ма(т + "/а/3.txt"));
файл_атын_өзгерт(т + "/а/1.txt", т + "/а/б/1.txt");
жаз(бума_тізімі(т + "/а/б"), файл_оқы(т + "/а/б/1.txt"));
файл_жой(т + "/а/б/1.txt");
файл_жой(т + "/а/б");
жаз(бума_тізімі(т + "/а"));
"#
    ));
    assert_eq!(
        out,
        "[\"1.txt\", \"2.txt\", \"б\"] 6 ақиқат жалған\n[\"1.txt\"] бір\n[\"2.txt\"]\n"
    );
    for (source, message) in [
        (
            format!("файл_жой(\"{d}/а\");"),
            format!("\"{d}/а\" бумасы бос емес"),
        ),
        (
            format!("файл_жой(\"{d}/жоқ\");"),
            format!("\"{d}/жоқ\" жоқ"),
        ),
        (
            format!("бума_тізімі(\"{d}/а/2.txt\");"),
            format!("\"{d}/а/2.txt\" бума емес"),
        ),
        (
            format!("файл_өлшемі(\"{d}/а\");"),
            format!("\"{d}/а\" файл емес"),
        ),
        (
            format!("файл_атын_өзгерт(\"{d}/а/2.txt\", \"{d}/жоқ/2.txt\");"),
            format!("\"{d}/жоқ/2.txt\" — оның бумасы жоқ"),
        ),
        (
            "деректер_бумасы(\"..\");".to_string(),
            "\"..\" — бағдарламаның атауы емес".to_string(),
        ),
    ] {
        let e = run_err(&source);
        assert_eq!(e.kind, ErrorKind::Runtime, "{source}");
        assert!(e.message.contains(&message), "{source}: {}", e.message);
    }
    let sep = if cfg!(windows) { "\\" } else { "/" };
    assert_eq!(
        run("жаз(жол_біріктір(\"а\", \"б\"), жол_біріктір(\"а/\", \"б\"), жол_біріктір(\"\", \"б\"));"),
        format!("а{sep}б а/б б\n")
    );
    for (source, words) in [
        ("бума_жаса(1);", "мәтін күтілді, бірақ бүтін берілді"),
        (
            "айнымалы т: мәтін = бума_тізімі(\"а\");",
            "мәтін күтілді, бірақ тізім<мәтін> берілді",
        ),
        (
            "файл_атын_өзгерт(\"а\");",
            "'файл_атын_өзгерт' 2 аргумент күтеді, бірақ 1 берілді",
        ),
        (
            "айнымалы с: мәтін = файл_өлшемі(\"а\");",
            "мәтін күтілді, бірақ бүтін берілді",
        ),
        (
            "бағдарлама_бумасы(1);",
            "'бағдарлама_бумасы' 0 аргумент күтеді, бірақ 1 берілді",
        ),
        (
            "файл_ашу_терезесі();",
            "'файл_ашу_терезесі' 1 аргумент күтеді, бірақ 0 берілді",
        ),
        (
            "файл_сақтау_терезесі(1);",
            "мәтін күтілді, бірақ бүтін берілді",
        ),
        (
            "айнымалы б: бүтін = бума_таңдау_терезесі();",
            "бүтін күтілді, бірақ мәтін берілді",
        ),
    ] {
        let errors = compile_errors(source);
        assert!(
            errors.iter().any(|e| e.message.contains(words)),
            "{source}: {:?}",
            errors.iter().map(|e| &e.message).collect::<Vec<_>>()
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pictures: `сурет_ені`/`сурет_биіктігі` need no window, `сурет_сал` does; a file that is
/// missing or not a PNG is a run-time error naming it; arguments are checked before running.
#[test]
fn picture_built_ins() {
    // Forward slashes: a Windows path's backslashes would be escapes in KZA text.
    let images = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/images/").replace('\\', "/");
    assert_eq!(
        run(&format!(
            "тұрақты ж = \"{images}rgb8-big.png\"; жаз(сурет_ені(ж), сурет_биіктігі(ж), сурет_ені(\"{images}one.png\"));"
        )),
        "64 48 1\n"
    );
    let e = run_err(&format!("сурет_сал(\"{images}kza64.png\", 0, 0);"));
    assert!(e.message.contains("алдымен терезе ашыңыз"), "{}", e.message);
    let e = run_err("жаз(сурет_ені(\"жоқ.png\"));");
    assert_eq!(e.kind, ErrorKind::Runtime);
    assert_eq!(e.message, "сурет: 'жоқ.png' файлы оқылмады");
    let this = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/language.rs").replace('\\', "/");
    let e = run_err(&format!("жаз(сурет_биіктігі(\"{this}\"));"));
    assert_eq!(e.message, format!("сурет: '{this}' — PNG емес"));
    for (source, words) in [
        ("сурет_сал(\"а.png\", 1);", "'сурет_сал'"),
        ("сурет_сал(\"а.png\", 1, 2, 3, 4, 5);", "'сурет_сал'"),
        ("сурет_сал(1, 2, 3);", "мәтін күтілді, бірақ бүтін берілді"),
        (
            "сурет_сал(\"а.png\", 1, 2, \"кең\");",
            "бөлшек күтілді, бірақ мәтін берілді",
        ),
        (
            "айнымалы м: мәтін = сурет_ені(\"а.png\");",
            "мәтін күтілді, бірақ бүтін берілді",
        ),
        ("сурет_биіктігі();", "'сурет_биіктігі' 1 аргумент күтеді"),
    ] {
        let errors = compile_errors(source);
        assert!(
            errors.iter().any(|e| e.message.contains(words)),
            "{source}: {:?}",
            errors.iter().map(|e| &e.message).collect::<Vec<_>>()
        );
    }
}

/// Anonymous functions: values, arguments, closures over a loop variable and over `бұл`,
/// fields of objects, functions that return functions.
#[test]
fn anonymous_functions() {
    let out = run(r##"// Анонимді функциялар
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
"##);
    assert_eq!(
        out,
        "42\n42\nбасылды: 7\nбасылды: 8\nбасылды: +\n3\nтерезе: Негізгі\nішкі\n"
    );
    // Written as a statement and called at once.
    assert_eq!(run("функция() { жаз(\"бірден\"); }();"), "бірден\n");
    for (source, words) in [
        (
            "тұрақты ф = функция(х: бүтін): бүтін { қайтар \"а\"; };",
            "бүтін күтілді, бірақ мәтін берілді",
        ),
        (
            "тұрақты ф = функция(х: бүтін): бүтін { };",
            "мән қайтаруы керек",
        ),
        (
            "тұрақты ф = функция(х: бүтін) { }; ф(\"а\");",
            "бүтін күтілді, бірақ мәтін берілді",
        ),
        (
            "айнымалы ф: функция(): мәтін = функция(): бүтін { қайтар 1; };",
            "күтілді",
        ),
        (
            "үшін і ішінде 0..3 { тұрақты ф = функция() { тоқта; }; }",
            "тоқта",
        ),
    ] {
        let errors = compile_errors(source);
        assert!(
            errors.iter().any(|e| e.message.contains(words)),
            "{source}: {:?}",
            errors.iter().map(|e| &e.message).collect::<Vec<_>>()
        );
    }
}

/// `жүкте "@терезе";`: the widget library built into kzrunb, used without a window.
#[test]
fn the_widget_library() {
    let run_program = |source: &str| -> (String, Result<(), KzaError>) {
        let (_, compiled) = kza::compile_program("main.kza", source);
        let compiled = match compiled {
            Ok(compiled) => compiled,
            Err(errors) => return (String::new(), Err(errors.into_iter().next().unwrap())),
        };
        let mut out = Vec::new();
        let mut input: &[u8] = b"";
        let result =
            kza::interpreter::Interpreter::with_input(&mut out, &mut input).run(&compiled.program);
        (String::from_utf8(out).unwrap(), result)
    };
    let (out, result) = run_program(
        "жүкте \"@терезе\";\n         айнымалы басылды = 0;\n         тұрақты б = жаңа Батырма(\"OK\", функция() { басылды = басылды + 1; });\n         тұрақты баған = жаңа Баған().қос(жаңа Жазу(\"Тақырып\")).қос(б);\n         баған.аралық = 10;\n         б.созылу = 1;\n         баған.орналастыр(0, 0, 300, 200);\n         б.бас();\n         б.қосулы = жалған;\n         б.бас();\n         жаз(басылды, б.у > 20.0, б.у + б.биіктігі == 200.0, б.ені == 300.0);\n         жаз(баған.тап(150, 190) == бос);\n         б.қосулы = ақиқат;\n         жаз(баған.тап(150, 190) == б, баған.тап(150, 5) == бос);\n         тұрақты тор = жаңа Тор(3);\n         үшін і ішінде 0..5 { тор.қос(жаңа Жазу(мәтінге(і))); }\n         тор.орналастыр(0, 0, 320, 100);\n         жаз(тор.жолдар(), тор.балалар[4].х > 100.0, тор.балалар[4].у > 40.0);\n         жаз(ақшыл_тақырып().фон, қараңғы_тақырып().фон);",
    );
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(
        out,
        "1 ақиқат ақиқат ақиқат\nақиқат\nақиқат ақиқат\n2 ақиқат ақиқат\n#f5f6f8 #0d1117\n"
    );
    // More windows (0.10): a `Терезе` takes its widgets like `Қосымша` and the application's
    // theme; shown before `іске_қос` it waits for the application, closed it does not.
    let (out, result) = run_program(
        "жүкте \"@терезе\";\nтұрақты т = жаңа Терезе(\"Баптаулар\", 200, 100);\nтұрақты б = т.қос(жаңа Жазу(\"а\")).қос(жаңа Жазу(\"б\"));\nжаз(б == т, ұзындық(т.түбір.балалар), т.ашық_па(), т.нөмірі, т.тақырыбы().қараңғы);\nтұрақты қ = жаңа Қосымша(\"Қ\", 300, 200);\nқ.қараңғы();\nжаз(т.тақырыбы().қараңғы, т.тақырып == бос);\nт.көрсет();\nт.көрсет();\nжаз(ұзындық(қ.терезелер), т.ашық_па());\nт.жап();\nжаз(ұзындық(қ.терезелер), қ.сұрақ_қой(\"?\", \"терезе жоқ\"));\nбайқа { қ.модаль_көрсет(қ); } ұста (қате) { жаз(қате); }",
    );
    assert!(result.is_err(), "қ.модаль_көрсет(қ) is a type error");
    assert!(out.is_empty(), "{out}");
    let (out, result) = run_program(
        "жүкте \"@терезе\";\nтұрақты т = жаңа Терезе(\"Баптаулар\", 200, 100);\nтұрақты б = т.қос(жаңа Жазу(\"а\")).қос(жаңа Жазу(\"б\"));\nжаз(б == т, ұзындық(т.түбір.балалар), т.ашық_па(), т.нөмірі, т.тақырыбы().қараңғы);\nтұрақты қ = жаңа Қосымша(\"Қ\", 300, 200);\nқ.қараңғы();\nжаз(т.тақырыбы().қараңғы, т.тақырып == бос);\nт.көрсет();\nт.көрсет();\nжаз(ұзындық(қ.терезелер), т.ашық_па());\nт.жап();\nжаз(ұзындық(қ.терезелер), қ.сұрақ_қой(\"?\", \"терезе жоқ\"));",
    );
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(
        out,
        "ақиқат 2 жалған 0 жалған\nақиқат ақиқат\n1 жалған\n0 жалған\n"
    );
    let (_, result) = run_program(
        "жүкте \"@терезе\";\nтұрақты т = жаңа Терезе(\"Жалғыз\", 200, 100);\nт.көрсет();",
    );
    assert!(result
        .unwrap_err()
        .message
        .contains("Терезе: алдымен Қосымша жасаңыз"),);
    let (_, result) = run_program("жүкте \"@жоқ\";");
    let error = result.unwrap_err();
    assert!(
        error
            .message
            .contains("'@жоқ' кітапханасы жоқ; бары: @терезе, @json, @желі, @кадр, @баптаулар"),
        "{}",
        error.message
    );
}

/// `желі_сұрау`: argument types and counts are checked before running (an empty `{}` is a
/// сөздік<мәтін, мәтін>); a wrong address is a run-time error that can be caught, before any
/// curl is started. Real requests: tests/net.rs.
#[test]
fn network_requests_are_checked() {
    assert!(kza::compile(
        "тұрақты ж: сөздік<мәтін, мәтін> = желі_сұрау(\"GET\", \"http://a.kz\", {}, \"\");"
    )
    .is_ok());
    assert!(kza::compile(
        "жаз(желі_сұрау(\"GET\", \"http://a.kz\", {\"X-A\": \"1\"}, \"\", 5000)[\"дене\"]);"
    )
    .is_ok());
    for (source, part) in [
        ("желі_сұрау(\"GET\", \"http://a.kz\");", "аргумент"),
        ("желі_сұрау(1, \"http://a.kz\", {}, \"\");", "мәтін"),
        (
            "желі_сұрау(\"GET\", \"http://a.kz\", {\"a\": 1}, \"\");",
            "сөздік",
        ),
        (
            "желі_сұрау(\"GET\", \"http://a.kz\", {}, \"\", \"5\");",
            "бүтін",
        ),
    ] {
        let errors = compile_errors(source);
        assert!(
            errors[0].message.contains(part),
            "{source}: {}",
            errors[0].message
        );
    }
    assert_eq!(
        run("байқа {\n    желі_сұрау(\"GET\", \"ftp://a.kz\", {}, \"\");\n} ұста (е) {\n    жаз(е);\n}"),
        format!("{}\n", kza::net::BAD_URL)
    );
    let e = run_err("желі_сұрау(\"TRACE\", \"http://a.kz\", {}, \"\");");
    assert_eq!(e.kind, ErrorKind::Runtime);
    assert_eq!(e.message, kza::net::BAD_METHOD);
}

/// The `@json` library: reading (exact integers, escapes, Kazakh keys), writing (compact and
/// indented), building, and errors with their line and column. Compiled: tests/native.rs.
#[test]
fn the_json_library() {
    let source = include_str!("json_program.kza");
    let (sources, compiled) = kza::compile_program("main.kza", source);
    let compiled = match compiled {
        Ok(compiled) => compiled,
        Err(errors) => panic!("{}", sources.render(&errors[0], false)),
    };
    let mut out = Vec::new();
    let mut input: &[u8] = b"";
    let result =
        kza::interpreter::Interpreter::with_input(&mut out, &mut input).run(&compiled.program);
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(
        String::from_utf8(out).unwrap(),
        include_str!("json_program.txt")
    );
}

/// The `@желі` library without a network: answers made by hand (headers by any case, a
/// repeated header, `тексер`), addresses with parameters, `адрес_кодта`. Requests:
/// tests/net.rs.
#[test]
fn the_network_library_offline() {
    let source = r##"жүкте "@желі";
жүкте "@json";
жаз(параметрлермен("https://a.kz/іздеу", {"с": "алма", "q": "a b&c=d"}));
жаз(параметрлермен("https://a.kz/x?a=1", {"b": "2"}), параметрлермен("https://a.kz/x", {}));
жаз(адрес_кодта("Қазақстан 2026"));
тұрақты ж = жаңа Жауап({"мәртебе": "201", "тақырыптар": "Content-Type: application/json\nSet-Cookie: a=1\nset-cookie: b=2\nX-Бос:\n", "дене": "{\"курс\": 470.5}"});
жаз(ж.мәртебе, ж.сәтті_ме(), ж.тақырып("CONTENT-TYPE"), ж.тақырып("set-cookie"), "[" + ж.тақырып("жоқ") + "]");
жаз(ж.json().ал("курс").саны());
тұрақты қате = жаңа Жауап({"мәртебе": "404", "тақырыптар": "", "дене": "табылмады"});
байқа { қате.тексер(); } ұста (е) { жаз(е); }
жаз(желі_күту_мс);
"##;
    let (sources, compiled) = kza::compile_program("main.kza", source);
    let compiled = match compiled {
        Ok(compiled) => compiled,
        Err(errors) => panic!("{}", sources.render(&errors[0], false)),
    };
    let mut out = Vec::new();
    let mut input: &[u8] = b"";
    let result =
        kza::interpreter::Interpreter::with_input(&mut out, &mut input).run(&compiled.program);
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(
        String::from_utf8(out).unwrap(),
        r##"https://a.kz/іздеу?%D1%81=%D0%B0%D0%BB%D0%BC%D0%B0&q=a%20b%26c%3Dd
https://a.kz/x?a=1&b=2 https://a.kz/x
%D2%9A%D0%B0%D0%B7%D0%B0%D2%9B%D1%81%D1%82%D0%B0%D0%BD%202026
201 ақиқат application/json a=1, b=2 []
470.5
желі: сервер 404 қайтарды: табылмады
30000
"##
    );
}

/// Background requests without a network: the checks come at the start, an unknown number is
/// an error, `@кадр` calls what was registered.
#[test]
fn background_requests_are_checked() {
    assert!(kza::compile("тұрақты н: бүтін = желі_бастау(\"GET\", \"http://a.kz\", {}, \"\");\nжаз(желі_дайын_ба(н), желі_нәтиже(н)[\"дене\"]);").is_ok());
    assert_eq!(
        run("байқа {\n    желі_бастау(\"GET\", \"ftp://a.kz\", {}, \"\");\n} ұста (е) {\n    жаз(е);\n}"),
        format!("{}\n", kza::net::BAD_URL)
    );
    for call in ["желі_дайын_ба(7)", "желі_нәтиже(7)"] {
        let e = run_err(&format!("{call};"));
        assert_eq!(e.message, kza::net::no_such(7), "{call}");
    }
    let (sources, compiled) = kza::compile_program(
        "main.kza",
        "жүкте \"@кадр\";\nайнымалы н = 0;\nкадр_сайын(функция() { н += 1; });\nкадр_сайынғыларды_шақыр();\nкадр_сайынғыларды_шақыр();\nжаз(н);\n",
    );
    let compiled = compiled.unwrap_or_else(|e| panic!("{}", sources.render(&e[0], false)));
    let mut out = Vec::new();
    let mut input: &[u8] = b"";
    kza::interpreter::Interpreter::with_input(&mut out, &mut input)
        .run(&compiled.program)
        .unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "2\n");
}
