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
тоқта  жалғастыр  класс  конструктор  бұл  жаңа  ақиқат  жалған  бос
және  немесе  емес  байқа  ұста  лақтыр  жүкте  интерфейс  негіз
```

`сынып`, the word for `класс` before 0.10.1, is a keyword too and means the same: programs
written with it work unchanged (`kzrunb fmt` keeps the word that is written).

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
класс Шот {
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
- A class has at most one constructor. Without a constructor, `жаңа Класс()` takes no
  arguments.
- Inside methods and the constructor, `бұл` refers to the current object.
- Objects are passed by reference. `==` on objects compares identity.

### Inheritance, interfaces, static and private members

```kza
интерфейс Дыбысты {
    дыбыс(): мәтін;                       // a method without a body
}

класс Жануар: Дыбысты {                   // implements an interface
    аты: мәтін;
    жеке жасы: бүтін = 1;                 // private: only inside Жануар
    конструктор(аты: мәтін) { бұл.аты = аты; }
    дыбыс(): мәтін { қайтар "..."; }
    ортақ жаса(аты: мәтін): Жануар {      // static: Жануар.жаса("Бобик")
        қайтар жаңа Жануар(аты);
    }
}

класс Ит: Жануар {                        // inherits from Жануар
    дыбыс(): мәтін { қайтар "Ау-ау"; }   // overrides
}

класс Күшік: Ит {
    конструктор(аты: мәтін) { негіз(аты + " (кіші)"); }   // the parent's constructor
    дыбыс(): мәтін { қайтар негіз.дыбыс() + "!"; }        // the parent's method
}
```

- `класс Атауы: Ата, Интерфейс1, ...`: at most one parent class, any number of interfaces.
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
- `ортақ` methods belong to the class: called as `Класс.әдіс(...)`, without `бұл`; they are
  inherited, and `Класс.әдіс` without `(...)` is a function value.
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

**Modules (0.9).** `жүкте "<файл>" ретінде <атау>;` loads the file as a module: its
top-level names stay its own and are reached through the module's name.

```kza
жүкте "esep.kza" ретінде есеп;

