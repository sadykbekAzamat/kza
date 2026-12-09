//! The system's file dialogs: `файл_ашу_терезесі(сүзгі)`, `файл_сақтау_терезесі(атауы)`,
//! `бума_таңдау_терезесі()` give the chosen path, or `""` when the user cancels.
//!
//! - macOS: `NSOpenPanel` / `NSSavePanel` (`ui::macos::dialog`), on the main thread;
//! - Windows: `GetOpenFileNameW` / `GetSaveFileNameW` / `SHBrowseForFolderW`;
//! - Linux and other Unix: `zenity`, else `kdialog` (`KZA_DIALOG_PROGRAM` picks one);
//! - the playground: the page asks for a file (`set_dialog_host`); a file to save and a folder
//!   are under `/жүктеу`, whose files the browser downloads.
//!
//! `KZA_DIALOG_ANSWERS=<file>`: no dialog opens; each line of the file answers the next one (an
//! empty line: cancelled) — for tests. With `KZA_UI_TRACE` each dialog is printed.

/// A dialog the program asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    /// Open a file; the extensions it may have (`["txt", "md"]`), all when empty.
    Open(Vec<String>),
    /// Save a file; the name it suggests.
    Save(String),
    /// Choose a folder.
    Folder,
}

pub const NO_DIALOG: &str = "файл терезесі ашылмады: Linux-та zenity не kdialog керек";
pub const NO_ANSWERS: &str = "KZA_DIALOG_ANSWERS: жауаптар файлы оқылмады";

impl Dialog {
    /// `сүзгі`: extensions apart by spaces, commas or semicolons, with or without `*.`.
    pub fn open(filter: &str) -> Dialog {
        let extensions = filter
            .split([' ', ',', ';'])
            .map(|e| e.trim_start_matches('*').trim_start_matches('.'))
            .filter(|e| !e.is_empty() && *e != "*")
            .map(str::to_string)
            .collect();
        Dialog::Open(extensions)
    }

    /// How `KZA_UI_TRACE` prints it.
    pub fn words(&self) -> String {
        match self {
            Dialog::Open(extensions) => format!("диалог ашу {}", extensions.join(" ")),
            Dialog::Save(name) => format!("диалог сақтау {name}"),
            Dialog::Folder => "диалог бума".into(),
        }
    }
}

/// Answers from `KZA_DIALOG_ANSWERS`, taken in order.
static ANSWERS: std::sync::Mutex<Option<std::collections::VecDeque<String>>> =
    std::sync::Mutex::new(None);

/// The dialog's answer: a path, `""` when cancelled; an error when no dialog can open.
pub fn ask(dialog: Dialog) -> Result<String, String> {
    if std::env::var_os("KZA_UI_TRACE").is_some_and(|v| !v.is_empty()) {
        eprintln!("{}", dialog.words());
    }
    if let Some(path) = std::env::var_os("KZA_DIALOG_ANSWERS").filter(|v| !v.is_empty()) {
        let mut answers = ANSWERS.lock().unwrap_or_else(|e| e.into_inner());
        if answers.is_none() {
            let text = std::fs::read_to_string(path).map_err(|_| NO_ANSWERS.to_string())?;
            *answers = Some(text.lines().map(str::to_string).collect());
        }
        return Ok(answers
            .as_mut()
            .and_then(|a| a.pop_front())
            .unwrap_or_default());
    }
    #[cfg(target_family = "wasm")]
    return page(dialog);
    #[cfg(not(target_family = "wasm"))]
    {
        // `kzrunb run`: the window's (main) thread shows it, as macOS wants.
        #[cfg(any(unix, windows))]
        if let Some(host) = crate::ui::host::sender() {
            let (reply, answer) = std::sync::mpsc::channel();
            if host
                .send(crate::ui::host::Request::Dialog(dialog.clone(), reply))
                .is_ok()
            {
                return answer.recv().unwrap_or_else(|_| Ok(String::new()));
            }
        }
        show(&dialog)
    }
}

/// Shows the dialog here and now (on the main thread on macOS).
#[cfg(not(target_family = "wasm"))]
pub fn show(dialog: &Dialog) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    if std::env::var("KZA_DIALOG_PROGRAM").map_or(true, |p| p.is_empty()) {
        return Ok(crate::ui::macos::dialog(dialog).unwrap_or_default());
    }
    #[cfg(windows)]
    return Ok(crate::ui::windows::dialog(dialog).unwrap_or_default());
    #[cfg(not(windows))]
    unix_program(dialog)
}

/// `zenity` or `kdialog` (`KZA_DIALOG_PROGRAM`: that one): its output is the path, an exit
/// code other than 0 a cancel.
#[cfg(all(not(windows), not(target_family = "wasm")))]
fn unix_program(dialog: &Dialog) -> Result<String, String> {
    let chosen = std::env::var("KZA_DIALOG_PROGRAM")
        .ok()
        .filter(|p| !p.is_empty());
    let programs: Vec<String> = match chosen {
        Some(p) => vec![p],
        None => vec!["zenity".into(), "kdialog".into()],
    };
    for program in programs {
        let kdialog = program.rsplit('/').next() == Some("kdialog");
        let args = if kdialog {
            kdialog_args(dialog)
        } else {
            zenity_args(dialog)
        };
        match std::process::Command::new(&program)
            .args(&args)
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
        {
            Ok(out) if out.status.success() => {
                let text = String::from_utf8_lossy(&out.stdout);
                return Ok(text.trim_end_matches(['\n', '\r']).to_string());
            }
            Ok(_) => return Ok(String::new()),
            Err(_) => continue,
        }
    }
    Err(NO_DIALOG.into())
}

