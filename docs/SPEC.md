# KZA Language Reference — v0.2

This document describes the language as implemented by `kzrunb` 0.2. It is a working
reference, not yet a formal specification; parts of it will change before 1.0.

## 1. Source files

- Source files use the `.kza` extension and are UTF-8 encoded (a leading BOM is ignored).
- A program is a sequence of statements executed from top to bottom. There is no `main`
  function.
- Statements end with `;`. Blocks are enclosed in `{ }`.

## 2. Lexical structure

### Comments

```kza
// to the end of the line
/* block comment — /* may be nested */ */
```

### Identifiers

An identifier starts with a Unicode letter or `_`, followed by letters, digits or `_`.
Kazakh, Russian, Latin and other alphabets can be used: `жас`, `атауы_2`, `userName`.
Identifiers are case-sensitive.

### Keywords

```text
айнымалы  тұрақты  функция  қайтар  егер  әйтпесе  әзірге  үшін  ішінде
тоқта  жалғастыр  сынып  конструктор  бұл  жаңа  ақиқат  жалған  бос
және  немесе  емес
```

### Literals

| Kind      | Examples                          |
|-----------|-----------------------------------|
| integer   | `0`, `42`, `1_000_000`            |
| float     | `3.14`, `0.5`                     |
| string    | `"Сәлем"`, `"жол\nжаңа жол"`      |
| boolean   | `ақиқат`, `жалған`                |
| null      | `бос`                             |
| list      | `[1, 2, 3]`, `[[1], []]`          |

String escapes: `\n` `\t` `\r` `\0` `\\` `\"`.

## 3. Types

| Type         | Values                         | Default value |
|--------------|--------------------------------|---------------|
| `бүтін`      | 64-bit signed integers         | `0`           |
| `бөлшек`     | 64-bit IEEE 754 floats         | `0.0`         |
| `мәтін`      | immutable Unicode strings      | `""`          |
| `логикалық`  | `ақиқат`, `жалған`             | `жалған`      |
| `тізім<T>`   | mutable lists of `T` values    | `[]`          |
| `функция(T1, T2): R` | functions with these parameter and return types, or `бос` | `бос` |
| `бос`        | only `бос`; "no value"         | `бос`         |
| class name   | objects of that class, or `бос`| `бос`         |

Types can be nested: `тізім<тізім<мәтін>>`, `тізім<функция(бүтін): бүтін>`. A function type
without `: R` returns nothing: `функция(мәтін)`.

Rules:

- An `бүтін` value is converted to `бөлшек` automatically when a `бөлшек` is expected.
  No other conversion is implicit; use `мәтінге`, `бүтінге`, `бөлшекке`.
  The conversion does not apply to list elements: a `тізім<бөлшек>` only accepts `бөлшек`
  values (write `1.0`, not `1`).
- Object and function types are nullable: a variable of type `Адам` may hold `бос`.
- Lists are invariant: a `тізім<бүтін>` cannot be used where a `тізім<бөлшек>` is expected.
- Function types are compared by shape: any function with the same parameter and return
  types fits. Built-in functions (`жаз`, `ұзындық`, …) cannot be stored as function values.
- Types are checked before the program runs. A program with a type or name error does not
  start; `kzrunb check` runs only this step.

### List literals

- All elements of a literal must have the same type: `[1, 2]` is a `тізім<бүтін>`, while
  `[1, "а"]` and `[1, 2.5]` are errors. `бос` may be mixed with objects: `[бос, жаңа Адам()]`.
- An empty list `[]` takes its type from where it is stored (a typed variable, parameter,
  field, return value or list element). `айнымалы т = [];` is an error; write
  `айнымалы т: тізім<бүтін> = [];`.

## 4. Declarations

### Variables and constants

```kza
айнымалы жас: бүтін = 18;   // explicit type
айнымалы есім = "Айгүл";    // type inferred from the value: мәтін
айнымалы саны: бүтін;       // no value: gets the type's default (0)
тұрақты ПИ = 3.14;          // constant: must have a value, cannot be reassigned
```

A variable keeps its type for its whole life: assigning a value of another type is a type
error. The type cannot be inferred from `бос`: `айнымалы x = бос;` is an error, write
`айнымалы x: Адам = бос;`. A name may be declared only once per block; inner blocks may
shadow outer names.

### Functions

```kza
функция қосу(а: бүтін, б: бүтін): бүтін {
    қайтар а + б;
}

функция сәлемдес(есім: мәтін) {      // no return type: returns nothing
    жаз("Сәлем, " + есім);
}
```

- Every parameter must have a type.
- A function with a return type must return a value of that type on every path. This is
  checked before running; an `әзірге ақиқат { ... }` loop without `тоқта` counts as never
  finishing.
- A function without a return type must not return a value (`қайтар;` is allowed).
- Functions are values: they can be passed as arguments and stored in variables, fields
  and lists. Methods can be taken as values too (`тұрақты ф = адам.сәлемБер;`); `бұл` stays
  bound to the object.

```kza
функция қолдан(ф: функция(бүтін): бүтін, x: бүтін): бүтін {
    қайтар ф(x);
}
```
- Functions capture the variables of the scope where they are declared (closures).
- Functions and classes declared in a block can be used anywhere in that block, even
  before the declaration.
- A function body may use variables declared later in the same block. Calling the function
  before such a variable is declared is a run-time error.

### Classes

