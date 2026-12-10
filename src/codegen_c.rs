//! C backend: turns KIR into one self-contained C file that any C compiler can build.
//!
//! The generated program must behave exactly like the interpreter: the same output, the same
//! error messages and exit code. `tests/native.rs` runs both and compares them.
//!
//! Evaluation order: KZA evaluates left to right, but C leaves the order of operands and
//! arguments unspecified. So every sub-expression is computed into its own temporary, one C
//! statement at a time; the C compiler optimizes the temporaries away. Only literals are used
//! in place.
//!
//! Lists are `kza_list *` holding elements of one C type. For every list type the program
//! uses (`тізім<тізім<мәтін>>`, …) the generator writes a function that shows it as text and
//! one that compares two lists.
//!
//! Objects are pointers to C structs of their fields (`kza_c0 *`, `NULL` for `бос`). A new
//! object runs its field initializer function, then its constructor.
//!
//! Closures: a variable used by a nested function (`captured` in KIR) lives in a *frame*, a
//! heap struct created each time the block that declares it is entered — so every loop
//! iteration gets its own variable, as in the interpreter. A frame points to the frame of the
//! enclosing block. A function declared where frames exist takes that frame as its first
//! parameter, `env`, and reaches outer variables by following parent pointers; how many
//! steps is known at compile time.
//!
//! Function values are `kza_fn *`: a "trampoline" with one calling convention for every
//! function of a type, the environment, and the object of a method taken as a value.
//!
//! Memory: the runtime's garbage collector finds live values by scanning the stack and the
//! registers, so the generated code needs no bookkeeping. The generator only writes
//! `kza_mark_globals`, which shows the collector the global variables that hold pointers.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;

use crate::error::{ErrorKind, KzaError};
use crate::files;
use crate::interpreter;
use crate::ir::{
    BinaryOp, ClassId, CmpKind, Comparison, Conversion, EqKind, Expr, ExprKind, FnId, FnType,
    LibOp, LocalId, Module, Place, Stmt, Type, UnaryOp, VarRef, MAIN,
};
use crate::stdlib;
use crate::token::Span;
use crate::value::{Builtin, MAX_DISPLAY_DEPTH};
use crate::Sources;

const RUNTIME: &str = include_str!("../runtime/kza_runtime.c");

type Result<T> = std::result::Result<T, KzaError>;

/// Generates the C program for a checked module. The program's files are embedded for
/// run-time error messages.
pub fn generate(module: &Module, sources: &Sources) -> Result<String> {
    // The runtime gets a file number in the bits of a line from 24 up (Span::packed_line).
    if sources.files.len() > 120 {
        return Err(KzaError::new(
            ErrorKind::Unsupported,
            "Компиляция шектеуі: бағдарлама 120-дан көп файлдан тұрады",
            Span::new(1, 1),
        ));
    }
    let file_name = sources.files[0].path.as_str();
    let mut gen = Gen {
        module,
        body: String::new(),
        indent: 0,
        temps: 0,
        func: MAIN,
        lists: BTreeMap::new(),
        dicts: BTreeMap::new(),
        frame_parents: Vec::new(),
        frame_structs: String::new(),
        frame_of_local: HashMap::new(),
        home: HashMap::new(),
        frames: Vec::new(),
        values: BTreeSet::new(),
        bound: BTreeSet::new(),
        tries: Vec::new(),
        loops: 0,
        volatile_locals: false,
        uses_ui: false,
        uses_net: false,
        uses_json: false,
        uses_dialog: false,
        uses_clipboard: false,
        uses_system: false,
        uses_media: false,
        uses_camera: false,
        uses_microphone: false,
        uses_args: false,
    };
    // Functions in order: a function's enclosing function comes first, and records where the
    // functions it declares live (their `env`).
    let mut functions = String::new();
    let mut prototypes = String::new();
    for i in 0..module.functions.len() {
        let id = FnId(i);
        let (signature, body) = gen.function(id)?;
        let name = &module.function(id).name;
        writeln!(prototypes, "{signature};").unwrap();
        writeln!(
            functions,
            "/* {} */\n{signature} {{\n{body}}}\n",
            comment(name)
        )
        .unwrap();
    }
    let trampolines = gen.trampolines(&mut prototypes)?;

    // List helpers; writing one may ask for the helpers of its element type.
    let mut helper_prototypes = String::new();
    let mut helpers = String::new();
    let mut written = BTreeSet::new();
    loop {
        let lists: Vec<(String, Type)> = gen
            .lists
            .iter()
            .filter(|(name, _)| !written.contains(*name))
            .map(|(name, elem)| (name.clone(), elem.clone()))
            .collect();
        let dicts: Vec<(String, (Type, Type))> = gen
            .dicts
            .iter()
            .filter(|(name, _)| !written.contains(*name))
            .map(|(name, types)| (name.clone(), types.clone()))
            .collect();
        if lists.is_empty() && dicts.is_empty() {
            break;
        }
        for (name, elem) in lists {
            let (prototype, code) = gen.list_helpers(&name, &elem)?;
            helper_prototypes.push_str(&prototype);
            helpers.push_str(&code);
            written.insert(name);
        }
        for (name, (key, value)) in dicts {
            let (prototype, code) = gen.dict_helpers(&name, &key, &value);
            helper_prototypes.push_str(&prototype);
            helpers.push_str(&code);
            written.insert(name);
        }
    }

    // Objects are structs of their fields. An object starts with its class (kza_class_info);
    // a subclass's struct starts with its parent's struct (`base`), so a pointer to it is
    // also a pointer to the parent's part. Object references are `void *`.
    let mut structs = String::new();
    for (i, class) in module.classes.iter().enumerate() {
        if !class.is_interface {
            writeln!(
                structs,
                "typedef struct kza_c{i} kza_c{i}; /* {} */",
                comment(&class.name)
            )
            .unwrap();
        }
    }
    for i in parents_first(module) {
        let class = &module.classes[i];
        writeln!(structs, "struct kza_c{i} {{").unwrap();
        let own_from = match class.parent {
            Some(parent) => {
                writeln!(structs, "    kza_c{} base;", parent.0).unwrap();
                module.class(parent).fields.len()
            }
            None => {
                writeln!(structs, "    const kza_class_info *kza_class;").unwrap();
                0
            }
        };
        for (j, field) in class.fields.iter().enumerate().skip(own_from) {
            let ty = c_type(&field.ty);
            writeln!(structs, "    {ty} f{j}; /* {} */", comment(&field.name)).unwrap();
        }
        writeln!(structs, "}};").unwrap();
        writeln!(
            structs,
            "static const kza_class_info kza_info{i} = {{{i}, {}}};",
            c_string(&class.name)
        )
        .unwrap();
    }

    // Globals, and the function that shows the garbage collector the ones holding pointers.
    let mut globals = String::new();
    let mut mark_globals = String::from("static void kza_mark_globals(void) {\n");
    for (i, global) in module.globals.iter().enumerate() {
        let ty = c_type(&global.ty);
        writeln!(globals, "static {ty} g{i}; /* {} */", comment(&global.name)).unwrap();
        writeln!(globals, "static bool g{i}_set;").unwrap();
        if holds_pointers(&global.ty) {
            writeln!(mark_globals, "    kza_mark_range(&g{i}, sizeof g{i});").unwrap();
        }
    }
    mark_globals.push_str("}\n");
    globals.push_str(&mark_globals);

    let mut c = String::new();
    writeln!(
        c,
        "/* Generated by kzrunb {} from {} - do not edit.\n * \
         Build: cc -O2 -o program program.c -lm   (MSVC: cl /O2 /utf-8 program.c) */\n",
        crate::VERSION,
        comment(file_name)
    )
    .unwrap();
    if gen.uses_ui {
        // The program draws: the runtime prepares for a window (on Windows, a GUI program).
        c.push_str("#define KZA_UI 1\n");
    }
    if gen.uses_clipboard {
        // A headless window's script can put text on the program's own clipboard.
        c.push_str("#define KZA_CLIP 1\n");
    }
    if gen.uses_camera {
        c.push_str(CAMERA_MARK);
    }
    if gen.uses_microphone {
        c.push_str(MICROPHONE_MARK);
    }
    c.push_str(&constants(sources));
    c.push('\n');
    c.push_str(RUNTIME);
    if gen.uses_ui || gen.uses_clipboard || gen.uses_system || gen.uses_media {
        // The X11 connection: windows, the clipboard and the screen's size on Linux.
        c.push_str(X11_RUNTIME);
    }
    if gen.uses_ui || gen.uses_media {
        // A camera's frame is a picture: the drawing runtime's pictures, PNG and frames (a
        // program with a camera but no window stays a console program on Windows).
        c.push_str(&ui_runtime());
    }
    if gen.uses_media {
        c.push_str(&media_runtime());
    }
    if gen.uses_net {
        c.push_str(&net_runtime());
    }
    if gen.uses_json {
        c.push_str(&json_runtime());
    }
    if gen.uses_dialog {
        c.push_str(&dialog_runtime());
    }
    if gen.uses_clipboard {
        c.push_str(&clipboard_runtime());
    }
    if gen.uses_system {
        c.push_str(&system_runtime());
    }
    c.push_str(
        "\n/* ---------------------------------------------------------------- program */\n\n",
    );
    for part in [
        &structs,
        &gen.frame_structs,
        &globals,
        &helper_prototypes,
        &prototypes,
        &helpers,
        &functions,
        &trampolines,
    ] {
        c.push_str(part);
        c.push('\n');
    }
    // `аргументтер()`: main keeps argc and argv; other programs take none.
    let (params, keep) = if gen.uses_args {
        (
            "int argc, char **argv",
            "    kza_sys_argc = argc;\n    kza_sys_argv = argv;\n",
        )
    } else {
        ("void", "")
    };
    if gen.uses_ui {
        // A window still open when the program ends stays until the user closes it.
        writeln!(
            c,
            "int main({params}) {{\n{keep}    int code = kza_main({});\n    kza_ui_finish();\n    return code;\n}}",
            fn_name(MAIN)
        )
        .unwrap();
    } else {
        writeln!(
            c,
            "int main({params}) {{\n{keep}    return kza_main({});\n}}",
            fn_name(MAIN)
        )
        .unwrap();
    }
    Ok(c)
}

/// The definitions the runtime expects before it (see `runtime/kza_runtime.c`).
fn constants(sources: &Sources) -> String {
    let mut c = String::from("#define KZA_GENERATED 1\n");
    let mut names = Vec::new();
    let mut texts = Vec::new();
    let mut lengths = Vec::new();
    for (i, file) in sources.files.iter().enumerate() {
        writeln!(c, "{}", byte_array(&format!("KZA_SOURCE_{i}"), &file.text)).unwrap();
        names.push(c_string(&file.path));
        texts.push(format!("KZA_SOURCE_{i}"));
        lengths.push(file.text.len().to_string());
    }
    writeln!(
        c,
        "static const char *const KZA_FILES[] = {{{}}};",
        names.join(", ")
    )
    .unwrap();
    writeln!(
        c,
        "static const unsigned char *const KZA_SOURCES[] = {{{}}};",
        texts.join(", ")
    )
    .unwrap();
    writeln!(
        c,
        "static const unsigned long KZA_SOURCE_LENS[] = {{{}}};",
        lengths.join(", ")
    )
    .unwrap();
    writeln!(c, "#define KZA_MAX_DEPTH {}", interpreter::MAX_CALL_DEPTH).unwrap();
    writeln!(c, "#define KZA_MAX_RANGE {}", interpreter::MAX_RANGE_LIST).unwrap();
    let texts = [
        ("KZA_TITLE_RUNTIME", ErrorKind::Runtime.title().to_string()),
        ("KZA_TITLE_TYPE", ErrorKind::Type.title().to_string()),
        ("KZA_MSG_DIV_ZERO", interpreter::DIVISION_BY_ZERO.into()),
        ("KZA_MSG_OVERFLOW", interpreter::INTEGER_OVERFLOW.into()),
        ("KZA_MSG_DEPTH", interpreter::call_depth_message()),
        ("KZA_MSG_INDEX", interpreter::INDEX_OUT_OF_RANGE.into()),
        ("KZA_MSG_RANGE", interpreter::RANGE_TOO_LARGE.into()),
        ("KZA_MSG_FLOAT_TO_INT", interpreter::NOT_AN_INTEGER.into()),
        (
            "KZA_MSG_STR_TO_INT",
            interpreter::TEXT_NOT_AN_INTEGER.into(),
        ),
        ("KZA_MSG_STR_TO_FLOAT", interpreter::TEXT_NOT_A_FLOAT.into()),
        ("KZA_WORD_TRUE", "ақиқат".into()),
        ("KZA_WORD_FALSE", "жалған".into()),
        ("KZA_WORD_NULL", "бос".into()),
        (
            "KZA_MSG_PRESS_ENTER",
            "Бағдарлама аяқталды. Терезені жабу үшін Enter басыңыз.".into(),
        ),
        ("KZA_MSG_RANGE_BOUNDS", stdlib::RANGE_OUT_OF_BOUNDS.into()),
        ("KZA_MSG_RANDOM", stdlib::RANDOM_EMPTY_RANGE.into()),
        ("KZA_NAME_RANDOM", Builtin::Random.name().into()),
        ("KZA_MSG_NEG_EXP", stdlib::NEGATIVE_EXPONENT.into()),
        ("KZA_MSG_FILE_READ", stdlib::FILE_CANNOT_READ.into()),
        ("KZA_MSG_FILE_UTF8", stdlib::FILE_NOT_UTF8.into()),
        ("KZA_MSG_FILE_WRITE", stdlib::FILE_CANNOT_WRITE.into()),
        ("KZA_MSG_FILE_NOT_FOUND", files::NOT_FOUND.into()),
        ("KZA_MSG_FILE_NO_PERMISSION", files::NO_PERMISSION.into()),
        ("KZA_MSG_FILE_NO_FOLDER", files::NO_FOLDER.into()),
        ("KZA_MSG_FILE_NOT_A_FOLDER", files::NOT_A_FOLDER.into()),
        ("KZA_MSG_FILE_NOT_A_FILE", files::NOT_A_FILE.into()),
        ("KZA_MSG_FILE_NOT_EMPTY", files::NOT_EMPTY.into()),
        ("KZA_MSG_FILE_CANNOT_CREATE", files::CANNOT_CREATE.into()),
        ("KZA_MSG_FILE_CANNOT_LIST", files::CANNOT_LIST.into()),
        ("KZA_MSG_FILE_CANNOT_DELETE", files::CANNOT_DELETE.into()),
        ("KZA_MSG_FILE_CANNOT_RENAME", files::CANNOT_RENAME.into()),
        ("KZA_MSG_FILE_BAD_NAME", files::BAD_NAME.into()),
        ("KZA_MSG_FILE_NO_HOME", files::NO_HOME.into()),
        ("KZA_MSG_DICT_NO_KEY", stdlib::DICT_NO_KEY.into()),
        ("KZA_WORD_OBJECT", " нысаны>".into()),
    ];
    for (name, text) in texts {
        writeln!(c, "static const char {name}[] = {};", c_string(&text)).unwrap();
    }
    c
}

