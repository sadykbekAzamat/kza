<div align="center">

# KZA Language

**An open-source programming language with Kazakh syntax.**

*Code beyond language barriers.*

[![CI](https://github.com/sadykbekAzamat/kza/actions/workflows/ci.yml/badge.svg)](https://github.com/sadykbekAzamat/kza/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

</div>

```kza
класс Адам {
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

> **Status: early development (v0.10).** The front end (lexer, parser, AST), a static type
> checker and a reference interpreter work today, and `kzrunb build` compiles every program
> the interpreter runs into a native executable. See the [roadmap](#roadmap).

## Try it in the browser

The [**playground**](https://sadykbekazamat.github.io/kza/) runs KZA in a web browser — write
a program and press **Іске қосу** (Ctrl+Enter); nothing to install.

**Learning KZA:** the [tutorial in Kazakh](docs/oqulyq/README.md) (*KZA оқулығы*) has 22 short
lessons, from the first `жаз` to classes, a game, dictionaries, catching errors,
inheritance, programs with windows and buttons, requests to the internet with JSON, a desktop
application, modules, several windows and the camera with sound, each with an example that
opens in the playground. A project of
several files: [`examples/dukan`](examples/dukan).

## Install

**macOS and Linux:**

```bash
curl -fsSL https://raw.githubusercontent.com/sadykbekAzamat/kza/main/install.sh | sh
```

**Windows** (PowerShell):

```powershell
irm https://raw.githubusercontent.com/sadykbekAzamat/kza/main/install.ps1 | iex
```

The scripts download `kzrunb` for your system from the latest
[release](https://github.com/sadykbekAzamat/kza/releases), check its SHA-256, put it in
`~/.kza/bin` and add that to your `PATH`. Set `KZA_VERSION=v0.10.1` for a particular release,
`KZA_INSTALL_DIR` for another directory, `KZA_NO_MODIFY_PATH=1` to leave `PATH` alone. Or
download an archive from the releases page yourself: it holds just `kzrunb` (`kzrunb.exe`).

**Homebrew** (macOS and Linux):

```bash
brew install sadykbekAzamat/kza/kza
```

Homebrew builds `kzrunb` from source and fetches Rust for the build by itself, so the first
install takes a minute or two ([tap](https://github.com/sadykbekAzamat/homebrew-kza)).

**From source**, with [Rust](https://rustup.rs) 1.74 or newer:

```bash
git clone https://github.com/sadykbekAzamat/kza.git
cd kza
cargo install --path .
```

## Quick start

```bash
kzrunb new my-project
cd my-project
kzrunb run                # runs main.kza
kzrunb build main.kza     # makes a native executable: ./main (main.exe on Windows)
```

More programs are in [`examples/`](examples).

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

**macOS applications.** `kzrunb build app.kza --app -o Калькулятор` makes `Калькулятор.app`
(with `Info.plist` and the KZA icon, or yours with `--icon my.png` — a square PNG of 16 to 1024
points): it opens with a double click and shows its icon in the Dock.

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
is about 30–120 KB and needs nothing else to run.

A compiled program prints exactly what `kzrunb run` prints, including error messages, and
runs 5 to 200 times faster: most for function calls and loops, least where the time goes to
sorting, dictionaries and text, which the interpreter also does in Rust (`bench/run.sh`). Every language feature is supported: lists, classes, function
values and closures included. Memory is managed automatically: a garbage collector built into
the program frees strings, lists and objects that are no longer used, so a long-running loop
keeps using the same small amount of memory.

### Windows programs

- **Icon and details.** A Windows program built with Zig (always with `--target windows`; on
  Windows itself whenever Zig is installed) has the KZA icon, and its properties name the
  program. `--icon my.ico` (or `--icon my.png`) sets another icon; the window shows it too.
- **Double-click.** Started from Explorer, a program gets a console window of its own that
  would close the moment it ends. So it waits for Enter first — after an error too — and its
  output stays readable. Started from a terminal, it does not wait.
- **Kazakh input.** `оқы` reads what is typed in the console in any language, whatever the
  console's code page.
- **Needs:** Windows 10 or 11 (Zig builds need only the C library Windows includes).
- **"Windows protected your PC".** A new program from the internet that is not code-signed
  gets this SmartScreen warning: click *More info → Run anyway*. Code signing removes it, but
  needs a paid certificate.

## Windows and graphics

Since 0.7 a program can open a window, draw, and read the mouse and the keyboard — the same in
`kzrunb run`, in an executable for Windows, macOS or Linux, and in the playground. KZA draws
everything itself (shapes, and text in Noto Sans with every Kazakh letter), so a picture is
the same pixel for pixel everywhere, and executables need no libraries.

<p align="center">
  <img src="docs/images/kalkulyator.png" alt="A calculator with buttons, written in KZA" height="240">
  <img src="docs/images/suret.png" alt="A drawing program written in KZA" height="240">
  <img src="docs/images/zhylan.png" alt="The snake game «Жылан» written in KZA" height="240">
</p>

```kza
терезе(400, 300, "Сәлем, терезе!");
айнымалы х = 0.0;
әзірге терезе_ашық_па() {
    фон("ақ");
    шеңбер(х, 150, 30, "қызыл");
    мәтін_сал("Сәлем!", 20, 20, 24, "қара", ақиқат);
    х = х + 3;
    егер х > 430 {
        х = -30;
    }
    кадр();
}
```

Buttons, text fields, check boxes, sliders and lists come from the built-in library
`@терезе` (written in KZA itself); an anonymous function says what a click does:

```kza
жүкте "@терезе";

айнымалы саны = 0;
тұрақты жазу = жаңа Жазу("Басылды: 0");
тұрақты батырма = жаңа Батырма("Бас!", функция() {
    саны += 1;
    жазу.мәтіні = "Басылды: " + мәтінге(саны);
});
тұрақты қосымша = жаңа Қосымша("Санауыш", 300, 160);
қосымша.қос(жазу);
қосымша.қос(батырма);
қосымша.іске_қос();
жаз(жазу.мәтіні);
```

- Programs: [`kalkulyator.kza`](examples/kalkulyator.kza) (the calculator above),
  [`suret.kza`](examples/suret.kza) (drawing with the mouse), [`zhylan.kza`](examples/zhylan.kza)
  (the snake game); lessons 15–17 of the [tutorial](docs/oqulyq/README.md).
- Windows on macOS (Cocoa), Windows (Win32; a program that draws has no console window) and
  Linux (X11, also through XWayland). `KZA_UI_HEADLESS=<script>` runs a program with an
  invisible window and scripted input, for tests.
- Reference: [drawing and windows](docs/SPEC.md#drawing-and-windows-07); how it works:
  [`docs/UI.md`](docs/UI.md).

## Desktop applications

Since 0.8 a KZA program is a real desktop application: its own icon and title bar, menus,
dialogs, files of its own, pictures.

<p align="center">
  <img src="docs/images/zhazbalar.png" alt="The notes application «Жазбалар» written in KZA" height="300">
</p>

- **Widgets** (`@терезе`): also radio buttons, a multi-line text area (selection, scrolling),
  a drop-down list, tabs, a progress bar, scroll areas and scroll bars, menus (a menu bar and
  right-click menus), tooltips, PNG pictures; messages and questions over the application:
  `қ.хабар_көрсет(...)`, `егер қ.сұрақ_қой("Жою", "Жойылсын ба?") { … }`.
- **The window:** `қ.өз_тақырыбы()` — a title bar of the application's own, with its buttons
  next to minimize, maximize and close (on macOS the traffic lights stay); `терезе_атауы`,
  `терезе_кішірейт`, `терезе_үлкейт`, `терезе_сүйре`, a dark frame with a dark theme.
- **Files:** `деректер_бумасы("Атауы")` — the application's own data folder; folders and files
  (`бума_жаса`, `бума_тізімі`, `файл_жой`, `файл_атын_өзгерт`, `файл_өлшемі`, …); settings
  kept between runs with `жүкте "@баптаулар";`; the system's «Open», «Save» and folder
  dialogs. In the playground the data folder lives in the browser and «Save» downloads.
- **Pictures and icons:** `сурет_сал("сурет.png", х, у)` draws a PNG (KZA decodes it itself);
  `kzrunb build app.kza --icon icon.png` gives an executable its icon, `--app` makes a macOS
  `.app`.

The notes application above is [`zhazbalar.kza`](examples/zhazbalar.kza) (0.10: its
«Баптаулар» opens in a modal window); a form with every widget is
[`forma.kza`](examples/forma.kza); lesson 19 of the [tutorial](docs/oqulyq/README.md) builds a
small one, lesson 21 opens a palette and a modal window
([`21-terezeler.kza`](docs/oqulyq/examples/21-terezeler.kza)).

## Networking and JSON

Also since 0.8: HTTP and HTTPS requests (through the system's `curl`, which macOS, Windows 10/11
and Linux have) and JSON, in the playground too.

```kza
жүкте "@желі";

байқа {
    тұрақты бағам = json_ал("https://open.er-api.com/v6/latest/USD");
    жаз("1 доллар =", бағам.ал("rates").ал("KZT").саны(), "теңге");
} ұста (қате) {
    жаз("Интернеттен алу мүмкін болмады:", қате);
}
```

`json_ал`, `ал`, `жібер`, `json_жібер` wait for the answer; `фонда_ал(...)` makes a request in
the background, so a window stays responsive. `жүкте "@json";` reads and writes JSON on its
own. Examples: [`valyuta.kza`](examples/valyuta.kza), [`aiyrbastau.kza`](examples/aiyrbastau.kza);
the reference is [`docs/NET.md`](docs/NET.md).

## New in 0.10: timers, several windows, the camera and sound

**Timers.** An application updates by itself: `қ.секунд_сайын(функция)` and
`қ.таймер_қос(мс, функция)` in `@терезе`, `оқиға_күт(мс)` below it (wait for input at most `мс`).

**Several windows.** `Терезе` is another window of an application — a palette, «Баптаулар»;
`қ.модаль_көрсет(т)` opens it modally (the others wait until it closes). Below `@терезе`,
`терезе_аш(...)` gives a window's number and `терезені_таңда(нөмір)` sends drawing to it.

```kza
жүкте "@терезе";

тұрақты сәлем = жаңа Жазу("Сәлем!");
тұрақты қосымша = жаңа Қосымша("Сәлемдесу", 360, 200);
тұрақты баптаулар = жаңа Терезе("Баптаулар", 300, 160);
тұрақты өріс = жаңа Өріс("Сәлемдесу мәтіні");
баптаулар.қос(өріс).қос(жаңа Батырма("Сақтау", функция() {
    сәлем.мәтіні = өріс.мәтіні;
    баптаулар.жап();
}));
қосымша.қос(сәлем).қос(жаңа Батырма("Баптаулар...", функция() {
    қосымша.модаль_көрсет(баптаулар);
}));
қосымша.іске_қос();
```

**The camera, the microphone, sound and video** — on macOS, Windows, Linux and in the browser;
the system asks the user first:

```kza
жүкте "@терезе";

тұрақты камера = камера_қос();                  // "камера:0" — a picture for сурет_сал
тұрақты қосымша = жаңа Қосымша("Камера", 480, 420);
қосымша.қос(жаңа КамераКөрінісі(камера));
қосымша.қос(жаңа Батырма("Суретке түсіру", функция() {
    суретке_түсір(камера, "сурет.png");
}));
қосымша.қос(жаңа Батырма("Бейне жазу", функция() {
    егер жазып_жатыр_ма() { жазуды_тоқтат(); } әйтпесе { бейне_жазу(камера, "бейне.mov"); }
}));
қосымша.іске_қос();
```

`микрофон_жазу("дауыс.wav")` records sound, `дыбыс_ойнат(жол)` plays it,
`терезе_суретін_сақта(жол)` saves a window's picture. Video is QuickTime `.mov` (Motion JPEG and
PCM) written by KZA itself. Tests use stand-ins — `KZA_CAMERA_FAKE`, `KZA_MIC_FAKE` — and never
turn on a real camera. The full example is [`kamera.kza`](examples/kamera.kza); lessons 21–22
of the [tutorial](docs/oqulyq/README.md); the design is [`docs/MEDIA.md`](docs/MEDIA.md).

## New in 0.9: the clipboard, modules, the system

**The clipboard.** `буферге_жаз(мәтін)` and `буферден_оқы()` use the system's clipboard on
macOS, Windows and Linux (X11) and in the playground. The text fields of `@терезе` have
selection, ⌘C / ⌘X / ⌘V (Ctrl on Windows and Linux), undo and a right-click menu.

**Modules with names of their own.** A file loaded `ретінде` (as) a name keeps its names to
itself: two files may both have a `есепте`, and a file's `жеке` top-level names stay inside it.

```kza
жүкте "tauar.kza" ретінде тауар;
жүкте "chek.kza" ретінде чек;

тұрақты себет = [жаңа тауар.Тауар("Нан", 250, 2), жаңа тауар.Тауар("Сүт", 480, 1)];
жаз("Төлем:", чек.шығар(себет));
```

A project of several files: [`examples/dukan`](examples/dukan); lesson 20 of the
[tutorial](docs/oqulyq/20-modulder.md).

**The system.** A program learns where it runs:

```kza
жаз("Батарея:", батарея_деңгейі(), "%, қуатта:", қуатқа_қосулы_ма());
жаз(жүйе_нұсқасы(), жүйе_тілі(), желі_бар_ма());
жаз(экран_ені(), "×", экран_биіктігі(), процессор_саны(), "ядро", жад_көлемі(), "МБ");
жаз("Бос орын:", бос_орын("."), "МБ");
жаз(аргументтер(), орта_айнымалысы("HOME"));
жүйеде_аш("https://kza.kz");
```

Also `компьютер_аты()`, `пайдаланушы_аты()`; `@желі`'s `қолжетімді_ма(адрес, күту_мс)` asks
whether a server answers (`желі_бар_ма()` asks none), and `желі_сұрау` takes `HEAD`.
`kzrunb run main.kza а б` passes `["а", "б"]` to the program. The window above, updated every
second, is [`zhuie.kza`](examples/zhuie.kza); the reference is
[the system](docs/SPEC.md#the-system-09).

## Editor support

**VS Code:** the [KZA Language](https://marketplace.visualstudio.com/items?itemName=kz-beta.kza-language)
extension ([`editors/vscode`](editors/vscode)) highlights `.kza` files, has snippets and a ▷
button (or F5) that runs the program; with `kzrunb` installed it also shows errors while you type (with "did you mean"
hints), completes names, goes to definitions, explains keywords on hover and formats the
file. To install from source:

```bash
cd editors/vscode
npx @vscode/vsce package
code --install-extension kza-language-0.10.2.vsix
```

**Other editors:** `kzrunb lsp` is a language server (Language Server Protocol over
standard input and output); point your editor's LSP client at it for `.kza` files.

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
| `kzrunb repl` (or `kzrunb` alone in a terminal) | Type KZA a line at a time; values are shown |
| `kzrunb fmt file.kza`    | Put a program in the standard layout (`--check` only checks) |
| `kzrunb lsp`             | Language server for editors                           |
| `kzrunb licenses`        | The licences of KZA and of its font (Noto Sans, SIL Open Font License) |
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
| `айнымалы`    | let / var   | `класс`      | class       |
| `тұрақты`     | const       | `конструктор`| constructor |
| `функция`     | function (also as a value: `функция(х: бүтін) { … }`) | `бұл` | this |
| `қайтар`      | return      | `жаңа`       | new         |
| `егер`        | if          | `ақиқат`     | true        |
| `әйтпесе`     | else        | `жалған`     | false       |
| `әзірге`      | while       | `бос`        | null / void |
| `үшін`        | for         | `және`       | and         |
| `ішінде`      | in          | `немесе`     | or          |
| `тоқта`       | break       | `емес`       | not         |
| `жалғастыр`   | continue    | `байқа`      | try         |
| `ұста`        | catch       | `лақтыр`     | throw       |
| `жүкте`       | load a file (`жүкте "көмекші.kza";`; `… ретінде м;` as a module, 0.9) | `интерфейс` | interface |
| `негіз`       | base (parent class) | `жеке` / `ортақ` | private / static (before a class member) |

Before 0.10.1 a class was `сынып`; that word still works and means the same as `класс`.

### Types

| KZA          | Meaning                 |
|--------------|-------------------------|
| `бүтін`      | 64-bit integer          |
| `бөлшек`     | 64-bit floating point   |
| `мәтін`      | string                  |
| `логикалық`  | boolean                 |
| `тізім<T>`   | list of `T`, e.g. `тізім<мәтін>` |
| `сөздік<K, V>` | dictionary, e.g. `сөздік<мәтін, бүтін>` = `{"алма": 3}` |
| `функция(T): R` | function, e.g. `функция(бүтін, бүтін): бүтін` |
| `бос`        | no value                |
| `Адам`       | any class name          |

### Built-in functions

`жаз` (print) · `оқы` (read a line) · `ұзындық` (length) · `мәтінге` (to string) ·
`бүтінге` (to integer) · `бөлшекке` (to float) · `түрі` (type of a value) ·
`бүтін_бе` / `бөлшек_пе` (is it a number?)

Numbers: `түбір` (square root) · `дәреже` (power) · `модуль` (absolute value) · `ең_кіші` /
`ең_үлкен` (min / max) · `дөңгелекте` (round) · `кездейсоқ(а, б)` (random integer).
Time and files: `уақыт` · `күт` (sleep) · `файл_оқы` · `файл_жаз` · `файл_қос` (append) ·
`файл_бар_ма` (exists).
Drawing and windows: `терезе` (open a window) · `кадр` / `оқиға_күт` (show a frame, read the
input) · `фон` · `тіктөртбұрыш` · `жиек` · `шеңбер` · `сызық` · `мәтін_сал` · `түс` ·
`тінтуір_х` / `тінтуір_у` · `тінтуір_басылды` · `перне_басылды` · `енгізілген_мәтін` ·
`сурет_сал` (a PNG) · `қию` (clipping) · `терезе_атауы` · … — and the widget library
`жүкте "@терезе";`.
Folders and dialogs: `деректер_бумасы` (the application's data folder) · `бума_жаса` ·
`бума_тізімі` · `файл_жой` · `файл_атын_өзгерт` · `жол_біріктір` · `файл_ашу_терезесі` /
`файл_сақтау_терезесі` (the system's «Open» / «Save»).
Networking: `желі_сұрау` (an HTTP request) · `желі_бастау` (in the background) — and the
libraries `@желі`, `@json`, `@баптаулар` (settings).
The clipboard: `буферге_жаз` · `буферден_оқы`.
Several windows (0.10): `терезе_аш` · `терезені_таңда` · `таңдалған_терезе` · `белсенді_терезе` ·
`терезе_суретін_сақта` (a window's picture as PNG); `оқиға_күт(мс)` waits at most `мс`.
The camera and sound (0.10): `камералар` · `камера_қос` · `камера_тоқтат` · `суретке_түсір` ·
`микрофон_жазу` · `бейне_жазу` · `жазуды_тоқтат` · `жазып_жатыр_ма` · `дыбыс_деңгейі` ·
`дыбыс_ойнат` · `дыбысты_тоқтат`.
The system (0.9): `батарея_деңгейі` · `қуатқа_қосулы_ма` · `желі_бар_ма` · `жүйе_нұсқасы` ·
`жүйе_тілі` · `компьютер_аты` · `пайдаланушы_аты` · `экран_ені` / `экран_биіктігі` ·
`процессор_саны` · `жад_көлемі` · `бос_орын` · `аргументтер` · `орта_айнымалысы` ·
`жүйеде_аш` (open an address or a file).

String methods: `бөл` (split) · `ауыстыр` (replace) · `бар_ма` (contains) · `басталады` /
`аяқталады` (starts / ends with) · `орны` (index of) · `кесінді` (substring) · `тазала`
(trim) · `бас_әріп` / `кіші_әріп` (upper / lower case). List methods: `қосу` · `кірістір`
(insert) · `жой` (remove) · `бар_ма` · `орны` · `кесінді` · `кері` (reverse) · `сұрыпта`
(sort) · `біріктір` (join). Details are in the [language reference](docs/SPEC.md#7-built-in-functions-and-methods).

```kza
тұрақты сөздер = "алма бал әже алма".бөл();
сөздер.сұрыпта();
жаз(сөздер.біріктір(", "), кездейсоқ(1, 6), түбір(2));
```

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
| [`src/ui/`](src/ui), [`runtime/kza_ui.c`](runtime/kza_ui.c) | Drawing, the font and windows (interpreter, executables) |
| [`lib/tereze.kza`](lib/tereze.kza)         | The widget library `@терезе`, in KZA       |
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
- [x] Inheritance and polymorphism (`класс Ит: Жануар`, `негіз`)
- [x] Encapsulation (`жеке` members)
- [x] Interfaces (`интерфейс`), static methods (`ортақ`)
- [x] Typed lists (`тізім<бүтін>`) and function types (`функция(бүтін): бүтін`)
- [ ] User-defined generic classes and functions

**Phase 3 — Native compiler (KZA → C → native executable)**
- [x] Typed intermediate representation (KIR)
- [x] C code generation and `kzrunb build`: the whole language, closures included
- [x] Memory management (garbage collection)
- [x] Building for another OS (`--target windows`) without installing a C compiler
- [x] Errors that can be caught: `байқа` / `ұста` / `лақтыр`

**Phase 4 — Developer experience**
- [x] `kzrunb` CLI: `run`, `check`, `new`
- [x] VS Code extension: syntax highlighting and snippets
- [ ] VS Code extension on the Marketplace and Open VSX
- [x] Language server (`kzrunb lsp`): errors while typing, completion, definitions, hover
- [x] `kzrunb fmt`, a REPL, "did you mean" hints in errors
- [ ] Debugger support

**Phase 5 — Ecosystem**
- [x] Standard library, first part: math, random numbers, time, files, string and list methods
- [x] Dictionaries `сөздік<K, V>` and programs of several files (`жүкте`)
- [x] Modules with names of their own (`жүкте "f.kza" ретінде м;`, `м.функция()`) (0.9)
- [x] The system: battery, network, version, language, screen, processors, memory, disk,
  arguments, environment variables, opening addresses and files (0.9)
- [x] Standard library: networking (HTTP, HTTPS, JSON, requests in the background), folders and
  dialogs (0.8)
- [ ] Package manager and registry
- [x] Tutorial in Kazakh and an online playground (WebAssembly)
- [ ] Documentation website
- [x] Prebuilt `kzrunb` for Windows, Linux and macOS; one-line install scripts
- [x] Homebrew tap: `brew install sadykbekAzamat/kza/kza`
- [ ] Installers: `brew install kza` (official Homebrew), winget, `.deb`, `.rpm`

**Phase 6 — Graphics and applications**
- [x] Windows, drawing, the mouse and the keyboard on macOS, Windows, Linux and in the playground (0.7)
- [x] Text in Kazakh with a built-in font; the same picture interpreted and compiled
- [x] Widget library `@терезе`: buttons, text fields, check boxes, sliders, lists, layout
- [x] Anonymous functions `функция(...) { ... }`
- [x] Images, more widgets (menus, tabs, text areas, scroll areas, dialogs, tooltips) (0.8)
- [x] A full desktop application in KZA: its own icon and title bar, files, «Open» / «Save»
  ([`zhazbalar.kza`](examples/zhazbalar.kza), 0.8)
- [x] The clipboard; selection, copy, paste and undo in text fields (0.9)
- [x] Timers in applications; several windows and modal windows (0.10)
- [x] The camera, the microphone, sound and video (0.10)

The long-term vision (in Russian) is in [`start.md`](start.md).

## Contributing

Contributions are welcome: bug reports, ideas about syntax and keywords, documentation,
examples and code. Start with [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE) © KZ Beta
