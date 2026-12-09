//! HTTP requests (KZA 0.8), through the system's `curl`: what `желі_сұрау` and the other
//! network built-ins are made of. See `docs/NET.md`.
//!
//! `curl` gets everything in a config file (`curl -q -K <file>`), never on its command line, so
//! that nothing needs quoting for a shell or for Windows' `CreateProcess`; the request's body,
//! the response's headers and body, and curl's messages are files too. `runtime/kza_net.c` does
//! the same for compiled programs; both must agree.

/// Methods a request may use. `HEAD` (0.9) sends no body and gets none: only the status and
/// the headers.
pub const METHODS: [&str; 6] = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"];

/// How long a request may take when the program does not say: 30 seconds.
pub const DEFAULT_TIMEOUT_MS: i64 = 30_000;

/// The largest response body: 100 MB.
pub const MAX_BODY: u64 = 100 * 1024 * 1024;

pub const NO_CURL: &str =
    "желі: curl табылмады — оны орнатыңыз (Windows 10/11 мен macOS-та ол бар)";
pub const BAD_METHOD: &str = "желі: әдіс GET, HEAD, POST, PUT, PATCH не DELETE болуы керек";
pub const BAD_URL: &str = "желі: адрес http:// не https:// деп басталуы керек";
pub const BAD_HEADER: &str = "желі: тақырып аты тек латын әріптері, цифрлар мен '-' болуы керек, \
мәнінде жол ауысуы болмауы керек";
pub const BAD_TIMEOUT: &str = "желі: күту уақыты 1-ден 600000 мс-қа дейін болуы керек";
pub const NOT_TEXT: &str = "желі: жауап UTF-8 мәтін емес";
pub const NO_RESPONSE: &str = "желі: сервер жауап бермеді";

/// One request, as the program gives it.
pub struct Request<'a> {
    pub method: &'a str,
    pub url: &'a str,
    pub headers: &'a [(String, String)],
    pub body: &'a str,
    pub timeout_ms: i64,
}

/// Where curl reads and writes, for one request.
pub struct Files<'a> {
    pub body: &'a str,
    pub headers: &'a str,
    pub output: &'a str,
    pub errors: &'a str,
}

/// The method in capitals, if it is one of [`METHODS`].
pub fn method(name: &str) -> Option<String> {
    let upper = name.to_ascii_uppercase();
    METHODS.contains(&upper.as_str()).then_some(upper)
}

/// A header name is an HTTP token: ASCII letters, digits and `!#$%&'*+-.^_`|~`.
fn is_token(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

/// Checks a request before anything runs; the error is the message for the program.
pub fn check(request: &Request) -> Result<String, &'static str> {
    let method = method(request.method).ok_or(BAD_METHOD)?;
    let lower = request.url.to_ascii_lowercase();
    let scheme = lower.starts_with("http://") || lower.starts_with("https://");
    if !scheme || request.url.chars().any(|c| c.is_control() || c == ' ') {
        return Err(BAD_URL);
    }
    for (name, value) in request.headers {
        if !is_token(name) || value.chars().any(|c| c == '\r' || c == '\n' || c == '\0') {
            return Err(BAD_HEADER);
        }
    }
    if !(1..=600_000).contains(&request.timeout_ms) {
        return Err(BAD_TIMEOUT);
    }
    Ok(method)
}

/// A value in double quotes for a curl config file.
fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Whether the request sends its body: always for POST, PUT and PATCH, never for HEAD,
/// otherwise if there is one.
pub fn sends_body(method: &str, body: &str) -> bool {
    method != "HEAD" && (matches!(method, "POST" | "PUT" | "PATCH") || !body.is_empty())
}

