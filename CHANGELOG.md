# Changelog

## 0.7.0 — 2026-12-08

Windows and graphics: a KZA program can open a window, draw, and read the mouse and the
keyboard, the same in `kzrunb run`, in executables and in the playground.

- **Drawing and windows:** `терезе`, `кадр`, `оқиға_күт`, `терезе_ашық_па`, `терезе_жап`,
  `терезе_ені`, `терезе_биіктігі`; shapes `фон`, `тіктөртбұрыш`, `жиек`, `шеңбер`, `сызық`;
  text `мәтін_сал`, `мәтін_ені`; colours by name, `"#rrggbb(aa)"` or `түс(r, g, b, a)`; input
  `тінтуір_х`, `тінтуір_у`, `тінтуір_басулы`, `тінтуір_басылды`, `тінтуір_жіберілді`,
  `айналдыру`, `перне_басулы`, `перне_басылды`, `енгізілген_мәтін`. Checked before running,
  like every built-in.
- **Own renderer and font:** shapes and text (Noto Sans Regular and Bold, every Kazakh letter;
  `kzrunb licenses` shows the font's licence) are drawn by KZA itself, pixel for pixel the same
  in the interpreter, in executables and in the browser.
- **Real windows:** macOS (Cocoa), Windows (Win32; a program that draws is built as a window
  program, with no console window behind it) and Linux (X11 spoken directly, also through
  XWayland). HiDPI screens, resizing, typed text in any keyboard layout. Executables link no
  new libraries.
- **Playground:** programs that draw show their window next to the output, with the mouse,
  touch and the keyboard.
- **Anonymous functions:** `функция(х: бүтін): бүтін { қайтар х * 2; }` is a value; it sees the
  variables around it.
- **Built-in libraries:** `жүкте "@терезе";` loads the widget library, written in KZA:
  `Қосымша`, `Баған`, `Қатар`, `Тор`, `Жазу`, `Батырма`, `Өріс`, `Құсбелгі`, `Жүгірткі`,
  `ТаңдауТізімі`; focus with Tab, a light and a dark theme.
- **Testing:** `KZA_UI_HEADLESS=<script>` runs a program with an invisible window and scripted
  input; `KZA_UI_TRACE`, `KZA_UI_DUMP`, `KZA_UI_FRAMES`. `KZA_CFLAGS` passes more flags to
  the C compiler (for example sanitizers).
- **Examples and lessons:** a calculator with buttons, a drawing program, the game «Жылан»;
  lessons 15–17 of the tutorial (windows, input, widgets).
- VS Code extension 0.7.0: highlighting for the new built-ins and anonymous functions, new
  snippets.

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