```kza
сынып Шот {
    иесі: мәтін;                 // field with the type's default value
    қалдық: бөлшек = 0.0;        // field with an initial value

    конструктор(иесі: мәтін) {
        бұл.иесі = иесі;
    }

    салу(сома: бөлшек) {         // method; `функция` before the name is optional
        бұл.қалдық += сома;
    }
}

тұрақты шот = жаңа Шот("Айгүл");
шот.салу(100);
```

- Fields must be declared with a type. Assigning to an undeclared field is an error.
- Field initial values are evaluated for each new object, before the constructor runs.
- A class has at most one constructor. Without a constructor, `жаңа Сынып()` takes no
  arguments.
- Inside methods and the constructor, `бұл` refers to the current object.
- Objects are passed by reference. `==` on objects compares identity.

## 5. Statements

```kza
егер шарт { ... } әйтпесе егер басқа_шарт { ... } әйтпесе { ... }

әзірге шарт { ... }

үшін i ішінде 0..10 { ... }      // 0, 1, ..., 9
үшін элемент ішінде тізім { ... }
үшін әріп ішінде "мәтін" { ... }

тоқта;        // leave the innermost loop
жалғастыр;    // go to the next iteration
қайтар мән;   // return from the function
```

- Conditions must be `логикалық`; there is no implicit truthiness.
- Parentheses around conditions are optional: `егер (x > 0) { }` and `егер x > 0 { }` are
  the same.
- The loop variable of `үшін` is a constant inside the loop body.
- `үшін` over a list iterates over a snapshot taken when the loop starts.

## 6. Expressions

### Operators, from lowest to highest precedence

| Operators                          | Meaning                       | Associativity |
|------------------------------------|-------------------------------|---------------|
| `=` `+=` `-=` `*=` `/=`            | assignment                    | right         |
| `немесе` `\|\|`                    | logical or (short-circuit)    | left          |
| `және` `&&`                        | logical and (short-circuit)   | left          |
| `==` `!=`                          | equality                      | left          |
| `<` `<=` `>` `>=`                  | comparison                    | left          |
| `..`                               | range (end excluded)          | none          |
| `+` `-`                            | addition, subtraction         | left          |
| `*` `/` `%`                        | multiplication, division, remainder | left    |
| `-` `!` `емес`                     | negation, logical not         | prefix        |
| `f(x)` `a.b` `a[i]`                | call, member access, index    | left          |

### Arithmetic

- `бүтін` with `бүтін` gives `бүтін`. Integer division truncates: `7 / 2 == 3`.
- If either operand is `бөлшек`, the result is `бөлшек`.
- Integer overflow and integer division by zero are runtime errors.
- `+` with a `мәтін` on either side concatenates: `"жас: " + 18 == "жас: 18"`.
- `+` on two lists creates a new, concatenated list.

### Comparison

- Numbers compare by value (`1 == 1.0`), strings compare alphabetically by code point.
- `==` and `!=` only compare values of compatible types: numbers with numbers, strings with
  strings, lists of the same type, objects of the same class, functions of the same type, and
  an object or function with `бос`. Anything else (`1 == "а"`) is a type error.
- Lists are equal when their elements are equal; objects only when they are the same object.
- Two function values are equal when they are the same function; for methods taken as values,
  also of the same object (`а.ф == а.ф`, but not `а.ф == б.ф`).

### Indexing

`тізім[i]` and `мәтін[i]` use zero-based indexes. An index outside the range is an error.
List elements can be assigned: `тізім[0] = 5;`. Strings are immutable.

## 7. Built-in functions and methods

| Function           | Description                                                  |
|--------------------|--------------------------------------------------------------|
| `жаз(a, b, ...)`   | Prints the values separated by spaces, then a newline        |
| `оқы()` / `оқы(сұрақ)` | Prints the optional prompt, reads one line, returns `мәтін` |
| `ұзындық(x)`       | Length of a `мәтін` (in characters) or a `тізім`             |
| `мәтінге(x)`       | Converts any value to `мәтін`                                |
| `бүтінге(x)`       | Converts a `мәтін`, `бөлшек` (truncates) or `логикалық` to `бүтін` |
| `бөлшекке(x)`      | Converts a `мәтін` or `бүтін` to `бөлшек`                    |
| `түрі(x)`          | The type name of a value, e.g. `"бүтін"`, `"Адам"`           |

| Method                 | Description                     |
|------------------------|---------------------------------|
| `тізім.қосу(x)`        | Appends `x` (must be of the element type) |
| `тізім.ұзындық()`      | Number of elements              |
| `мәтін.ұзындық()`      | Number of characters            |

Built-in names can be shadowed by your own declarations.

## 8. Errors

Errors are reported with the file, line and column. All errors found before running are
reported together, and the program does not start.

| Kind                | When                                                         |
|---------------------|--------------------------------------------------------------|
| `Синтаксис қатесі`  | Before running: the text is not a valid program              |
| `Атау қатесі`       | Before running: an unknown name or type, or a name declared twice in one block |
| `Түр қатесі`        | Before running: a value has the wrong type. For values taken from lists, while running |
| `Орындау қатесі`    | While running: division by zero, index out of range, integer overflow, failed conversion, … |

`kzrunb build` may also report `Компиляция шектеуі` (compilation limit): the program is
correct, but the native compiler does not support one of its features yet.

Calls nested deeper than 3000 levels stop with an error instead of crashing.
