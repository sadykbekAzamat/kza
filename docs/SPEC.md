# KZA Language Reference — v0.7

This document describes the language as implemented by `kzrunb` 0.7 (0.7 adds drawing and
windows, anonymous functions and built-in libraries such as `@терезе`). It is a working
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
және  немесе  емес  байқа  ұста  лақтыр  жүкте  интерфейс  негіз
```

`жеке` and `ортақ` are words with a meaning only before a member of a class (see Classes);
elsewhere they are ordinary names.

### Literals

| Kind      | Examples                          |
|-----------|-----------------------------------|
| integer   | `0`, `42`, `1_000_000`            |
| float     | `3.14`, `0.5`                     |
| string    | `"Сәлем"`, `"жол\nжаңа жол"`      |
| boolean   | `ақиқат`, `жалған`                |
| null      | `бос`                             |
| list      | `[1, 2, 3]`, `[[1], []]`          |
| dictionary | `{"алма": 3, "нан": 1}`, `{}`    |

String escapes: `\n` `\t` `\r` `\0` `\\` `\"`.

## 3. Types

| Type         | Values                         | Default value |
|--------------|--------------------------------|---------------|
| `бүтін`      | 64-bit signed integers         | `0`           |
| `бөлшек`     | 64-bit IEEE 754 floats         | `0.0`         |
| `мәтін`      | immutable Unicode strings      | `""`          |
| `логикалық`  | `ақиқат`, `жалған`             | `жалған`      |
| `тізім<T>`   | mutable lists of `T` values    | `[]`          |
| `сөздік<K, V>` | mutable dictionaries from `K` keys to `V` values; `K` is `бүтін`, `мәтін` or `логикалық` | `{}` |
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
- Printed, a list shows its strings in quotes: `["а", "б\"в"]`. In them `"` and `\` get a
  backslash, as do line breaks, tabs and NUL (`\n`, `\r`, `\t`, `\0`); other control
  characters (U+0000–U+001F, U+007F–U+009F) are written `\u{1b}`; every other character is
  printed as it is. Dictionaries show their string keys and values the same way.

### Dictionary literals

- `{кілт: мән, ...}`: like list literals, all keys must have one type and all values one type;
  `{}` takes its type from where it is stored (`айнымалы с: сөздік<мәтін, бүтін> = {};`).
- Entries keep the order in which their keys were first added; printing and `үшін` follow
  it. A key given twice keeps its first place and its last value.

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
- **Anonymous functions** are expressions: `функция(параметрлер): R { ... }` (without `: R`
  they return nothing). They are closures like nested named functions, see the variables
  declared before them, and are values of a function type:

  ```kza
  тұрақты екі_есе = функция(х: бүтін): бүтін { қайтар х * 2; };
  батырмалар.қосу(функция() { жаз("басылды"); });
  ```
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
- Field initial values are evaluated for each new object, before the constructor runs, in
  the order the fields are declared. Until its initial value is set, a field has its type's
  default value: an initializer that reads a field declared after it gets that default.
- A class has at most one constructor. Without a constructor, `жаңа Сынып()` takes no
  arguments.
- Inside methods and the constructor, `бұл` refers to the current object.
- Objects are passed by reference. `==` on objects compares identity.

### Inheritance, interfaces, static and private members

```kza
интерфейс Дыбысты {
    дыбыс(): мәтін;                       // a method without a body
}

сынып Жануар: Дыбысты {                   // implements an interface
    аты: мәтін;
    жеке жасы: бүтін = 1;                 // private: only inside Жануар
    конструктор(аты: мәтін) { бұл.аты = аты; }
    дыбыс(): мәтін { қайтар "..."; }
    ортақ жаса(аты: мәтін): Жануар {      // static: Жануар.жаса("Бобик")
        қайтар жаңа Жануар(аты);
    }
}

сынып Ит: Жануар {                        // inherits from Жануар
    дыбыс(): мәтін { қайтар "Ау-ау"; }   // overrides
}