/// Drawing and windows, for programs that use them: the messages `ui::session` gives, the
/// font, and the C runtime parts (docs/UI.md).
fn ui_runtime() -> String {
    use crate::ui::{font, render, session};
    let mut c = String::from(
        "\n/* ---------------------------------------------------------------- drawing */\n\n",
    );
    for (name, text) in [
        ("KZA_MSG_UI_NO_WINDOW", session::NO_WINDOW),
        ("KZA_MSG_UI_TWICE", session::WINDOW_TWICE),
        ("KZA_MSG_UI_BAD_SIZE", session::BAD_SIZE),
        ("KZA_MSG_UI_BAD_COLOR", session::BAD_COLOR),
        ("KZA_MSG_UI_BAD_KEY", session::BAD_KEY),
        ("KZA_MSG_UI_NO_BACKEND", session::NO_BACKEND),
        ("KZA_MSG_UI_BAD_WAIT", session::BAD_WAIT),
        ("KZA_MSG_UI_NO_SUCH_WINDOW", session::NO_SUCH_WINDOW),
        ("KZA_MSG_UI_BAD_SCRIPT", session::BAD_SCRIPT),
        ("KZA_MSG_UI_NO_SCRIPT", session::NO_SCRIPT),
        ("KZA_WORD_UI_FRAME", "кадр"),
        ("KZA_MSG_UI_FRAMELESS_LATE", session::FRAMELESS_LATE),
        ("KZA_MSG_IMG_PREFIX", crate::ui::image::PREFIX),
        ("KZA_MSG_IMG_CANNOT_READ", crate::ui::image::CANNOT_READ),
        ("KZA_MSG_IMG_NOT_PNG", crate::ui::image::NOT_PNG),
        ("KZA_MSG_IMG_BROKEN", crate::ui::image::BROKEN),
        ("KZA_MSG_IMG_TOO_BIG", crate::ui::image::TOO_BIG),
        ("KZA_CAM_PREFIX", crate::media::PREFIX),
        ("KZA_MSG_CAM_NOT_ON", crate::media::NOT_ON),
        ("KZA_MSG_CAM_NOT_A_CAMERA", crate::media::NOT_A_CAMERA),
    ] {
        writeln!(c, "static const char {name}[] = {};", c_string(text)).unwrap();
    }
    c.push_str(&icon_array(crate::icon::kza_png()));
    c.push_str(&font::c_array());
    c.push_str(font::C_SOURCE);
    c.push_str(render::C_SOURCE);
    c.push_str(IMAGE_RUNTIME);
    c.push_str(UI_RUNTIME);
    c
}

const UI_RUNTIME: &str = include_str!("../runtime/kza_ui.c");
const MEDIA_RUNTIME: &str = include_str!("../runtime/kza_media.c");
/// In generated C: the program turns a camera on (0.10).
pub const CAMERA_MARK: &str = "#define KZA_USES_CAMERA 1\n";
/// In generated C: the program records the microphone (0.10).
pub const MICROPHONE_MARK: &str = "#define KZA_USES_MICROPHONE 1\n";

/// Cameras (0.10, docs/MEDIA.md): the messages of `src/media`, then `runtime/kza_media.c`.
fn media_runtime() -> String {
    use crate::media;
    let mut c = String::from(
        "\n/* ---------------------------------------------------------------- cameras */\n\n",
    );
    for (name, text) in [
        ("KZA_MSG_CAM_NONE", media::NO_CAMERA),
        ("KZA_MSG_CAM_NO_SUCH", media::NO_SUCH_CAMERA),
        ("KZA_MSG_CAM_NO_FRAME", media::NO_FRAME),
        ("KZA_MSG_CAM_NO_PERMISSION", media::NO_PERMISSION),
        ("KZA_MSG_CAM_FAILED", media::FAILED),
        ("KZA_CAM_FAKE_NAME", media::FAKE_NAME),
        ("KZA_MSG_MIC_NONE", media::sound::NO_MICROPHONE),
        ("KZA_MSG_MIC_NO_PERMISSION", media::sound::MIC_NO_PERMISSION),
        ("KZA_MSG_MIC_FAILED", media::sound::MIC_FAILED),
        ("KZA_MSG_SND_BUSY", media::sound::BUSY),
        ("KZA_MSG_SND_NOT_WAV", media::sound::NOT_WAV),
        ("KZA_MSG_SND_WAV_KIND", media::sound::WAV_KIND),
        ("KZA_MSG_SND_FAILED", media::sound::PLAY_FAILED),
        ("KZA_MSG_SND_TOOLS", media::sound::NO_SOUND_TOOLS),
        ("KZA_MSG_SND_FAKE_BAD", media::sound::FAKE_BAD),
    ] {
        writeln!(c, "static const char {name}[] = {};", c_string(text)).unwrap();
    }
    writeln!(
        c,
        "#define KZA_CAM_FAKE_WIDTH {}\n#define KZA_CAM_FAKE_HEIGHT {}",
        media::FAKE_WIDTH,
        media::FAKE_HEIGHT
    )
    .unwrap();
    c.push_str(MEDIA_RUNTIME);
    c
}
const X11_RUNTIME: &str = include_str!("../runtime/kza_x11.c");
const IMAGE_RUNTIME: &str = include_str!("../runtime/kza_image.c");

const ICON_START: &str = "/* the program's icon (PNG) */\n";
const ICON_END: &str = "/* end of the icon */\n";

/// `kza_icon_png`: the icon of a program that draws (the macOS Dock, a Linux window's
/// `_NET_WM_ICON`; Windows takes it from the resource instead).
fn icon_array(png: &[u8]) -> String {
    let mut c =
        format!("{ICON_START}#ifndef _WIN32\nstatic const unsigned char kza_icon_png[] = {{");
    for (i, b) in png.iter().enumerate() {
        if i % 24 == 0 {
            c.push_str("\n   ");
        }
        write!(c, " {b},").unwrap();
    }
    c.push_str("\n};\n#endif\n");
    c.push_str(ICON_END);
    c
}

/// Puts another icon (a PNG) into generated C code (`kzrunb build --icon`).
pub fn set_icon(c_code: &mut String, png: &[u8]) {
    if let (Some(start), Some(end)) = (c_code.find(ICON_START), c_code.find(ICON_END)) {
        c_code.replace_range(start..end + ICON_END.len(), &icon_array(png));
    }
}

/// HTTP requests (docs/NET.md): the messages of `src/net.rs`, then `runtime/kza_net.c`.
fn net_runtime() -> String {
    use crate::net;
    let mut c = String::from(
        "\n/* ---------------------------------------------------------------- network */\n\n",
    );
    for (name, text) in [
        ("KZA_MSG_NET_NO_CURL", net::NO_CURL),
        ("KZA_MSG_NET_BAD_METHOD", net::BAD_METHOD),
        ("KZA_MSG_NET_BAD_URL", net::BAD_URL),
        ("KZA_MSG_NET_BAD_HEADER", net::BAD_HEADER),
        ("KZA_MSG_NET_BAD_TIMEOUT", net::BAD_TIMEOUT),
        ("KZA_MSG_NET_NOT_TEXT", net::NOT_TEXT),
        ("KZA_MSG_NET_NO_RESPONSE", net::NO_RESPONSE),
        ("KZA_MSG_NET_NO_TEMP", net::NO_TEMP),
        ("KZA_MSG_NET_FAILED", net::FAILED),
        ("KZA_MSG_NET_NO_SUCH_BEFORE", net::NO_SUCH_BEFORE),
        ("KZA_MSG_NET_NO_SUCH_AFTER", net::NO_SUCH_AFTER),
        ("KZA_WORD_NET_STATUS", net::KEYS[0]),
        ("KZA_WORD_NET_HEADERS", net::KEYS[1]),
        ("KZA_WORD_NET_BODY", net::KEYS[2]),
    ] {
        writeln!(c, "static const char {name}[] = {};", c_string(text)).unwrap();
    }
    writeln!(
        c,
        "static const char KZA_NET_USER_AGENT[] = {};",
        c_string(&format!("KZA/{}", crate::VERSION))
    )
    .unwrap();
    writeln!(c, "#define KZA_NET_MAX_BODY {}", net::MAX_BODY).unwrap();
    c.push_str("/* curl's exit codes with a message of their own (net::FAILURES). */\n");
    c.push_str("static const char *kza_net_failure_text(int code) {\n    switch (code) {\n");
    for (codes, message) in net::FAILURES {
        for code in codes {
            writeln!(c, "    case {code}:").unwrap();
        }
        writeln!(c, "        return {};", c_string(message)).unwrap();
    }
    c.push_str("    }\n    return NULL;\n}\n");
    c.push_str(NET_RUNTIME);
    c
}

const NET_RUNTIME: &str = include_str!("../runtime/kza_net.c");

/// The JSON tokenizer for `@json`: the messages of `src/json.rs`, then `runtime/kza_json.c`.
fn json_runtime() -> String {
    use crate::json;
    let mut c = String::from(
        "\n/* ---------------------------------------------------------------- JSON */\n\n",
    );
    for (name, text) in [
        ("KZA_MSG_JSON_ERROR", json::JSON_ERROR),
        ("KZA_MSG_JSON_UNCLOSED", json::UNCLOSED),
        ("KZA_MSG_JSON_BAD_ESCAPE", json::BAD_ESCAPE),
        ("KZA_MSG_JSON_BAD_UNICODE", json::BAD_UNICODE),
        ("KZA_MSG_JSON_CONTROL", json::CONTROL),
        ("KZA_MSG_JSON_BAD_NUMBER", json::BAD_NUMBER),
        ("KZA_MSG_JSON_UNEXPECTED", json::UNEXPECTED),
    ] {
        writeln!(c, "static const char {name}[] = {};", c_string(text)).unwrap();
    }
    c.push_str(JSON_RUNTIME);
    c
}

const JSON_RUNTIME: &str = include_str!("../runtime/kza_json.c");

/// File dialogs: the messages of `src/dialogs.rs`, then `runtime/kza_dialog.c`.
fn dialog_runtime() -> String {
    use crate::dialogs;
    let mut c = String::from(
        "\n/* ---------------------------------------------------------------- dialogs */\n\n",
    );
    let open = dialogs::Dialog::Open(Vec::new()).words();
    let save = dialogs::Dialog::Save(String::new()).words();
    for (name, text) in [
        ("KZA_MSG_DIALOG_NONE", dialogs::NO_DIALOG),
        ("KZA_MSG_DIALOG_NO_ANSWERS", dialogs::NO_ANSWERS),
        ("KZA_WORD_DIALOG_OPEN", open.as_str()),
        ("KZA_WORD_DIALOG_SAVE", save.as_str()),
        ("KZA_WORD_DIALOG_FOLDER", "диалог бума"),
    ] {
        writeln!(c, "static const char {name}[] = {};", c_string(text)).unwrap();
    }
    c.push_str(DIALOG_RUNTIME);
    c
}

const DIALOG_RUNTIME: &str = include_str!("../runtime/kza_dialog.c");

/// The clipboard: the messages of `src/clipboard.rs`, then `runtime/kza_clip.c`.
fn clipboard_runtime() -> String {
    use crate::clipboard;
    let mut c = String::from(
        "\n/* ---------------------------------------------------------------- clipboard */\n\n",
    );
    for (name, text) in [
        ("KZA_MSG_CLIP_BUSY", clipboard::BUSY),
        ("KZA_MSG_CLIP_NOT_WRITTEN", clipboard::NOT_WRITTEN),
        ("KZA_MSG_CLIP_UNAVAILABLE", clipboard::UNAVAILABLE),
        ("KZA_MSG_CLIP_NO_SERVER", clipboard::NO_SERVER),
        ("KZA_MSG_CLIP_TOO_LONG", clipboard::TOO_LONG),
        ("KZA_WORD_CLIP", "буфер "),
    ] {
        writeln!(c, "static const char {name}[] = {};", c_string(text)).unwrap();
    }
    c.push_str(CLIPBOARD_RUNTIME);
    c
}

const CLIPBOARD_RUNTIME: &str = include_str!("../runtime/kza_clip.c");

