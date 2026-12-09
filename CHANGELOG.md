# Changelog

## 0.9.0 — 2026-12-09

The clipboard, modules and the system: a KZA program can copy and paste, be split into
modules with names of their own, and learn about the computer it runs on.

- **The clipboard:** `буферге_жаз(мәтін)` and `буферден_оқы()` use the system's clipboard —
  macOS (`NSPasteboard`), Windows, Linux (X11: the `CLIPBOARD` selection on a connection of
  its own, long texts read in pieces) — and the browser's in the playground. Line ends are
  `\n` everywhere. Without a window (`KZA_UI_HEADLESS`) the clipboard is the program's own,
  so tests never touch the user's.
- **Text fields in `@терезе`:** `Өріс` and `МәтінАлаңы` select with the mouse and Shift, copy,
  cut and paste with ⌘C / ⌘X / ⌘V (Ctrl on Windows and Linux), select all, undo (⌘Z) and have a
  right-click menu. The key `"пәрмен"` / `"cmd"` is ⌘ on macOS and Ctrl elsewhere. «Жазбалар»
  gets all this without a change of its own.
- **Modules:** `жүкте "есеп.kza" ретінде есеп;` loads a file as a module: its names are
  `есеп.қос`, `жаңа есеп.Санауыш()`, `есеп.Санауыш` as a type, so two files may use the same
  names. A module sees only its own names and the built-ins; `жеке` before a top-level
  declaration keeps it inside the file. A module loaded twice is one module, run once. Errors
  name the module and suggest the right member. The language server completes after `есеп.`,
  goes to definitions and shows hovers inside modules.
- **The system:** `батарея_деңгейі()`, `қуатқа_қосулы_ма()`, `желі_бар_ма()`, `жүйе_нұсқасы()`,
  `жүйе_тілі()`, `компьютер_аты()`, `пайдаланушы_аты()`, `экран_ені()`, `экран_биіктігі()`
  (points, as windows count them), `процессор_саны()`, `жад_көлемі()` and `бос_орын(жол)` (MB)
  — on macOS, Windows and Linux, and in the playground what the browser knows. Each call asks
  the system again.
- **Arguments, variables, opening:** `аргументтер()` (`kzrunb run main.kza а б`, `./main а б`;
  on Windows any letters), `орта_айнымалысы(атау)`, `жүйеде_аш(адрес_не_жол)` — an `http(s)://`
  address in the browser, a file or folder with its program, never a program itself (`.exe`,
  `.bat`, `.app`, … are refused).
- **Networking:** `желі_сұрау` takes `HEAD` (no body either way); `@желі`'s
  `қолжетімді_ма(адрес, күту_мс)` says whether a server answers.
- **Examples and lessons:** «Жүйе туралы» (`examples/zhuie.kza`, a window updated every
  second), the shop project of several files (`examples/dukan`); lesson 20 (modules), the
  clipboard in lesson 16, the system in lesson 18 of the tutorial.
- **Testing:** `KZA_SYSTEM=<file>` gives fixed answers for the system functions, the same
  interpreted and compiled; `KZA_OPEN_PROGRAM` replaces the opener; the stand-in X server
  serves selections and screen sizes; a property test runs random programs as modules; the
  clipboard is tested on a named pasteboard of its own on macOS.
- VS Code extension 0.9.0: modules (`ретінде`, `жаңа есеп.Санауыш`), highlighting for every new
  built-in, snippets `модуль`, `буфер`, `қолжетімді`, `аргументтер`, `жүйе_туралы`.

## 0.8.0 — 2026-12-09

Networking and desktop applications: a KZA program can talk to web services and be a real
desktop application — its own icon and title bar, menus, dialogs, files, pictures.

- **Networking:** `желі_сұрау(әдіс, адрес, тақырыптар, дене, күту_мс?)` makes an HTTP or HTTPS
  request through the system's `curl` (part of macOS, Windows 10/11 and Linux); `желі_бастау`,
  `желі_дайын_ба`, `желі_нәтиже` make it in the background; `адрес_кодта` encodes a URL part.
  Clear errors in Kazakh (no curl, no server, a time-out). In the playground requests go
  through the browser.