сынып Күшік: Ит {
    конструктор(аты: мәтін) { негіз(аты + " (кіші)"); }   // the parent's constructor
    дыбыс(): мәтін { қайтар негіз.дыбыс() + "!"; }        // the parent's method
}
```

- `сынып Атауы: Ата, Интерфейс1, ...`: at most one parent class, any number of interfaces.
  A class has every field and method of its parent; it may not declare a field again, and a
  method it declares again (overrides) must have the same parameter and return types.
- Methods are virtual: a call runs the method of the object's class when the program runs.
  `түрі(x)` and printing show that class too.
- An object of a class fits wherever its parent class or an interface it implements (or its
  parent implements) is expected: `айнымалы ж: Жануар = жаңа Ит("Бобик");`. Lists stay
  invariant: a `тізім<Ит>` is not a `тізім<Жануар>`; a literal of objects of different classes,
  `[жаңа Ит(..), жаңа Мысық(..)]`, has the type of their nearest common parent class.
- A class without a constructor runs its parent's (with the parent's arguments). Field
  initial values run first, the parent's before the child's. `негіз(...)`, in a constructor,
  calls the parent's constructor; `негіз.әдіс(...)` calls the parent's version of a method.
- `интерфейс` declares method signatures only. A class that names it must have all of
  them, with the same types. An interface is a type; objects of it cannot be created.
- `ортақ` methods belong to the class: called as `Сынып.әдіс(...)`, without `бұл`; they are
  inherited, and `Сынып.әдіс` without `(...)` is a function value.
- `жеке` members can be used only inside the class that declares them (not in subclasses).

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

байқа {                     // try
    ...
} ұста (қате) {             // catch: `қате` is the error message (мәтін)
    ...
}
лақтыр "хабар";             // throw: a run-time error with this message
```

- Conditions must be `логикалық`; there is no implicit truthiness.
- Parentheses around conditions are optional: `егер (x > 0) { }` and `егер x > 0 { }` are
  the same.
- The loop variable of `үшін` is a constant inside the loop body.
- `үшін` over a list iterates over a snapshot taken when the loop starts; over a dictionary,
  over its keys as they were when the loop starts.
- `байқа` catches every error that happens while its block runs, in functions it calls too:
  run-time errors (`Орындау қатесі`, and the type errors found while running) and `лақтыр`.
  The rest of the block is skipped and the `ұста` block runs, with the message in its
  variable (`ұста { ... }` without a variable is allowed). An error in the `ұста` block
  goes on to an outer `байқа`, or ends the program. `қайтар`, `тоқта` and `жалғастыр` work
  inside `байқа` as anywhere else.
- `лақтыр` takes a `мәтін`. Not caught, it ends the program like any run-time error, with
  its message.
- A function that must return a value may end with `лақтыр`, or with a `байқа` whose two
  blocks both return.

### Programs of several files

```kza
жүкте "көмекші.kza";          // at the top of the file
```

`жүкте` puts the statements of another file in its place: its functions, classes, variables
and constants become part of the program. The file is found next to the file that names it
(`жүкте "lib/есеп.kza";`). A file is loaded once, however many files load it; a file that
loads itself, directly or through others, is an error. `жүкте` is written at the top level
of a file only, and works when the program is run from a file (`kzrunb run`, `check`,
`build`); errors are shown in the file they are in.

A name that starts with `@` is a **library built into `kzrunb`** (and the playground): no file
is read. `жүкте "@терезе";` gives the widgets of `docs/UI.md` — `Қосымша`, `Жазу`,
`Батырма`, `Өріс`, `Құсбелгі`, `Жүгірткі`, `ТаңдауТізімі`, `Баған`, `Қатар`, `Тор` —
written in KZA (`lib/tereze.kza`). An unknown `@` name is an error that lists the libraries.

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
- Lists are equal when their elements are equal; dictionaries when they have the same keys
  with equal values (in any order); objects only when they are the same object.
- Two function values are equal when they are the same function; for methods taken as values,
  also of the same object (`а.ф == а.ф`, but not `а.ф == б.ф`).

### Indexing

`тізім[i]` and `мәтін[i]` use zero-based indexes. An index outside the range is an error.
List elements can be assigned: `тізім[0] = 5;`. Strings are immutable.

