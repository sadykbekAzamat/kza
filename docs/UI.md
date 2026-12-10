# KZA graphics and UI — design (KZA 0.7)

Status: implemented in 0.7.0, extended for desktop applications in 0.8.0, with the
clipboard in 0.9.0, and with timers, several windows and cameras in 0.10.0 (December 2026);
this document describes how. The Kazakh names may still change before 1.0.

KZA programs today write text to a console. 0.7 lets them open a window, draw, read the mouse
and the keyboard, and build real applications from buttons, labels and text fields: a
calculator, a form, a drawing program, a game. The same program must run, and look the same,
in `kzrunb run`, as a native executable on Windows and macOS, and in the playground.

## Principles

1. **Two levels.**
   - **Drawing** (*сурет*): a window, shapes, text, the mouse, the keyboard and a frame loop.
     These are built-in functions, like `жаз` and `түбір`: the checker, the interpreter and the
     C runtime each implement them.
   - **Widgets** (*басқару элементтері*): buttons, labels, text fields, check boxes, sliders,
     lists, rows, columns and grids. They are written **in KZA**, on top of the drawing level,
     in a library built into `kzrunb`: one implementation for all three ways of running a
     program, and one that students can read.
2. **One picture everywhere.** KZA draws every pixel itself into a framebuffer, with the same
   integer algorithms written twice (Rust for the interpreter and the playground, C for
   executables). The system only shows the buffer and reports input. So a frame is the same
   bytes in `kzrunb run`, in a `.exe` and in the browser, and tests compare hashes of frames.
3. **No dependencies.** `kzrunb` stays a Rust program without crates, and executables need no
   libraries that the system does not have. System libraries are loaded at run time
   (`dlopen`/`GetProcAddress`), so Zig can still cross-compile a Windows `.exe` on a Mac and a
   macOS program on Windows.
4. **Console programs do not change.** The UI runtime and the font are compiled into an
   executable only when the program calls a drawing function.

## Level 1: drawing

### Window and frames