жаз(есеп.қос(2, 3));                     // a function
тұрақты с: есеп.Санауыш = жаңа есеп.Санауыш();   // a class, as a type and with жаңа
жаз(есеп.ЕҢ_КӨП);                        // a constant
```

- `ретінде` means something only after `жүкте "…"`; elsewhere it is an ordinary name.
- A module sees its own names, the built-in functions and the modules it loads itself — not
  the names of the program that loads it. Its top-level code runs once, where it is first
  loaded; its variables exist once, however many files load it and under whatever names.
- Two modules may have names in common; a program may have the same names as its modules.
- `жеке` before a top-level function, class, variable or constant of a module keeps it inside
  that file: `есеп.көмекші` is an error. Outside a module, a top-level `жеке` means nothing.
- The module's name is a name of the file that loads it (not of the files that file loads);
  it is not a value: `есеп` alone, `есеп = …` are errors. A local name hides it, as any other.
- A file is loaded either as a module or not: both in one program is an error. Built-in
  libraries can be modules too: `жүкте "@json" ретінде json;`.
- Inside a module its names are `есеп.қос`, `есеп.Санауыш`: so they appear in error messages,
  `түрі(...)` and printed objects.
- Errors (before running, in the file they are in): `'есеп' модулінде 'қс' жоқ ('қос' деп
  жазғыңыз келді ме?)`; `'есеп.тексер': 'тексер' — жеке, ол тек өз файлында көрінеді`;
  `'есеп' — модуль: оның ішіндегісін есеп.атау деп жазыңыз`; `'а' — бұл файлда модуль емес`;
  a name given to two modules in one file; a module's name that is also a top-level name of
  the file; in a module, `белгісіз атау 'х': модуль тек өз атауларын және кірістірілген
  функцияларды көреді` (and the same for a class); a file loaded both as a module and not,
  or into the program and into a module.

A name that starts with `@` is a **library built into `kzrunb`** (and the playground): no file
is read. `жүкте "@терезе";` gives the widgets of `docs/UI.md` — `Қосымша`, `Жазу`,
`Батырма`, `Өріс`, `Құсбелгі`, `Жүгірткі`, `ТаңдауТізімі`, `Сурет`, `АйналмаАймақ`,
`АйналдыруЖолағы`, `Ауыстырғыш` (with `АуыстырғышТобы`), `МәтінАлаңы`, `ТүсетінТізім`,
`Қойындылар`, `Үдеріс`, `Мәзір`, `МәзірЖолағы`, `ТерезеТақырыбы` (`қ.өз_тақырыбы()`),
`КамераКөрінісі` (0.10, a camera's picture), `Баған`,
`Қатар`, `Тор`; timers (0.10: `қ.таймер_қос(мс, функция)`, `қ.секунд_сайын(функция)` give a
`Таймер` with `тоқтат()` and `қайта_қос()`); more windows (0.10: `Терезе(атауы, ені, биіктігі)`
with `қос`, `көрсет()`, `жап()`, `жасыр()`, `жабылғанда`; `қ.модаль_көрсет(т)` blocks the other
windows until `т` closes); `кеңесі` (a tooltip)
and `мәзірі` (a context menu) on every element; `қ.хабар_көрсет(...)`, `қ.сұрақ_қой(...)` —
written in KZA (`lib/tereze.kza`). `жүкте "@json";` (0.8) reads and writes JSON
(`lib/json.kza`, see `docs/NET.md`):

- `json_талда(мәтін): JSON` reads a text; an error names its line and column, e.g.
  `JSON қатесі (1:9): кілт (мәтін) күтілді, бірақ '}' табылды`.
- A `JSON` value: `түрі()` (`"нысан"`, `"тізім"`, `"мәтін"`, `"сан"`, `"логикалық"`,
  `"бос"`), `ал(кілт)`, `бар_ма(кілт)`, `кілттер()`, `элемент(і)`, `элементтер()`,
  `ұзындық()`, `мәтіні()`, `саны()`, `бүтіні()` (exact, from the number as written),
  `логикалығы()`, `бос_па()`; asking for the wrong kind is an error.
- Building: `json_нысан()`, `json_тізім()`, `json_мәтін(м)`, `json_сан(с)`,
  `json_бүтін(б)`, `json_логикалық(л)`, `json_бос()`; `.орнат(кілт, мән)` and `.қос(мән)`
  return the value itself. `json_жаз(мән)` writes compact JSON, `json_әдемі(мән)` indented.
- The library rests on two built-in functions: `json_бөлшектер(мәтін): тізім<мәтін>` (the
  tokens, each followed by its `"line:column"`) and `json_тырнақта(мәтін): мәтін` (the text
  as a JSON string, with `"`, `\` and control characters escaped).

`жүкте "@желі";` (0.8, loads `@json` too) makes requests easy (`lib/zheli.kza`):
`ал(адрес)`, `жібер(адрес, дене)`, `сұрау(әдіс, адрес, тақырыптар, дене)` give a `Жауап`
(`мәртебе`, `денесі`, `тақырып(аты)` in any case, `сәтті_ме()` for 200–299, `тексер()` — an
error unless it is, `json()`); `json_ал(адрес): JSON` and `json_жібер(адрес, мән)`;
`параметрлермен(адрес, сөздік)` adds encoded parameters; the variable `желі_күту_мс` (30000)
is the timeout. The built-in `адрес_кодта(мәтін)` writes every byte except `A–Z a–z 0–9 - .
_ ~` as `%XX`. In the background: `фонда(әдіс, адрес, тақырыптар, дене)` and `фонда_ал(адрес)`
give a `Сұрау` — `дайын_ба()`, `жауап()` (waits), `орындалғанда(функция(ж: Жауап) {…})`,
`қате_болғанда(функция(қате: мәтін) {…})`; a `Қосымша` runs these each frame by itself, other
programs call `фондағыларды_тексер()` (it gives the number still running).
`қолжетімді_ма(адрес, күту_мс): логикалық` (0.9) asks whether a server answers: a `HEAD`
request; any answer (404 and 500 too) is `ақиқат`, none within `күту_мс` (no network, no
server, too slow) is `жалған`; a wrong address or timeout is an error.

`жүкте "@кадр";` is the link between the two: `кадр_сайын(функция() {…})` registers a function
that `Қосымша` (or `кадр_сайынғыларды_шақыр()`) calls each frame.