- **JSON and `@желі`:** `жүкте "@json";` reads and writes JSON (errors say the line and
  column); `жүкте "@желі";` gives `json_ал`, `ал`, `жібер`, `json_жібер`, `Жауап`, and requests
  in the background with handlers (`фонда_ал(...).орындалғанда(...)`) that keep a window
  responsive. `@кадр` calls registered functions every frame.
- **Pictures:** `сурет_сал(жол, х, у, ені?, биіктігі?)`, `сурет_ені`, `сурет_биіктігі`: every kind
  of PNG, decoded by KZA itself (no libraries), scaled smoothly, the same pixel for pixel
  interpreted and compiled; the widget `Сурет`.
- **Icons:** the window shows the program's icon (Windows, macOS Dock, Linux `_NET_WM_ICON`);
  `kzrunb build --icon` takes a PNG too; `--app` makes a macOS `.app` with its `.icns`.
- **Clipping and scrolling:** `қию` / `қиюды_тоқтат`; widgets `АйналмаАймақ` (a scroll area)
  and `АйналдыруЖолағы` (a scroll bar); `ТаңдауТізімі` gets a scroll bar; keys Home, End,
  Page Up, Page Down.
- **New widgets in `@терезе`:** `Ауыстырғыш` (radio buttons), `МәтінАлаңы` (several lines:
  selection, scrolling), `ТүсетінТізім` (drop-down), `Қойындылар` (tabs), `Үдеріс` (progress),
  `Мәзір` and `МәзірЖолағы` (menus, right-click menus), tooltips (`кеңесі`), messages and
  questions over the application (`хабар_көрсет`, `сұрақ_қой`, `диалог_көрсет`);
  `тінтуір_оң_басылды()` for the right button.
- **The window:** `терезе_атауы`, `терезе_кішірейт`, `терезе_үлкейт`, `терезе_сүйре`,
  `терезе_қараңғы` (a dark frame; `@терезе` follows its theme), `терезе_жақтаусыз()` with the
  widget `ТерезеТақырыбы` (`қ.өз_тақырыбы()`): a title bar of the application's own, buttons
  next to minimize / maximize / close; `жүйе()` says the system.
- **Files and folders:** `деректер_бумасы` (the application's own data folder), `бума_жаса`,
  `бума_тізімі`, `бума_ма`, `файл_жой`, `файл_атын_өзгерт`, `файл_өлшемі`, `жол_біріктір`,
  `бағдарлама_бумасы`; file errors now say why (`"а.txt" жоқ`, `— рұқсат жоқ`, `— оның бумасы
  жоқ`); `жүкте "@баптаулар";` keeps settings between runs. In the playground the data folder
  is kept by the browser.
- **Dialogs:** `файл_ашу_терезесі`, `файл_сақтау_терезесі`, `бума_таңдау_терезесі` — the
  system's (macOS panels, Windows common dialogs, zenity / kdialog on Linux); in the
  playground the page's own, and «Save» downloads.
- **Examples and lessons:** «Жазбалар» (notes, with its own icon), a form with every widget,
  currency rates and a converter from the internet; lessons 18 (networking) and 19 (a desktop
  application) of the tutorial.
- **Fixes:** on macOS a click after dragging the window by its title bar was lost; a minimized
  macOS window counted as closed; `kzrunb fmt` indents chains of calls (`.қос(...)` lines).
- **Testing:** a local HTTP server for the network tests (never the internet), a stand-in X
  server for window requests, `KZA_DIALOG_ANSWERS` for dialogs, `KZA_DATA_HOME` for data
  folders; fuzzing of JSON, PNG decoding and drawing with clipping and pictures; sanitizers.
- VS Code extension 0.8.0: highlighting for every new built-in, new snippets.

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