/// The curl config file for a request already [`check`]ed; `method` is the checked method.
pub fn curl_config(request: &Request, method: &str, files: &Files) -> String {
    let mut c = String::new();
    let mut line = |key: &str, value: Option<String>| {
        c.push_str(key);
        if let Some(value) = value {
            c.push_str(" = ");
            c.push_str(&value);
        }
        c.push('\n');
    };
    line("silent", None);
    line("show-error", None);
    // A POST redirected by 301, 302 or 303 becomes a GET, as in browsers.
    line("location", None);
    line("max-redirs", Some("10".into()));
    line("proto", Some(quote("=http,https")));
    line("proto-redir", Some(quote("=http,https")));
    line(
        "max-time",
        Some(format!(
            "{}.{:03}",
            request.timeout_ms / 1000,
            request.timeout_ms % 1000
        )),
    );
    line("max-filesize", Some(MAX_BODY.to_string()));
    line(
        "user-agent",
        Some(quote(&format!("KZA/{}", env!("CARGO_PKG_VERSION")))),
    );
    line("url", Some(quote(request.url)));
    let body = sends_body(method, request.body);
    // curl chooses GET, or POST when there is a body; anything else is said. HEAD is curl's
    // `head` (with `request`, curl would wait for a body that never comes); the headers it
    // then also writes to `output` are not the body.
    let implied = if body { "POST" } else { "GET" };
    if method == "HEAD" {
        line("head", None);
    } else if method != implied {
        line("request", Some(quote(method)));
    }
    let mut has_type = false;
    for (name, value) in request.headers {
        has_type |= name.eq_ignore_ascii_case("content-type");
        line("header", Some(quote(&format!("{name}: {value}"))));
    }
    if body {
        if !has_type {
            // curl's own default would be a form (application/x-www-form-urlencoded).
            line(
                "header",
                Some(quote("Content-Type: text/plain; charset=utf-8")),
            );
        }
        line("data-binary", Some(quote(&format!("@{}", files.body))));
    }
    line("dump-header", Some(quote(files.headers)));
    line("output", Some(quote(files.output)));
    line("stderr", Some(quote(files.errors)));
    c
}

/// The final response's status and header lines (`Name: value`, one per line), from curl's
/// header dump: with redirects (and `100 Continue`) it holds several responses, the last is
/// the one whose body came.
pub fn parse_headers(dump: &str) -> Option<(i64, String)> {
    let start = dump.rfind("\nHTTP/").map_or(0, |i| i + 1);
    let last = dump.get(start..)?;
    if !last.starts_with("HTTP/") {
        return None;
    }
    let mut lines = last.lines().map(|l| l.trim_end_matches('\r'));
    let status = lines.next()?.split(' ').nth(1)?.parse().ok()?;
    let mut headers = String::new();
    for l in lines.take_while(|l| !l.is_empty()) {
        headers.push_str(l);
        headers.push('\n');
    }
    Some((status, headers))
}

/// curl's exit codes with a message of their own; others get [`FAILED`] and curl's words.
pub const FAILURES: [(&[i32], &str); 10] = [
    (&[1], BAD_URL),
    (&[3], "желі: адрес дұрыс емес"),
    (
        &[5, 6],
        "желі: сервердің атауы табылмады (интернет бар ма?)",
    ),
    (&[7], "желі: серверге қосылу мүмкін болмады"),
    (&[28], "желі: күту уақыты бітті"),
    (
        &[35, 51, 53, 54, 58, 59, 60, 77, 80, 82, 83, 90, 91],
        "желі: қауіпсіз байланыс (HTTPS) орнамады",
    ),
    (&[47], "желі: бағыттау тым көп"),
    (&[52], NO_RESPONSE),
    (&[18, 55, 56], "желі: байланыс үзілді"),
    (&[63], "желі: жауап тым үлкен (100 МБ-тан артық)"),
];

/// The start of the message for other failures: `желі: сұрау орындалмады (curl N: …)`.
pub const FAILED: &str = "желі: сұрау орындалмады (curl ";