| Function | Meaning |
|---|---|
| `терезе(ені, биіктігі, атауы)` | Opens the window: width and height in points, title. A second call is an error. |
| `терезе_ашық_па(): логикалық` | `ақиқат` until the user closes the window (or `терезе_жап()`). |
| `кадр()` | Shows what was drawn, waits for the next frame (60 per second), reads the input. For animation and games. |
| `оқиға_күт(мс?)` | Shows what was drawn and sleeps until something happens (a click, a key, a resize). For applications: no CPU while idle. 0.10: with `мс`, at most that many milliseconds — a clock or a timer wakes without input (below 0: an error). |
| `терезе_жап()` | Closes the window. |
| `терезе_ені(): бүтін`, `терезе_биіктігі(): бүтін` | The current size in points; the user may resize the window. |
| `терезе_атауы(мәтін)` | A new title (0.8). |
| `терезе_кішірейт()`, `терезе_үлкейт()` | Minimizes the window; maximizes it, or restores a maximized one. |
| `терезе_сүйре()` | Called while the left button is down (on a title bar of the program's own): the system moves the window — on Windows with Aero Snap — and the press ends; the program sees the release in the next frame. |
| `терезе_қараңғы(логикалық)` | The system's part of the window (frame, title bar) dark or light: Windows `DWMWA_USE_IMMERSIVE_DARK_MODE`, macOS `NSAppearance`, X11 `_GTK_THEME_VARIANT`. `@терезе` follows its theme with it. |
| `терезе_жақтаусыз()` | Before `терезе(...)`: a window without the system's title bar; the program draws its own. The system still resizes it by its edges. Windows: `WM_NCCALCSIZE`/`WM_NCHITTEST` (edges, a maximized window on the work area), DWM's shadow and rounded corners; macOS: the content goes under a transparent title bar, the traffic lights stay and the top 28 points still move the window; X11: Motif hints without decorations, `_NET_WM_MOVERESIZE` from the edges. |
| `жүйе(): мәтін` | `"macos"`, `"windows"`, `"linux"`, `"unix"`, or `"веб"` in the playground. |

With `KZA_UI_TRACE` these requests are printed (`терезе атауы …`, `терезе сүйре`, …), so
scripted tests see them; the playground shows only the title. A minimized window is still
open (`терезе_ашық_па()`).

A program draws a frame, then calls `кадр()` or `оқиға_күт()`:

```kza
терезе(400, 300, "Шар");
айнымалы х = 0.0;
әзірге терезе_ашық_па() {
    фон("ақ");
    шеңбер(х, 150, 30, "#e53935");
    х = х + 2;
    егер х > 430 { х = -30.0; }
    кадр();
}
```

A clock that redraws once a second, and at once on input (0.10):

```kza
терезе(300, 120, "Сағат");
әзірге терезе_ашық_па() {
    фон("ақ");
    мәтін_сал(мәтінге(уақыт() / 1000 % 60), 20, 40, 32, "қара");
    оқиға_күт(1000 - уақыт() % 1000);   // until the next second, or input
}
```

`оқиға_күт(мс)` (0.10) waits like `оқиға_күт()` but ends after `мс` milliseconds at the latest:
the hosts give their wait a time-out (`nextEventMatchingMask` with a date on macOS,
`MsgWaitForMultipleObjects` with milliseconds on Windows, `poll` on X11, `Atomics.wait` with
milliseconds in the playground). A test window (`KZA_UI_FRAMES`) still waits the limit, as it
can never hang; without a window (`KZA_UI_HEADLESS`) a frame with nothing in the script
sleeps `мс`, so a program's timers see the time go by. While requests run in the background
it is a `кадр()`, like `оқиға_күт()`.

Drawing happens on the next frame's buffer; nothing is shown until `кадр()`/`оқиға_күт()`.
When the program ends with the window open, the window stays until the user closes it (like
a console program that waits for Enter when double-clicked).

### Shapes and text

Coordinates and sizes are numbers in **points** (`бөлшек`; integers are widened), with
(0, 0) at the top left. On a Retina or high-DPI screen one point is several pixels; KZA scales.

| Function | Draws |
|---|---|
| `фон(түс)` | Fills the whole window. |
| `тіктөртбұрыш(х, у, ені, биіктігі, түс)` | A filled rectangle; with a 6th argument `радиус`, rounded corners. |
| `жиек(х, у, ені, биіктігі, қалыңдық, түс)` | A rectangle's outline; with `радиус`, rounded. |
| `шеңбер(х, у, радиус, түс)` | A filled circle centred at (х, у). |
| `сызық(х1, у1, х2, у2, қалыңдық, түс)` | A line with round ends. |
| `мәтін_сал(мәтін, х, у, өлшем, түс)` | Text, its top left corner at (х, у), `өлшем` points high; a 6th argument `ақиқат` makes it bold. |
| `мәтін_ені(мәтін, өлшем): бөлшек` | The width the text would take (bold: a 3rd argument `ақиқат`). |
| `сурет_сал(жол, х, у, ені?, биіктігі?)` | A PNG picture from a file, its top left corner at (х, у): its own size (a pixel a point), `ені` and `биіктігі`, or one of them with the proportions kept (`-1` for the other). |
| `сурет_ені(жол): бүтін`, `сурет_биіктігі(жол): бүтін` | A picture's size in pixels; no window needed. 0.10: `жол` may be a camera's picture, `"камера:0"` from `камера_қос()` — its newest frame (`docs/MEDIA.md`). |
| `терезе_суретін_сақта(жол)` | 0.10: saves the selected window's picture, as drawn so far, as a PNG file in pixels (8-bit RGB; on a Retina screen twice the points). The same bytes in `kzrunb run`, compiled programs and the playground (there into a data folder). |
| `қию(х, у, ені, биіктігі)` | From now on, draw only inside this rectangle (edges rounded to pixels) — and inside the clip before it: clips nest. |
| `қиюды_тоқтат()` | Back to the clip before the last `қию` (nothing if there is none). Each frame starts without a clip. |

Edges are anti-aliased. Colours (`түс`) are text:
- `"#rrggbb"`, or `"#rrggbbaa"` with transparency;
- a name: `қара`, `ақ`, `сұр`, `қызыл`, `қызғылт сары` (orange), `сары`, `жасыл`, `көгілдір`
  (sky blue), `көк` (blue), `күлгін` (purple), `қызғылт` (pink), `қоңыр` (brown);
- `түс(қызыл, жасыл, көк)` and `түс(қызыл, жасыл, көк, мөлдірлік)`: numbers 0–255 (others
  are clamped) → `"#rrggbb"` / `"#rrggbbaa"`.

An invalid colour is a run-time error.

**Pictures (0.8).** `сурет_сал` reads every kind of PNG — grey, grey with alpha, RGB, RGBA,
a palette; 1–16 bits; interlaced (Adam7); `tRNS` transparency — with a decoder of its own,
in Rust and in C (`src/ui/image.rs`, `runtime/kza_image.c`, an inflate like zlib's `puff`),
so programs link nothing new and a picture is the same pixel for pixel in `kzrunb run` and
an executable. Up to 8192 pixels a side and 16 million pixels; checksums are not checked.
Scaling is bilinear on premultiplied colour, in integers; the edges are rounded to pixels
like a rectangle's. A file is read once (by its path) and kept for the frames after. A file
that cannot be read or is not a PNG is a run-time error: `сурет: 'а.png' файлы оқылмады`,
`сурет: 'а.png' — PNG емес` / `PNG бүлінген` / `сурет тым үлкен (…)`. The playground has no files
yet (26.6).

### Input

Input is read once per frame, by `кадр()`/`оқиға_күт()`; between two of them the answers do
not change.

| Function | Answer |
|---|---|
| `тінтуір_х(): бөлшек`, `тінтуір_у(): бөлшек` | Where the mouse is, in points. |
| `тінтуір_басулы(): логикалық` | The left button is held down. |
| `тінтуір_басылды(): логикалық` | It was pressed during the last frame. |
| `тінтуір_жіберілді(): логикалық` | It was released during the last frame (a click ends here). |
| `тінтуір_оң_басылды(): логикалық` | The right button was pressed during the last frame (0.8: context menus; in the playground too). |
| `айналдыру(): бөлшек` | How far the wheel or the touchpad scrolled during the last frame. |
| `перне_басулы(перне: мәтін): логикалық` | The key is held down. |
| `перне_басылды(перне: мәтін): логикалық` | It was pressed during the last frame. |
| `енгізілген_мәтін(): мәтін` | Text typed during the last frame, in any keyboard layout (Kazakh too). |

Keys are named in Kazakh or English: `"сол"`/`"left"`, `"оң"`/`"right"`, `"жоғары"`/`"up"`,
`"төмен"`/`"down"`, `"бос орын"`/`"space"`, `"енгізу"`/`"enter"`, `"шығу"`/`"escape"`,
`"өшіру"`/`"backspace"`, `"жою"`/`"delete"`, `"басы"`/`"home"`, `"соңы"`/`"end"`,
`"бет жоғары"`/`"pageup"`, `"бет төмен"`/`"pagedown"` (0.8), `"tab"`, `"shift"`, `"ctrl"`, `"пәрмен"`/`"cmd"` (0.9), letters `"a"`–`"z"`
(the key's place on a Latin keyboard) and digits `"0"`–`"9"`. An unknown name is an error.

On a touch screen (the playground on a phone) a finger is the mouse.

### Clipboard (0.9)

| Function | Answer |
|---|---|
| `буферден_оқы(): мәтін` | The text on the system's clipboard; `""` when it holds none (a picture, files, nothing). |
| `буферге_жаз(мәтін: мәтін)` | Puts the text on the clipboard, in place of what was there. |

Text only, with or without a window (a console program can copy too). Lines end in `\n`:
`\r\n` and `\r` read from the clipboard become `\n`, and on Windows `\n` is written as
`\r\n`. A NUL character is left out. When the clipboard cannot be used, the error is in Kazakh
and `байқа` catches it: another program keeps it open (Windows), the system refused the text,
or there is no X server (Linux).

The key **`"пәрмен"`** (also `"cmd"`) is the one shortcuts are made with: ⌘ on macOS, Ctrl on
Windows and Linux. `перне_басулы("пәрмен")` and `перне_басылды("c")` are a copy everywhere;
`"ctrl"` stays the Control key (on macOS too). A key pressed with ⌘ on macOS goes up with ⌘
(macOS keeps its own release). Typed text never comes with Ctrl or ⌘ held — the systems give
none (AltGr, which is Ctrl+Alt on Windows, still types) — so widgets need not check.

How each system does it (`src/clipboard.rs`; the C runtime the same):

| Where | How |
|---|---|
| macOS | `NSPasteboard` through the Objective-C runtime (`generalPasteboard`, `stringForType:` / `clearContents` + `setString:forType:` with `public.utf8-plain-text`), with `dlopen` like the window. `kzrunb run` asks the window's (main) thread; it works from any thread as well. |
| Windows | `OpenClipboard(NULL)` — no owner window, so the system never sends the program a message and a busy program never holds up another one — then `GetClipboardData(CF_UNICODETEXT)` or `EmptyClipboard` + `SetClipboardData` with `GlobalAlloc` memory; another program keeping the clipboard open is waited for up to 200 ms. The C runtime finds the functions with `GetProcAddress`, so console programs link nothing new. |
| Linux (X11) | **Done (27.3).** The `CLIPBOARD` selection over a connection of its own (not the window's) with a hidden `InputOnly` window, served by a thread of its own (`src/ui/x11_clip.rs`; in C a pthread that touches only `malloc`'d memory). Reading: what the program owns comes back at once; otherwise `ConvertSelection` to `UTF8_STRING` (refused: `STRING`, Latin-1), then the property, also in pieces (`INCR`); no answer within a second gives `""`. Writing: `SetSelectionOwner`, then the thread answers other programs' `SelectionRequest` for `TARGETS`, `UTF8_STRING`, `TEXT`, `text/plain;charset=utf-8` and `STRING` (`?` for what Latin-1 lacks) until another program takes the clipboard (`SelectionClear`). A text longer than one request (about 256 KB on most servers) is an error, `мәтін алмасу буфері үшін тым ұзын`: it is never sent in pieces. As with every X11 program without a clipboard manager, the text goes when the program ends. No X server: `алмасу буфері ашылмады: X сервері жоқ (DISPLAY)`. On macOS `KZA_UI_X11=1` uses it too. The connection's basics (`DISPLAY`, the cookie) are shared with windows (`runtime/kza_x11.c`). |
| Playground | **Done (27.5).** The worker cannot reach the clipboard, so the program has its own: `буферге_жаз` keeps the text and the page copies it to the system's clipboard (`kza_host_clipboard` → `navigator.clipboard.writeText`; the browser may refuse, Safari outside a key press). When the user pastes (⌘V on a Mac, Ctrl+V elsewhere, over the window) the page holds the key back until the browser's `paste` event, sends its text as a `буфер` line (`\n`, `\\`, `\#`), then the key — `буферден_оқы()` gives the text in that frame; a browser that fires no `paste` on the canvas gets the key alone. The page sends `cmd` for its command key (⌘ / Ctrl), so `"пәрмен"` works as on the desktop. Text copied in another program reaches a KZA program only by pasting. |

`@терезе` (27.4): ⌘/Ctrl + C, X, V and A in `Өріс` and `МәтінАлаңы` (pasting several lines
into an `Өріс` joins them into one), and a right-click menu: «Қиып алу», «Көшіру», «Қою»,
«Барлығын белгілеу».

### Several windows (0.10)

A program may open more windows than one: a palette next to a drawing, «Баптаулар» over an
application, a second document. The functions of this page keep working on one window — the
**selected** one — so nothing changes for programs with one window.

| Function | Meaning |
|---|---|
| `терезе_аш(ені, биіктігі, атауы, иесі?): бүтін` | Opens another window and gives its number (the first window ever is 1, as with `терезе`; then 2, 3, …; numbers are not reused). `иесі`: the window it belongs to — it stays above it and closes with it |
| `терезені_таңда(нөмір)` | Drawing, input, `терезе_ені`, `терезе_атауы` and the rest go to that window from now on (opening a window does not select it) |
| `таңдалған_терезе(): бүтін` | The selected window (0 before any) |
| `белсенді_терезе(): бүтін` | The window with the keyboard — the last one opened or pressed in; 0 when it is closed |
| `терезе_ашық_па(нөмір?)`, `терезе_жап(нөмір?)` | That window (without a number, or 0: the selected one); no such window is not open, and closing it is an error |

- **Frames are the program's:** `кадр()` and `оқиға_күт(мс?)` show every open window's
  picture and read the input of all; each window has its own «during the last frame» input
  and its own picture.
- **Closing:** the user closes any window; the program sees it with `терезе_ашық_па(н)`.
  Windows owned by a closed window close with it. When window 1 closes the others stay —
  the program decides (a loop `әзірге терезе_ашық_па(1)` usually ends there).
- **Without a window:** a script's `3 @2 басу` is an event for window 2 (without `@`, window
  1). `KZA_UI_TRACE` prints `кадр <n> @<k> <hash>` for each window after the first, and
  `терезе @<k> ашу <атауы>`; `KZA_UI_DUMP` writes `frame-<n>-<k>.ppm`.
- **Errors:** `5 нөмірлі терезе жоқ`; `терезе(...)` a second time says to use `терезе_аш`.
- **Hosts** (30.2–30.7):
  - `ui/host.rs` — requests with a window's number, a picture for each in a frame, events
    tagged with their window;
  - macOS (**done in 30.3**) — an `NSWindow` each, one Dock icon; one pump reads the app's
    queue and gives each event to its window (`[event window]`), each window keeps its own
    modifier keys; an owned window is the owner's child (`addChildWindow:ordered:`: above it,
    moving with it);
  - Windows (**done in 30.4**) — an `HWND` each of one class (registered once), each with its
    own state found by its `HWND` in the window procedure; one pump drains the thread's
    messages for all; an owned window is created with its owner as the parent (`hWndParent`):
    above it, minimized and closed with it;
  - X11 (**done in 30.5**) — a connection each (the server's window ids are global, so an
    owned window names its owner in `WM_TRANSIENT_FOR` across connections); one pump reads
    what has come on each and then `poll`s all their sockets;
  - the playground (**done in 30.7**) — a canvas each: window 1 in its panel above the
    output, the others in panels over the page beside their owner's, dragged by the title;
    a frame sends every open window's picture, input comes back as `@k` lines;
  - the C runtime — an array of windows, the same rules (`session.rs` is the reference).
- **`@терезе` (done in 30.6):** `Терезе(атауы, ені, биіктігі)` — another window of the
  application (see `Терезе` below); one `Қосымша.іске_қос` serves every window;
  `қ.модаль_көрсет(т)` — while a modal window is open the others get no input and it stays
  above its owner.

## Level 2: widgets

A library written in KZA (`lib/tereze.kza`), loaded with `жүкте "@терезе";` (the `@` marks a
library built into `kzrunb` and the playground). It builds on level 1:

| Class | What it is |
|---|---|
| `Қосымша(атауы, ені, биіктігі)` | The application: its window, theme (`.қараңғы()`), focus and main loop (`.іске_қос()`, `.жап()`); `.қос(элемент)` adds to its column. 0.10: `.таймер_қос(мс, функция): Таймер` and `.секунд_сайын(функция): Таймер` call a function every `мс` milliseconds (every second) while nobody touches the window — a clock, a refresh; `т.тоқтат()`, `т.қайта_қос()`. The loop calls the timers that are due before it draws (inside a message too), then waits with `оқиға_күт(мс)` until the next one; a timer is not called again while its function runs (one that shows a message), and late calls do not pile up. |
| `КамераКөрінісі(камера)` | 0.10: a camera's picture (`камера_қос()`'s name) — its newest frame, its proportions kept, in the middle; «Камера жоқ» without a camera, «Камера күтілуде…» before the first frame. While it shows, the application draws every frame (`docs/MEDIA.md`); `.көрінетін_ені`, `.көрінетін_биіктігі` (320 × 240). Example: [`kamera.kza`](../examples/kamera.kza), lesson 22. |
| `Терезе(атауы, ені, биіктігі)` | 0.10: another window of the application — «Баптаулар», «Анықтама», a palette. The API of `Қосымша` for its own content: `.қос(элемент)`, `.мәзір_жолағын_қой(...)`, `.қараңғы()` (without it, the application's theme), `.атауын_өзгерт(...)`, `.хабар_көрсет(...)`, `.сұрақ_қой(...)`, its own focus, tooltips and popups. `.көрсет()` opens it (before `іске_қос` — when the application starts), `.жап()` closes it, `.жасыр()` closes it without calling `.жабылғанда`, `.ашық_па()`; shown again, it is a new window with the same widgets and state. `.жабылғанда = функция() {...}` runs when the user or the program closes it. It belongs to the main window: it stays above it and closes with it. `қ.модаль_көрсет(т)` opens it as a **modal** window and returns when it closes: meanwhile the other windows draw and the timers tick but get no input, and Esc closes it. A message (`хабар_көрсет`) in any window blocks the others the same way. The system draws its title bar (`өз_тақырыбы()` is the main window's only). Examples: «Баптаулар» in [`zhazbalar.kza`](../examples/zhazbalar.kza), lesson 21 of the [tutorial](oqulyq/21-terezeler.md). |
| `Жазу(мәтіні)` | A label: `өлшемі`, `қалың`, `оңға` (right-aligned), `түсі`; lines by `\n`. |
| `Батырма(мәтіні, басқанда)` | A button; `басқанда` is a function called on a click, Enter or Space; `негізгі` colours it. |
| `Өріс(кеңес)` | A one-line text field: typing in any layout, a cursor (click, ←/→, Home/End), Backspace, Delete; `өзгергенде(мәтін)`, `енгізгенде(мәтін)` (Enter), `.орнат(мәтін)`. 0.9: a selection (dragging, Shift, ⌘/Ctrl+A; `.белгіленгені()`), ⌘/Ctrl + C, X, V (several lines are pasted as one, joined by spaces) and Z (undo, the last 100 changes; `.орнат` forgets them), a right-click menu «Қиып алу», «Көшіру», «Қою», «Барлығын белгілеу» (a program can set `.мәзірі` to its own). |
| `Құсбелгі(мәтіні, мәні)` | A check box; `өзгергенде(логикалық)`. |
| `Жүгірткі(ең_кіші, ең_үлкен, мәні)` | A slider (drag, ←/→); `қадам`, `өзгергенде(бөлшек)`. |
| `ТаңдауТізімі(тізім)` | A list to choose from (click, ↑/↓, Page Up/Down, Home/End, the wheel, its scroll bar when the rows do not fit); `таңдалғаны`, `таңдалғанда(бүтін)`, `көрінетін` rows. |
| `АйналмаАймақ(ішкі)` | A scroll area: the element inside (a `Баған`, say) keeps its own size, the area shows part of it (`көрінетін_биіктігі`, 200) with a scroll bar. The wheel, the bar, and — when the area has the focus — ↑/↓, Page Up/Down, Space, Home/End scroll it; `көлденең = ақиқат` scrolls sideways too (Shift + wheel, ←/→, `көрінетін_ені`); Tab to an element inside brings it into view; `жиегі`; its bars are `тік` and `жатық`. |
| `АйналдыруЖолағы(көлденең)` | A scroll bar: `мәні` (0 … `толығы` − `көрінетіні`), drag the thumb, click the track for a page, the wheel (`қадам`); `өзгергенде(бөлшек)`. It does not take the focus. |
| `Ауыстырғыш(мәтіні, тобы)`, `АуыстырғышТобы()` | Radio buttons: one of a group (`тобы.таңдалғаны`, `тобы.таңда(і)`, `тобы.өзгергенде(бүтін)`); a click or Space chooses, ↑/↓ (←/→) choose the neighbour and move the focus to it. |
| `МәтінАлаңы()` | Several lines of text: `.мәтіні()`, `.орнат(мәтін)`, `.белгіленгені()`, `өзгергенде(мәтін)`, `бос_мәтіні`, `көрінетін` lines. A cursor by the mouse and the arrows, Home/End (Ctrl: the whole text), Page Up/Down; a selection by dragging or Shift, ⌘/Ctrl+A; Enter, Backspace and Delete join and split lines; typing replaces the selection; the wheel scrolls; the cursor stays in view. 0.9: ⌘/Ctrl + C, X, V, Z (undo, the last 100 changes) and the same right-click menu as `Өріс`. |
| `ТүсетінТізім(тізім)` | A drop-down list: the chosen item, a click (or Enter/Space) opens the list over everything (eight rows, a scroll bar beyond), ↑/↓ change it while closed; `таңдалғаны`, `таңдалғанда(бүтін)`, `бос_мәтіні`. |
| `Қойындылар()` | Tabs: `.қос(атауы, элемент)`, a click or ←/→ on the focused titles; `таңдалғаны`, `ауысқанда(бүтін)`. Only the open page takes part (focus, the mouse). |
| `Үдеріс()` | A progress bar: `мәні` 0 … 1; `мәтіні_бар` adds the percentage. |
| `ТерезеТақырыбы` | `қ.өз_тақырыбы()` (before `іске_қос`): the window's own title bar — the title, the program's buttons (`.қос(э)`, right to left), and minimize, maximize, close as on Windows (on macOS the system's traffic lights instead, the title centred). Dragging it moves the window, a double click maximizes. `қ.атауын_өзгерт(мәтін)` changes the title everywhere; the menu bar goes under it. |
| `Мәзір()` | A menu: `.қос(мәтіні, функция)`, `.бөлгіш()`. Opened as a pop-up — `элемент.мәзірі = м` opens it on a right click on the element, `МәзірЖолағы().қос("Файл", м)` with `қ.мәзір_жолағын_қой(ж)` on a menu bar at the top. Chosen by a click or ↑/↓ and Enter; Esc or a click elsewhere closes it. |

Every element also has `кеңесі` — a tooltip shown when the mouse rests on it (`қ.кеңес_кешігуі`
frames, 30 = half a second; the application ticks frames only while it waits for one) —
and `мәзірі`. `қ.хабар_көрсет(атауы, мәтіні)` shows a message with «Жақсы»,
`қ.сұрақ_қой(атауы, мәтіні): логикалық` asks «Иә / Жоқ», `қ.диалог_көрсет(атауы, мәтіні,
батырмалар): бүтін` any buttons (−1: Esc or the window closed): a window over the application
that runs its own loop and returns the answer, so a button's function can simply ask. While a
pop-up or a message is open, only it gets the input. `examples/forma.kza` uses them all.
| `Сурет(жол)` | A PNG picture: its own size times `масштабы` (1.0); where there is less room, smaller with the proportions kept, centred. |
| `Баған()`, `Қатар()`, `Тор(бағандар)` | Layout: a column, a row, a grid of equal cells; `.қос(э)` returns the container, so calls chain; `аралық`, `шегініс`. |

Every element (`Элемент`) has `х`, `у`, `ені`, `биіктігі`, `созылу` (its share of free space in
a column or row), `қосулы` (a disabled one cannot be used). Tab moves the focus, Shift+Tab
back; a press captures the mouse until the release, so a slider can be dragged off it. The
library redraws only after an event (`оқиға_күт()`), so an application costs no CPU while
nobody touches it. Themes: `ақшыл_тақырып()`, `қараңғы_тақырып()`.

```kza
жүкте "@терезе";

тұрақты экран = жаңа Жазу("0");
экран.өлшемі = 32;
экран.оңға = ақиқат;
тұрақты тор = жаңа Тор(4);
тор.созылу = 1;
үшін белгі ішінде ["7", "8", "9", "/", "4", "5", "6", "*", "1", "2", "3", "-", "0", ".", "=", "+"] {
    тор.қос(жаңа Батырма(белгі, функция() { басу(белгі); }));
}
тұрақты қосымша = жаңа Қосымша("Калькулятор", 320, 440);
қосымша.қос(экран).қос(тор);
қосымша.іске_қос();
```

Anonymous functions (`функция(...) { ... }` as an expression) came with the library: in the
checker each is a function declared in its block (as a named one would be), so the C
generator needed no change.

## Text

- **Font:** Noto Sans 2.015 (SIL Open Font License 1.1, © The Noto Project Authors), Regular
  and Bold. It has every Kazakh letter (Ә Ғ Қ Ң Ө Ұ Ү Һ І), the rest of Cyrillic, Latin and
  punctuation. The licence travels inside the font file and `kzrunb licenses` prints it.
- **Subset and format:** `tools/fontgen` keeps 597 glyphs in each face (ASCII, Latin-1,
  Latin Extended-A for the Kazakh Latin alphabet, all of Cyrillic, punctuation such as
  « » — … № ₸), flattens composite glyphs and writes outlines (TrueType quadratic curves),
  advance widths and the character map into `runtime/kza_font.bin` (129 KB with the
  licence). `src/ui/font.rs` reads it in `kzrunb` and the playground, `runtime/kza_font.c`
  in executables, which carry it only when they draw text. No TrueType parsing at run time.
- **Width:** `мәтін_ені` adds the glyphs' advance widths in font units (a tab is four spaces,
  `\n` starts a new line: the widest line counts) and scales once:
  `units × size / units_per_em`. There is no kerning.
