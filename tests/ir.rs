//! Tests of the typed intermediate representation (KIR) built by the checker.
//!
//! The snapshots below were reviewed by hand. If a change to the checker alters them,
//! check the new output (`kzrunb ir file.kza`) before updating the expected text.

use kza::ErrorKind;

fn ir(source: &str) -> String {
    match kza::compile(source) {
        Ok(compiled) => compiled.module.to_string(),
        Err(errors) => panic!("unexpected errors: {errors:?}"),
    }
}

/// Widening, `+` with text and `+=` are explicit; top-level variables are globals.
#[test]
fn conversions_and_compound_assignment() {
    let source = r#"айнымалы x: бөлшек = 1;
x += 2;
жаз("x = " + x, x == 3);
"#;
    let expected = r#"global x#g0: бөлшек

main f0 main() {
  let x#g0: бөлшек = int_to_float(1)
  x#g0 add.float= int_to_float(2)
  print(concat("x = ", to_str(x#g0)), eq.float(x#g0, int_to_float(3)))
}
"#;
    assert_eq!(ir(source), expected);
}

/// Field initial values, methods and `бұл` as the first parameter.
#[test]
fn classes_become_functions_with_this() {
    let source = r#"сынып Нүкте {
    x: бүтін = 0;
    жылжыт(dx: бүтін) { бұл.x += dx; }
}
тұрақты н = жаңа Нүкте();
н.жылжыт(2);
жаз(н.x);
"#;
    let expected = r#"global н#g0: Нүкте
class c0 Нүкте {
  field .0 x: бүтін
  init f1, method f2
}

main f0 main() {
  declare f1, f2
  let н#g0: Нүкте = new Нүкте()
  н#g0.f2:жылжыт(2)
  print(н#g0.x)
}

init c0 f1 init(бұл#l0: Нүкте) {
  бұл#l0.x = 0
}

method c0 f2 жылжыт(бұл#l0: Нүкте, dx#l1: бүтін) {
  бұл#l0.x add.int= dx#l1
}
"#;
    assert_eq!(ir(source), expected);
}

/// A variable used by nested functions is captured, also through an intermediate function.
#[test]
fn captured_variables() {
    let source = r#"функция сыртқы(): бүтін {
    айнымалы x = 1;
    функция орта(): бүтін {
        функция ішкі(): бүтін { қайтар x; }
        қайтар ішкі();
    }
    қайтар орта();
}
{
    айнымалы y = 2;
    функция f(): бүтін { қайтар y; }
    жаз(сыртқы() + f());
}
"#;
    let expected = r#"
main f0 main() {
  captured y#l0
  declare f1
  {
    declare f2
    let y#l0: бүтін = 2
    print(add.int(call f1:сыртқы(), call f2:f()))
  }
}

fn f1 сыртқы(): бүтін {
  captured x#l0
  declare f3
  let x#l0: бүтін = 1
  return call f3:орта()
}

fn f2 f(): бүтін {
  captures y#f0.l0
  return y#f0.l0
}

fn f3 орта(): бүтін {
  captures x#f1.l0
  declare f4
  return call f4:ішкі()
}

fn f4 ішкі(): бүтін {
  captures x#f1.l0
  return x#f1.l0
}
"#;
    assert_eq!(ir(source), expected);
}

#[test]
fn every_example_lowers_to_ir() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/examples");
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "kza") {
            let source = std::fs::read_to_string(&path).unwrap();
            // Programs that use a library (`жүкте "@терезе"`) are loaded first.
            let (sources, compiled) = kza::compile_program(&path.display().to_string(), &source);
            let printed = match compiled {
                Ok(compiled) => compiled.module.to_string(),
                Err(errors) => panic!("{}", sources.render(&errors[0], false)),
            };
            assert!(printed.contains("main f0 main()"), "{}", path.display());
        }
    }
}

#[test]
fn equality_needs_compatible_types() {
    let errors = [
        "жаз(1 == \"а\");",
        "жаз([1] == [1.0]);",
        "сынып А { } сынып Б { } жаз(жаңа А() == жаңа Б());",
        "жаз(жаз == ұзындық);",
    ];
    for source in errors {
        let errs = kza::compile(source)
            .err()
            .unwrap_or_else(|| panic!("{source}"));
        assert_eq!(errs[0].kind, ErrorKind::Type, "{source}");
    }
    let fine = [
        "жаз(1 == 1.0);",
        "сынып А { } тұрақты а: А = бос; жаз(а == бос, бос == бос);",
        "жаз([[1]] == [[1]], жаз == жаз);",
    ];
    for source in fine {
        assert!(kza::compile(source).is_ok(), "{source}");
    }
}