/// The message for a curl that ended with `code` and wrote `errors`. 127 is a shell's "no
/// such program".
pub fn failure(code: i32, errors: &str) -> String {
    if code == 127 {
        return NO_CURL.into();
    }
    if let Some((_, message)) = FAILURES.iter().find(|(codes, _)| codes.contains(&code)) {
        return message.to_string();
    }
    let mut detail = errors.trim_matches(|c: char| c.is_ascii_whitespace());
    while let Some(rest) = detail.strip_prefix("curl: ") {
        detail = rest;
    }
    format!("{FAILED}{code}: {detail})")
}

/// Text from curl's files: each line as it is if it is UTF-8, else with every byte above
/// 127 as `?` (a header value may be in Latin-1; the other lines keep their letters).
pub fn text(bytes: Vec<u8>) -> String {
    let mut out = String::with_capacity(bytes.len());
    for line in bytes.split_inclusive(|&b| b == b'\n') {
        match std::str::from_utf8(line) {
            Ok(s) => out.push_str(s),
            Err(_) => out.extend(line.iter().map(|&b| if b < 0x80 { b as char } else { '?' })),
        }
    }
    out
}

/// `адрес_кодта(мәтін)`: every UTF-8 byte but the unreserved ones (`A–Z a–z 0–9 - . _ ~`)
/// as `%XX`, for a part of an address.
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for &b in text.as_bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The answer to a request.
#[derive(Debug)]
pub struct Response {
    pub status: i64,
    /// The final response's header lines, `Name: value` each, every one ending in `\n`.
    pub headers: String,
    pub body: String,
}

/// The keys of the dictionary `желі_сұрау` gives back, in its order: status, headers, body.
pub const KEYS: [&str; 3] = ["мәртебе", "тақырыптар", "дене"];

pub const NO_TEMP: &str = "желі: уақытша файлдар жасалмады";
/// In the playground until it has requests of its own.
pub const NOT_HERE: &str = "желі: бұл жерде сұрау жіберуге болмайды";

/// Makes the request with the system's `curl` and waits for the answer.
pub fn perform(request: &Request) -> Result<Response, String> {
    let id = start(request)?;
    result(id)
}

/// The message for a request number that is not (or no longer) there.
pub fn no_such(id: i64) -> String {
    format!("{NO_SUCH_BEFORE}{id}{NO_SUCH_AFTER}")
}

pub const NO_SUCH_BEFORE: &str = "желі: ";
pub const NO_SUCH_AFTER: &str = " нөмірлі сұрау жоқ (не нәтижесі алынып қойған)";

/// A request in the background: curl, still running or done, and its directory.
#[cfg(not(target_arch = "wasm32"))]
struct Pending {
    id: i64,
    /// A HEAD request: its answer has no body.
    head: bool,
    child: std::process::Child,
    dir: TempDir,
    code: Option<i32>,
}

#[cfg(not(target_arch = "wasm32"))]
static PENDING: std::sync::Mutex<Vec<Pending>> = std::sync::Mutex::new(Vec::new());

#[cfg(not(target_arch = "wasm32"))]
fn pending() -> std::sync::MutexGuard<'static, Vec<Pending>> {
    PENDING.lock().unwrap_or_else(|e| e.into_inner())
}

/// `желі_бастау`: checks the request and starts curl; the request's number (from 1).
#[cfg(not(target_arch = "wasm32"))]
pub fn start(request: &Request) -> Result<i64, String> {
    use std::sync::atomic::{AtomicI64, Ordering};
    static NEXT: AtomicI64 = AtomicI64::new(1);
    let method = check(request).map_err(String::from)?;
    let dir = TempDir::new().ok_or(NO_TEMP)?;
    let (body, headers, output, errors, config) = (
        dir.file("body"),
        dir.file("headers"),
        dir.file("output"),
        dir.file("errors"),
        dir.file("config"),
    );
    let files = Files {
        body: &body,
        headers: &headers,
        output: &output,
        errors: &errors,
    };
    let written = std::fs::write(&config, curl_config(request, &method, &files))
        .and_then(|_| std::fs::write(&body, request.body));
    written.map_err(|_| NO_TEMP.to_string())?;
    let child = spawn_curl(&config)?;
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    pending().push(Pending {
        id,
        head: method == "HEAD",
        child,
        dir,
        code: None,
    });
    Ok(id)
}