- **Rasterizing:** at run time, for any size: outlines → line segments → signed-area
  coverage accumulation in integers, the same algorithm in Rust and C. Glyphs are cached
  per size. Characters outside the subset are drawn as a box.

## Renderer

`src/ui/render.rs` (Rust) and `runtime/kza_render.c` (C) are the same code; a test draws the
same scenes with both and compares the picture after every command.

- The framebuffer is 32-bit `0xFFRRGGBB`, `ені × масштаб` by `биіктігі × масштаб` pixels
  (scale 1, 1.25, 1.5, 2, … from the screen), white at first.
- A coordinate becomes an integer once: `floor(v × scale × 256 + 0.5)`, in 1/256 of a pixel,
  clamped to ±2²⁶. Everything after that is integer arithmetic; `-ffp-contract=off` keeps the
  C compiler from fusing that one multiply-add.
- **Coverage:** each pixel row is sampled at 16 heights; at each, a shape covers intervals of
  x, counted exactly in 1/256 pixel (whole pixels through a running sum, so a wide shape
  costs one pass per row). The sum, 0–4096, becomes 0–255.
- **Shapes** give their intervals directly: rectangles, rounded rectangles and circles by an
  integer square root (no `sin`/`cos`, whose last bits differ between C libraries), outlines
  as an outer minus an inner rounded rectangle, lines as a band with two round ends.
