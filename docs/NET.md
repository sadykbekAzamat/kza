# KZA networking and JSON — design (KZA 0.8)

Status: implemented for 0.8.0 (PLAN.md, stage 25, December 2026), `HEAD` and `қолжетімді_ма`
in 0.9.0; this document describes
how. The Kazakh names may still change before 1.0.

A KZA program — a console program or an app with a window — calls a REST API over HTTP or
HTTPS, gets the answer and reads its JSON. The example to aim for: a currency converter that
fetches today's rate and shows it in a window, the same in `kzrunb run`, in executables and
in the playground.

## Principles

- **Two levels, like graphics.**
  - Built-in functions make one request and give back status, headers and body: the checker,
    the interpreter, the C runtime and the playground.
  - Libraries written in KZA (`@json`, `@желі`) make them pleasant to use.
- **No libraries, no TLS of our own.** Requests go through the system's `curl`: it is part of
  macOS, of Windows 10 (1803 and later) and 11, and of nearly every Linux; it does HTTPS with
  the system's certificates. The Linux `kzrunb` is a static program that cannot load
  `libcurl` or OpenSSL; a separate `curl` process it can start.
- **Nothing on a command line.** curl gets its options in a config file (`curl -q -K <file>`),
  and reads the body from a file, so no shell is involved and nothing needs quoting for
  `CreateProcess` on Windows. Headers, body and curl's messages come back as files.
- **Errors are Kazakh run-time errors**, caught with `байқа` / `ұста` like any other. A 404 or
  a 500 is not an error: it is the status of the answer.
- **Tests need no internet:** a small HTTP server inside the tests.

## Level 1: built-in functions

| Function | Meaning |
|---|---|
| `желі_сұрау(әдіс, адрес, тақырыптар, дене, күту_мс?): сөздік<мәтін, мәтін>` | One request; waits for the answer |
| `желі_бастау(әдіс, адрес, тақырыптар, дене, күту_мс?): бүтін` | Starts a request in the background; its number |
| `желі_дайын_ба(нөмір): логикалық` | Whether that request has finished |
| `желі_нәтиже(нөмір): сөздік<мәтін, мәтін>` | Its answer (waits if it has not finished); a number is used once |

- `әдіс`: `GET`, `HEAD` (0.9), `POST`, `PUT`, `PATCH` or `DELETE` (any case). `адрес`:
  `http://…` or `https://…`. `тақырыптар`: `сөздік<мәтін, мәтін>` of header names (ASCII
  tokens) and values (no line breaks). `дене`: the body; POST, PUT and PATCH always send it,
  GET and DELETE only when it is not empty, HEAD never. A HEAD answer has the status and the
  headers, and `"дене"` is `""` (curl gets `head`, not `request = "HEAD"`, with which it
  would wait for a body that never comes). Without a `Content-Type` header a body is
  `text/plain; charset=utf-8`. `күту_мс`: 1–600000, default 30000.
- The answer: `{"мәртебе": "200", "тақырыптар": "Content-Type: …\n…", "дене": "…"}` —
  the status as text, the final response's header lines, the body (UTF-8 text). Redirects
  are followed (at most 10; a POST answered with 301, 302 or 303 continues as a GET).
- Errors:

  | When | Message |
  |---|---|
  | No `curl` | `желі: curl табылмады — оны орнатыңыз (Windows 10/11 мен macOS-та ол бар)` |
  | Wrong method, address, header or timeout | `желі: әдіс GET, POST, …`, `желі: адрес http:// не https:// деп басталуы керек`, … |
  | Unknown host / no internet (curl 6) | `желі: сервердің атауы табылмады (интернет бар ма?)` |
  | Cannot connect (7) | `желі: серверге қосылу мүмкін болмады` |
  | Timeout (28) | `желі: күту уақыты бітті` |
  | TLS (35, 60, …) | `желі: қауіпсіз байланыс (HTTPS) орнамады` |
  | Too many redirects (47) | `желі: бағыттау тым көп` |
  | Body over 100 MB (63) | `желі: жауап тым үлкен (100 МБ-тан артық)` |
  | Body not UTF-8 | `желі: жауап UTF-8 мәтін емес` |
  | Anything else | `желі: сұрау орындалмады (curl N: …)` |

