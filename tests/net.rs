//! HTTP requests (`желі_сұрау`, docs/NET.md) against a small HTTP server in this test, never
//! the internet: methods, headers, bodies, status codes, a redirect, a timeout, a large body,
//! Kazakh text, refusals and the request checks — the same in `kzrunb run` and in the
//! compiled program. curl must be installed (it is on macOS, Windows 10/11 and CI's Linux).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::Duration;

fn work_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("kza-net-tests");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn kzrunb() -> Command {
    Command::new(env!("CARGO_BIN_EXE_kzrunb"))
}

fn curl_installed() -> bool {
    let found = Command::new("curl")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok();
    if !found {
        assert!(std::env::var_os("KZA_REQUIRE_CC").is_none(), "no curl");
        eprintln!("skipped: no curl");
    }
    found
}

/// Starts the server; its address, like `http://127.0.0.1:PORT`.
fn server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            thread::spawn(move || {
                let _ = answer(stream);
            });
        }
    });
    address
}

fn answer(stream: TcpStream) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut first = String::new();
    reader.read_line(&mut first)?;
    let mut parts = first.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let mut headers: Vec<(String, Vec<u8>)> = Vec::new();
    loop {
        let mut line = Vec::new();
        reader.read_until(b'\n', &mut line)?;
        while line.last().is_some_and(|&b| b == b'\n' || b == b'\r') {
            line.pop();
        }
        if line.is_empty() {
            break;
        }
        if let Some(colon) = line.iter().position(|&b| b == b':') {
            let name = String::from_utf8_lossy(&line[..colon]).to_ascii_lowercase();
            let value = line[colon + 1..].trim_ascii().to_vec();
            headers.push((name, value));
        }
    }
    let header = |name: &str| {
        headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    let length: usize = String::from_utf8_lossy(&header("content-length"))
        .parse()
        .unwrap_or(0);
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body)?;

    let mut status = "200 OK".to_string();
    let mut extra: Vec<u8> = Vec::new();
    let content: Vec<u8> = match path {
        "/hello" => "Сәлем, әлем!".as_bytes().to_vec(),
        "/method" => {
            extra.extend(format!("X-Method: {method}\r\nX-Length: {length}\r\n").as_bytes());
            "денесі".as_bytes().to_vec()
        }
        "/json" => {
            extra.extend(b"Content-Type: application/json\r\n");
            "{\"курс\": 470.5, \"валюта\": \"USD\", \"тізім\": [1, 2]}"
                .as_bytes()
                .to_vec()
        }
        _ if path.starts_with("/echo") => {
            let mut e = format!("{method} {path}\nX-Name: ").into_bytes();
            e.extend(header("x-name"));
            e.extend(b"\nContent-Type: ");
            e.extend(header("content-type"));
            e.extend(format!("\nContent-Length: {length}\nUser-Agent: ").as_bytes());
            e.extend(header("user-agent"));
            e.extend(b"\n");
            e.extend(&body);
            e
        }
        "/redirect" => {
            status = "302 Found".into();
            extra.extend(b"Location: /echo\r\n");
            Vec::new()
        }
        "/status/404" => {
            status = "404 Not Found".into();
            "табылмады".as_bytes().to_vec()
        }
        "/big" => "а".repeat(500_000).into_bytes(),
        "/headers" => {
            extra.extend("X-Kza: бар\r\n".as_bytes());
            extra.extend(b"X-Latin: caf\xe9\r\n");
            b"ok".to_vec()
        }
        "/latin1" => b"caf\xe9".to_vec(),
        "/wait" => {
            thread::sleep(Duration::from_millis(500));
            "кешікті".as_bytes().to_vec()
        }
        "/slow" => {
            thread::sleep(Duration::from_secs(3));
            b"late".to_vec()
        }
        _ => {
            status = "500 Internal Server Error".into();
            Vec::new()
        }
    };
    let mut out = format!("HTTP/1.1 {status}\r\n").into_bytes();
    out.extend(&extra);
    out.extend(
        format!(
            "Content-Length: {}\r\nConnection: close\r\n\r\n",
            content.len()
        )
        .as_bytes(),
    );
    // A HEAD answer says how long the body is, and sends none.
    if method != "HEAD" {
        out.extend(&content);
    }
    let mut stream = stream;
    stream.write_all(&out)?;
    stream.flush()
}