- **Text:** glyph outlines in font units → 1/256 pixel at the size (`size × scale` in 1/64
  pixel), quadratic curves cut into 1–64 lines (off by at most about 1/10 pixel), filled by
  the non-zero rule. A glyph is drawn once per (face, glyph, size) and kept; glyphs land on
  whole pixels, the pen advances in 1/256 pixel.
- **Blending:** `a = (alpha × coverage + 127) / 255`, each channel
  `(src × a + dst × (255 − a) + 127) / 255`.
- **Tests:** frame hash = FNV-1a of the pixels (`Canvas::hash`, `kza_canvas_hash`);
  `Canvas::ppm` writes a frame as a picture.

## Platforms

| Where | Window | Checked in 21.1 |
|---|---|---|
| macOS | **Done (21.5).** Cocoa through the Objective-C runtime (`objc_msgSend`), AppKit and CoreGraphics opened with `dlopen` (the program links only `libSystem`, so `zig cc` builds it too); the frame is a `CGImage` in sRGB set as the view layer's contents; Retina scale from `backingScaleFactor`. Keys by their place (virtual key codes), typed text in any layout from the key events, the wheel, Shift/Ctrl, resizing (a new, white picture of the new size), closing (the red button, Cmd+W, Cmd+Q). `кадр()` keeps 60 frames a second; `оқиға_күт()` sleeps in `nextEventMatchingMask` until input comes. A window still open when the program ends stays until the user closes it; one closed by an error goes with it. | Interpreter and executable: 30 real frames each, the same hashes; key, typed text (`ә`) and mouse events posted to the window arrive. |
| Windows | **Done (21.6).** Win32 + GDI, every function found with `GetProcAddress` (C) or linked from `user32`/`gdi32` with the DPI functions looked up (Rust), so programs start on any Windows 10. `StretchDIBits` puts the picture on the screen; per-monitor DPI v2 (`WM_DPICHANGED` gives a new scale); keys by virtual-key code, typed text from `WM_CHAR` (UTF-16 → UTF-8, surrogate pairs), the wheel, resizing, closing (also Alt+F4). A program that draws is built for the GUI subsystem by Zig and MSVC: no console window behind it; started from a terminal, it attaches to it, so `жаз` still shows there. | Built by `zig cc` for x64 and arm64 (GUI subsystem; `-Wall -Wextra` clean); `cargo clippy --target x86_64-pc-windows-msvc` clean. Runs in CI (headless tests). |
| Playground | **Done (21.7).** The interpreter (WebAssembly) draws with the same renderer; `kza::ui::session::set_window_host` gives it the page's window. The worker sends each frame to the page as a message (an `OffscreenCanvas` would show nothing while the program keeps the worker busy) and the page draws the newest one at each screen refresh. Input — pointer events (mouse and touch), the wheel, keys by `event.code`, typed characters (as `таңба <code>`) — goes through a `SharedArrayBuffer` ring (`web/events.js`), read at each frame; `оқиға_күт()` waits on it with `Atomics.wait`, `кадр()` sleeps 1/60 s, `күт` no longer keeps the processor busy. Cross-origin isolation: `web/sw.js` adds COOP/COEP (GitHub Pages cannot); without it programs draw without input and the page says so. **✕** closes the window like a user. | Node: a drawing program through `kza.wasm` with scripted input gives the same output and frame hashes as `kzrunb run` (`test.mjs`). Headless Chrome, desktop and phone: the service worker gives isolation, the window opens, two clicks (taps), typed `ә`, a space and `#` reach the program, ✕ ends it. |
| Linux (and other Unix) | **Done (21.10).** X11 spoken over the X server's socket directly, no Xlib (the Linux `kzrunb` is a static musl program and cannot load `libX11`; programs link nothing new): `src/ui/x11.rs` and the X11 part of `kza_ui.c`. Wayland desktops show the window through XWayland. `DISPLAY` as `:0`, `host:0` (TCP) or a socket's path; MIT-MAGIC-COOKIE-1 from `XAUTHORITY`/`~/.Xauthority`. Needs a TrueColor screen of 24 bits in 32-bit pixels (every desktop); otherwise, or with no X server, `терезе` is the usual error. The picture goes with `PutImage` in pieces under the server's request limit; `Expose` puts it again; the scale is `Xft.dpi` / 96 from the X resources. Keys by keysym (letters and digits by their place when the first layout is not Latin); typed text from the keyboard map, with the layout group, Shift, Caps Lock and Num Lock: Latin-1, Cyrillic and Kazakh (Unicode keysyms); a held key's repeats are not releases. Closing through `WM_DELETE_WINDOW`; a test window sets `_NET_WM_USER_TIME` 0, so it does not take the focus. On macOS `KZA_UI_X11=1` uses X11 instead of Cocoa (XQuartz). | `tests/x11.rs`: a stand-in X server (here, on macOS too) checks the cookie, the window's properties and every picture pixel for pixel against `KZA_UI_TRACE`, and sends the mouse, the wheel, Latin/Cyrillic/Kazakh keys, a held key, an Expose, a resize and the close button — interpreter and executable, at scale 1 and 2. CI: real windows under Xvfb on Ubuntu. |