/// The system: the names `KZA_SYSTEM` knows and the messages of `src/system.rs`, then
/// `runtime/kza_system.c`.
fn system_runtime() -> String {
    use crate::system;
    let mut c = String::from(
        "\n/* ---------------------------------------------------------------- system */\n\n",
    );
    for (name, text) in [
        ("KZA_MSG_SYS_NO_FAKES", system::NO_FAKES),
        ("KZA_MSG_SYS_BAD_FAKE", system::BAD_FAKE),
        ("KZA_MSG_SYS_NOT_INT", system::NOT_INT),
        ("KZA_MSG_SYS_NOT_BOOL", system::NOT_BOOL),
        ("KZA_MSG_SYS_OPEN_BAD", system::OPEN_BAD),
        ("KZA_MSG_SYS_OPEN_PROGRAM", system::OPEN_PROGRAM),
        ("KZA_MSG_SYS_OPEN_FAILED", system::OPEN_FAILED),
        ("KZA_WORD_SYS_OPEN", "ашу "),
    ] {
        writeln!(c, "static const char {name}[] = {};", c_string(text)).unwrap();
    }
    c.push_str("static const char *const kza_sys_facts[] = {\n");
    for name in system::FACTS {
        writeln!(c, "    {},", c_string(name)).unwrap();
    }
    c.push_str("};\nstatic const char *const kza_sys_programs[] = {\n");
    for name in system::PROGRAMS {
        writeln!(c, "    {},", c_string(name)).unwrap();
    }
    c.push_str("};\n");
    c.push_str(SYSTEM_RUNTIME);
    c
}

const SYSTEM_RUNTIME: &str = include_str!("../runtime/kza_system.c");

fn fn_name(id: FnId) -> String {
    format!("f{}", id.0)
}

/// The C type of a KZA type.
fn c_type(ty: &Type) -> String {
    match ty {
        Type::Int => "int64_t".into(),
        Type::Float => "double".into(),
        Type::Bool => "bool".into(),
        Type::Str => "kza_str".into(),
        Type::Null => "void *".into(),
        Type::List(_) => "kza_list *".into(),
        Type::Dict(..) => "kza_dict *".into(),
        Type::Object(_) => "void *".into(),
        Type::Function(_) => "kza_fn *".into(),
        // A built-in function or a class as a value carries no data: its type says it all.
        Type::Builtin(_) | Type::Class(_) => "char".into(),
        Type::Error => unreachable!("checked modules have no error types"),
    }
}

/// Whether a value of this type may point to memory the garbage collector manages.
fn holds_pointers(ty: &Type) -> bool {
    match ty {
        Type::Str | Type::List(_) | Type::Dict(..) | Type::Object(_) | Type::Function(_) => true,
        Type::Int | Type::Float | Type::Bool | Type::Null | Type::Builtin(_) | Type::Class(_) => {
            false
        }
        Type::Error => unreachable!("checked modules have no error types"),
    }
}

/// Classes (not interfaces) in an order where every parent comes before its children.
fn parents_first(module: &Module) -> Vec<usize> {
    let mut order = Vec::new();
    let mut placed = vec![false; module.classes.len()];
    while order.len() < module.classes.iter().filter(|c| !c.is_interface).count() {
        for (i, class) in module.classes.iter().enumerate() {
            let ready = match class.parent {
                None => true,
                Some(parent) => placed[parent.0],
            };
            if !placed[i] && !class.is_interface && ready {
                placed[i] = true;
                order.push(i);
            }
        }
    }
    order
}

/// Objects of `a` can be where `b` is expected: `a` is `b`, a descendant, or implements the
/// interface `b` (itself or through an ancestor).
fn is_subtype(module: &Module, a: ClassId, b: ClassId) -> bool {
    let mut current = Some(a);
    while let Some(class) = current {
        if class == b || module.class(class).interfaces.contains(&b) {
            return true;
        }
        current = module.class(class).parent;
    }
    false
}

/// The C lvalue of field `field` of object `object` (a `void *`) whose type is `class`: an
/// inherited field is in the parent's part (`base`), possibly several levels up.
fn field_slot(module: &Module, object: &str, class: ClassId, field: usize) -> String {
    let mut path = String::new();
    let mut owner = class;
    while let Some(parent) = module.class(owner).parent {
        if field >= module.class(parent).fields.len() {
            break;
        }
        path.push_str("base.");
        owner = parent;
    }
    format!("((kza_c{} *){object})->{path}f{field}", class.0)
}

/// Whether a function's statements have a `байқа` (not counting nested functions, which
/// are generated on their own).
fn contains_try(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|stmt| match stmt {
        Stmt::Try { .. } => true,
        Stmt::If {
            then_body,
            else_body,
            ..
        } => contains_try(then_body) || contains_try(else_body),
        Stmt::While { body, .. }
        | Stmt::ForRange { body, .. }
        | Stmt::ForList { body, .. }
        | Stmt::ForStr { body, .. }
        | Stmt::Block(body) => contains_try(body),
        _ => false,
    })
}

/// How the runtime compares and hashes keys of this type (`KZA_KEY_...`).
fn key_kind(key: &Type) -> &'static str {
    match key {
        Type::Str => "KZA_KEY_STR",
        Type::Bool => "KZA_KEY_BOOL",
        _ => "KZA_KEY_INT",
    }
}

/// A short name for a type, used in the names of list helpers.
fn mangle(ty: &Type) -> String {
    match ty {
        Type::Int => "i".into(),
        Type::Float => "f".into(),
        Type::Bool => "b".into(),
        Type::Str => "s".into(),
        Type::Null => "n".into(),
        Type::List(elem) => format!("l{}", mangle(elem)),
        Type::Dict(key, value) => format!("d{}{}", mangle(key), mangle(value)),
        Type::Object(class) => format!("o{}", class.0),
        // Function values show and compare the same way whatever their signature.
        Type::Function(_) => "F".into(),
        Type::Builtin(builtin) => format!("x{}", builtin_index(*builtin)),
        Type::Class(class) => format!("k{}", class.0),
        Type::Error => unreachable!("checked modules have no error types"),
    }
}

fn builtin_index(builtin: Builtin) -> usize {
    Builtin::ALL.iter().position(|b| *b == builtin).unwrap()
}

/// A C string literal holding the UTF-8 bytes of `text`. Non-ASCII bytes are written as
/// octal escapes (at most three digits, so a following digit is never swallowed).
fn c_string(text: &str) -> String {
    let mut out = String::from("\"");
    for byte in text.bytes() {
        match byte {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            b'?' => out.push_str("\\?"), // no trigraphs
            0x20..=0x7e => out.push(byte as char),
            _ => write!(out, "\\{byte:03o}").unwrap(),
        }
    }
    out.push('"');
    out
}

/// A C expression for a string constant.
fn str_literal(text: &str) -> String {
    format!("kza_str_lit({}, {})", c_string(text), text.len())
}

/// A byte array (not a string literal: those have length limits in some compilers).
fn byte_array(name: &str, text: &str) -> String {
    let mut out = format!("static const unsigned char {name}[] = {{");
    for (i, byte) in text.bytes().chain(std::iter::once(0)).enumerate() {
        if i % 20 == 0 {
            out.push_str("\n    ");
        }
        write!(out, "{byte},").unwrap();
    }
    out.push_str("\n};");
    out
}

/// Text for a C comment.
fn comment(text: &str) -> String {
    text.replace("*/", "* /")
}

/// A float literal that C reads as the same `double`.
fn float_literal(value: f64) -> String {
    let text = format!("{value:?}");
    if text.contains(['.', 'e']) {
        text
    } else {
        format!("{text}.0")
    }
}

fn object_class(object: &Type) -> ClassId {
    match object {
        Type::Object(class) => *class,
        _ => unreachable!("the checker gives objects an object type"),
    }
}

fn element_type(list: &Type) -> &Type {
    match list {
        Type::List(elem) => elem,
        _ => unreachable!("the checker gives lists a list type"),
    }
}

/// `a, b, c` with a leading `, ` when not empty.
fn more_args(args: &[String]) -> String {
    args.iter().map(|a| format!(", {a}")).collect()
}

struct Gen<'a> {
    module: &'a Module,
    /// The body of the function being generated.
    body: String,
    indent: usize,
    temps: usize,
    func: FnId,
    /// List types that need helpers: mangled list type → element type.
    lists: BTreeMap<String, Type>,
    /// Dictionary types the program uses: helper name → (key type, value type).
    dicts: BTreeMap<String, (Type, Type)>,
    /// The parent of every frame (indexed by frame number).
    frame_parents: Vec<Option<usize>>,
    frame_structs: String,
    /// The frame of every captured local.
    frame_of_local: HashMap<(FnId, LocalId), usize>,
    /// The frame a function is declared in; such a function takes it as `env`.
    home: HashMap<FnId, usize>,
    /// The frames of the current function, innermost last: (number, C variable).
    frames: Vec<(usize, String)>,
    /// Functions used as values, and methods taken as values (they need trampolines).
    values: BTreeSet<FnId>,
    bound: BTreeSet<FnId>,
    /// The `байқа` blocks the code being generated is inside (in this function): the C
    /// variable of each and how many loops were open when it began.
    tries: Vec<(String, usize)>,
    /// How many loops the code being generated is inside (in this function).
    loops: usize,
    /// In a function with `байқа`, locals are `volatile`: after an error jumps back
    /// (`longjmp`), only memory keeps the values the variables had.
    volatile_locals: bool,
    /// The program draws: it needs the font, the renderer and the window runtime.
    uses_ui: bool,
    /// The program makes HTTP requests: `runtime/kza_net.c` goes in.
    uses_net: bool,
    /// The program uses `json_бөлшектер` / `json_тырнақта`: `runtime/kza_json.c` goes in.
    uses_json: bool,
    /// File dialogs: runtime/kza_dialog.c.
    uses_dialog: bool,
    /// The clipboard: runtime/kza_clip.c.
    uses_clipboard: bool,
    /// The system: runtime/kza_system.c.
    uses_system: bool,
    /// Cameras (0.10): `runtime/kza_media.c`, with the drawing runtime's pictures and PNG.
    uses_media: bool,
    /// The camera or the microphone is turned on: `kzrunb build --app` says why in
    /// `Info.plist` ([`CAMERA_MARK`], [`MICROPHONE_MARK`]).
    uses_camera: bool,
    uses_microphone: bool,
    /// `аргументтер()`: main() keeps argc and argv.
    uses_args: bool,
}