fn run(command: &mut Command) -> Output {
    command
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

/// `kzrunb build`; `None` when there is no C compiler.
fn build(source: &Path, name: &str) -> Option<PathBuf> {
    let exe = work_dir().join(if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    });
    let out = run(kzrunb().arg("build").arg(source).arg("-o").arg(&exe));
    if out.status.code() == Some(3) {
        assert!(
            std::env::var_os("KZA_REQUIRE_CC").is_none(),
            "no C compiler"
        );
        eprintln!("skipped: no C compiler");
        return None;
    }
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    Some(exe)
}

/// Runs the program both ways (with `env`); its output, the same both ways.
fn both_ways(name: &str, source: &str, env: &[(&str, &str)]) -> String {
    let path = work_dir().join(format!("{name}.kza"));
    std::fs::write(&path, source).unwrap();
    let interpreted = run(kzrunb().arg("run").arg(&path).envs(env.iter().copied()));
    let text = |o: &Output| {
        (
            String::from_utf8_lossy(&o.stdout).into_owned(),
            String::from_utf8_lossy(&o.stderr).into_owned(),
            o.status.code(),
        )
    };
    let expected = text(&interpreted);
    assert_eq!(expected.2, Some(0), "{name}: {}", expected.1);
    if let Some(exe) = build(&path, name) {
        let native = run(Command::new(&exe)
            .env("KZA_GC_STRESS", "1")
            .envs(env.iter().copied()));
        assert_eq!(
            text(&native),
            expected,
            "{name}: native and interpreted runs differ"
        );
    }
    expected.0
}

#[test]
fn requests_and_answers() {
    if !curl_installed() {
        return;
    }
    let base = server();
    let source = format!(
        r##"тұрақты сайт = "{base}";
тұрақты сәлем = желі_сұрау("GET", сайт + "/hello", {{}}, "");
жаз(сәлем["мәртебе"], сәлем["дене"]);
жаз(желі_сұрау("put", сайт + "/echo", {{"X-Name": "Айгерім \"т\" \\ к", "Content-Type": "application/json"}}, "{{\"а\": 1}}")["дене"]);
жаз(желі_сұрау("POST", сайт + "/echo", {{}}, "")["дене"]);
жаз(желі_сұрау("DELETE", сайт + "/echo", {{}}, "")["дене"]);
жаз(желі_сұрау("POST", сайт + "/redirect", {{}}, "x")["дене"]);
тұрақты жоқ = желі_сұрау("GET", сайт + "/status/404", {{}}, "");
жаз(жоқ["мәртебе"], жоқ["дене"]);
жаз(ұзындық(желі_сұрау("GET", сайт + "/big", {{}}, "", 60000)["дене"]));
тұрақты т = желі_сұрау("GET", сайт + "/headers", {{}}, "")["тақырыптар"];
жаз(т.бар_ма("X-Kza: бар\n"), т.бар_ма("X-Latin: caf?\n"), т.бар_ма("Content-Length: 2\n"));
тұрақты бас = желі_сұрау("head", сайт + "/method", {{}}, "жіберілмейді");
тұрақты бт = бас["тақырыптар"];
жаз(бас["мәртебе"], "[" + бас["дене"] + "]", бт.бар_ма("X-Method: HEAD\n"), бт.бар_ма("X-Length: 0\n"), бт.бар_ма("Content-Length: 12\n"));
тұрақты қателер: тізім<функция()> = [
    функция() {{ желі_сұрау("GET", сайт + "/slow", {{}}, "", 300); }},
    функция() {{ желі_сұрау("GET", сайт + "/latin1", {{}}, ""); }},
    функция() {{ желі_сұрау("GET", "http://127.0.0.1:1/", {{}}, ""); }},
    функция() {{ желі_сұрау("GET", "file:///etc/passwd", {{}}, ""); }},
    функция() {{ желі_сұрау("OPTIONS", сайт, {{}}, ""); }},
    функция() {{ желі_сұрау("GET", сайт, {{"Аты": "x"}}, ""); }},
    функция() {{ желі_сұрау("GET", сайт, {{"X-A": "a\nX-B: b"}}, ""); }},
    функция() {{ желі_сұрау("GET", сайт, {{}}, "", 0); }}
];
үшін ф ішінде қателер {{
    байқа {{
        ф();
    }} ұста (е) {{
        жаз(е);
    }}
}}
"##
    );
    let out = both_ways("net_requests", &source, &[]);
    // A POST redirected with 302 goes on as a GET without its body; curl keeps the headers
    // it was given (the Content-Type too).
    let version = env!("CARGO_PKG_VERSION");
    let expected = format!(
        "200 Сәлем, әлем!\n\
         PUT /echo\nX-Name: Айгерім \"т\" \\ к\nContent-Type: application/json\nContent-Length: 9\nUser-Agent: KZA/{version}\n{{\"а\": 1}}\n\
         POST /echo\nX-Name: \nContent-Type: text/plain; charset=utf-8\nContent-Length: 0\nUser-Agent: KZA/{version}\n\n\
         DELETE /echo\nX-Name: \nContent-Type: \nContent-Length: 0\nUser-Agent: KZA/{version}\n\n\
         GET /echo\nX-Name: \nContent-Type: text/plain; charset=utf-8\nContent-Length: 0\nUser-Agent: KZA/{version}\n\n\
         404 табылмады\n\
         500000\n\
         ақиқат ақиқат ақиқат\n\
         200 [] ақиқат ақиқат ақиқат\n\
         желі: күту уақыты бітті\n\
         желі: жауап UTF-8 мәтін емес\n\
         желі: серверге қосылу мүмкін болмады\n\
         {}\n{}\n{}\n{}\n{}\n",
        kza::net::BAD_URL,
        kza::net::BAD_METHOD,
        kza::net::BAD_HEADER,
        kza::net::BAD_HEADER,
        kza::net::BAD_TIMEOUT,
    );
    assert_eq!(out, expected);
}