/// zenity's arguments (also what `runtime/kza_dialog.c` passes).
pub fn zenity_args(dialog: &Dialog) -> Vec<String> {
    let mut args = vec!["--file-selection".to_string()];
    match dialog {
        Dialog::Open(extensions) if !extensions.is_empty() => {
            let patterns: Vec<String> = extensions.iter().map(|e| format!("*.{e}")).collect();
            args.push(format!("--file-filter={}", patterns.join(" ")));
        }
        Dialog::Open(_) => {}
        Dialog::Save(name) => {
            args.push("--save".into());
            args.push("--confirm-overwrite".into());
            args.push(format!("--filename={name}"));
        }
        Dialog::Folder => args.push("--directory".into()),
    }
    args
}

/// kdialog's arguments.
pub fn kdialog_args(dialog: &Dialog) -> Vec<String> {
    match dialog {
        Dialog::Open(extensions) => {
            let patterns: Vec<String> = extensions.iter().map(|e| format!("*.{e}")).collect();
            let mut args = vec!["--getopenfilename".to_string(), ".".into()];
            if !patterns.is_empty() {
                args.push(patterns.join(" "));
            }
            args
        }
        Dialog::Save(name) => vec!["--getsavefilename".into(), name.clone()],
        Dialog::Folder => vec!["--getexistingdirectory".into(), ".".into()],
    }
}

/// Where the playground's page answers: `ask(kind, argument)` gives JSON — `{"name": …,
/// "data": "<base64>"}` for a file, `{"cancel": true}`, or `{"unavailable": true}`.
#[derive(Clone, Copy)]
pub struct DialogHost {
    pub ask: fn(kind: &str, argument: &str) -> String,
}

static DIALOG_HOST: std::sync::OnceLock<DialogHost> = std::sync::OnceLock::new();

/// The playground's page (the first call counts).
pub fn set_dialog_host(host: DialogHost) {
    let _ = DIALOG_HOST.set(host);
}

pub const PAGE_UNAVAILABLE: &str =
    "файл терезесі ашылмады: бұл браузерде бет бағдарламамен жад бөлісе алмайды";

/// The playground: a chosen file goes to `/жүктелген/<name>`; saving and folders use
/// `/жүктеу`, whose files the page downloads.
#[cfg(target_family = "wasm")]
fn page(dialog: Dialog) -> Result<String, String> {
    match dialog {
        Dialog::Save(name) => {
            let name = name.rsplit(['/', '\\']).next().unwrap_or("").to_string();
            Ok(format!(
                "{}/{}",
                crate::files::DOWNLOADS,
                if name.is_empty() { "файл" } else { &name }
            ))
        }
        Dialog::Folder => Ok(crate::files::DOWNLOADS.to_string()),
        Dialog::Open(extensions) => {
            let Some(host) = DIALOG_HOST.get() else {
                return Err(PAGE_UNAVAILABLE.into());
            };
            let answer = (host.ask)("ашу", &extensions.join(" "));
            let Some(crate::json::Json::Object(fields)) = crate::json::parse(&answer) else {
                return Ok(String::new());
            };
            let field = |key: &str| fields.iter().find(|(k, _)| k == key).map(|(_, v)| v);
            if field("unavailable").is_some() {
                return Err(PAGE_UNAVAILABLE.into());
            }
            let (Some(crate::json::Json::String(name)), Some(crate::json::Json::String(data))) =
                (field("name"), field("data"))
            else {
                return Ok(String::new());
            };
            let name = name.rsplit(['/', '\\']).next().unwrap_or("файл");
            let path = format!("{}/{name}", crate::files::UPLOADS);
            crate::files::put(
                &path,
                &crate::files::base64_decode(data).unwrap_or_default(),
            )?;
            Ok(path)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_and_arguments() {
        assert_eq!(
            Dialog::open("*.txt; md, .png"),
            Dialog::Open(vec!["txt".into(), "md".into(), "png".into()])
        );
        assert_eq!(Dialog::open(" * *.* "), Dialog::Open(vec![]));
        assert_eq!(
            zenity_args(&Dialog::open("txt md")),
            ["--file-selection", "--file-filter=*.txt *.md"]
        );
        assert_eq!(
            zenity_args(&Dialog::Save("а.txt".into())),
            [
                "--file-selection",
                "--save",
                "--confirm-overwrite",
                "--filename=а.txt"
            ]
        );
        assert_eq!(
            kdialog_args(&Dialog::Folder),
            ["--getexistingdirectory", "."]
        );
        assert_eq!(Dialog::open("").words(), "диалог ашу ");
    }
}