An unknown `@` name is an error that lists the libraries.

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
| `бума_ма(жол)`          | `ақиқат` if it is a folder (0.8)                        |
| `бума_жаса(жол)`        | Makes the folder and the folders above it (nothing if it is there) |
| `бума_тізімі(жол): тізім<мәтін>` | The names in a folder, in order (by code point) |
| `файл_жой(жол)`         | Deletes a file or an empty folder                       |
| `файл_атын_өзгерт(ескі, жаңа)` | Renames or moves a file or folder (a file at `жаңа` is replaced) |
| `файл_өлшемі(жол): бүтін` | The file's size in bytes                              |
| `жол_біріктір(а, б): мәтін` | `а`, the system's separator (`\` on Windows, `/` elsewhere) unless `а` ends with one, `б` |
| `деректер_бумасы(атауы): мәтін` | The application's own data folder, made if missing: `%APPDATA%\атауы`, `~/Library/Application Support/атауы`, `~/.local/share/атауы` (or `$XDG_DATA_HOME`); `KZA_DATA_HOME` moves them |
| `бағдарлама_бумасы(): мәтін` | The program's folder: the `.kza` file's (`kzrunb run`), the executable's (built) |
| `файл_ашу_терезесі(сүзгі): мәтін` | The system's «Open» dialog: the chosen file's path, `""` if cancelled; `сүзгі` — extensions like `"txt md"` or `"*.png"`, `""` for all |
| `файл_сақтау_терезесі(атауы): мәтін` | The «Save» dialog, `атауы` suggested: the path to write, `""` if cancelled |
| `бума_таңдау_терезесі(): мәтін` | Choosing a folder: its path, `""` if cancelled |

Errors name the path and say why: `"а.txt" жоқ` (missing), `"а.txt" — рұқсат жоқ` (no
permission), `"б/а.txt" — оның бумасы жоқ` (writing where there is no folder), `"а" бумасы
бос емес`, `"а" бума емес`, `"а" файл емес`. In the playground files live in memory for the
run; what is under `деректер_бумасы(...)` (`/деректер/атауы`) the browser keeps
(`localStorage`). `жүкте "@баптаулар";` gives `Баптаулар(атауы)`: settings in
`баптаулар.json` in the data folder — `ал`, `бүтін_ал`, `бөлшек_ал`, `логикалық_ал` (with a
default), `орнат`, `бүтін_орнат`, `бөлшек_орнат`, `логикалық_орнат`, `жой`, `бар_ма`, `кілттер`;
each change is saved at once.

The dialogs are the system's: `NSOpenPanel`/`NSSavePanel` on macOS, the common dialogs on
Windows, `zenity` or `kdialog` on Linux (without either they are an error). In the playground
«Open» is the page's own (the chosen file goes to `/жүктелген/`), and «Save» and folders give
paths under `/жүктеу`, whose files the browser downloads. `KZA_DIALOG_ANSWERS=<file>` answers
them line by line without opening any (tests).