/// `желі_дайын_ба`: whether that request has finished.
#[cfg(not(target_arch = "wasm32"))]
pub fn is_done(id: i64) -> Result<bool, String> {
    let mut list = pending();
    let p = list
        .iter_mut()
        .find(|p| p.id == id)
        .ok_or_else(|| no_such(id))?;
    if p.code.is_none() {
        if let Ok(Some(status)) = p.child.try_wait() {
            p.code = Some(status.code().unwrap_or(-1));
        }
    }
    Ok(p.code.is_some())
}

/// `желі_нәтиже`: the answer (waiting for it if need be); the number is used up.
#[cfg(not(target_arch = "wasm32"))]
pub fn result(id: i64) -> Result<Response, String> {
    let mut p = {
        let mut list = pending();
        let i = list
            .iter()
            .position(|p| p.id == id)
            .ok_or_else(|| no_such(id))?;
        list.remove(i)
    };
    let code = match p.code {
        Some(code) => code,
        None => p.child.wait().map_or(-1, |s| s.code().unwrap_or(-1)),
    };
    let read = |name: &str| std::fs::read(p.dir.file(name)).unwrap_or_default();
    if code != 0 {
        return Err(failure(code, &text(read("errors"))));
    }
    let (status, headers) = parse_headers(&text(read("headers"))).ok_or(NO_RESPONSE)?;
    let body = if p.head {
        String::new()
    } else {
        String::from_utf8(read("output")).map_err(|_| NOT_TEXT.to_string())?
    };
    Ok(Response {
        status,
        headers,
        body,
    })
}

/// Whether requests are running in the background (or done, not yet collected): then
/// `оқиға_күт()` does not sleep until input comes, so the program sees the answers.
#[cfg(not(target_arch = "wasm32"))]
pub fn busy() -> bool {
    !pending().is_empty()
}

/// Makes requests where there is no curl: the playground's page. It gets the request as JSON
/// (`{"method", "url", "headers": [[name, value]…], "body", "timeout"}`) and gives the answer
/// as JSON: `{"status", "headers", "body"}`, or `{"failed": true}` (the browser does not say
/// why), `{"timeout": true}`, `{"unavailable": true}`.
#[derive(Clone, Copy)]
pub struct NetHost {
    pub request: fn(&str) -> String,
}

static NET_HOST: std::sync::OnceLock<NetHost> = std::sync::OnceLock::new();

/// Set once, before the program runs (the playground).
pub fn set_host(host: NetHost) {
    let _ = NET_HOST.set(host);
}

/// When the page cannot make the request: no server, or one that does not allow the page
/// to ask (CORS) — the browser does not say which.
pub const PAGE_FAILED: &str =
    "желі: сұрау орындалмады — сервер жоқ немесе ол браузерге рұқсат бермейді (CORS)";

/// The request through the page, as JSON there and back.
pub fn page_request(host: NetHost, request: &Request, method: &str) -> Result<Response, String> {
    use crate::json::{self, Json};
    let headers = request
        .headers
        .iter()
        .map(|(n, v)| Json::Array(vec![Json::str(n.as_str()), Json::str(v.as_str())]))
        .collect();
    let asked = Json::object([
        ("method", Json::str(method)),
        ("url", Json::str(request.url)),
        ("headers", Json::Array(headers)),
        ("body", Json::str(request.body)),
        ("timeout", Json::Number(request.timeout_ms as f64)),
    ]);
    let answer = json::parse(&(host.request)(&asked.to_string())).unwrap_or(Json::Null);
    let flag = |name: &str| matches!(answer.get(name), Json::Bool(true));
    if flag("unavailable") {
        return Err(NOT_HERE.into());
    }
    if flag("timeout") {
        return Err(failure(28, ""));
    }
    match (
        answer.get("status").as_i64(),
        answer.get("headers").as_str(),
        answer.get("body").as_str(),
    ) {
        (Some(status), Some(headers), Some(body)) if status > 0 => Ok(Response {
            status,
            headers: headers.to_string(),
            body: body.to_string(),
        }),
        _ => Err(PAGE_FAILED.into()),
    }
}