/// Without curl, a clear error — and both ways the same config file for curl (a stand-in
/// curl keeps it).
#[test]
fn no_curl_and_the_same_config() {
    let source = "байқа {\n    желі_сұрау(\"PATCH\", \"https://example.kz/a?b=\\\"c\\\"\", {\"X-Tab\": \"a\\tb\"}, \"дене\", 2500);\n} ұста (е) {\n    жаз(е);\n}\nбайқа {\n    желі_сұрау(\"HEAD\", \"https://example.kz/\", {}, \"жіберілмейді\", 900);\n} ұста (е) {\n    жаз(е);\n}\n";
    let missing = work_dir().join("no-such-curl");
    let out = both_ways(
        "net_no_curl",
        source,
        &[("KZA_CURL", missing.to_str().unwrap())],
    );
    assert_eq!(out, format!("{}\n", kza::net::NO_CURL).repeat(2));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let fake = work_dir().join("fake-curl.sh");
        std::fs::write(
            &fake,
            "#!/bin/sh\ncat \"$3\" >> \"$KZA_TEST_CONFIG\"\nexit 7\n",
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut configs = Vec::new();
        for way in ["run", "exe"] {
            let saved = work_dir().join(format!("config-{way}.txt"));
            let _ = std::fs::remove_file(&saved);
            let env = [
                ("KZA_CURL", fake.to_str().unwrap()),
                ("KZA_TEST_CONFIG", saved.to_str().unwrap()),
            ];
            let path = work_dir().join("net_config.kza");
            std::fs::write(&path, source).unwrap();
            let out = if way == "run" {
                run(kzrunb().arg("run").arg(&path).envs(env))
            } else {
                match build(&path, "net_config") {
                    Some(exe) => run(Command::new(exe).envs(env)),
                    None => return,
                }
            };
            assert_eq!(
                String::from_utf8_lossy(&out.stdout),
                "желі: серверге қосылу мүмкін болмады\n".repeat(2)
            );
            let config = std::fs::read_to_string(&saved).unwrap();
            // The request's own directory differs from run to run.
            let normal: Vec<String> = config
                .lines()
                .map(|l| match l.find("kza-net-") {
                    Some(i) => {
                        let rest = &l[i..];
                        let name = &rest[rest.find('/').unwrap_or(0)..];
                        format!("{}<dir>{name}", &l[..i])
                    }
                    None => l.to_string(),
                })
                .collect();
            configs.push(normal.join("\n"));
        }
        assert_eq!(
            configs[0], configs[1],
            "the interpreter and the program give curl the same"
        );
        let version = env!("CARGO_PKG_VERSION");
        assert!(configs[0].contains(&format!("user-agent = \"KZA/{version}\"")));
        assert!(configs[0].contains("url = \"https://example.kz/a?b=\\\"c\\\"\""));
        assert!(configs[0].contains("request = \"PATCH\""));
        assert!(configs[0].contains("header = \"X-Tab: a\\tb\""));
        assert!(configs[0].contains("max-time = 2.500"));
        // HEAD: curl's own `head`, no body sent.
        let head = &configs[0][configs[0].find("max-time = 0.900").unwrap()..];
        assert!(head.contains("\nhead\n"), "{head}");
        assert!(
            !head.contains("request =") && !head.contains("data-binary"),
            "{head}"
        );
    }
}