`сөздік[кілт]` is the value of that key; a key that is not there is an error
(`"алма" кілті жоқ`). `сөздік[кілт] = мән;` adds the entry or changes its value;
`сөздік[кілт] += 1;` needs the key to be there.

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
| `бүтін_бе(м)`      | `ақиқат` if `бүтінге(м)` would succeed                       |
| `бөлшек_пе(м)`     | `ақиқат` if `бөлшекке(м)` would succeed                      |

**Numbers.** Arguments may be `бүтін` or `бөлшек`; where both are `бүтін` the result is too.

| Function            | Description                                                 |
|---------------------|-------------------------------------------------------------|
| `түбір(x)`          | Square root, a `бөлшек` (`NaN` for a negative number)       |
| `дәреже(а, б)`      | `а` to the power `б`. For integers `б` must not be negative; overflow is an error |
| `модуль(x)`         | Absolute value                                              |
| `ең_кіші(а, б)`, `ең_үлкен(а, б)` | The smaller, the larger of two numbers (a `NaN` loses) |
| `дөңгелекте(x)`     | The nearest `бүтін`, halves away from zero (`2.5` → `3`, `-2.5` → `-3`) |
| `кездейсоқ(а, б)`   | A random `бүтін` from `а` to `б`, both included; an error if `а > б` |

**Time and files.** File names are UTF-8; relative names start from the current directory.
Files are read and written as UTF-8 text, byte for byte (no line-ending conversion).

| Function                | Description                                             |
|-------------------------|---------------------------------------------------------|
| `уақыт()`               | Milliseconds since 1970-01-01 UTC                       |
| `күт(мс)`               | Pauses for that many milliseconds (shows the output so far first) |
| `файл_оқы(жол)`         | The file's contents; an error if it cannot be read or is not UTF-8 |
| `файл_жаз(жол, мәтін)`  | Writes the text to the file, replacing what it held     |
| `файл_қос(жол, мәтін)`  | Adds the text to the end of the file (creates it if needed) |
| `файл_бар_ма(жол)`      | `ақиқат` if a file or directory of that name exists     |

**Methods of `мәтін`.** Positions count characters, not bytes, and start at 0.

| Method                      | Description                                            |
|-----------------------------|--------------------------------------------------------|
| `м.ұзындық()`               | Number of characters                                   |
| `м.бөл(бөлгіш)`             | `тізім<мәтін>` of the pieces between separators, empty ones included; an empty separator gives the characters |
| `м.бөл()`                   | The words between whitespace                           |
| `м.ауыстыр(ескі, жаңа)`     | Every `ескі`, left to right, becomes `жаңа` (an empty `ескі` changes nothing) |
| `м.бар_ма(бөлік)`           | `ақиқат` if `бөлік` appears in `м`                     |
| `м.басталады(бөлік)`, `м.аяқталады(бөлік)` | Whether `м` starts, ends with `бөлік`   |
| `м.орны(бөлік)`             | Position of the first `бөлік`, or `-1`                 |
| `м.кесінді(басы, соңы)`     | The characters from `басы` up to `соңы` (not included); outside the string is an error |
| `м.тазала()`                | Without whitespace at both ends                        |
| `м.бас_әріп()`, `м.кіші_әріп()` | Upper case, lower case. Latin (ASCII, Latin-1, Latin Extended-A) and Cyrillic letters, Kazakh included, change; other characters stay |

**Methods of `тізім<T>`.** Lists change in place, except `кесінді`.

| Method                      | Description                                            |
|-----------------------------|--------------------------------------------------------|
| `т.қосу(x)`                 | Appends `x` (must be of the element type)              |
| `т.ұзындық()`               | Number of elements                                     |
| `т.кірістір(i, x)`          | Inserts `x` at position `i` (`0` to the length)        |
| `т.жой(i)`                  | Removes the element at `i` and returns it              |
| `т.бар_ма(x)`, `т.орны(x)`  | Whether `x` is in the list (as `==` compares), its first position or `-1` |
| `т.кесінді(басы, соңы)`     | A new list of the elements from `басы` up to `соңы`    |
| `т.кері()`                  | Reverses the order                                     |
| `т.сұрыпта()`               | Sorts a list of numbers or strings (strings by code point; `-0.0` before `0.0`; every `NaN` last, whatever its sign) |
| `т.біріктір(бөлгіш)`        | For `тізім<мәтін>`: one string, the elements with `бөлгіш` between |

