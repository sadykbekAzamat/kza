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
| `src/interpreter.rs`   | Reference interpreter                     |
| `src/value.rs`         | Runtime values and scopes                 |
| `src/error.rs`         | Diagnostics                               |
| `src/main.rs`          | The `kzrunb` CLI                          |
| `tests/language.rs`    | End-to-end tests                          |
| `tests/ir.rs`          | KIR snapshots (`kzrunb ir file.kza` prints KIR) |
| `examples/`            | Example programs (all are run by CI)      |
| `docs/SPEC.md`         | Language reference                        |
| `editors/vscode/`      | VS Code extension (TextMate grammar, snippets) |

A language feature needs both `src/checker.rs` (rules checked before running) and
`src/interpreter.rs` (behaviour while running); their rules must agree.

If you add a keyword or a built-in function, also add it to
`editors/vscode/syntaxes/kza.tmLanguage.json` so that it is highlighted.

## License

By contributing, you agree that your contributions are licensed under the [MIT License](LICENSE).