## Level 2: libraries in KZA

`жүкте "@json";`

- `json_талда(мәтін): JSON` — parse; an error names the line and column.
- `JSON`: `түрі()` (`"нысан"`, `"тізім"`, `"мәтін"`, `"сан"`, `"логикалық"`, `"бос"`),
  `ал(кілт)`, `бар_ма(кілт)`, `кілттер()`, `элемент(і)`, `ұзындық()`, `мәтіні()`,
  `саны()`, `бүтіні()` (exact for integers, from the number's text), `логикалығы()`,
  `бос_па()`. Asking a value for the wrong kind is an error that says what it holds.
- Building: `json_нысан()`, `json_тізім()`, `json_мәтін(м)`, `json_сан(с)`,
  `json_логикалық(л)`, `json_бос()`; `.орнат(кілт, мән)`, `.қос(мән)`;
  `json_жаз(мән, шегініс?)` → text.
- **Speed:** strings are UTF-8 and `м[і]` counts from the start, so a parser that walks a
  string in KZA is quadratic. A built-in `json_бөлшектер(мәтін): тізім<мәтін>` splits the
  text into tokens (strings already decoded, numbers as written, punctuation), each followed
  by its `"line:column"`, in Rust (`src/json.rs`) and C (`runtime/kza_json.c`); the library
  builds the tree from them. `json_тырнақта(мәтін)` writes a JSON string. Measured (25.3) on
  1 MB: reading 0.62 s interpreted, 0.12 s compiled; writing 0.27 s / 0.01 s.
- Also `json_бүтін(б)` (an exact integer), `json_әдемі(мән)` (indented), `элементтер()`.
  A lone surrogate `\ud800` becomes U+FFFD; nesting deeper than 500 is an error.

`жүкте "@желі";` (loads `@json` too)

- `ал(адрес)`, `жібер(адрес, дене)`, `json_жібер(адрес, мән)`,
  `сұрау(әдіс, адрес, тақырыптар, дене)` → `Жауап`; `json_ал(адрес): JSON` (asks for JSON,
  an error unless the status is 2xx).
- `Жауап`: `мәртебе: бүтін`, `денесі: мәтін`, `тақырып(аты)` (any case; repeated headers
  joined with `, `), `сәтті_ме()` (200–299), `тексер()` (an error with the status and the
  start of the body unless it succeeded; gives the answer back), `json()`.
- `адрес_кодта(мәтін)` — a built-in function (KZA cannot see a character's bytes): every
  UTF-8 byte except `A–Z a–z 0–9 - . _ ~` as `%XX`; `параметрлермен(адрес, сөздік)`.
- `желі_күту_мс` — a variable of the library, 30000; a program may change it.
- In the background: `фонда(...)` → `Сұрау` with `дайын_ба()`, `жауап()`,
  `орындалғанда(функция(ж: Жауап) { … })`, `қате_болғанда(функция(қате: мәтін) { … })`;
  `фонда_ал(адрес)`; `фондағыларды_тексер()`.
- `қолжетімді_ма(адрес, күту_мс): логикалық` (0.9): whether a server answers — a `HEAD`
  request in the background, then its result: any answer (404, 500 too) is `ақиқат`; no
  answer within `күту_мс` (no network, no server, a timeout, TLS) is `жалған`. A wrong
  address or timeout is an error, as `желі_бастау` checks them first. `желі_бар_ма()` asks no
  server; this does.

## Transport: curl

```text
curl -q -K <dir>/config
```

`-q` (first) ignores the user's `.curlrc`. The config, for one request:

```text
silent
show-error
location
max-redirs = 10
proto = "=http,https"
proto-redir = "=http,https"
max-time = 30.000
max-filesize = 104857600
user-agent = "KZA/0.10.1"
url = "https://api.example.kz/rates?from=KZT"
request = "PUT"                                  # only when curl would not choose it
header = "Content-Type: application/json"
data-binary = "@<dir>/body"                      # when the body is sent
dump-header = "<dir>/headers"
output = "<dir>/output"
stderr = "<dir>/errors"
```

- Values are in double quotes with `\\` and `\"` escaped (`src/net.rs`, `quote`).
- Each request gets a directory of its own in the system's temporary directory, removed
  afterwards.
- `headers` may hold several responses (redirects, `100 Continue`): the last one counts.
- curl's exit code becomes the message above.
- Which `curl`: `KZA_CURL` if set (tests use it), else `curl` on the `PATH`; on Windows also
  `%SystemRoot%\System32\curl.exe`.
- Options used exist since curl 7.20 (2010); Windows 10 1803 ships 7.55, Windows 11, macOS and
  current Linux ship 8.x.

## Background requests and the window

- A background request is a curl process the program has not waited for; `желі_дайын_ба`
  asks whether it has ended (no threads; `waitpid(WNOHANG)` / `WaitForSingleObject(0)`).
- While any is running (or done and not yet collected), `оқиға_күт()` is `кадр()`: frames
  go on 60 times a second, so the program sees the answer soon (`net::busy`, and
  `kza_busy_hook` in the C runtime, set by `kza_net.c`).
- `@кадр` links the libraries without them knowing each other: `Қосымша` calls the functions
  registered with `кадр_сайын` each frame; the first `фонда(...)` registers
  `фондағыларды_тексер`, which collects finished requests and calls their handlers.
- In the playground the worker is busy with the program, so a background request runs at
  once (synchronously) and is ready when asked.

## Playground

- The interpreter (WebAssembly) gives each request to the page as JSON and gets the answer as
  JSON (`kza::net::NetHost`; imports `kza_host_http` / `kza_host_http_take`; `http` in
  `web/kza.js`).
- Requests go through `XMLHttpRequest` in the worker: synchronous requests are allowed there,
  with a timeout. Response header names come in small letters.
- Only APIs that allow it (CORS) answer; custom headers need the server to allow them too.
- A refused request and a server that is down look the same to the page (`NetworkError`,
  status 0): `желі: сұрау орындалмады — сервер жоқ немесе ол браузерге рұқсат бермейді (CORS)`.

## Limits and safety

- `http` and `https` only, for redirects too; no `file://`, no other protocols curl knows.
- No shell; header names must be tokens and values cannot hold line breaks (no header
  injection); the address cannot hold spaces or control characters.
- 30 s by default, 10 redirects, 100 MB.

## Testing

- `src/net.rs` unit tests: checks, the config and its quoting, the header dump, messages.
- A test HTTP server (Rust, no dependencies) in the tests: methods, headers, bodies, status
  codes, redirects, a slow answer, a large answer, Kazakh text, a refused connection; every
  program both ways (`kzrunb run` = executable). No test needs the internet.
- `KZA_CURL` pointing at nothing: the "no curl" error.
- The JSON tokenizer and parser get fuzzed; the C part runs under the sanitizers
  (`KZA_CFLAGS`).

Checked in 25.6 in headless Chrome: GET and POST JSON to a local server that allows CORS
(the browser's preflight included); a server without CORS and a closed port give the one
message above. `playground/test.mjs` runs a program with a fake page through `kza.wasm`.

## Checked in 25.1

| What | Result |
|---|---|
| curl 8.7.1 (macOS), config file, against a local server | POST with a UTF-8 body and header value, quotes and backslashes in values, `Content-Type`, `KZA/0.8` user agent: all arrive |
| A header name that is not ASCII | curl drops it — so `check` refuses such names |
| POST answered with 302 | Followed as a GET, both responses in the header dump |
| 404 | exit 0, status 404 |
| Refused, unknown host, timeout, `file://`, a malformed address | exit 7, 6, 28, 1, 3 with readable messages |
| Headless Chrome: synchronous XHR in a worker | Same origin: works (status, headers, UTF-8 body); without CORS and to a closed port: `NetworkError`, status 0 |