### Icons (0.8)

- **Windows:** the window class takes the program's own icon (resource 1 of the `.exe`: the
  KZA icon, or `--icon`), so the title bar, Alt+Tab and the taskbar show it. `--icon` takes an
  `.ico` or a PNG (`src/icon.rs` wraps a PNG into an `.ico`; Windows reads PNG icons).
- **macOS:** a program that draws sets its Dock icon from a PNG built into it
  (`kza_icon_png`, the KZA icon or the `--icon` PNG; `kzrunb run` shows the KZA icon).
  `kzrunb build --app` makes `<name>.app`: `Info.plist`, the program in `Contents/MacOS`,
  `Contents/Resources/icon.icns` (PNG images inside, 16–1024 points), an ad-hoc signature.
- **Linux (X11):** the window's `_NET_WM_ICON` (64, 32 and 16 pixels, each the average of
  the pixels it covers) from the program's PNG (`kza_icon_png`: the KZA icon or the `--icon`
  PNG; `kzrunb run` shows the KZA icon), sent in pieces under the server's request limit.

### The interpreter's threads

`kzrunb run` already runs the program on its own thread with a large stack. With a window,
the main thread becomes the window's (`src/ui/host.rs`, on every system): macOS allows
windows only there. The
program thread asks for a window, sends each frame (a pointer to its pixels: it waits until
they are shown) and gets the input back as a list of events; the C runtime turns system
events into the same events. The REPL and other users of the library get no window.
- **Test windows:** with `KZA_UI_FRAMES` a real window does not take the keyboard from the
  user, `оқиға_күт()` does not wait for input, and the window does not stay after the
  program. `KZA_UI_REAL=1 cargo test` runs the real-window test.

