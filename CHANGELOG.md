# Changelog

## 0.10.1 — 2026-12-10

- **`класс`** is the word for a class now: `класс Адам { … }`, `класс Ит: Жануар`. `сынып`, the
  word before, still works and means the same — programs written with it need no change, both
  may be used in one program, and `kzrunb fmt` keeps the word that is written. Messages say
  `класс` (`белгісіз класс 'А'`, `'А' класында 'х' өрісі жоқ`), and so do `түрі(...)` of a
  class (`класс`) and a class printed (`<класс Адам>`); a message about a word in the wrong
  place names it as written. The examples, the tutorial, the libraries and the documents use
  `класс`.

## 0.10.0 — 2026-12-10

Timers, several windows, the camera and the microphone: a KZA application ticks by itself,
opens «Баптаулар» in a window of its own, takes pictures, records sound and video and plays
sound back — on macOS, Windows, Linux and in the playground.

- **Timers and waiting:** `оқиға_күт(мс)` waits for input at most `мс` milliseconds (frames go
  on without input). In `@терезе`, `қ.таймер_қос(мс, функция)` and `қ.секунд_сайын(функция)`
  give a `Таймер` (`тоқтат()`, `қайта_қос()`): an application that nobody touches still
  updates — a clock, «Жүйе туралы».
- **Several windows:** `терезе_аш(ені, биіктігі, атауы, иесі?)` opens another window and gives
  its number; `терезені_таңда(нөмір)` sends drawing and input to it; `таңдалған_терезе()`,
  `белсенді_терезе()`; `терезе_ашық_па(нөмір)`, `терезе_жап(нөмір)`. An owned window stays
  above its owner and closes with it. On macOS (an `NSWindow` each, a child window), Windows
  (an `HWND` each, owned), Linux (a connection each, `WM_TRANSIENT_FOR`) and in the playground
  (a canvas each, panels that can be dragged). Without a window a script's `3 @2 басу` is
  window 2's.
- **`@терезе`:** `Терезе(атауы, ені, биіктігі)` — another window of the application with the API
  of `Қосымша` (`қос`, `көрсет()`, `жап()`, `жасыр()`, `жабылғанда`); one loop serves every
  window; `қ.модаль_көрсет(т)` — a modal window: the others wait, Esc closes it, a message
  (`хабар_көрсет`) blocks the others too. `КамераКөрінісі(камера)` shows a camera live.
- **Pictures:** `терезе_суретін_сақта(жол)` saves the window's picture as PNG — KZA writes PNG
  now, the same bytes interpreted and compiled.
- **The camera:** `камералар()`, `камера_қос(нөмір)`, `камера_тоқтат(камера)`; the camera's
  newest frame is a picture (`сурет_сал("камера:0", …)`); `суретке_түсір(камера, жол)` saves it.
  AVFoundation on macOS, Media Foundation on Windows, V4L2 on Linux, `getUserMedia` in the
  playground. The system asks the user first; a refusal is `камераға рұқсат берілмеді`.
- **Sound:** `микрофон_жазу(жол)` records a WAV file (16-bit, mono, 44 100 Hz),
  `жазуды_тоқтат()`, `жазып_жатыр_ма()`, `дыбыс_деңгейі()` (0–100), `дыбыс_ойнат(жол)`,
  `дыбысты_тоқтат()` — AudioQueue, winmm, ALSA, an `AudioWorklet` in the playground. A program
  that ends while recording still writes its file; a sound plays to its end.
- **Linux without `libasound`:** the static `kzrunb` of the release archives and programs built
  with `--target linux` (musl cannot `dlopen`) record and play sound through `arecord` and
  `aplay` (alsa-utils); neither installed is `дыбыс үшін alsa-utils (arecord, aplay) орнату
  керек`. `KZA_SOUND_COMMANDS=1` takes this way anywhere.
- **Video:** `бейне_жазу(камера, жол)` records the camera, with the microphone's sound, into a
  QuickTime `.mov` (Motion JPEG 4:2:0 + PCM) — KZA's own encoder, the same bytes everywhere;
  QuickTime and VLC open it.
- **`kzrunb build --app`** adds `NSCameraUsageDescription` and `NSMicrophoneUsageDescription` to
  `Info.plist` when the program uses the camera or the microphone.
- **Examples and lessons:** «Камера» (`examples/kamera.kza`: snapshots, video, sound, a
  gallery), «Жазбалар» with a modal «Баптаулар» window, «Жүйе туралы» on a timer; lesson 21
  (several windows) and lesson 22 (the camera and sound) of the tutorial — 22 lessons now.
- **Testing:** `KZA_CAMERA_FAKE` (colour bars, or a PNG) and `KZA_MIC_FAKE=<wav>` stand in for
  the camera and the microphone — tests never turn the real ones on; `KZA_CAMERA_REAL=1` and
  `KZA_MIC_REAL=1` check the real devices by hand. PNG, WAV and MOV are compared byte for byte
  interpreted and compiled, the encoders are fuzzed; real windows are tested on every system
  (`KZA_UI_REAL=1`, also in CI on Windows and under Xvfb).
- **Fixed:** a compiled program printed a float that lies exactly halfway between its two
  shortest forms differently from `kzrunb run` (`1614809532616517.25`: `…517.2` instead of
  `…517.3`, numbers around 10¹⁵ ending in .25 or .75) — now both round it up. Found by a
  longer fuzzing run.
- VS Code extension 0.10.0: highlighting for every new built-in and class, snippets
  `таймер`, `терезе_аш`, `модаль`, `камера`, `дыбыс_жазу`, `бейне`.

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
