# Changelog

## 0.6.1 — 2026-12-08

The first release with prebuilt `kzrunb` for Windows, Linux and macOS, and the first with
CI passing on all three.

- `сұрыпта` puts every `NaN` last, whatever its sign, and `-0.0` before `0.0`: the same order
  in `kzrunb run` and in executables on every processor. On x86_64 the interpreter used to
  put `NaN` first, because `0.0 / 0` is a negative `NaN` there.
- Windows executables: `уақыт()` reads the precise clock (it moved in steps of about 15.6 ms),
  and `күт(мс)` waits until that clock has moved on by `мс`.
- The repository checks out with LF line endings on every system, Windows too.
- Homebrew: `brew install sadykbekAzamat/kza/kza`.
- Issue templates: a bug, an idea, a better Kazakh word.

## 0.6.0 — 2026-12-08

Tagged without prebuilt binaries.

- Language server `kzrunb lsp`: errors while typing, completion, go to definition, hover and
  formatting; the VS Code extension uses it.
- `kzrunb fmt`, a REPL (`kzrunb repl`), and "did you mean" hints in errors.
- Earlier in 0.3–0.5: the standard library, dictionaries, catching errors, programs of
  several files, inheritance, interfaces, private and static members, the playground and
  the tutorial in Kazakh. See the [roadmap](README.md#roadmap).