## Testing

- **Without a window:** `KZA_UI_HEADLESS=<file>` runs a program with an invisible window of
  the requested size (scale 1, or `KZA_UI_SCALE`). The file is a script of input, one event
  per line by frame number; frame *n* is what the *n*-th `кадр()`/`оқиға_күт()` reads, and
  after the script's last frame the window closes by itself:

  ```text
  3 тінтуір 120 40        # the mouse moves
  3 басу                  # the left button goes down…
  4 жіберу                # …and up
  4 оң_басу               # the right button (a context menu)
  5 айналдыру -2.5        # the wheel
  6 мәтін Сәлем әлем      # typed text (the rest of the line)
  6 таңба 32              # a character by its code (a space, `#`)
  7 перне енгізу          # a key pressed and let go
  8 перне_басу сол        # a key held down…
  9 перне_жіберу сол      # …and let go
  20 жабу                 # the user closes the window
  21 буфер бір\nекі       # another program copies text (0.9; `\n` a line break, `\\` a `\`)
  ```

  `KZA_UI_TRACE=1` prints `кадр <n> <hash>` (FNV-1a of the frame) to standard error after
  each frame; `KZA_UI_DUMP=<dir>` writes frames as `.ppm`.
- **Clipboard (0.9):** with `KZA_UI_HEADLESS` the clipboard is the program's own, in memory —
  tests never touch the user's. A script's `буфер` puts text there as another program would,
  and `KZA_UI_TRACE` prints each `буферге_жаз` (`буфер бір\nекі`). The system's clipboard is
  checked by `KZA_UI_REAL=1 cargo test real_clipboard`: on macOS on a pasteboard of the test's
  own (`KZA_CLIPBOARD_NAME`, which every clipboard test sets); on Windows the user's text is
  put back after. X11: `tests/x11.rs` has a stand-in server with selections — «another
  program» gives text (also with INCR), asks the program for `TARGETS`, `UTF8_STRING`, `STRING`
  and a target nobody has, then takes the clipboard back — interpreted and compiled.
- **Interpreter = executable:** `tests/native.rs` runs UI programs both ways headless and
  compares the output, the frame hashes and the exit code, as for console programs.
- **File dialogs (0.8):** `файл_ашу_терезесі`, `файл_сақтау_терезесі`, `бума_таңдау_терезесі`
  (see SPEC) open no dialog with `KZA_DIALOG_ANSWERS=<file>`: each line answers the next one
  (an empty line cancels), and `KZA_UI_TRACE` prints them (`диалог ашу txt md`). On Unix
  `KZA_DIALOG_PROGRAM` picks `zenity`/`kdialog` (the tests give stand-ins); on macOS
  `KZA_DIALOG_CLOSE_AFTER=<ms>` closes a real panel by itself without taking the focus.
- **Real windows:** `KZA_UI_FRAMES=<n>` closes the window after `n` frames; checks with real
  windows on a developer's Mac or in CI use it, and test windows do not take the focus.
- **Idle:** a program waiting in `оқиға_күт()` sleeps — `tests/x11.rs` keeps one waiting
  1.5 s and checks it drew nothing and used (almost) no processor time, interpreted and
  compiled (measured: under 10 ms).
- **Fuzzing:** `tests/fuzz.rs` draws random shapes and text with odd numbers (negative, huge,
  `NaN`, infinite), sizes and colours at scales 1, 1.5 and 2: interpreter and executable
  give the same pixels. Damaged PNG files (bytes changed, cut, repeated; odd sizes, depths
  and colour types in the header) never make the decoder panic, and are read, refused and
  drawn the same both ways.
- **Sanitizers:** `KZA_CFLAGS="-fsanitize=address,undefined …"` builds every test program
  with them (CI does on Linux): the renderer, the font, the headless and X11 windows.

## Subtasks

See `PLAN.md`, stage 21: 21.2 font, 21.3 renderer, 21.4 language, 21.5 macOS, 21.6
Windows, 21.7 playground, 21.8 widgets (and anonymous functions), 21.9 examples and
lessons, 21.10 Linux, 21.11 release 0.7.0.
