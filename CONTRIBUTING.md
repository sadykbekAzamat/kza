# Contributing to KZA

Thank you for helping build KZA! Every kind of contribution helps: reporting bugs, proposing
syntax, improving the Kazakh wording of keywords and error messages, writing examples and docs,
and working on the compiler.

## Getting started

1. Install Rust: <https://rustup.rs>
2. Clone and build:

   ```bash
   git clone https://github.com/sadykbekAzamat/kza.git
   cd kza
   cargo build
   cargo test
   ```

3. Run a program with your local build:

   ```bash
   cargo run -- run examples/adam.kza
   ```

## Before you open a pull request

```bash
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test
```

CI runs the same checks on Linux, macOS and Windows.

- Keep each pull request focused on one change.
- Add a test in `tests/language.rs` for every new feature or bug fix.
- If you change the language itself, update [`docs/SPEC.md`](docs/SPEC.md) and the README.
- Error messages shown to KZA programmers are written in Kazakh. Code, comments and commit
  messages are in English so that anyone can contribute.

## Proposing language changes

Changes to syntax or keywords affect every KZA programmer, so please open an issue to discuss
the idea before writing code. Describe:

- what problem it solves,
- an example of KZA code with the new feature,
- how the keywords read in Kazakh.

## Where things are

| Path                   | Contents                                  |
|------------------------|-------------------------------------------|
| `src/lexer.rs`         | Source text → tokens                      |
| `src/parser.rs`        | Tokens → syntax tree                      |
| `src/ast.rs`           | Syntax tree types                         |
| `src/checker.rs`       | Static type checker; builds KIR           |
| `src/ir.rs`            | Typed intermediate representation (KIR)   |
| `src/codegen_c.rs`     | KIR → C code generator (`kzrunb build`)   |
| `src/native.rs`        | Finds and runs the C compiler or Zig; `kzrunb setup` |
| `src/sha256.rs`        | SHA-256, to verify the downloaded Zig     |
| `runtime/kza_runtime.c`| Runtime built into every native program   |
| `runtime/kza.ico`      | Icon of Windows programs (built in by Zig) |
| `src/lsp.rs`, `src/json.rs` | The language server (`kzrunb lsp`) and its JSON |
| `src/format.rs`        | `kzrunb fmt`: the standard layout         |
| `src/repl.rs`          | `kzrunb repl`                             |
| `src/suggest.rs`       | "Did you mean …?" hints in errors         |
| `playground/`          | The interpreter in WebAssembly and the playground page ([README](playground/README.md)) |
| `docs/oqulyq/`         | The tutorial in Kazakh; each lesson's example is in `examples/` |
| `src/interpreter.rs`   | Reference interpreter                     |
| `src/value.rs`         | Runtime values and scopes                 |
| `src/error.rs`         | Diagnostics                               |
| `src/main.rs`          | The `kzrunb` CLI                          |
| `tests/language.rs`    | End-to-end tests                          |
| `tests/ir.rs`          | KIR snapshots (`kzrunb ir file.kza` prints KIR) |
| `tests/native.rs`      | Native programs must behave exactly like the interpreter |
| `examples/`            | Example programs (all are run by CI)      |
| `docs/SPEC.md`         | Language reference                        |
| `editors/vscode/`      | VS Code extension (TextMate grammar, snippets) |

A language feature needs both `src/checker.rs` (rules checked before running) and
`src/interpreter.rs` (behaviour while running); their rules must agree. The C code generator
must either support it — with a case in `tests/native.rs` — or report it as not supported
yet (`Компиляция шектеуі`).

`tests/native.rs` needs a C compiler (Clang, GCC or MSVC). Without one its tests are skipped
locally; CI sets `KZA_REQUIRE_CC=1` so they always run there. The cross-compilation tests
(`cargo test --test native cross`) need Zig: run `cargo run -- setup` once. CI builds every
example on macOS for Windows and Linux and runs the programs on those systems.

Native programs manage memory with a conservative mark-and-sweep garbage collector
(`runtime/kza_runtime.c`, section "memory"). It finds live values by scanning the stack, the
registers and the program's global variables (`kza_mark_globals`, written by the code
generator), so generated code needs no bookkeeping. Two rules keep it correct: allocate every
program value with `kza_alloc` (or `kza_alloc_text` for text, which never holds pointers),
never with `malloc`; and keep pointers as plain pointers, never hidden in some other form.
`tests/native.rs` runs every program with `KZA_GC_STRESS=1`, which collects before every
allocation and spoils freed memory, so a value freed too early shows up as a test failure.
`KZA_GC_STATS=1` prints how much a program allocated and the largest its heap grew.

If you add a keyword or a built-in function, also add it to
`editors/vscode/syntaxes/kza.tmLanguage.json` and to the lists at the top of
`playground/web/playground.js` so that it is highlighted.

## Fuzzing and benchmarks

`cargo test` also runs `tests/fuzz.rs` with a fixed seed: damaged examples must get errors,
never a panic, and random well-typed programs — and random drawings with odd numbers, sizes
and colours — must behave the same interpreted and compiled (drawings pixel for pixel). For
a longer run: `KZA_FUZZ=300 cargo test --release --test fuzz` (and `KZA_FUZZ_SEED=<n>` for
other programs). `bench/run.sh [kzrunb]` times the programs in `bench/` both ways.

`KZA_CFLAGS` adds flags to the C compiler for programs built for this system, so every test
that builds programs can run under AddressSanitizer and UndefinedBehaviorSanitizer (the
collector's stack scan is already excluded from them):

```bash
KZA_CFLAGS="-O1 -g -fsanitize=address,undefined -fno-sanitize-recover=undefined" \
ASAN_OPTIONS=detect_leaks=0 cargo test --test native --test x11 --test fuzz -- --skip cross
```

Programs that draw are tested without a window (`KZA_UI_HEADLESS`, see `docs/UI.md`);
`tests/x11.rs` drives the X11 window against a stand-in X server, on macOS too;
`KZA_UI_REAL=1 cargo test --test native real_windows` opens real windows for a moment (CI
does it on Linux under Xvfb).

## Releases

1. Set the new `version` in `Cargo.toml` and `playground/Cargo.toml` (run `cargo build` in
   both to update the `Cargo.lock` files), and add the changes to `CHANGELOG.md`.
2. Commit, wait for CI to pass, then tag the commit with the same version and push the tag:
   `git tag v0.10.0 && git push origin v0.10.0`.
3. `.github/workflows/release.yml` builds `kzrunb` for Windows, Linux and macOS (x64 and
   ARM64), checks that the tag matches `Cargo.toml`, and publishes a release with the
   archives and `SHA256SUMS`. `install.sh` and `install.ps1` install from the latest release.
4. Homebrew: in the [tap](https://github.com/sadykbekAzamat/homebrew-kza), run
   `./update.sh 0.10.0`, then commit and push the formula.

Running the workflow by hand (Actions → Release → Run workflow) builds the archives without
publishing anything. The `install` job of CI tests both install scripts on every push.

## License

By contributing, you agree that your contributions are licensed under the [MIT License](LICENSE).