/// The `@желі` library on top of `желі_сұрау`: `ал`, `жібер`, `json_ал`, `json_жібер`,
/// `сұрау`, headers by any case, an address with parameters, `тексер`, `желі_күту_мс`.
#[test]
fn the_network_library() {
    if !curl_installed() {
        return;
    }
    let base = server();
    let source = format!(
        r##"жүкте "@желі";
тұрақты сайт = "{base}";
тұрақты с = ал(сайт + "/hello");
жаз(с.мәртебе, с.денесі, с.сәтті_ме(), с.тақырып("CONTENT-LENGTH"));
тұрақты ж = json_ал(сайт + "/json");
жаз(ж.ал("курс").саны(), ж.ал("валюта").мәтіні(), ж.ал("тізім").ұзындық());
жаз(json_жібер(сайт + "/echo", json_нысан().орнат("аты", json_мәтін("Айгерім"))).денесі);
жаз(жібер(сайт + "/echo", "мәтін").денесі);
жаз(ал(параметрлермен(сайт + "/echo", {{"с": "алма", "q": "a b"}})).денесі.бөл("\n")[0]);
жаз(сұрау("DELETE", сайт + "/echo", {{"X-Name": "Ә"}}, "").денесі.бөл("\n")[1]);
байқа {{
    json_ал(сайт + "/status/404");
}} ұста (е) {{
    жаз(е);
}}
желі_күту_мс = 300;
байқа {{
    ал(сайт + "/slow");
}} ұста (е) {{
    жаз(е);
}}
жаз(қолжетімді_ма(сайт + "/hello", 5000), қолжетімді_ма(сайт + "/status/404", 5000), қолжетімді_ма("http://127.0.0.1:1/", 5000), қолжетімді_ма(сайт + "/slow", 300));
үшін адрес ішінде ["ftp://kza.kz", сайт + " /бос орын"] {{
    байқа {{
        қолжетімді_ма(адрес, 1000);
    }} ұста (е) {{
        жаз(е);
    }}
}}
байқа {{
    қолжетімді_ма(сайт, 0);
}} ұста (е) {{
    жаз(е);
}}
"##
    );
    let out = both_ways("net_library", &source, &[]);
    let version = env!("CARGO_PKG_VERSION");
    let expected = format!(
        "200 Сәлем, әлем! ақиқат 21\n\
         470.5 USD 2\n\
         POST /echo\nX-Name: \nContent-Type: application/json; charset=utf-8\nContent-Length: 27\nUser-Agent: KZA/{version}\n{{\"аты\":\"Айгерім\"}}\n\
         POST /echo\nX-Name: \nContent-Type: text/plain; charset=utf-8\nContent-Length: 10\nUser-Agent: KZA/{version}\nмәтін\n\
         GET /echo?%D1%81=%D0%B0%D0%BB%D0%BC%D0%B0&q=a%20b\n\
         X-Name: Ә\n\
         желі: сервер 404 қайтарды: табылмады\n\
         желі: күту уақыты бітті\n\
         ақиқат ақиқат жалған жалған\n\
         {}\n{}\n{}\n",
        kza::net::BAD_URL,
        kza::net::BAD_URL,
        kza::net::BAD_TIMEOUT,
    );
    assert_eq!(out, expected);
}