**Methods of `сөздік<K, V>`.**

| Method                      | Description                                            |
|-----------------------------|--------------------------------------------------------|
| `с.ұзындық()`, `ұзындық(с)` | Number of entries                                      |
| `с.бар_ма(кілт)`            | Whether the key is there                               |
| `с.алу(кілт, әдепкі)`       | The value of the key, or `әдепкі` when it is not there |
| `с.жой(кілт)`               | Removes the entry and returns its value; an error if it is not there |
| `с.кілттер()`, `с.мәндер()` | New lists of the keys, of the values, in order         |

Built-in names can be shadowed by your own declarations, and built-in functions can be used
as values: `тұрақты ф = түбір;`.

`KZA_SEED=<number>` (an environment variable) makes `кездейсоқ` give the same numbers on
every run, in `kzrunb run` and in compiled programs alike.

### Drawing and windows (0.7)

A program opens one window, draws into it and shows each frame; see `docs/UI.md`. Sizes and
coordinates are numbers in points (integers are widened), (0, 0) is the top left; colours are
text: `"#rrggbb"`, `"#rrggbbaa"` or a name (`қара`, `ақ`, `сұр`, `қызыл`, `қызғылт сары`,
`сары`, `жасыл`, `көгілдір`, `көк`, `күлгін`, `қызғылт`, `қоңыр`, `мөлдір`).

| Function | Meaning |
|---|---|
| `терезе(ені, биіктігі, атауы)` | Opens the window (sizes 1–8192; once only) |
| `терезе_ашық_па(): логикалық` | Whether it is still open (`жалған` before `терезе`) |
| `кадр()` / `оқиға_күт()` | Shows the picture, then reads the input of the next frame (waiting for the next frame / for an event) |
| `терезе_жап()`, `терезе_ені(): бүтін`, `терезе_биіктігі(): бүтін` | Closes it; its size |
| `фон(түс)` | Fills the window |
| `тіктөртбұрыш(х, у, ені, биіктігі, түс, радиус?)` | A filled rectangle, rounded with `радиус` |
| `жиек(х, у, ені, биіктігі, қалыңдық, түс, радиус?)` | A rectangle's outline |
| `шеңбер(х, у, радиус, түс)` | A filled circle |
| `сызық(х1, у1, х2, у2, қалыңдық, түс)` | A line with round ends |
| `мәтін_сал(мәтін, х, у, өлшем, түс, қалың?)` | Text from its top left corner; `\n` starts a line |
| `мәтін_ені(мәтін, өлшем, қалың?): бөлшек` | The text's width (needs no window) |
| `түс(қызыл, жасыл, көк, мөлдірлік?): мәтін` | `"#rrggbb"` / `"#rrggbbaa"` from 0–255 (needs no window) |
| `тінтуір_х()`, `тінтуір_у()`: бөлшек | The mouse |
| `тінтуір_басулы()`, `тінтуір_басылды()`, `тінтуір_жіберілді()`: логикалық | The left button: held, pressed / released during the last frame |
| `айналдыру(): бөлшек` | How far the wheel turned during the last frame |
| `перне_басулы(перне)`, `перне_басылды(перне)`: логикалық | A key held / pressed during the last frame (`"сол"`, `"оң"`, `"жоғары"`, `"төмен"`, `"бос орын"`, `"енгізу"`, `"шығу"`, `"өшіру"`, `"жою"`, `"tab"`, `"shift"`, `"ctrl"`, `"a"`–`"z"`, `"0"`–`"9"`, or the English names) |
| `енгізілген_мәтін(): мәтін` | Text typed during the last frame, in any keyboard layout |

Drawing or reading input before `терезе`, an unknown colour or key, a second window and a
size outside 1–8192 are run-time errors. Windows open on macOS, Windows and Linux (X11, also
through XWayland; it needs `DISPLAY`); elsewhere, or with no X server, `терезе` is an error. On Windows a program that draws is a window
program: no console window behind it. A window still open when the program ends stays
until the user closes it. `KZA_UI_HEADLESS=<file>` runs a program with an invisible window
whose input comes from a script (`docs/UI.md`, Testing).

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