impl Gen<'_> {
    fn line(&mut self, text: impl AsRef<str>) {
        for _ in 0..self.indent {
            self.body.push_str("    ");
        }
        self.body.push_str(text.as_ref());
        self.body.push('\n');
    }

    fn fresh(&mut self, prefix: &str) -> String {
        let name = format!("{prefix}{}", self.temps);
        self.temps += 1;
        name
    }

    /// Stores `value` in a new temporary and returns its name.
    fn temp(&mut self, ty: impl AsRef<str>, value: String) -> String {
        let ty = ty.as_ref();
        let name = self.fresh("t");
        self.line(format!("{ty} {name} = {value};"));
        name
    }

    /// The mangled name of `тізім<elem>`, whose helpers will be written.
    fn list_name(&mut self, elem: &Type) -> String {
        let name = format!("l{}", mangle(elem));
        self.lists.insert(name.clone(), elem.clone());
        name
    }

    fn dict_name(&mut self, key: &Type, value: &Type) -> String {
        let name = format!("d{}{}", mangle(key), mangle(value));
        self.dicts
            .insert(name.clone(), (key.clone(), value.clone()));
        name
    }

    /// C expressions that show the value `a` (inside a container, at `depth`) and compare
    /// `a` with `b`, for values of type `ty`.
    fn value_ops(&mut self, ty: &Type, a: &str, b: &str) -> (String, String) {
        match ty {
            Type::Int => (format!("kza_int_to_str({a})"), format!("{a} == {b}")),
            Type::Float => (format!("kza_float_to_str({a})"), format!("{a} == {b}")),
            Type::Bool => (format!("kza_bool_to_str({a})"), format!("{a} == {b}")),
            Type::Null => ("kza_null_to_str()".into(), format!("{a} == {b}")),
            Type::Str => (
                format!("kza_str_debug({a})"),
                format!("kza_str_eq({a}, {b})"),
            ),
            Type::List(inner) => {
                let inner = self.list_name(inner);
                (
                    format!("kza_show_{inner}({a}, depth + 1)"),
                    format!("kza_eq_{inner}({a}, {b})"),
                )
            }
            Type::Dict(key, value) => {
                let name = self.dict_name(key, value);
                (
                    format!("kza_show_{name}({a}, depth + 1)"),
                    format!("kza_eq_{name}({a}, {b})"),
                )
            }
            Type::Object(_) => (format!("kza_object_text({a})"), format!("{a} == {b}")),
            Type::Function(_) => (
                format!("kza_fn_to_str({a})"),
                format!("kza_fn_eq({a}, {b})"),
            ),
            Type::Builtin(_) | Type::Class(_) => (self.unit_text(ty), "true".into()),
            Type::Error => unreachable!("checked modules have no error types"),
        }
    }

    /// Shows and compares dictionaries of one type: `{"а": 1, "б": 2}`, equal when they have
    /// the same keys with equal values.
    fn dict_helpers(&mut self, name: &str, key: &Type, value: &Type) -> (String, String) {
        let (kt, vt) = (c_type(key), c_type(value));
        let (show_key, _) = self.value_ops(key, "k", "k");
        let (show_value, _) = self.value_ops(value, "v", "v");
        let (_, equal) = self.value_ops(value, "x", "y");
        let prototypes = format!(
            "static kza_str kza_show_{name}(kza_dict *d, int depth);\n\
             static bool kza_eq_{name}(kza_dict *a, kza_dict *b);\n"
        );
        let code = format!(
            "static kza_str kza_show_{name}(kza_dict *d, int depth) {{
    kza_buf b;
    int64_t i;
    if (depth >= {MAX_DISPLAY_DEPTH}) return kza_cstr(\"{{...}}\");
    kza_buf_init(&b);
    kza_buf_add_cstr(&b, \"{{\");
    for (i = 0; i < d->len; i++) {{
        {kt} k = (({kt} *)d->keys)[i];
        {vt} v = (({vt} *)d->values)[i];
        (void)k;
        (void)v;
        if (i > 0) kza_buf_add_cstr(&b, \", \");
        kza_buf_add(&b, {show_key});
        kza_buf_add_cstr(&b, \": \");
        kza_buf_add(&b, {show_value});
    }}
    kza_buf_add_cstr(&b, \"}}\");
    return kza_buf_finish(&b);
}}

static bool kza_eq_{name}(kza_dict *a, kza_dict *b) {{
    int64_t i;
    if (a == b) return true;
    if (a->len != b->len) return false;
    for (i = 0; i < a->len; i++) {{
        int64_t j = kza_dict_find(b, a->keys + a->ksize * (size_t)i);
        {vt} x;
        {vt} y;
        if (j < 0) return false;
        x = (({vt} *)a->values)[i];
        y = (({vt} *)b->values)[j];
        (void)x;
        (void)y;
        if (!({equal})) return false;
    }}
    return true;
}}

"
        );
        (prototypes, code)
    }

    fn has_env(&self, func: FnId) -> bool {
        self.home.contains_key(&func)
    }

    /// Returns the C signature and body of a function.
    fn function(&mut self, id: FnId) -> Result<(String, String)> {
        let module = self.module;
        let func = module.function(id);
        self.func = id;
        self.body.clear();
        self.indent = 1;
        self.temps = 0;
        self.frames.clear();
        self.tries.clear();
        self.loops = 0;
        self.volatile_locals = contains_try(&func.body);
        let qualifier = if self.volatile_locals {
            "volatile "
        } else {
            ""
        };

        let ret = match &func.ret {
            Some(ty) => c_type(ty),
            None => "void".to_string(),
        };
        let mut params = Vec::new();
        if self.has_env(id) {
            params.push("void *env".to_string());
        }
        for local in &func.params {
            let ty = c_type(&func.locals[local.0].ty);
            params.push(format!("{qualifier}{ty} l{}", local.0));
        }
        let params = if params.is_empty() {
            "void".to_string()
        } else {
            params.join(", ")
        };
        // Parameters and the body share one scope, as in the interpreter.
        let preset: Vec<(LocalId, String)> = func
            .params
            .iter()
            .map(|local| (*local, format!("l{}", local.0)))
            .collect();
        self.scope(&func.body, &preset, false)?;
        let signature = format!("static {ret} {}({params})", fn_name(id));
        Ok((signature, std::mem::take(&mut self.body)))
    }

    /// The C type of a function pointer that calls values of type `ty`.
    fn pointer_type(ty: &FnType) -> String {
        let ret = match &ty.ret {
            Some(ret) => c_type(ret),
            None => "void".to_string(),
        };
        let mut params = vec!["kza_fn *".to_string()];
        for param in &ty.params {
            params.push(c_type(param));
        }
        format!("{ret} (*)({})", params.join(", "))
    }

    /// Trampolines: one calling convention for function values. Adds their prototypes.
    fn trampolines(&mut self, prototypes: &mut String) -> Result<String> {
        let module = self.module;
        let mut code = String::new();
        let wanted: Vec<(FnId, bool)> = self
            .values
            .iter()
            .map(|f| (*f, false))
            .chain(self.bound.iter().map(|f| (*f, true)))
            .collect();
        for (id, bound) in wanted {
            let func = module.function(id);
            let ret = match &func.ret {
                Some(ty) => c_type(ty),
                None => "void".to_string(),
            };
            // A bound method gets its object from the value instead of a parameter.
            let params = if bound {
                &func.params[1..]
            } else {
                &func.params[..]
            };
            let mut declared = vec!["kza_fn *fn".to_string()];
            let mut passed = Vec::new();
            if self.has_env(id) {
                passed.push("fn->env".to_string());
            }
            if bound {
                let this = &func.locals[func.params[0].0].ty;
                passed.push(format!("({})fn->self", c_type(this)));
            }
            for (i, local) in params.iter().enumerate() {
                let ty = c_type(&func.locals[local.0].ty);
                declared.push(format!("{ty} a{i}"));
                passed.push(format!("a{i}"));
            }
            let name = format!("{}_{}", fn_name(id), if bound { "bound" } else { "value" });
            let signature = format!("static {ret} {name}({})", declared.join(", "));
            let call = format!("{}({})", fn_name(id), passed.join(", "));
            let body = if func.ret.is_some() {
                format!("return {call};")
            } else {
                format!("{call};")
            };
            writeln!(prototypes, "{signature};").unwrap();
            writeln!(code, "{signature} {{\n    {body}\n}}\n").unwrap();
        }
        Ok(code)
    }

    /// The text and equality helpers of `тізім<elem>`, named after `name`.
    fn list_helpers(&mut self, name: &str, elem: &Type) -> Result<(String, String)> {
        let ty = c_type(elem);
        let (show, equal) = self.value_ops(elem, "x", "y");
        let prototypes = format!(
            "static kza_str kza_show_{name}(kza_list *l, int depth);\n\
             static bool kza_eq_{name}(kza_list *a, kza_list *b);\n"
        );
        let code = format!(
            "static kza_str kza_show_{name}(kza_list *l, int depth) {{
    kza_buf b;
    int64_t i;
    if (depth >= {MAX_DISPLAY_DEPTH}) return kza_cstr(\"[...]\");
    kza_buf_init(&b);
    kza_buf_add_cstr(&b, \"[\");
    for (i = 0; i < l->len; i++) {{
        {ty} x = (({ty} *)l->data)[i];
        (void)x;
        if (i > 0) kza_buf_add_cstr(&b, \", \");
        kza_buf_add(&b, {show});
    }}
    kza_buf_add_cstr(&b, \"]\");
    return kza_buf_finish(&b);
}}

static bool kza_eq_{name}(kza_list *a, kza_list *b) {{
    int64_t i;
    if (a == b) return true;
    if (a->len != b->len) return false;
    for (i = 0; i < a->len; i++) {{
        {ty} x = (({ty} *)a->data)[i];
        {ty} y = (({ty} *)b->data)[i];
        (void)x;
        (void)y;
        if (!({equal})) return false;
    }}
    return true;
}}

"
        );
        Ok((prototypes, code))
    }

    // ---------------------------------------------------------------- frames

    /// The innermost frame visible here: a frame of this function, or the one it is
    /// declared in.
    fn innermost_frame(&self) -> Option<usize> {
        self.frames
            .last()
            .map(|(id, _)| *id)
            .or_else(|| self.home.get(&self.func).copied())
    }

    /// Whether frame `target` can be reached from here (see `frame_expr`).
    fn frame_visible(&self, target: usize) -> bool {
        if self.frames.iter().any(|(id, _)| *id == target) {
            return true;
        }
        let mut current = self.home.get(&self.func).copied();
        while let Some(frame) = current {
            if frame == target {
                return true;
            }
            current = self.frame_parents[frame];
        }
        false
    }

    /// A C expression for frame `target`, which must be visible here.
    fn frame_expr(&self, target: usize) -> String {
        if let Some((_, name)) = self.frames.iter().rev().find(|(id, _)| *id == target) {
            return name.clone();
        }
        let mut hops = 0;
        let mut current = self.home.get(&self.func).copied();
        while let Some(frame) = current {
            if frame == target {
                return if hops == 0 {
                    "env".to_string()
                } else {
                    format!("kza_up(env, {hops})")
                };
            }
            hops += 1;
            current = self.frame_parents[frame];
        }
        unreachable!("a variable's frame is on the chain of every function that uses it")
    }

    /// Generates a block whose scope also holds `preset` locals (parameters or a loop
    /// variable, with their values). Captured locals of the block live in a new frame;
    /// with `declare`, the other preset locals become C variables.
    fn scope(&mut self, stmts: &[Stmt], preset: &[(LocalId, String)], declare: bool) -> Result<()> {
        let module = self.module;
        let func = self.func;
        let span = module.function(func).span;
        let locals = &module.function(func).locals;
        let mut captured: Vec<LocalId> = preset
            .iter()
            .map(|(local, _)| *local)
            .filter(|local| locals[local.0].captured)
            .collect();
        for stmt in stmts {
            if let Stmt::Let {
                var: VarRef::Local(owner, local),
                ..
            } = stmt
            {
                if *owner == func && locals[local.0].captured {
                    captured.push(*local);
                }
            }
        }

        let has_frame = !captured.is_empty();
        if has_frame {
            let id = self.frame_parents.len();
            let parent = self.innermost_frame();
            self.frame_parents.push(parent);
            let mut def = format!("typedef struct kza_frame{id} {{\n    void *parent;\n");
            for local in &captured {
                let ty = c_type(&locals[local.0].ty);
                writeln!(def, "    {ty} l{0};\n    bool l{0}_set;", local.0).unwrap();
            }
            writeln!(def, "}} kza_frame{id};").unwrap();
            self.frame_structs.push_str(&def);

            let name = format!("fr{id}");
            self.line(format!(
                "kza_frame{id} *{name} = (kza_frame{id} *)kza_new_object(sizeof(kza_frame{id}));"
            ));
            if let Some(parent) = parent {
                let parent = self.frame_expr(parent);
                self.line(format!("{name}->parent = {parent};"));
            }
            for local in &captured {
                self.frame_of_local.insert((func, *local), id);
            }
            self.frames.push((id, name));
        }
        for (local, value) in preset {
            if locals[local.0].captured {
                let slot = self.local_slot(func, *local, None, span);
                self.line(format!("{slot} = {value};"));
                self.line(format!("{slot}_set = true;"));
            } else if declare {
                let ty = self.local_type(&locals[local.0].ty);
                self.line(format!("{ty} l{} = {value};", local.0));
            }
        }
        let result = self.stmts(stmts);
        if has_frame {
            self.frames.pop();
        }
        result
    }

    /// The C lvalue of a local. For a local of an enclosing function, `missing` is the
    /// error to report when the function runs before the variable is declared.
    fn local_slot(
        &mut self,
        owner: FnId,
        local: LocalId,
        missing: Option<&str>,
        span: Span,
    ) -> String {
        let info = &self.module.function(owner).locals[local.0];
        if !info.captured {
            return format!("l{}", local.0);
        }
        let frame = self.frame_of_local[&(owner, local)];
        let slot = format!(
            "((kza_frame{frame} *){})->l{}",
            self.frame_expr(frame),
            local.0
        );
        if let (true, Some(message)) = (owner != self.func, missing) {
            let message = c_string(&format!("{message} '{}'", info.name));
            self.line(format!(
                "if (!{slot}_set) kza_fail(KZA_TITLE_RUNTIME, {message}, {}, {});",
                span.packed_line(),
                span.col
            ));
        }
        slot
    }

    // ------------------------------------------------------------ statements

    fn stmts(&mut self, stmts: &[Stmt]) -> Result<()> {
        stmts.iter().try_for_each(|stmt| self.stmt(stmt))
    }

    /// The C type of a local variable (`volatile` in a function with `байқа`).
    fn local_type(&self, ty: &Type) -> String {
        if self.volatile_locals {
            format!("volatile {}", c_type(ty))
        } else {
            c_type(ty)
        }
    }

    /// Before leaving the `байқа` blocks opened after `loops` loops (all of them for
    /// `қайтар`), their error handlers are taken off.
    fn leave_tries(&mut self, from_loops: Option<usize>) {
        let outermost = self
            .tries
            .iter()
            .find(|(_, loops)| match from_loops {
                None => true,
                Some(n) => *loops == n,
            })
            .map(|(name, _)| name.clone());
        if let Some(name) = outermost {
            self.line(format!("kza_try_leave(&{name});"));
        }
    }

    /// A loop body: `break` and `continue` inside it leave only the `байқа` blocks opened
    /// inside the loop.
    fn loop_body(
        &mut self,
        body: &[Stmt],
        preset: &[(LocalId, String)],
        declare: bool,
    ) -> Result<()> {
        self.loops += 1;
        let result = self.scope(body, preset, declare);
        self.loops -= 1;
        result
    }

    fn nested(&mut self, stmts: &[Stmt]) -> Result<()> {
        self.indent += 1;
        let result = self.scope(stmts, &[], false);
        self.indent -= 1;
        result
    }

    fn loop_local(var: VarRef) -> LocalId {
        match var {
            VarRef::Local(_, local) => local,
            VarRef::Global(_) => unreachable!("loop variables are locals"),
        }
    }

    fn stmt(&mut self, stmt: &Stmt) -> Result<()> {
        match stmt {
            Stmt::Declare(functions) => {
                if let Some(frame) = self.innermost_frame() {
                    for func in functions {
                        self.home.insert(*func, frame);
                    }
                }
            }
            Stmt::Let { var, init } => {
                let value = self.expr(init)?;
                match *var {
                    VarRef::Global(g) => {
                        self.line(format!("g{} = {value};", g.0));
                        self.line(format!("g{}_set = true;", g.0));
                    }
                    VarRef::Local(func, local) => {
                        let info = &self.module.function(func).locals[local.0];
                        if info.captured {
                            let slot = self.local_slot(func, local, None, init.span);
                            self.line(format!("{slot} = {value};"));
                            self.line(format!("{slot}_set = true;"));
                        } else {
                            let ty = self.local_type(&info.ty);
                            self.line(format!("{ty} l{} = {value};", local.0));
                        }
                    }
                }
            }
            Stmt::Expr(expr) => {
                self.expr(expr)?;
            }
            Stmt::If {
                cond,
                then_body,
                else_body,
            } => {
                let cond = self.expr(cond)?;
                self.line(format!("if ({cond}) {{"));
                self.nested(then_body)?;
                if !else_body.is_empty() {
                    self.line("} else {");
                    self.nested(else_body)?;
                }
                self.line("}");
            }
            Stmt::While { cond, body } => {
                // The condition may need statements, so it is evaluated inside the loop.
                self.line("for (;;) {");
                self.indent += 1;
                let cond = self.expr(cond)?;
                self.line(format!("if (!{cond}) break;"));
                self.loop_body(body, &[], false)?;
                self.indent -= 1;
                self.line("}");
            }
            Stmt::ForRange {
                var,
                start,
                end,
                body,
            } => {
                let start = self.expr(start)?;
                let end = self.expr(end)?;
                let counter = self.fresh("i");
                self.line(format!(
                    "for (int64_t {counter} = {start}; {counter} < {end}; {counter}++) {{"
                ));
                self.indent += 1;
                self.loop_body(body, &[(Self::loop_local(*var), counter)], true)?;
                self.indent -= 1;
                self.line("}");
            }
            Stmt::ForList { var, list, body } => {
                let ty = c_type(element_type(&list.ty));
                let value = self.expr(list)?;
                // Iterate over the list as it was when the loop started.
                let copy = self.temp("kza_list *", format!("kza_list_copy({value})"));
                let counter = self.fresh("i");
                self.line(format!(
                    "for (int64_t {counter} = 0; {counter} < {copy}->len; {counter}++) {{"
                ));
                self.indent += 1;
                let item = format!("(({ty} *){copy}->data)[{counter}]");
                self.loop_body(body, &[(Self::loop_local(*var), item)], true)?;
                self.indent -= 1;
                self.line("}");
            }
            Stmt::ForStr { var, string, body } => {
                let value = self.expr(string)?;
                let text = self.temp("kza_str", value);
                let pos = self.fresh("i");
                self.line(format!("for (int64_t {pos} = 0; {pos} < {text}.len;) {{"));
                self.indent += 1;
                let char = self.temp(
                    "kza_str",
                    format!(
                        "kza_str_lit({text}.ptr + {pos}, kza_utf8_len((unsigned char){text}.ptr[{pos}]))"
                    ),
                );
                self.line(format!("{pos} += {char}.len;"));
                self.loop_body(body, &[(Self::loop_local(*var), char)], true)?;
                self.indent -= 1;
                self.line("}");
            }
            Stmt::Break => {
                self.leave_tries(Some(self.loops));
                self.line("break;");
            }
            Stmt::Continue => {
                self.leave_tries(Some(self.loops));
                self.line("continue;");
            }
            Stmt::Return(None) => {
                self.leave_tries(None);
                self.line("return;");
            }
            Stmt::Return(Some(value)) => {
                // The value is computed while the `байқа` blocks still catch its errors.
                let value = self.expr(value)?;
                self.leave_tries(None);
                if self.module.function(self.func).ret.is_some() {
                    self.line(format!("return {value};"));
                } else {
                    self.line("return;");
                }
            }
            Stmt::Block(body) => {
                self.line("{");
                self.nested(body)?;
                self.line("}");
            }
            Stmt::Try { body, var, handler } => {
                let name = self.fresh("try");
                self.line("{");
                self.indent += 1;
                self.line(format!("kza_try {name};"));
                self.line(format!("kza_try_enter(&{name});"));
                self.line(format!("if (setjmp({name}.jump) == 0) {{"));
                self.tries.push((name.clone(), self.loops));
                let result = self.nested(body);
                self.tries.pop();
                result?;
                self.indent += 1;
                self.line(format!("kza_try_leave(&{name});"));
                self.indent -= 1;
                // kza_jump has taken the handler off already.
                self.line("} else {");
                self.indent += 1;
                let preset: Vec<(LocalId, String)> = var
                    .iter()
                    .map(|var| (Self::loop_local(*var), "kza_caught".to_string()))
                    .collect();
                self.scope(handler, &preset, true)?;
                self.indent -= 1;
                self.line("}");
                self.indent -= 1;
                self.line("}");
            }
            Stmt::Throw(value) => {
                let message = self.expr(value)?;
                let (line, col) = (value.span.packed_line(), value.span.col);
                self.line(format!("kza_throw({message}, {line}, {col});"));
            }
        }
        Ok(())
    }

    // ----------------------------------------------------------- expressions

    /// Emits the statements that compute `expr` and returns a C expression for its value:
    /// a literal or a temporary.
    fn expr(&mut self, expr: &Expr) -> Result<String> {
        let span = expr.span;
        let (line, col) = (span.packed_line(), span.col);
        Ok(match &expr.kind {
            ExprKind::Int(v) => format!("INT64_C({v})"),
            ExprKind::Float(v) => float_literal(*v),
            ExprKind::Bool(b) => (if *b { "true" } else { "false" }).to_string(),
            ExprKind::Str(s) => str_literal(s),
            ExprKind::Null => "NULL".to_string(),
            ExprKind::Var(var) => self.read_var(*var, span)?,
            ExprKind::Function(func) => self.function_value(*func, None)?,
            // Values of these types carry no data.
            ExprKind::Builtin(_) | ExprKind::Class(_) => "0".to_string(),
            ExprKind::Unary(op, operand) => {
                let a = self.expr(operand)?;
                match op {
                    UnaryOp::NegInt => {
                        self.temp("int64_t", format!("kza_neg_int({a}, {line}, {col})"))
                    }
                    UnaryOp::NegFloat => self.temp("double", format!("-{a}")),
                    UnaryOp::Not => self.temp("bool", format!("!{a}")),
                }
            }
            ExprKind::Binary(op, left, right) => {
                let a = self.expr(left)?;
                let b = self.expr(right)?;
                let (ty, value) = self.operation(*op, &a, &b, &left.ty, span)?;
                self.temp(ty, value)
            }
            ExprKind::And(left, right) => self.logical(true, left, right)?,
            ExprKind::Or(left, right) => self.logical(false, left, right)?,
            ExprKind::Convert(conversion, operand) => self.convert(*conversion, operand, expr)?,
            ExprKind::Assign { place, op, value } => self.assign(place, *op, value, expr)?,
            ExprKind::Call { func, args } => {
                let values = self.exprs(args)?;
                self.emit_call(*func, values, span)?
            }
            ExprKind::CallValue { callee, args } => {
                let function = self.expr(callee)?;
                let values = self.exprs(args)?;
                // As in the interpreter: the callee and the arguments first, then the check.
                self.null_check(&function, "бос түрін шақыруға болмайды", span);
                self.call_value(&function, &callee.ty, values, span)?
            }
            ExprKind::Print(args) => self.print(args)?,
            ExprKind::List(items) => {
                let ty = c_type(element_type(&expr.ty));
                let values = self.exprs(items)?;
                let list = self.temp(
                    "kza_list *",
                    format!("kza_list_new(sizeof({ty}), {})", values.len()),
                );
                for value in values {
                    self.line(format!("KZA_PUSH({list}, {ty}, {value});"));
                }
                list
            }
            ExprKind::Dict(entries) => {
                let Type::Dict(key, value) = &expr.ty else {
                    unreachable!("a dictionary literal has a dictionary type")
                };
                let (kt, vt) = (c_type(key), c_type(value));
                let dict = self.temp(
                    "kza_dict *",
                    format!(
                        "kza_dict_new({}, sizeof({kt}), sizeof({vt}))",
                        key_kind(key)
                    ),
                );
                for (k, v) in entries {
                    let k = self.expr(k)?;
                    let v = self.expr(v)?;
                    self.line(format!("KZA_DICT_SET({dict}, {kt}, {k}, {vt}, {v});"));
                }
                dict
            }
            ExprKind::DictGet { dict, key } => {
                let d = self.expr(dict)?;
                let k = self.expr(key)?;
                let k = self.temp(c_type(&key.ty), k);
                let vt = c_type(&expr.ty);
                let (kl, kc) = (key.span.packed_line(), key.span.col);
                self.temp(&vt, format!("*({vt} *)kza_dict_get({d}, &{k}, {kl}, {kc})"))
            }
            ExprKind::Range(start, end) => {
                let a = self.expr(start)?;
                let b = self.expr(end)?;
                self.temp("kza_list *", format!("kza_range({a}, {b}, {line}, {col})"))
            }
            ExprKind::Index { object, index } => {
                let o = self.expr(object)?;
                let i = self.expr(index)?;
                let (il, ic) = (index.span.packed_line(), index.span.col);
                match &object.ty {
                    Type::List(elem) => {
                        let ty = c_type(elem);
                        self.temp(&ty, format!("*({ty} *)kza_list_at({o}, {i}, {il}, {ic})"))
                    }
                    _ => self.temp("kza_str", format!("kza_str_char_at({o}, {i}, {il}, {ic})")),
                }
            }
            ExprKind::Len(object) => {
                let o = self.expr(object)?;
                match object.ty {
                    Type::List(_) | Type::Dict(..) => self.temp("int64_t", format!("{o}->len")),
                    _ => self.temp("int64_t", format!("kza_str_char_count({o})")),
                }
            }
            ExprKind::Push { list, value } => {
                let ty = c_type(element_type(&list.ty));
                let l = self.expr(list)?;
                let v = self.expr(value)?;
                self.line(format!("KZA_PUSH({l}, {ty}, {v});"));
                "NULL".to_string()
            }
            ExprKind::Read(prompt) => {
                if let Some(prompt) = prompt {
                    let value = self.expr(prompt)?;
                    let text = self.text_of(&value, &prompt.ty);
                    self.line(format!("kza_out({text});"));
                }
                self.temp("kza_str", "kza_read_line()".to_string())
            }
            ExprKind::TypeName(arg) => self.type_name(arg)?,
            ExprKind::New { class, args } => self.new_object(*class, args, span)?,
            ExprKind::Field { object, field } => {
                let module = self.module;
                let class = object_class(&object.ty);
                let info = &module.class(class).fields[field.0];
                let o = self.expr(object)?;
                self.null_check(&o, &format!("бос түрінде '{}' мүшесі жоқ", info.name), span);
                let ty = c_type(&info.ty);
                self.temp(&ty, field_slot(module, &o, class, field.0))
            }
            ExprKind::Method { object, name, .. } => {
                let o = self.expr(object)?;
                self.null_check(&o, &format!("бос түрінде '{name}' мүшесі жоқ"), span);
                let class = object_class(&object.ty);
                self.method_value(&o, class, name, span)?
            }
            ExprKind::CallMethod {
                object, name, args, ..
            } => {
                let o = self.expr(object)?;
                let mut values = vec![o.clone()];
                values.extend(self.exprs(args)?);
                // As in the interpreter: the object and the arguments first, then the check.
                self.null_check(&o, &format!("бос түрінде '{name}' әдісі жоқ"), span);
                let class = object_class(&object.ty);
                self.dispatch_call(&o, class, name, values, &expr.ty, span)?
            }
            ExprKind::Lib { op, args } => self.library(*op, args, expr)?,
            ExprKind::CallField {
                object,
                field,
                args,
            } => {
                let module = self.module;
                let class = object_class(&object.ty);
                let info = &module.class(class).fields[field.0];
                let o = self.expr(object)?;
                let values = self.exprs(args)?;
                self.null_check(&o, &format!("бос түрінде '{}' әдісі жоқ", info.name), span);
                let function = self.temp("kza_fn *", field_slot(module, &o, class, field.0));
                self.null_check(&function, "бос түрін шақыруға болмайды", span);
                self.call_value(&function, &info.ty, values, span)?
            }
        })
    }

    fn exprs(&mut self, exprs: &[Expr]) -> Result<Vec<String>> {
        exprs.iter().map(|e| self.expr(e)).collect()
    }

    /// A drawing or window built-in: a call to `runtime/kza_ui.c`. Statements give `NULL`.
    fn ui_call(&mut self, builtin: Builtin, v: &[String], line: usize, col: usize) -> String {
        let a = |i: usize| v[i].as_str();
        let at = format!("{line}, {col}");
        let (ty, value) = match builtin {
            Builtin::UiIsOpen => ("bool", format!("kza_ui_is_open_number({})", a(0))),
            Builtin::UiCurrent => ("int64_t", "kza_ui_current()".to_string()),
            Builtin::UiNewWindow => (
                "int64_t",
                format!(
                    "kza_ui_open_another({}, {}, {}, {}, {at})",
                    a(0),
                    a(1),
                    a(2),
                    a(3)
                ),
            ),
            Builtin::UiFocused => ("int64_t", "kza_ui_focused()".to_string()),
            Builtin::UiWidth => ("int64_t", format!("kza_ui_size(0, {at})")),
            Builtin::UiHeight => ("int64_t", format!("kza_ui_size(1, {at})")),
            Builtin::UiTextWidth => (
                "double",
                format!("kza_ui_text_width({}, {}, {})", a(0), a(1), a(2)),
            ),
            Builtin::UiColor => {
                let alpha = if v.len() == 4 { (a(3), 1) } else { ("0", 0) };
                (
                    "kza_str",
                    format!(
                        "kza_ui_color({}, {}, {}, {}, {})",
                        a(0),
                        a(1),
                        a(2),
                        alpha.0,
                        alpha.1
                    ),
                )
            }
            Builtin::UiMouseX => ("double", format!("kza_ui_mouse_x({at})")),
            Builtin::UiMouseY => ("double", format!("kza_ui_mouse_y({at})")),
            Builtin::UiMouseDown => ("bool", format!("kza_ui_mouse_state(0, {at})")),
            Builtin::UiMousePressed => ("bool", format!("kza_ui_mouse_state(1, {at})")),
            Builtin::UiMouseReleased => ("bool", format!("kza_ui_mouse_state(2, {at})")),
            Builtin::UiRightPressed => ("bool", format!("kza_ui_mouse_state(3, {at})")),
            Builtin::UiScroll => ("double", format!("kza_ui_scroll({at})")),
            Builtin::UiKeyDown => ("bool", format!("kza_ui_key_state({}, 0, {at})", a(0))),
            Builtin::UiKeyPressed => ("bool", format!("kza_ui_key_state({}, 1, {at})", a(0))),
            Builtin::UiTypedText => ("kza_str", format!("kza_ui_typed_text({at})")),
            Builtin::UiImageWidth => ("int64_t", format!("kza_ui_image_size({}, 0, {at})", a(0))),
            Builtin::UiImageHeight => ("int64_t", format!("kza_ui_image_size({}, 1, {at})", a(0))),
            statement => {
                let call = match statement {
                    Builtin::UiOpen => format!("kza_ui_open({}, {}, {}, {at})", a(0), a(1), a(2)),
                    // wait, limited, the limit in ms (below 0: an error in kza_ui_frame)
                    Builtin::UiFrame => format!("kza_ui_frame(0, 0, 0, {at})"),
                    Builtin::UiWait if v.is_empty() => format!("kza_ui_frame(1, 0, 0, {at})"),
                    Builtin::UiWait => format!("kza_ui_frame(1, 1, {}, {at})", a(0)),
                    Builtin::UiClose => format!("kza_ui_close_number({}, {at})", a(0)),
                    Builtin::UiSelect => format!("kza_ui_select({}, {at})", a(0)),
                    Builtin::UiClear => format!("kza_ui_clear({}, {at})", a(0)),
                    Builtin::UiClip => {
                        format!("kza_ui_clip({}, {}, {}, {}, {at})", a(0), a(1), a(2), a(3))
                    }
                    Builtin::UiUnclip => format!("kza_ui_unclip({at})"),
                    Builtin::UiTitle => format!("kza_ui_title({}, {at})", a(0)),
                    Builtin::UiMinimize => format!("kza_ui_act(KZA_ACT_MINIMIZE, {at})"),
                    Builtin::UiMaximize => format!("kza_ui_act(KZA_ACT_MAXIMIZE, {at})"),
                    Builtin::UiDrag => format!("kza_ui_act(KZA_ACT_DRAG, {at})"),
                    Builtin::UiDark => {
                        format!("kza_ui_act({} ? KZA_ACT_DARK : KZA_ACT_LIGHT, {at})", a(0))
                    }
                    Builtin::UiFrameless => format!("kza_ui_frameless({at})"),
                    Builtin::UiSavePicture => format!("kza_ui_save_picture({}, {at})", a(0)),
                    Builtin::UiImage => format!(
                        "kza_ui_image({}, {}, {}, {}, {}, {at})",
                        a(0),
                        a(1),
                        a(2),
                        a(3),
                        a(4)
                    ),
                    Builtin::UiRect => format!(
                        "kza_ui_rect({}, {}, {}, {}, {}, {}, {at})",
                        a(0),
                        a(1),
                        a(2),
                        a(3),
                        a(4),
                        a(5)
                    ),
                    Builtin::UiOutline => format!(
                        "kza_ui_outline({}, {}, {}, {}, {}, {}, {}, {at})",
                        a(0),
                        a(1),
                        a(2),
                        a(3),
                        a(4),
                        a(5),
                        a(6)
                    ),
                    Builtin::UiCircle => format!(
                        "kza_ui_circle({}, {}, {}, {}, {at})",
                        a(0),
                        a(1),
                        a(2),
                        a(3)
                    ),
                    Builtin::UiLine => format!(
                        "kza_ui_line({}, {}, {}, {}, {}, {}, {at})",
                        a(0),
                        a(1),
                        a(2),
                        a(3),
                        a(4),
                        a(5)
                    ),
                    Builtin::UiText => format!(
                        "kza_ui_text({}, {}, {}, {}, {}, {}, {at})",
                        a(0),
                        a(1),
                        a(2),
                        a(3),
                        a(4),
                        a(5)
                    ),
                    _ => unreachable!("drawing built-ins only"),
                };
                self.line(format!("{call};"));
                return "NULL".to_string();
            }
        };
        self.temp(ty, value)
    }

    /// A standard library operation: the arguments in order, then the runtime function.
    fn library(&mut self, op: LibOp, args: &[Expr], expr: &Expr) -> Result<String> {
        let (line, col) = (expr.span.packed_line(), expr.span.col);
        let v = self.exprs(args)?;
        let arg = |i: usize| v[i].as_str();
        let elem = || element_type(&args[0].ty).clone();
        if let LibOp::Ui(builtin) = op {
            self.uses_ui = true;
            return Ok(self.ui_call(builtin, &v, line, col));
        }
        let (ty, value) = match op {
            LibOp::Ui(_) => unreachable!("handled above"),
            LibOp::IsInt => ("bool", format!("kza_is_int_text({})", arg(0))),
            LibOp::IsFloat => ("bool", format!("kza_is_float_text({})", arg(0))),
            LibOp::Random => (
                "int64_t",
                format!("kza_random({}, {}, {line}, {col})", arg(0), arg(1)),
            ),
            LibOp::Time => ("int64_t", "kza_time_ms()".to_string()),
            LibOp::Sleep => {
                self.line(format!("kza_sleep_ms({});", arg(0)));
                return Ok("NULL".to_string());
            }
            LibOp::Sqrt => ("double", format!("sqrt({})", arg(0))),
            LibOp::PowInt => (
                "int64_t",
                format!("kza_pow_int({}, {}, {line}, {col})", arg(0), arg(1)),
            ),
            LibOp::PowFloat => ("double", format!("pow({}, {})", arg(0), arg(1))),
            LibOp::AbsInt => ("int64_t", format!("kza_abs_int({}, {line}, {col})", arg(0))),
            LibOp::AbsFloat => ("double", format!("fabs({})", arg(0))),
            LibOp::MinInt => {
                let (a, b) = (arg(0), arg(1));
                ("int64_t", format!("({b} < {a} ? {b} : {a})"))
            }
            LibOp::MaxInt => {
                let (a, b) = (arg(0), arg(1));
                ("int64_t", format!("({b} > {a} ? {b} : {a})"))
            }
            LibOp::MinFloat => ("double", format!("kza_min_float({}, {})", arg(0), arg(1))),
            LibOp::MaxFloat => ("double", format!("kza_max_float({}, {})", arg(0), arg(1))),
            LibOp::Round => ("int64_t", format!("kza_round({}, {line}, {col})", arg(0))),
            LibOp::ReadFile => (
                "kza_str",
                format!("kza_read_file({}, {line}, {col})", arg(0)),
            ),
            LibOp::WriteFile | LibOp::AppendFile => {
                let append = i32::from(op == LibOp::AppendFile);
                self.line(format!(
                    "kza_write_file({}, {}, {append}, {line}, {col});",
                    arg(0),
                    arg(1)
                ));
                return Ok("NULL".to_string());
            }
            LibOp::FileExists => ("bool", format!("kza_file_exists({})", arg(0))),
            LibOp::DataDir => (
                "kza_str",
                format!("kza_data_dir({}, {line}, {col})", arg(0)),
            ),
            LibOp::MakeDir | LibOp::RemoveFile => {
                let f = if op == LibOp::MakeDir {
                    "kza_make_dir"
                } else {
                    "kza_remove_file"
                };
                self.line(format!("{f}({}, {line}, {col});", arg(0)));
                return Ok("NULL".to_string());
            }
            LibOp::RenameFile => {
                self.line(format!(
                    "kza_rename_file({}, {}, {line}, {col});",
                    arg(0),
                    arg(1)
                ));
                return Ok("NULL".to_string());
            }
            LibOp::ListDir => (
                "kza_list *",
                format!("kza_list_dir({}, {line}, {col})", arg(0)),
            ),
            LibOp::IsDir => ("bool", format!("kza_is_dir({})", arg(0))),
            LibOp::FileSize => (
                "int64_t",
                format!("kza_file_size({}, {line}, {col})", arg(0)),
            ),
            LibOp::JoinPath => ("kza_str", format!("kza_join_path({}, {})", arg(0), arg(1))),
            LibOp::ProgramDir => ("kza_str", "kza_program_dir()".to_string()),
            LibOp::OpenDialog | LibOp::SaveDialog | LibOp::FolderDialog => {
                self.uses_dialog = true;
                let (kind, argument) = match op {
                    LibOp::OpenDialog => (0, arg(0).to_string()),
                    LibOp::SaveDialog => (1, arg(0).to_string()),
                    _ => (2, "kza_str_lit(\"\", 0)".to_string()),
                };
                (
                    "kza_str",
                    format!("kza_dialog({kind}, {argument}, {line}, {col})"),
                )
            }
            LibOp::NetStart => {
                self.uses_net = true;
                (
                    "int64_t",
                    format!(
                        "kza_net_start({}, {}, {}, {}, {}, {line}, {col})",
                        arg(0),
                        arg(1),
                        arg(2),
                        arg(3),
                        arg(4)
                    ),
                )
            }
            LibOp::NetDone => {
                self.uses_net = true;
                ("bool", format!("kza_net_done({}, {line}, {col})", arg(0)))
            }
            LibOp::NetResult => {
                self.uses_net = true;
                (
                    "kza_dict *",
                    format!("kza_net_result({}, {line}, {col})", arg(0)),
                )
            }
            LibOp::UrlEncode => {
                self.uses_net = true;
                ("kza_str", format!("kza_net_encode({})", arg(0)))
            }
            LibOp::System => ("kza_str", "kza_system_name()".to_string()),
            LibOp::Args => {
                self.uses_system = true;
                self.uses_args = true;
                ("kza_list *", "kza_sys_args()".to_string())
            }
            LibOp::Env => {
                self.uses_system = true;
                ("kza_str", format!("kza_sys_env({})", arg(0)))
            }
            LibOp::Cameras => {
                self.uses_media = true;
                ("kza_list *", "kza_cam_list()".to_string())
            }
            LibOp::CameraOn => {
                self.uses_media = true;
                self.uses_camera = true;
                ("kza_str", format!("kza_cam_on({}, {line}, {col})", arg(0)))
            }
            LibOp::CameraOff => {
                self.uses_media = true;
                self.line(format!("kza_cam_off({}, {line}, {col});", arg(0)));
                return Ok("NULL".to_string());
            }
            LibOp::CameraSnapshot => {
                self.uses_media = true;
                self.line(format!(
                    "kza_cam_snapshot({}, {}, {line}, {col});",
                    arg(0),
                    arg(1)
                ));
                return Ok("NULL".to_string());
            }
            LibOp::Record => {
                self.uses_media = true;
                self.uses_microphone = true;
                self.line(format!("kza_snd_record({}, {line}, {col});", arg(0)));
                return Ok("NULL".to_string());
            }
            LibOp::StopRecording => {
                self.uses_media = true;
                self.line(format!("kza_snd_stop({line}, {col});"));
                return Ok("NULL".to_string());
            }
            LibOp::IsRecording => {
                self.uses_media = true;
                ("bool", "kza_snd_recording()".to_string())
            }
            LibOp::SoundLevel => {
                self.uses_media = true;
                ("int64_t", "kza_snd_level()".to_string())
            }
            LibOp::PlaySound => {
                self.uses_media = true;
                self.line(format!("kza_snd_play({}, {line}, {col});", arg(0)));
                return Ok("NULL".to_string());
            }
            LibOp::RecordVideo => {
                self.uses_media = true;
                self.uses_camera = true;
                self.uses_microphone = true;
                self.line(format!(
                    "kza_vid_record({}, {}, {line}, {col});",
                    arg(0),
                    arg(1)
                ));
                return Ok("NULL".to_string());
            }
            LibOp::StopSound => {
                self.uses_media = true;
                self.line("kza_snd_stop_playing();");
                return Ok("NULL".to_string());
            }
            LibOp::Open => {
                self.uses_system = true;
                self.line(format!("kza_sys_open({}, {line}, {col});", arg(0)));
                return Ok("NULL".to_string());
            }
            LibOp::Battery => {
                self.uses_system = true;
                ("int64_t", format!("kza_sys_battery({line}, {col})"))
            }
            LibOp::OnPower => {
                self.uses_system = true;
                ("bool", format!("kza_sys_on_power({line}, {col})"))
            }
            LibOp::Online => {
                self.uses_system = true;
                ("bool", format!("kza_sys_online_now({line}, {col})"))
            }
            LibOp::OsVersion => {
                self.uses_system = true;
                ("kza_str", format!("kza_sys_version({line}, {col})"))
            }
            LibOp::Language => {
                self.uses_system = true;
                ("kza_str", format!("kza_sys_language_now({line}, {col})"))
            }
            LibOp::ComputerName => {
                self.uses_system = true;
                ("kza_str", format!("kza_sys_computer_name({line}, {col})"))
            }
            LibOp::UserName => {
                self.uses_system = true;
                ("kza_str", format!("kza_sys_user_name({line}, {col})"))
            }
            LibOp::ScreenWidth => {
                self.uses_system = true;
                ("int64_t", format!("kza_sys_screen_now(0, {line}, {col})"))
            }
            LibOp::ScreenHeight => {
                self.uses_system = true;
                ("int64_t", format!("kza_sys_screen_now(1, {line}, {col})"))
            }
            LibOp::Cpus => {
                self.uses_system = true;
                ("int64_t", format!("kza_sys_cpus_now({line}, {col})"))
            }
            LibOp::Memory => {
                self.uses_system = true;
                ("int64_t", format!("kza_sys_memory_now({line}, {col})"))
            }
            LibOp::FreeSpace => {
                self.uses_system = true;
                (
                    "int64_t",
                    format!("kza_sys_free_space_now({}, {line}, {col})", arg(0)),
                )
            }
            LibOp::ClipboardRead => {
                self.uses_clipboard = true;
                ("kza_str", format!("kza_clip_read({line}, {col})"))
            }
            LibOp::ClipboardWrite => {
                self.uses_clipboard = true;
                self.line(format!("kza_clip_write({}, {line}, {col});", arg(0)));
                return Ok("NULL".to_string());
            }
            LibOp::JsonTokens => {
                self.uses_json = true;
                (
                    "kza_list *",
                    format!("kza_json_tokens({}, {line}, {col})", arg(0)),
                )
            }
            LibOp::JsonQuote => {
                self.uses_json = true;
                ("kza_str", format!("kza_json_quote({})", arg(0)))
            }
            LibOp::NetRequest => {
                self.uses_net = true;
                (
                    "kza_dict *",
                    format!(
                        "kza_net_request({}, {}, {}, {}, {}, {line}, {col})",
                        arg(0),
                        arg(1),
                        arg(2),
                        arg(3),
                        arg(4)
                    ),
                )
            }
            LibOp::StrSplit => (
                "kza_list *",
                format!("kza_str_split({}, {})", arg(0), arg(1)),
            ),
            LibOp::StrSplitWhitespace => (
                "kza_list *",
                format!("kza_str_split_whitespace({})", arg(0)),
            ),
            LibOp::StrReplace => (
                "kza_str",
                format!("kza_str_replace({}, {}, {})", arg(0), arg(1), arg(2)),
            ),
            LibOp::StrContains => ("bool", format!("kza_str_contains({}, {})", arg(0), arg(1))),
            LibOp::StrStartsWith => ("bool", format!("kza_str_starts({}, {})", arg(0), arg(1))),
            LibOp::StrEndsWith => ("bool", format!("kza_str_ends({}, {})", arg(0), arg(1))),
            LibOp::StrUpper => ("kza_str", format!("kza_str_case({}, 1)", arg(0))),
            LibOp::StrLower => ("kza_str", format!("kza_str_case({}, 0)", arg(0))),
            LibOp::StrSlice => (
                "kza_str",
                format!(
                    "kza_str_slice({}, {}, {}, {line}, {col})",
                    arg(0),
                    arg(1),
                    arg(2)
                ),
            ),
            LibOp::StrTrim => ("kza_str", format!("kza_str_trim({})", arg(0))),
            LibOp::StrFind => ("int64_t", format!("kza_str_find({}, {})", arg(0), arg(1))),
            LibOp::ListRemove => {
                let ty = c_type(&elem());
                let out = self.fresh("t");
                self.line(format!("{ty} {out};"));
                self.line(format!(
                    "kza_list_remove({}, {}, &{out}, {line}, {col});",
                    arg(0),
                    arg(1)
                ));
                return Ok(out);
            }
            LibOp::ListInsert => {
                let ty = c_type(&elem());
                let value = self.temp(&ty, arg(2).to_string());
                self.line(format!(
                    "kza_list_insert({}, {}, &{value}, {line}, {col});",
                    arg(0),
                    arg(1)
                ));
                return Ok("NULL".to_string());
            }
            LibOp::ListSort => {
                let compare = match elem() {
                    Type::Int => "kza_cmp_int",
                    Type::Float => "kza_cmp_float",
                    _ => "kza_cmp_str",
                };
                self.line(format!("kza_list_sort({}, {compare});", arg(0)));
                return Ok("NULL".to_string());
            }
            LibOp::ListReverse => {
                self.line(format!("kza_list_reverse({});", arg(0)));
                return Ok("NULL".to_string());
            }
            LibOp::ListSlice => (
                "kza_list *",
                format!(
                    "kza_list_slice({}, {}, {}, {line}, {col})",
                    arg(0),
                    arg(1),
                    arg(2)
                ),
            ),
            LibOp::ListContains | LibOp::ListFind => {
                let elem = elem();
                let ty = c_type(&elem);
                let (list, wanted) = (arg(0).to_string(), arg(1).to_string());
                let found = self.temp("int64_t", "-1".to_string());
                let k = self.fresh("k");
                self.line(format!(
                    "for (int64_t {k} = 0; {k} < {list}->len; {k}++) {{"
                ));
                self.indent += 1;
                let item = format!("(({ty} *){list}->data)[{k}]");
                let equal = self.equal(&item, &wanted, &elem);
                self.line(format!("if ({equal}) {{ {found} = {k}; break; }}"));
                self.indent -= 1;
                self.line("}");
                if op == LibOp::ListFind {
                    return Ok(found);
                }
                ("bool", format!("{found} >= 0"))
            }
            LibOp::ListJoin => ("kza_str", format!("kza_list_join({}, {})", arg(0), arg(1))),
            LibOp::DictKeys => ("kza_list *", format!("kza_dict_list({}, 0)", arg(0))),
            LibOp::DictValues => ("kza_list *", format!("kza_dict_list({}, 1)", arg(0))),
            LibOp::DictContains | LibOp::DictRemove | LibOp::DictGetOr => {
                let Type::Dict(key, value) = &args[0].ty else {
                    unreachable!("a dictionary method")
                };
                let (kt, vt) = (c_type(key), c_type(value));
                let k = self.temp(&kt, arg(1).to_string());
                match op {
                    LibOp::DictContains => {
                        ("bool", format!("kza_dict_find({}, &{k}) >= 0", arg(0)))
                    }
                    LibOp::DictRemove => {
                        let out = self.fresh("t");
                        self.line(format!("{vt} {out};"));
                        self.line(format!(
                            "kza_dict_remove({}, &{k}, &{out}, {line}, {col});",
                            arg(0)
                        ));
                        return Ok(out);
                    }
                    _ => {
                        let fallback = self.temp(&vt, arg(2).to_string());
                        let found = format!("kza_dict_get_or({}, &{k}, &{fallback})", arg(0));
                        return Ok(self.temp(&vt, format!("*({vt} *){found}")));
                    }
                }
            }
        };
        Ok(self.temp(ty, value))
    }

    /// A C expression: whether two values of type `ty` are equal (as `==` compares them).
    fn equal(&mut self, a: &str, b: &str, ty: &Type) -> String {
        match ty {
            Type::Function(_) => format!("kza_fn_eq({a}, {b})"),
            Type::Str => format!("kza_str_eq({a}, {b})"),
            Type::List(elem) => {
                let name = self.list_name(elem);
                format!("kza_eq_{name}({a}, {b})")
            }
            Type::Dict(key, value) => {
                let name = self.dict_name(key, value);
                format!("kza_eq_{name}({a}, {b})")
            }
            // Values of these types carry no data: there is only one of each.
            Type::Builtin(_) | Type::Class(_) => "true".to_string(),
            _ => format!("{a} == {b}"),
        }
    }

    fn read_var(&mut self, var: VarRef, span: Span) -> Result<String> {
        match var {
            VarRef::Global(g) => {
                let global = &self.module.globals[g.0];
                // A function may run before the global is declared (the interpreter then
                // reports an unknown name). Top-level code cannot.
                if self.func != MAIN {
                    let message = c_string(&format!("белгісіз атау '{}'", global.name));
                    self.line(format!(
                        "if (!g{}_set) kza_fail(KZA_TITLE_RUNTIME, {message}, {}, {});",
                        g.0,
                        span.packed_line(),
                        span.col
                    ));
                }
                let ty = c_type(&global.ty);
                Ok(self.temp(ty, format!("g{}", g.0)))
            }
            VarRef::Local(owner, local) => {
                let ty = c_type(&self.module.function(owner).locals[local.0].ty);
                let slot = self.local_slot(owner, local, Some("белгісіз атау"), span);
                Ok(self.temp(ty, slot))
            }
        }
    }

    /// A value of a declared function, or of a method bound to `object`.
    fn function_value(&mut self, func: FnId, object: Option<String>) -> Result<String> {
        let env = match self.home.get(&func) {
            Some(frame) => self.frame_expr(*frame),
            None => "NULL".to_string(),
        };
        let (trampoline, object) = match object {
            Some(object) => {
                self.bound.insert(func);
                (format!("{}_bound", fn_name(func)), object)
            }
            None => {
                self.values.insert(func);
                (format!("{}_value", fn_name(func)), "NULL".to_string())
            }
        };
        let text = format!("<функция {}>", self.module.function(func).name);
        Ok(self.temp(
            "kza_fn *",
            format!(
                "kza_fn_new((void (*)(void)){trampoline}, {env}, {object}, {}, {})",
                c_string(&text),
                func.0
            ),
        ))
    }

    /// Calls the function value `function` (not `NULL`) of type `ty`.
    fn call_value(
        &mut self,
        function: &str,
        ty: &Type,
        args: Vec<String>,
        span: Span,
    ) -> Result<String> {
        let Type::Function(ft) = ty else {
            unreachable!("the checker gives function values a function type")
        };
        let pointer = Self::pointer_type(ft);
        let call = format!(
            "(({pointer}){function}->code)({function}{})",
            more_args(&args)
        );
        self.line(format!("kza_enter({}, {});", span.packed_line(), span.col));
        let result = match &ft.ret {
            Some(ret) => {
                let ret = c_type(ret);
                self.temp(&ret, call)
            }
            None => {
                self.line(format!("{call};"));
                "NULL".to_string()
            }
        };
        self.line("kza_leave();");
        Ok(result)
    }

    fn type_name(&mut self, arg: &Expr) -> Result<String> {
        let name = match &arg.ty {
            Type::Int => "бүтін",
            Type::Float => "бөлшек",
            Type::Str => "мәтін",
            Type::Bool => "логикалық",
            Type::Null => "бос",
            Type::List(_) => "тізім",
            Type::Dict(..) => "сөздік",
            Type::Builtin(_) => "функция",
            Type::Class(_) => "сынып",
            // An object's class is decided when the program runs (a subclass, or `бос`).
            Type::Object(_) => {
                let value = self.expr(arg)?;
                return Ok(self.temp("kza_str", format!("kza_object_type({value})")));
            }
            // References may be empty: decided when the program runs.
            Type::Function(_) => {
                let name = "функция".to_string();
                let value = self.expr(arg)?;
                return Ok(self.temp(
                    "kza_str",
                    format!(
                        "({value} == NULL ? {} : {})",
                        str_literal("бос"),
                        str_literal(&name)
                    ),
                ));
            }
            Type::Error => unreachable!("checked modules have no error types"),
        };
        self.expr(arg)?;
        Ok(str_literal(name))
    }

    /// The C type and expression of `a op b`; `left` is the type of `a`.
    fn operation(
        &mut self,
        op: BinaryOp,
        a: &str,
        b: &str,
        left: &Type,
        span: Span,
    ) -> Result<(&'static str, String)> {
        let (line, col) = (span.packed_line(), span.col);
        let checked = |name: &str| {
            (
                "int64_t",
                format!("kza_{name}_int({a}, {b}, {line}, {col})"),
            )
        };
        let symbol = |cmp: Comparison| match cmp {
            Comparison::Lt => "<",
            Comparison::LtEq => "<=",
            Comparison::Gt => ">",
            Comparison::GtEq => ">=",
        };
        Ok(match op {
            BinaryOp::AddInt => checked("add"),
            BinaryOp::SubInt => checked("sub"),
            BinaryOp::MulInt => checked("mul"),
            BinaryOp::DivInt => checked("div"),
            BinaryOp::RemInt => checked("rem"),
            BinaryOp::AddFloat => ("double", format!("{a} + {b}")),
            BinaryOp::SubFloat => ("double", format!("{a} - {b}")),
            BinaryOp::MulFloat => ("double", format!("{a} * {b}")),
            BinaryOp::DivFloat => ("double", format!("{a} / {b}")),
            BinaryOp::RemFloat => ("double", format!("fmod({a}, {b})")),
            BinaryOp::Concat => ("kza_str", format!("kza_concat({a}, {b})")),
            BinaryOp::ConcatList => ("kza_list *", format!("kza_list_concat({a}, {b})")),
            BinaryOp::Cmp(cmp, CmpKind::Int | CmpKind::Float) => {
                ("bool", format!("{a} {} {b}", symbol(cmp)))
            }
            BinaryOp::Cmp(cmp, CmpKind::Str) => {
                ("bool", format!("kza_str_cmp({a}, {b}) {} 0", symbol(cmp)))
            }
            BinaryOp::Eq(kind) | BinaryOp::NotEq(kind) => {
                let equal = match kind {
                    // Function values are equal when they are the same function of the same
                    // closure and object; other references when they are the same object.
                    EqKind::Ref if matches!(left, Type::Function(_)) => {
                        format!("kza_fn_eq({a}, {b})")
                    }
                    EqKind::Int | EqKind::Float | EqKind::Bool | EqKind::Ref => {
                        format!("{a} == {b}")
                    }
                    EqKind::Str => format!("kza_str_eq({a}, {b})"),
                    EqKind::Always => "true".to_string(),
                    EqKind::List => {
                        let name = self.list_name(element_type(left));
                        format!("kza_eq_{name}({a}, {b})")
                    }
                    EqKind::Dict => self.equal(a, b, left),
                };
                let value = if matches!(op, BinaryOp::Eq(_)) {
                    equal
                } else {
                    format!("!({equal})")
                };
                ("bool", value)
            }
        })
    }

    /// `және` / `немесе`: the right side runs only when needed.
    fn logical(&mut self, and: bool, left: &Expr, right: &Expr) -> Result<String> {
        let a = self.expr(left)?;
        let result = self.temp("bool", a);
        let test = if and {
            result.clone()
        } else {
            format!("!{result}")
        };
        self.line(format!("if ({test}) {{"));
        self.indent += 1;
        let b = self.expr(right)?;
        self.line(format!("{result} = {b};"));
        self.indent -= 1;
        self.line("}");
        Ok(result)
    }

    fn convert(&mut self, conversion: Conversion, operand: &Expr, expr: &Expr) -> Result<String> {
        let (line, col) = (expr.span.packed_line(), expr.span.col);
        if conversion == Conversion::Null {
            self.expr(operand)?;
            return Ok("NULL".to_string());
        }
        let a = self.expr(operand)?;
        Ok(match conversion {
            Conversion::IntToFloat => self.temp("double", format!("(double){a}")),
            Conversion::ToStr => {
                let text = self.text_of(&a, &operand.ty);
                self.temp("kza_str", text)
            }
            Conversion::FloatToInt => {
                self.temp("int64_t", format!("kza_float_to_int({a}, {line}, {col})"))
            }
            Conversion::BoolToInt => self.temp("int64_t", format!("({a} ? 1 : 0)")),
            Conversion::StrToInt => {
                self.temp("int64_t", format!("kza_str_to_int({a}, {line}, {col})"))
            }
            Conversion::StrToFloat => {
                self.temp("double", format!("kza_str_to_float({a}, {line}, {col})"))
            }
            Conversion::Null => unreachable!("handled above"),
        })
    }

    /// A C expression for the text of a value, as `жаз` prints it.
    fn text_of(&mut self, value: &str, ty: &Type) -> String {
        match ty {
            Type::Int => format!("kza_int_to_str({value})"),
            Type::Float => format!("kza_float_to_str({value})"),
            Type::Bool => format!("kza_bool_to_str({value})"),
            Type::Null => "kza_null_to_str()".to_string(),
            Type::Str => value.to_string(),
            Type::List(elem) => {
                let name = self.list_name(elem);
                format!("kza_show_{name}({value}, 0)")
            }
            Type::Dict(key, elem) => {
                let name = self.dict_name(key, elem);
                format!("kza_show_{name}({value}, 0)")
            }
            Type::Object(_) => format!("kza_object_text({value})"),
            Type::Function(_) => format!("kza_fn_to_str({value})"),
            Type::Builtin(_) | Type::Class(_) => self.unit_text(ty),
            Type::Error => unreachable!("checked modules have no error types"),
        }
    }

    /// A built-in function or a class as text.
    fn unit_text(&self, ty: &Type) -> String {
        match ty {
            Type::Builtin(builtin) => {
                str_literal(&format!("<кірістірілген функция {}>", builtin.name()))
            }
            Type::Class(class) => {
                str_literal(&format!("<сынып {}>", self.module.class(*class).name))
            }
            _ => unreachable!("only built-in functions and classes"),
        }
    }

    /// Fails with a type error, as the interpreter does, when a reference is `бос`.
    fn null_check(&mut self, value: &str, message: &str, span: Span) {
        self.line(format!(
            "if ({value} == NULL) kza_fail(KZA_TITLE_TYPE, {}, {}, {});",
            c_string(message),
            span.packed_line(),
            span.col
        ));
    }

    /// `жаңа Сынып(args)`: the arguments, a new object, its field initializers (not counted
    /// in the call depth), then the constructor.
    fn new_object(&mut self, class: ClassId, args: &[Expr], span: Span) -> Result<String> {
        let module = self.module;
        let info = module.class(class);
        let mut values = self.exprs(args)?;
        let object = self.temp(
            "void *",
            format!("kza_new_object(sizeof(kza_c{}))", class.0),
        );
        self.line(format!("KZA_CLASS({object}) = &kza_info{};", class.0));
        // Every field has its type's default value until its initializer runs; numbers,
        // `бос` and `жалған` are zero bytes already.
        for (i, field) in info.fields.iter().enumerate() {
            let value = match &field.ty {
                Type::Str => "kza_str_lit(\"\", 0)".to_string(),
                Type::List(elem) => format!("kza_list_new(sizeof({}), 0)", c_type(elem)),
                Type::Dict(key, value) => format!(
                    "kza_dict_new({}, sizeof({}), sizeof({}))",
                    key_kind(key),
                    c_type(key),
                    c_type(value)
                ),
                _ => continue,
            };
            let slot = field_slot(module, &object, class, i);
            self.line(format!("{slot} = {value};"));
        }
        let mut init_args = vec![object.clone()];
        if let Some(frame) = self.home.get(&info.field_init) {
            init_args.insert(0, self.frame_expr(*frame));
        }
        self.line(format!(
            "{}({});",
            fn_name(info.field_init),
            init_args.join(", ")
        ));
        // Its own constructor, or the nearest ancestor's.
        let mut owner = Some(class);
        let constructor = loop {
            match owner {
                None => break None,
                Some(c) if module.class(c).constructor.is_some() => {
                    break module.class(c).constructor;
                }
                Some(c) => owner = module.class(c).parent,
            }
        };
        if let Some(constructor) = constructor {
            values.insert(0, object.clone());
            self.emit_call(constructor, values, span)?;
        }
        Ok(object)
    }

    /// The functions `name` runs for objects whose type is `class` (a class or an
    /// interface): one per class that can be there, its own or inherited.
    fn implementations(&self, class: ClassId, name: &str) -> Vec<(ClassId, FnId)> {
        let module = self.module;
        (0..module.classes.len())
            .map(ClassId)
            .filter(|c| !module.class(*c).is_interface && is_subtype(module, *c, class))
            .filter_map(|c| module.class(c).dispatch.get(name).map(|f| (c, *f)))
            .collect()
    }

    /// The methods to choose from, grouped: each function with the classes that run it.
    fn dispatch_groups(
        &self,
        class: ClassId,
        name: &str,
        span: Span,
    ) -> Result<Vec<(FnId, Vec<ClassId>)>> {
        let mut groups: Vec<(FnId, Vec<ClassId>)> = Vec::new();
        for (c, func) in self.implementations(class, name) {
            match groups.iter_mut().find(|(f, _)| *f == func) {
                Some((_, classes)) => classes.push(c),
                None => groups.push((func, vec![c])),
            }
        }
        // A method that needs the variables of an enclosing function can only be called
        // where that function's frame is visible.
        for (func, _) in &groups {
            if let Some(frame) = self.home.get(func) {
                if !self.frame_visible(*frame) && groups.len() > 1 {
                    return Err(KzaError::new(
                        ErrorKind::Unsupported,
                        "Компиляция шектеуі: функция ішінде жарияланған мұрагер сыныптың әдісін осы жерден шақыру",
                        span,
                    ));
                }
            }
        }
        Ok(groups)
    }

    /// `object.name(values...)`: the method of the object's class when the program runs.
    fn dispatch_call(
        &mut self,
        object: &str,
        class: ClassId,
        name: &str,
        values: Vec<String>,
        ret: &Type,
        span: Span,
    ) -> Result<String> {
        let groups = self.dispatch_groups(class, name, span)?;
        if groups.len() == 1 {
            return self.emit_call(groups[0].0, values, span);
        }
        let result = (*ret != Type::Null).then(|| self.fresh("t"));
        if let Some(result) = &result {
            self.line(format!("{} {result};", c_type(ret)));
        }
        self.line(format!("switch (KZA_CLASS({object})->id) {{"));
        let last = groups.len() - 1;
        for (i, (func, classes)) in groups.into_iter().enumerate() {
            if i == last {
                self.line("default: {");
            } else {
                let cases: Vec<String> = classes.iter().map(|c| format!("case {}:", c.0)).collect();
                self.line(format!("{} {{", cases.join(" ")));
            }
            self.indent += 1;
            let value = self.emit_call(func, values.clone(), span)?;
            if let Some(result) = &result {
                self.line(format!("{result} = {value};"));
            }
            self.line("break;");
            self.indent -= 1;
            self.line("}");
        }
        self.line("}");
        Ok(result.unwrap_or_else(|| "NULL".to_string()))
    }

    /// `object.name` as a value: bound to the method of the object's class.
    fn method_value(
        &mut self,
        object: &str,
        class: ClassId,
        name: &str,
        span: Span,
    ) -> Result<String> {
        let groups = self.dispatch_groups(class, name, span)?;
        if groups.len() == 1 {
            return self.function_value(groups[0].0, Some(object.to_string()));
        }
        let result = self.fresh("t");
        self.line(format!("kza_fn *{result};"));
        self.line(format!("switch (KZA_CLASS({object})->id) {{"));
        let last = groups.len() - 1;
        for (i, (func, classes)) in groups.into_iter().enumerate() {
            if i == last {
                self.line("default: {");
            } else {
                let cases: Vec<String> = classes.iter().map(|c| format!("case {}:", c.0)).collect();
                self.line(format!("{} {{", cases.join(" ")));
            }
            self.indent += 1;
            let value = self.function_value(func, Some(object.to_string()))?;
            self.line(format!("{result} = {value};"));
            self.line("break;");
            self.indent -= 1;
            self.line("}");
        }
        self.line("}");
        Ok(result)
    }

    fn assign(
        &mut self,
        place: &Place,
        op: Option<BinaryOp>,
        value: &Expr,
        expr: &Expr,
    ) -> Result<String> {
        let (var, target_span) = match place {
            Place::Var { var, span } => (*var, *span),
            Place::Field {
                object,
                field,
                span,
            } => return self.assign_field(object, field.0, *span, op, value, expr),
            Place::Index { list, index } => {
                return self.assign_element(list, index, op, value, expr)
            }
            Place::DictEntry { dict, key } => return self.assign_entry(dict, key, op, value, expr),
        };
        let module = self.module;
        let (name, var_ty) = match var {
            VarRef::Global(g) => {
                let global = &module.globals[g.0];
                if self.func != MAIN {
                    let message = c_string(&format!("белгісіз айнымалы '{}'", global.name));
                    self.line(format!(
                        "if (!g{}_set) kza_fail(KZA_TITLE_RUNTIME, {message}, {}, {});",
                        g.0,
                        target_span.packed_line(),
                        target_span.col
                    ));
                }
                (format!("g{}", g.0), &global.ty)
            }
            VarRef::Local(owner, local) => (
                self.local_slot(owner, local, Some("белгісіз айнымалы"), target_span),
                &module.function(owner).locals[local.0].ty,
            ),
        };
        let ty = c_type(var_ty);
        // As in the interpreter: the value first, then the current value of the variable.
        let value = self.expr(value)?;
        let new_value = match op {
            None => value,
            Some(op) => self.operation(op, &name, &value, var_ty, expr.span)?.1,
        };
        let result = self.temp(ty, new_value);
        self.line(format!("{name} = {result};"));
        Ok(result)
    }

    /// `object.field = value` (or `op=`): the object and its check, then the value.
    fn assign_field(
        &mut self,
        object: &Expr,
        field: usize,
        target: Span,
        op: Option<BinaryOp>,
        value: &Expr,
        expr: &Expr,
    ) -> Result<String> {
        let module = self.module;
        let class = object_class(&object.ty);
        let field_ty = &module.class(class).fields[field].ty;
        let ty = c_type(field_ty);
        let o = self.expr(object)?;
        self.null_check(&o, "бос түрінің өрістері жоқ", target);
        let v = self.expr(value)?;
        let slot = field_slot(module, &o, class, field);
        let new_value = match op {
            None => v,
            Some(op) => self.operation(op, &slot, &v, field_ty, expr.span)?.1,
        };
        let result = self.temp(&ty, new_value);
        self.line(format!("{slot} = {result};"));
        Ok(result)
    }

    /// `тізім[i] = value` (or `op=`): the list, the index, the value, then the index check.
    fn assign_element(
        &mut self,
        list: &Expr,
        index: &Expr,
        op: Option<BinaryOp>,
        value: &Expr,
        expr: &Expr,
    ) -> Result<String> {
        let elem = element_type(&list.ty);
        let ty = c_type(elem);
        let l = self.expr(list)?;
        let i = self.expr(index)?;
        let v = self.expr(value)?;
        let slot = self.fresh("p");
        self.line(format!(
            "{ty} *{slot} = ({ty} *)kza_list_at({l}, {i}, {}, {});",
            index.span.packed_line(),
            index.span.col
        ));
        let new_value = match op {
            None => v,
            Some(op) => {
                self.operation(op, &format!("*{slot}"), &v, elem, expr.span)?
                    .1
            }
        };
        let result = self.temp(&ty, new_value);
        self.line(format!("*{slot} = {result};"));
        Ok(result)
    }

    /// `с[кілт] = value` (or `op=`, which needs the key): the dictionary, the key, the value.
    fn assign_entry(
        &mut self,
        dict: &Expr,
        key: &Expr,
        op: Option<BinaryOp>,
        value: &Expr,
        expr: &Expr,
    ) -> Result<String> {
        let Type::Dict(_, value_ty) = &dict.ty else {
            unreachable!("an entry of a dictionary")
        };
        let vt = c_type(value_ty);
        let d = self.expr(dict)?;
        let k = self.expr(key)?;
        let k = self.temp(c_type(&key.ty), k);
        let v = self.expr(value)?;
        let new_value = match op {
            None => v,
            Some(op) => {
                let (kl, kc) = (key.span.packed_line(), key.span.col);
                let current = format!("(*({vt} *)kza_dict_get({d}, &{k}, {kl}, {kc}))");
                self.operation(op, &current, &v, value_ty, expr.span)?.1
            }
        };
        let result = self.temp(&vt, new_value);
        self.line(format!("kza_dict_set({d}, &{k}, &{result});"));
        Ok(result)
    }

    /// Calls a declared function with already computed arguments, counting the call depth.
    /// A function declared where frames exist also gets its environment.
    fn emit_call(&mut self, func: FnId, mut values: Vec<String>, span: Span) -> Result<String> {
        if let Some(frame) = self.home.get(&func) {
            values.insert(0, self.frame_expr(*frame));
        }
        let callee = self.module.function(func);
        let call = format!("{}({})", fn_name(func), values.join(", "));
        self.line(format!("kza_enter({}, {});", span.packed_line(), span.col));
        let result = match &callee.ret {
            Some(ty) => {
                let ty = c_type(ty);
                self.temp(&ty, call)
            }
            None => {
                self.line(format!("{call};"));
                "NULL".to_string()
            }
        };
        self.line("kza_leave();");
        Ok(result)
    }

    fn print(&mut self, args: &[Expr]) -> Result<String> {
        let values = self.exprs(args)?;
        for (i, (value, arg)) in values.iter().zip(args).enumerate() {
            if i > 0 {
                self.line("kza_out_cstr(\" \");");
            }
            let text = self.text_of(value, &arg.ty);
            self.line(format!("kza_out({text});"));
        }
        self.line("kza_out_end();");
        Ok("NULL".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn c_strings_escape_non_ascii_as_octal() {
        assert_eq!(c_string("a\"?\\"), r#""a\"\?\\""#);
        assert_eq!(c_string("ә1"), r#""\323\2311""#);
    }

    #[test]
    fn float_literals_are_doubles() {
        assert_eq!(float_literal(2.0), "2.0");
        assert_eq!(float_literal(0.1), "0.1");
        assert_eq!(float_literal(1e300), "1e300");
    }

    #[test]
    fn list_types_have_short_names() {
        let ty = Type::List(Box::new(Type::List(Box::new(Type::Str))));
        assert_eq!(mangle(&ty), "lls");
    }
}