/// In the page a request is made at once (the worker is busy with the program, so nothing
/// would run it later); its answer waits here until the program asks.
#[cfg(target_arch = "wasm32")]
mod page {
    use super::Response;
    use std::cell::RefCell;

    thread_local! {
        pub static FINISHED: RefCell<Vec<(i64, Result<Response, String>)>> =
            const { RefCell::new(Vec::new()) };
        pub static NEXT: std::cell::Cell<i64> = const { std::cell::Cell::new(1) };
    }
}

#[cfg(target_arch = "wasm32")]
pub fn start(request: &Request) -> Result<i64, String> {
    let method = check(request).map_err(String::from)?;
    let host = *NET_HOST.get().ok_or(NOT_HERE)?;
    let answer = page_request(host, request, &method);
    let id = page::NEXT.with(|n| {
        let id = n.get();
        n.set(id + 1);
        id
    });
    page::FINISHED.with(|f| f.borrow_mut().push((id, answer)));
    Ok(id)
}

#[cfg(target_arch = "wasm32")]
pub fn is_done(id: i64) -> Result<bool, String> {
    let known = page::FINISHED.with(|f| f.borrow().iter().any(|(i, _)| *i == id));
    if known {
        Ok(true)
    } else {
        Err(no_such(id))
    }
}

#[cfg(target_arch = "wasm32")]
pub fn result(id: i64) -> Result<Response, String> {
    page::FINISHED.with(|f| {
        let mut f = f.borrow_mut();
        let i = f
            .iter()
            .position(|(i, _)| *i == id)
            .ok_or_else(|| no_such(id))?;
        f.remove(i).1
    })
}

#[cfg(target_arch = "wasm32")]
pub fn busy() -> bool {
    false
}

/// Starts `curl -q -K config` (`KZA_CURL` instead of `curl` if set).
#[cfg(not(target_arch = "wasm32"))]
fn spawn_curl(config: &str) -> Result<std::process::Child, String> {
    use std::process::{Command, Stdio};
    let chosen = std::env::var_os("KZA_CURL").filter(|v| !v.is_empty());
    let mut programs = vec![chosen.clone().unwrap_or_else(|| "curl".into())];
    if cfg!(windows) && chosen.is_none() {
        if let Some(root) = std::env::var_os("SystemRoot") {
            programs.push(
                std::path::Path::new(&root)
                    .join("System32")
                    .join("curl.exe")
                    .into(),
            );
        }
    }
    for program in programs {
        let mut command = Command::new(&program);
        command
            .arg("-q")
            .arg("-K")
            .arg(config)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No console window flashes up behind a window program.
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        match command.spawn() {
            Ok(child) => return Ok(child),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err(NO_CURL.into()),
        }
    }
    Err(NO_CURL.into())
}

/// A directory of its own for one request, in the system's temporary directory; removed
/// with everything in it when dropped.
#[cfg(not(target_arch = "wasm32"))]
struct TempDir {
    path: std::path::PathBuf,
    /// The path as curl is given it (on Windows the short, ASCII form: curl.exe reads file
    /// names in the system's code page).
    curl_path: String,
}

#[cfg(not(target_arch = "wasm32"))]
impl TempDir {
    /// A file in it, as curl is given it.
    fn file(&self, name: &str) -> String {
        format!("{}{}{name}", self.curl_path, std::path::MAIN_SEPARATOR)
    }