**Clipboard (0.9).** `буферден_оқы(): мәтін` gives the text on the system's clipboard (`""`
when it holds none); `буферге_жаз(мәтін)` puts text there. Text only, with or without a window.
Lines end in `\n` (`\r\n` and `\r` read back become `\n`; Windows gets `\r\n`); a NUL is left
out. An error says why the clipboard cannot be used (another program keeps it open, the
system refused the text, no X server on Linux, a text longer than one X11 request — about
256 KB) and `байқа` catches it. With
`KZA_UI_HEADLESS` the clipboard is the program's own, in memory (tests); see `docs/UI.md`.
In `@терезе`, `Өріс` and `МәтінАлаңы` copy, cut, paste and undo with ⌘/Ctrl (the key
`"пәрмен"`) + C, X, V, Z, select all with + A, and have a right-click menu. In the playground
the program has a clipboard of its own: what it writes the page copies to the system's
clipboard (if the browser allows), and what the user pastes with ⌘V / Ctrl+V comes in.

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
| `кадр()` / `оқиға_күт(мс?)` | Shows the picture, then reads the input of the next frame (waiting for the next frame / for an event — 0.10: at most `мс` milliseconds when given, so a clock or a timer wakes without input; `мс` below 0 is an error) |
| `терезе_жап()`, `терезе_ені(): бүтін`, `терезе_биіктігі(): бүтін` | Closes it; its size |
| `терезе_атауы(мәтін)`, `терезе_кішірейт()`, `терезе_үлкейт()` | Its title; minimize; maximize or restore (0.8) |
| `терезе_сүйре()` | While the left button is down: the system moves the window (a title bar of the program's own) |
| `терезе_қараңғы(логикалық)` | A dark frame and title bar (the system's part) |
| `терезе_жақтаусыз()` | Before `терезе`: no title bar of the system's — the program draws its own (on macOS the traffic lights stay); an error after |
| `терезе_аш(ені, биіктігі, атауы, иесі?): бүтін` | 0.10: opens another window, gives its number (the first is 1); `иесі` — the window it belongs to and closes with |
| `терезені_таңда(нөмір)`, `таңдалған_терезе(): бүтін` | 0.10: the window that drawing, input and the window functions use from now on; which one that is |
| `белсенді_терезе(): бүтін` | 0.10: the window with the keyboard (0: none) |
| `терезе_ашық_па(нөмір?)`, `терезе_жап(нөмір?)` | 0.10: with a number, that window (without, or 0: the selected one); see `docs/UI.md`, «Several windows» |
| `терезе_суретін_сақта(жол)` | 0.10: the selected window's picture as it is now, a PNG file (its pixels: twice the points on a Retina screen); the errors of `файл_жаз`. Camera, microphone and video: `docs/MEDIA.md` |
| `камералар(): тізім<мәтін>`, `камера_қос(нөмір = 0): мәтін`, `камера_тоқтат(камера)`, `суретке_түсір(камера, жол)` | 0.10, no window needed: the cameras' names; turns one on and gives its picture's name `"камера:0"` — `сурет_сал`, `сурет_ені`, `сурет_биіктігі` take it as the newest frame (0 × 0 before the first); turns it off; saves the newest frame as PNG. Errors: `камера жоқ`, `5 нөмірлі камера жоқ`, `камераға рұқсат берілмеді`, `"камера:0" — камера қосылмаған`, `камерада әлі кадр жоқ`. `KZA_CAMERA_FAKE` — a stand-in (`docs/MEDIA.md`) |
| `микрофон_жазу(жол)`, `жазуды_тоқтат()`, `жазып_жатыр_ма(): логикалық`, `дыбыс_деңгейі(): бүтін` | 0.10, no window needed: records the microphone into a WAV file (16-bit PCM, mono, 44 100 Hz; the file is made at once and filled when the recording stops or the program ends); stops it (nothing if none runs); whether one runs; how loud, 0–100, while it runs. One recording at a time: `жазу жүріп жатыр: алдымен жазуды_тоқтат()`; `микрофон жоқ`, `микрофонға рұқсат берілмеді`; on Linux without `libasound` (the static `kzrunb`, `--target linux`) through `arecord` / `aplay`, and without them `дыбыс үшін alsa-utils (arecord, aplay) орнату керек`. `KZA_MIC_FAKE=<wav>` — a stand-in |
| `бейне_жазу(камера, жол)` | 0.10: records the camera into a QuickTime `.mov` (Motion JPEG 4:2:0 + 16-bit PCM) — a frame at each of the program's frames when the camera has a new one, with the microphone's sound when there is one — until `жазуды_тоқтат()` (or the program's end); the same recording rules as `микрофон_жазу` |
| `дыбыс_ойнат(жол)`, `дыбысты_тоқтат()` | 0.10: plays a WAV file (PCM, 8 or 16 bits, 1 or 2 channels) while the program goes on — a new one replaces it, the program's end waits for it; stops it. `"а.wav" — WAV емес` |
| `жүйе(): мәтін` | `"macos"`, `"windows"`, `"linux"`, `"unix"` or `"веб"` (the playground); needs no window |
| `фон(түс)` | Fills the window |
| `тіктөртбұрыш(х, у, ені, биіктігі, түс, радиус?)` | A filled rectangle, rounded with `радиус` |
| `жиек(х, у, ені, биіктігі, қалыңдық, түс, радиус?)` | A rectangle's outline |
| `шеңбер(х, у, радиус, түс)` | A filled circle |
| `сызық(х1, у1, х2, у2, қалыңдық, түс)` | A line with round ends |
| `мәтін_сал(мәтін, х, у, өлшем, түс, қалың?)` | Text from its top left corner; `\n` starts a line |
| `мәтін_ені(мәтін, өлшем, қалың?): бөлшек` | The text's width (needs no window) |
| `түс(қызыл, жасыл, көк, мөлдірлік?): мәтін` | `"#rrggbb"` / `"#rrggbbaa"` from 0–255 (needs no window) |
| `сурет_сал(жол, х, у, ені?, биіктігі?)` | A PNG picture (0.8): its own size (a pixel a point) or scaled; one size given keeps the proportions; transparency blends |
| `сурет_ені(жол)`, `сурет_биіктігі(жол)`: бүтін | A PNG picture's size in pixels (needs no window) |
| `қию(х, у, ені, биіктігі)` / `қиюды_тоқтат()` | Clipping (0.8): drawing only inside the rectangle (and the clip before it) / back to the clip before; each frame starts without one |
| `тінтуір_х()`, `тінтуір_у()`: бөлшек | The mouse |
| `тінтуір_басулы()`, `тінтуір_басылды()`, `тінтуір_жіберілді()`: логикалық | The left button: held, pressed / released during the last frame |
| `тінтуір_оң_басылды(): логикалық` | The right button was pressed during the last frame (0.8; a context menu) |
| `айналдыру(): бөлшек` | How far the wheel turned during the last frame |
| `перне_басулы(перне)`, `перне_басылды(перне)`: логикалық | A key held / pressed during the last frame (`"сол"`, `"оң"`, `"жоғары"`, `"төмен"`, `"бос орын"`, `"енгізу"`, `"шығу"`, `"өшіру"`, `"жою"`, `"басы"`, `"соңы"`, `"бет жоғары"`, `"бет төмен"`, `"tab"`, `"shift"`, `"ctrl"`, `"пәрмен"` (0.9: ⌘ on macOS, Ctrl elsewhere), `"a"`–`"z"`, `"0"`–`"9"`, or the English names) |
| `енгізілген_мәтін(): мәтін` | Text typed during the last frame, in any keyboard layout |

Drawing or reading input before `терезе`, an unknown colour or key, a second window and a
size outside 1–8192 are run-time errors; so is a picture file that cannot be read or is not
a PNG (`сурет: '<жол>' — PNG бүлінген`). A picture is read once and kept. Windows open on macOS, Windows and Linux (X11, also
through XWayland; it needs `DISPLAY`); elsewhere, or with no X server, `терезе` is an error. On Windows a program that draws is a window
program: no console window behind it. A window still open when the program ends stays
until the user closes it. `KZA_UI_HEADLESS=<file>` runs a program with an invisible window
whose input comes from a script (`docs/UI.md`, Testing).

### Network (0.8, in progress)

A program makes HTTP and HTTPS requests through the system's `curl` (part of macOS, Windows
10/11 and most Linux systems); see `docs/NET.md`.

| Function | Meaning |
|---|---|
| `желі_сұрау(әдіс, адрес, тақырыптар, дене, күту_мс?): сөздік<мәтін, мәтін>` | Makes one request and waits for the answer: `{"мәртебе": "200", "тақырыптар": "Name: value\n…", "дене": "…"}` |
| `желі_бастау(әдіс, адрес, тақырыптар, дене, күту_мс?): бүтін` | Starts the same request in the background; its number |
| `желі_дайын_ба(нөмір): логикалық` | Whether it has finished |
| `желі_нәтиже(нөмір): сөздік<мәтін, мәтін>` | Its answer, waiting for it if need be; a number is used once (then, or if it never was, an error) |

- `әдіс`: `GET`, `HEAD` (0.9), `POST`, `PUT`, `PATCH` or `DELETE`, in any case. `адрес`:
  `http://…` or `https://…`, without spaces. `тақырыптар`: header names (ASCII letters,
  digits and `!#$%&'*+-.^_`|~`) and values without line breaks; `{}` for none. `дене`: POST,
  PUT and PATCH always send it, GET and DELETE when it is not empty, HEAD never (and its
  answer has no body: `"дене"` is `""`); without a `Content-Type` header it is
  `text/plain; charset=utf-8`. `күту_мс`: 1–600000, 30000 when left out.
- Redirects are followed (at most 10; a POST answered with 301, 302 or 303 goes on as a GET).
  A 4xx or 5xx answer is not an error. A header line that is not UTF-8 has its bytes above
  127 shown as `?`.
- In the playground requests are made by the browser: only servers that allow it (CORS)
  answer; otherwise `желі: сұрау орындалмады — сервер жоқ немесе ол браузерге рұқсат бермейді
  (CORS)`. A background request is made at once there.
- While requests run in the background, `оқиға_күт()` does not sleep until input comes:
  frames go on, so a program with a window sees the answers.
- Run-time errors (they can be caught): a wrong method, address, header or timeout; no
  `curl`; an unknown host, a refused connection, a timeout, a TLS failure, too many
  redirects, a body over 100 MB or one that is not UTF-8 text — each with its own message
  starting `желі:`.

### The system (0.9)

What a program learns about where it runs; each call asks the system again (a battery
drains, a network comes and goes).

| Function | Answer |
|---|---|
| `батарея_деңгейі(): бүтін` | The battery's charge, 0–100; `-1` without a battery (a desktop computer) |
| `қуатқа_қосулы_ма(): логикалық` | The computer runs from the mains (charging or full); `ақиқат` without a battery |
| `желі_бар_ма(): логикалық` | There is a network connection: an interface that is up, not loopback, with an IPv4 or a global IPv6 address. It asks no server: whether a server answers is `@желі`'s `қолжетімді_ма(адрес, күту_мс)` |
| `жүйе_нұсқасы(): мәтін` | «macOS 26.4.1», «Windows 11 (26100)», «Ubuntu 24.04.1 LTS» |
| `компьютер_аты(): мәтін`, `пайдаланушы_аты(): мәтін` | The computer's and the user's names (`""` when unknown) |
| `жүйе_тілі(): мәтін` | The system's language, like `kk-KZ`, `ru-RU`, `en-US` (`""` when unknown) |
| `экран_ені(): бүтін`, `экран_биіктігі(): бүтін` | The main screen's size in points, as windows count them (a 2560×1600 Retina screen is 1440×900 or so at its scale; on X11 the pixels over `Xft.dpi`'s scale); `0` without a screen |
| `процессор_саны(): бүтін` | Processors (logical cores) online, at least 1 |
| `жад_көлемі(): бүтін` | The memory in MB (1 MB = 1 048 576 bytes); `-1` when unknown |
| `бос_орын(жол): бүтін` | Free space for the user on the disk that holds `жол` (a file or folder that must exist, else the error `"жол" жоқ`), in MB; `-1` when unknown |
| `аргументтер(): тізім<мәтін>` | The program's arguments: `kzrunb run main.kza а б`, `./main а б` |
| `орта_айнымалысы(атау): мәтін` | An environment variable, `""` when it is not set |
| `жүйеде_аш(адрес_не_жол)` | Opens an `http(s)://` address in the browser, or a file or folder with its program (`open`, `ShellExecuteW`, `xdg-open`, without a shell). Anything else is an error, and so are files that would run rather than open (`.exe`, `.bat`, `.cmd`, `.ps1`, `.js`, `.msi`, `.lnk`, `.app`, `.desktop`, …) |

The computer's and the user's names are personal: a program should not send them anywhere
without the user knowing. `компьютер_аты()` drops mDNS's `.local`. In the playground the
answers are the browser's (names, arguments and variables are empty; the screen is the
page's; processors are `hardwareConcurrency`; memory is Chrome's `deviceMemory`, `-1`
elsewhere; `бос_орын` is `-1`; `жүйеде_аш` opens a new tab). `KZA_SYSTEM=<file>` gives fixed
answers for tests (lines `<функция> = <мән>`); with `KZA_UI_HEADLESS` `жүйеде_аш` opens
nothing and `KZA_UI_TRACE` prints it (`ашу …`); `KZA_OPEN_PROGRAM=<program>` opens with that
program instead. Built programs get their arguments from the command line (on Windows as
UTF-8, any letters); `kzrunb run main.kza а б` gives `["а", "б"]`.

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
