<div align="center">

# KZA Language

**An open-source programming language with Kazakh syntax.**

*Code beyond language barriers.*

[![CI](https://github.com/sadykbekAzamat/kza/actions/workflows/ci.yml/badge.svg)](https://github.com/sadykbekAzamat/kza/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

</div>

```kza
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

адам.сәлемБер();   // Сәлем, Қазақстан
```

KZA is a statically typed, object-oriented language whose keywords, built-in functions and
error messages are in Kazakh. The goal is a language that compiles to native executables
(through C, built with Clang/LLVM or GCC), and an ecosystem around it: the `kzrunb` CLI, a
package manager, editor support and a standard library.

> **Status: early development (v0.2).** The front end (lexer, parser, AST), a static type
> checker and a reference interpreter work today, and `kzrunb build` compiles every program
> the interpreter runs into a native executable. See the [roadmap](#roadmap).

## Quick start

You need [Rust](https://rustup.rs) 1.74 or newer.

```bash
git clone https://github.com/sadykbekAzamat/kza.git
cd kza
cargo install --path .

kzrunb run examples/adam.kza
```

Create a project:

```bash
kzrunb new my-project
cd my-project
kzrunb run
```

## Native executables

`kzrunb build` compiles a program into an executable that runs without KZA installed:
`hello.exe` on Windows, `hello` on macOS and Linux.

```bash
kzrunb build examples/fibonacci.kza        # creates ./fibonacci (fibonacci.exe on Windows)
./fibonacci
```

It translates the program to C and builds it with the C compiler of your system (Clang, GCC
or MSVC; set `KZA_CC` to choose one). No C compiler? Run `kzrunb setup` once: it downloads
[Zig](https://ziglang.org) (~50 MB, checked by SHA-256) into `~/.kza`, and `kzrunb` uses its
built-in C compiler. `kzrunb build file.kza --emit c` writes the C code without compiling it.

### Building for another system

With Zig installed (`kzrunb setup`), any computer can build for any other — for example, a
Windows `.exe` on a Mac:

```bash
kzrunb setup                                        # once
kzrunb build main.kza --target windows              # main.exe for Windows (x64)
kzrunb build main.kza --target linux                # a static Linux program: runs on any distribution
kzrunb build main.kza --target macos                # macOS on Apple Silicon
```

Targets: `windows-x64`, `windows-arm64`, `linux-x64`, `linux-arm64`, `macos-x64`,
`macos-arm64` (`windows`, `linux` and `macos` are short for the most common ones). A program
is about 30–80 KB and needs nothing else to run.

A compiled program prints exactly what `kzrunb run` prints, including error messages, and
runs about 100 times faster. Every language feature is supported: lists, classes, function
values and closures included. Memory is managed automatically: a garbage collector built into
the program frees strings, lists and objects that are no longer used, so a long-running loop
keeps using the same small amount of memory.

## Editor support

**VS Code:** syntax highlighting, snippets and a file icon for `.kza` files are in
[`editors/vscode`](editors/vscode). To install from source:

```bash
cd editors/vscode
npx @vscode/vsce package
code --install-extension kza-language-0.1.0.vsix
```

## The `kzrunb` CLI

| Command                  | What it does                                          |
|--------------------------|-------------------------------------------------------|
| `kzrunb run [file.kza]`  | Run a program (`main.kza` by default)                 |
| `kzrunb check file.kza`  | Check for errors without running                      |
| `kzrunb new <name>`      | Create a new project                                  |
| `kzrunb build file.kza`  | Compile to a native executable (`-o`, `--target`, `--emit c`) |
| `kzrunb setup`           | Download Zig once, to build without a C compiler and for other systems |
| `kzrunb ast file.kza`    | Print the syntax tree (for compiler development)      |
| `kzrunb ir file.kza`     | Print the typed intermediate representation (KIR)     |
| `kzrunb --version`       | Show the version                                      |

## A tour of the language

```kza
// Variables are typed. The type can be written or inferred.
айнымалы жас: бүтін = 18;
айнымалы есім = "Айгүл";          // inferred as мәтін
тұрақты ПИ = 3.14159;             // constants cannot be reassigned

// Functions declare parameter and return types.
функция аудан(r: бөлшек): бөлшек {
    қайтар ПИ * r * r;
}

// Conditions
егер жас >= 18 {
    жаз(есім, "кәмелетке толған");
} әйтпесе {
    жаз(есім, "әлі жас");
}

// Loops
үшін i ішінде 0..5 {
    жаз(i);
}

айнымалы сандар = [3, 1, 2];        // тізім<бүтін>
сандар.қосу(4);
үшін сан ішінде сандар {
    егер сан == 2 { жалғастыр; }
    жаз(сан);
}

// An empty list needs its element type.
айнымалы сөздер: тізім<мәтін> = [];
сөздер.қосу("сәлем");

// Functions are values with types.
функция екі_есе(x: бүтін): бүтін {
    қайтар x * 2;
}
айнымалы ф: функция(бүтін): бүтін = екі_есе;
жаз(ф(21));                       // 42
```

More programs are in [`examples/`](examples). The full reference is in [`docs/SPEC.md`](docs/SPEC.md).

### Keywords

| KZA           | English     | KZA          | English     |
|---------------|-------------|--------------|-------------|
| `айнымалы`    | let / var   | `сынып`      | class       |
| `тұрақты`     | const       | `конструктор`| constructor |
| `функция`     | function    | `бұл`        | this        |
| `қайтар`      | return      | `жаңа`       | new         |
| `егер`        | if          | `ақиқат`     | true        |
| `әйтпесе`     | else        | `жалған`     | false       |
| `әзірге`      | while       | `бос`        | null / void |
| `үшін`        | for         | `және`       | and         |
| `ішінде`      | in          | `немесе`     | or          |
| `тоқта`       | break       | `емес`       | not         |
| `жалғастыр`   | continue    |              |             |

### Types

| KZA          | Meaning                 |
|--------------|-------------------------|
| `бүтін`      | 64-bit integer          |
| `бөлшек`     | 64-bit floating point   |
| `мәтін`      | string                  |
| `логикалық`  | boolean                 |
| `тізім<T>`   | list of `T`, e.g. `тізім<мәтін>` |
| `функция(T): R` | function, e.g. `функция(бүтін, бүтін): бүтін` |
| `бос`        | no value                |
| `Адам`       | any class name          |

### Built-in functions

`жаз` (print) · `оқы` (read a line) · `ұзындық` (length) · `мәтінге` (to string) ·
`бүтінге` (to integer) · `бөлшекке` (to float) · `түрі` (type of a value)

### Errors in Kazakh

Name and type errors are found before the program runs, all at once:

```text
Түр қатесі: 'жас' айнымалысы: бүтін күтілді, бірақ мәтін берілді
 --> main.kza:1:23
  |
1 | айнымалы жас: бүтін = "он сегіз";
  |                       ^
```

## How it works

```text
source.kza → Lexer → Parser → AST → Type checker ─→ Interpreter                 (today)
                                                 └→ KIR → C → native binary  (in progress)
```

| Path                                       | Contents                                   |
|--------------------------------------------|--------------------------------------------|
| [`src/lexer.rs`](src/lexer.rs)             | Source text → tokens (Unicode identifiers) |
| [`src/parser.rs`](src/parser.rs)           | Tokens → AST (recursive descent)           |
| [`src/ast.rs`](src/ast.rs)                 | Syntax tree types                          |
| [`src/checker.rs`](src/checker.rs)         | Static type checker; builds KIR            |
| [`src/ir.rs`](src/ir.rs)                   | Typed intermediate representation (KIR)    |
| [`src/codegen_c.rs`](src/codegen_c.rs)     | KIR → C code generator                     |
| [`src/native.rs`](src/native.rs)           | Finds and runs the C compiler              |
| [`runtime/kza_runtime.c`](runtime/kza_runtime.c) | Runtime built into native programs   |
| [`src/interpreter.rs`](src/interpreter.rs) | Reference interpreter                      |
| [`src/value.rs`](src/value.rs)             | Runtime values and scopes                  |
| [`src/main.rs`](src/main.rs)               | The `kzrunb` CLI                           |
| [`tests/`](tests)                          | End-to-end tests                           |
| [`editors/vscode/`](editors/vscode)        | VS Code extension                          |

The compiler is written in Rust with no external dependencies.

## Roadmap

**Phase 1 — Foundation**
- [x] Lexer, parser, AST
- [x] Variables, constants, functions, recursion, closures
- [x] Conditions and loops (`егер`, `әзірге`, `үшін`)
- [x] Lists and strings
- [x] Static type checker: name and type errors are found before the program runs
- [x] Error messages in Kazakh with source locations
- [ ] Formal language specification

**Phase 2 — Object-oriented programming**
- [x] Classes, fields, methods, constructors
- [ ] Inheritance and polymorphism
- [ ] Encapsulation (private members)
- [ ] Interfaces, static methods
- [x] Typed lists (`тізім<бүтін>`) and function types (`функция(бүтін): бүтін`)
- [ ] User-defined generic classes and functions

**Phase 3 — Native compiler (KZA → C → native executable)**
- [x] Typed intermediate representation (KIR)
- [x] C code generation and `kzrunb build`: the whole language, closures included
- [x] Memory management (garbage collection)
- [x] Building for another OS (`--target windows`) without installing a C compiler
- [ ] Exceptions

**Phase 4 — Developer experience**
- [x] `kzrunb` CLI: `run`, `check`, `new`
- [x] VS Code extension: syntax highlighting and snippets
- [ ] VS Code extension on the Marketplace and Open VSX
- [ ] Language server (LSP)
- [ ] Debugger support

**Phase 5 — Ecosystem**
- [ ] Standard library (files, math, time, networking, async)
- [ ] Package manager and registry
- [ ] Documentation website
- [ ] Installers: Homebrew, winget, `.deb`, `.rpm`

The long-term vision (in Russian) is in [`start.md`](start.md).

## Contributing

Contributions are welcome: bug reports, ideas about syntax and keywords, documentation,
examples and code. Start with [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE) © KZ Beta