    fn new() -> Option<TempDir> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let base = std::env::temp_dir();
        for _ in 0..100 {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = base.join(format!("kza-net-{}-{n}", std::process::id()));
            let mut builder = std::fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700); // the body is private
            #[cfg(not(unix))]
            let _ = &mut builder;
            if builder.create(&path).is_ok() {
                let curl_path = curl_path(&path);
                return Some(TempDir { path, curl_path });
            }
        }
        None
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[cfg(all(not(target_arch = "wasm32"), not(windows)))]
fn curl_path(path: &std::path::Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(windows)]
fn curl_path(path: &std::path::Path) -> String {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    #[link(name = "kernel32")]
    extern "system" {
        fn GetShortPathNameW(long: *const u16, short: *mut u16, len: u32) -> u32;
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut short = vec![0u16; 1024];
    // SAFETY: both buffers are as long as we say; `wide` ends with 0.
    let n = unsafe { GetShortPathNameW(wide.as_ptr(), short.as_mut_ptr(), short.len() as u32) };
    if n > 0 && (n as usize) < short.len() {
        short.truncate(n as usize);
        return std::ffi::OsString::from_wide(&short)
            .to_string_lossy()
            .into_owned();
    }
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_page_answers_in_json() {
        static ASKED: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
        fn host(request: &str) -> String {
            *ASKED.lock().unwrap() = request.to_string();
            let url = crate::json::parse(request)
                .unwrap()
                .get("url")
                .as_str()
                .unwrap()
                .to_string();
            match url.rsplit('/').next().unwrap() {
                "ok" => r#"{"status": 201, "headers": "a: 1\n", "body": "сәлем"}"#,
                "slow" => r#"{"timeout": true}"#,
                "down" => r#"{"failed": true}"#,
                "none" => r#"{"unavailable": true}"#,
                _ => "not JSON",
            }
            .to_string()
        }
        let host = NetHost { request: host };
        let headers = [("X-A".to_string(), "б \"в\"".to_string())];
        let ask = |url: &str| {
            let r = Request {
                method: "post",
                url,
                headers: &headers,
                body: "дене",
                timeout_ms: 2500,
            };
            page_request(host, &r, "POST")
        };
        let ok = ask("https://a.kz/ok").unwrap();
        assert_eq!(
            (ok.status, ok.headers.as_str(), ok.body.as_str()),
            (201, "a: 1\n", "сәлем")
        );
        let asked = crate::json::parse(&ASKED.lock().unwrap()).unwrap();
        assert_eq!(asked.get("method").as_str(), Some("POST"));
        assert_eq!(asked.get("body").as_str(), Some("дене"));
        assert_eq!(asked.get("timeout").as_i64(), Some(2500));
        assert_eq!(
            asked.get("headers").as_array()[0].as_array()[1].as_str(),
            Some("б \"в\"")
        );
        assert_eq!(ask("https://a.kz/slow").unwrap_err(), failure(28, ""));
        assert_eq!(ask("https://a.kz/down").unwrap_err(), PAGE_FAILED);
        assert_eq!(ask("https://a.kz/none").unwrap_err(), NOT_HERE);
        assert_eq!(ask("https://a.kz/bad").unwrap_err(), PAGE_FAILED);
    }

    use super::*;

    fn request<'a>(method: &'a str, url: &'a str, headers: &'a [(String, String)]) -> Request<'a> {
        Request {
            method,
            url,
            headers,
            body: "",
            timeout_ms: DEFAULT_TIMEOUT_MS,
        }
    }

    #[test]
    fn requests_are_checked() {
        let none = [];
        assert_eq!(
            check(&request("get", "https://a.kz/x", &none)),
            Ok("GET".into())
        );
        assert_eq!(
            check(&request("head", "https://a.kz", &none)),
            Ok("HEAD".into())
        );
        assert_eq!(
            check(&request("OPTIONS", "https://a.kz", &none)),
            Err(BAD_METHOD)
        );
        assert_eq!(
            check(&request("GET", "file:///etc/passwd", &none)),
            Err(BAD_URL)
        );
        assert_eq!(
            check(&request("GET", "http://a.kz/a b", &none)),
            Err(BAD_URL)
        );
        assert_eq!(
            check(&request("GET", "http://a.kz/\nx", &none)),
            Err(BAD_URL)
        );
        let bad_name = [("Аты".to_string(), "x".to_string())];
        assert_eq!(
            check(&request("GET", "http://a.kz", &bad_name)),
            Err(BAD_HEADER)
        );
        let bad_value = [("X-A".to_string(), "a\r\nX-B: b".to_string())];
        assert_eq!(
            check(&request("GET", "http://a.kz", &bad_value)),
            Err(BAD_HEADER)
        );
        let mut slow = request("GET", "http://a.kz", &none);
        slow.timeout_ms = 0;
        assert_eq!(check(&slow), Err(BAD_TIMEOUT));
    }

    #[test]
    fn the_config_quotes_everything() {
        let headers = [(
            "X-Name".to_string(),
            "Айгерім \"тырнақша\" \\ кері".to_string(),
        )];
        let mut r = request("POST", "http://127.0.0.1:1/x?a=\"b\"", &headers);
        r.body = "{}";
        r.timeout_ms = 2500;
        let files = Files {
            body: "C:\\Temp\\kza\\body",
            headers: "/t/h",
            output: "/t/o",
            errors: "/t/e",
        };
        let c = curl_config(&r, "POST", &files);
        assert!(
            c.contains("url = \"http://127.0.0.1:1/x?a=\\\"b\\\"\"\n"),
            "{c}"
        );
        assert!(c.contains("header = \"X-Name: Айгерім \\\"тырнақша\\\" \\\\ кері\"\n"));
        assert!(c.contains("header = \"Content-Type: text/plain; charset=utf-8\"\n"));
        assert!(c.contains("data-binary = \"@C:\\\\Temp\\\\kza\\\\body\"\n"));
        assert!(c.contains("max-time = 2.500\n"));
        assert!(
            !c.contains("request ="),
            "POST with a body is curl's own choice"
        );
        let delete = curl_config(&request("DELETE", "http://a.kz", &[]), "DELETE", &files);
        assert!(delete.contains("request = \"DELETE\"\n") && !delete.contains("data-binary"));
        let put = curl_config(&request("PUT", "http://a.kz", &[]), "PUT", &files);
        assert!(put.contains("request = \"PUT\"\n") && put.contains("data-binary"));
        let mut head = request("HEAD", "http://a.kz", &[]);
        head.body = "ескерілмейді";
        let head = curl_config(&head, "HEAD", &files);
        assert!(
            head.contains("\nhead\n")
                && !head.contains("request =")
                && !head.contains("data-binary"),
            "{head}"
        );
    }

    #[test]
    fn the_last_response_counts() {
        assert_eq!(
            encode("сәлем a+b/c~"),
            "%D1%81%D3%99%D0%BB%D0%B5%D0%BC%20a%2Bb%2Fc~"
        );
        let dump = "HTTP/1.1 302 Found\r\nLocation: /b\r\n\r\nHTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nX-A: 1\r\n\r\n";
        assert_eq!(
            parse_headers(dump),
            Some((200, "Content-Type: text/plain\nX-A: 1\n".into()))
        );
        assert_eq!(
            parse_headers("HTTP/2 404 \r\n\r\n"),
            Some((404, String::new()))
        );
        assert_eq!(parse_headers(""), None);
        assert_eq!(
            failure(6, "curl: (6) Could not resolve host"),
            "желі: сервердің атауы табылмады (интернет бар ма?)"
        );
        assert_eq!(
            failure(99, "curl: (99) something\n"),
            "желі: сұрау орындалмады (curl 99: (99) something)"
        );
    }
}