/// Requests in the background: the program goes on while they run (`желі_бастау`,
/// `желі_дайын_ба`, `желі_нәтиже`; `фонда` with `орындалғанда` / `қате_болғанда`), a number
/// is used once; in a window (`Қосымша`) a button starts a slow request and the frames go on
/// until its answer changes a label.
#[test]
fn requests_in_the_background() {
    if !curl_installed() {
        return;
    }
    let base = server();
    let console = format!(
        r##"жүкте "@желі";
тұрақты сайт = "{base}";
тұрақты баяу = желі_бастау("GET", сайт + "/wait", {{}}, "");
тұрақты тез = желі_бастау("GET", сайт + "/hello", {{}}, "");
айнымалы айналым = 0;
әзірге емес желі_дайын_ба(баяу) {{
    айналым += 1;
    күт(5);
}}
жаз(айналым > 3, желі_нәтиже(баяу)["дене"], желі_нәтиже(тез)["дене"]);
байқа {{
    желі_нәтиже(тез);
}} ұста (е) {{
    жаз(е);
}}
айнымалы келгені = "";
фонда_ал(сайт + "/wait").орындалғанда(функция(ж: Жауап) {{
    келгені = келгені + "баяу:" + ж.денесі + " ";
}});
фонда("POST", сайт + "/echo", {{}}, "x").орындалғанда(функция(ж: Жауап) {{
    келгені = келгені + "эхо:" + мәтінге(ж.мәртебе) + " ";
}});
фонда_ал("http://127.0.0.1:1/").орындалғанда(функция(ж: Жауап) {{
    келгені = келгені + "болмауы керек ";
}}).қате_болғанда(функция(қате: мәтін) {{
    келгені = келгені + "қате:" + қате + " ";
}});
әзірге фондағыларды_тексер() > 0 {{
    күт(5);
}}
жаз(келгені.бар_ма("баяу:кешікті"), келгені.бар_ма("эхо:200"), келгені.бар_ма("қате:желі: серверге қосылу мүмкін болмады"), келгені.бар_ма("болмауы"));
тұрақты с = фонда_ал(сайт + "/hello");
жаз(с.жауап().денесі, с.дайын_ба(), с.жауап().мәртебе);
"##
    );
    let out = both_ways("net_background", &console, &[]);
    assert_eq!(
        out,
        format!(
            "ақиқат кешікті Сәлем, әлем!\n{}2{}\nақиқат ақиқат ақиқат жалған\nСәлем, әлем! ақиқат 200\n",
            kza::net::NO_SUCH_BEFORE,
            kza::net::NO_SUCH_AFTER
        )
    );

    let window = format!(
        r##"жүкте "@терезе";
жүкте "@желі";
тұрақты жазу = жаңа Жазу("күтуде");
айнымалы кадрлар = 0;
кадр_сайын(функция() {{
    кадрлар += 1;
}});
тұрақты қосымша = жаңа Қосымша("Фон", 300, 160);
тұрақты батырма = жаңа Батырма("Жүкте", функция() {{
    жазу.мәтіні = "жүктелуде";
    фонда_ал("{base}/wait").орындалғанда(функция(ж: Жауап) {{
        жазу.мәтіні = ж.денесі;
        қосымша.жап();
    }});
}});
қосымша.қос(жазу);
қосымша.қос(батырма);
қосымша.іске_қос();
жаз(жазу.мәтіні, кадрлар > 5);
"##
    );
    let script = work_dir().join("net-window.txt");
    std::fs::write(
        &script,
        "2 тінтуір 150 64\n2 басу\n3 жіберу\n10000000 тінтуір 0 0\n",
    )
    .unwrap();
    let out = both_ways(
        "net_window",
        &window,
        &[("KZA_UI_HEADLESS", script.to_str().unwrap())],
    );
    assert_eq!(out, "кешікті ақиқат\n");
}
