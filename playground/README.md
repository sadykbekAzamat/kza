# KZA playground

Write and run KZA in a web browser: <https://sadykbekazamat.github.io/kza/>. Nothing to
install; the program runs inside the page and is not sent anywhere.

The interpreter (`kza` crate, one directory up) is compiled to WebAssembly (`src/lib.rs`, no
dependencies, no generated glue code) and runs in a web worker (`web/worker.js`), so that a
long or endless program never freezes the page and **Stop** can end it. The page
(`web/`) is plain HTML, CSS and JavaScript.

- `#example=oqulyq/01-salem` opens an example or a tutorial lesson; `#code=<base64url>` opens
  shared code (the **Бөлісу** button makes such a link); add `&run` to run it at once.
- `оқы` reads the lines typed in the **Енгізу** box, one per call.
- **Programs that draw** (`терезе`, `docs/UI.md`) get a window above **Нәтиже**: the worker
  sends each frame (the same pixels as `kzrunb run`: the same renderer) and the page puts it
  on a canvas. The mouse, a finger, the wheel and the keyboard reach the running program
  through a `SharedArrayBuffer` (`web/events.js`); that needs cross-origin isolation, which
  GitHub Pages cannot give with headers, so `web/sw.js`, a service worker, adds COOP and COEP
  to every response (the first visit loads the page once more). Without it programs still
  draw, without input. **✕** closes the window as a user would.
- **Several windows** (0.10: `терезе_аш`, `Терезе` and `қ.модаль_көрсет` of `@терезе`): window
  1 stays above **Нәтиже**, every other one is a panel over the page beside its owner's (over
  the editor when there is room), with its own canvas, dragged by its title, brought to the
  front by a click. A frame brings the pictures of all open windows; the input of window `k`
  goes as `@k басу` (window 1 without `@`), as in a headless script.
- **Cameras and sound** (0.10, `docs/MEDIA.md`): the page has the devices — `getUserMedia` for
  the cameras (their frames drawn to a canvas about 30 times a second, at most 1280 × 720) and
  the microphone (an `AudioWorklet` in an `AudioContext` at 44 100 Hz), the speakers through an
  `AudioBuffer`. The worker asks the page (`web/media.js`) and waits for its answer, as with file
  dialogs; frames and samples come through a `SharedArrayBuffer`. The browser asks the user
  first; a refusal is `камераға рұқсат берілмеді`. A program's camera and microphone go off
  when it ends. Pictures, recordings and videos go to a data folder or, to download them, to
  `/жүктеу/` (a video is too big for the data folders kept in `localStorage`).
- Differences from `kzrunb run`: no files (`файл_...` report that the file cannot be read or
  written), and recursion stops at about 500 calls in Chrome (the browser's stack) instead of 3000.

## Build and try it

Needs Rust with the WebAssembly target and Node.js:

```bash
rustup target add wasm32-unknown-unknown
playground/build.sh                        # → playground/dist
python3 -m http.server --directory playground/dist
cargo build && node playground/test.mjs    # every example: the same output as kzrunb run,
                                           # and a program that draws: the same frames
```

`tools/examples.mjs` collects `examples/` and the tutorial's examples (`docs/oqulyq/examples/`)
into the page's menu; the first comment line of each file is its title.

## Publish

`.github/workflows/playground.yml`, started by hand (Actions → Playground → Run workflow),
builds the site, tests it and publishes it on GitHub Pages. Before the first run: Settings →
Pages → Source: GitHub Actions.
