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
use crate::interpreter;
use crate::ir::{
    BinaryOp, ClassId, CmpKind, Comparison, Conversion, EqKind, Expr, ExprKind, FnId, FnType,
    LocalId, Module, Place, Stmt, Type, UnaryOp, VarRef, MAIN,
};
use crate::token::Span;
use crate::value::{Builtin, MAX_DISPLAY_DEPTH};

const RUNTIME: &str = include_str!("../runtime/kza_runtime.c");

type Result<T> = std::result::Result<T, KzaError>;

/// Generates the C program for a checked module. `source` and `file_name` are embedded for
/// run-time error messages.
pub fn generate(module: &Module, source: &str, file_name: &str) -> Result<String> {
    let mut gen = Gen {
        module,
        body: String::new(),
        indent: 0,
        temps: 0,
        func: MAIN,
        lists: BTreeMap::new(),
        frame_parents: Vec::new(),
        frame_structs: String::new(),
        frame_of_local: HashMap::new(),
        home: HashMap::new(),
        frames: Vec::new(),
        values: BTreeSet::new(),
        bound: BTreeSet::new(),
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
        let pending: Vec<(String, Type)> = gen
            .lists
            .iter()
            .filter(|(name, _)| !written.contains(*name))
            .map(|(name, elem)| (name.clone(), elem.clone()))
            .collect();
        if pending.is_empty() {
            break;
        }
        for (name, elem) in pending {
            let (prototype, code) = gen.list_helpers(&name, &elem)?;
            helper_prototypes.push_str(&prototype);
            helpers.push_str(&code);
            written.insert(name);
        }
    }

    // Objects are structs of their fields; declare every struct first, since fields may refer
    // to other classes.
    let mut structs = String::new();
    for (i, class) in module.classes.iter().enumerate() {
        writeln!(
            structs,
            "typedef struct kza_c{i} kza_c{i}; /* {} */",
            comment(&class.name)
        )
        .unwrap();
    }
    for (i, class) in module.classes.iter().enumerate() {
        writeln!(structs, "struct kza_c{i} {{").unwrap();
        if class.fields.is_empty() {
            writeln!(structs, "    char unused;").unwrap();
        }
        for (j, field) in class.fields.iter().enumerate() {
            let ty = c_type(&field.ty);
            writeln!(structs, "    {ty} f{j}; /* {} */", comment(&field.name)).unwrap();
        }
        writeln!(structs, "}};").unwrap();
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
    c.push_str(&constants(source, file_name));
    c.push('\n');
    c.push_str(RUNTIME);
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
    writeln!(
        c,
        "int main(void) {{\n    return kza_main({});\n}}",
        fn_name(MAIN)
    )
    .unwrap();
    Ok(c)
}

/// The definitions the runtime expects before it (see `runtime/kza_runtime.c`).
fn constants(source: &str, file_name: &str) -> String {
    let mut c = String::from("#define KZA_GENERATED 1\n");
    writeln!(c, "static const char KZA_FILE[] = {};", c_string(file_name)).unwrap();
    writeln!(c, "{}", byte_array("KZA_SOURCE", source)).unwrap();
    writeln!(c, "#define KZA_SOURCE_LEN {}", source.len()).unwrap();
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
    ];
    for (name, text) in texts {
        writeln!(c, "static const char {name}[] = {};", c_string(&text)).unwrap();
    }
    c
}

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
        Type::Object(class) => format!("kza_c{} *", class.0),
        Type::Function(_) => "kza_fn *".into(),
        // A built-in function or a class as a value carries no data: its type says it all.
        Type::Builtin(_) | Type::Class(_) => "char".into(),
        Type::Error => unreachable!("checked modules have no error types"),
    }
}

/// Whether a value of this type may point to memory the garbage collector manages.
fn holds_pointers(ty: &Type) -> bool {
    match ty {
        Type::Str | Type::List(_) | Type::Object(_) | Type::Function(_) => true,
        Type::Int | Type::Float | Type::Bool | Type::Null | Type::Builtin(_) | Type::Class(_) => {
            false
        }
        Type::Error => unreachable!("checked modules have no error types"),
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
            params.push(format!("{ty} l{}", local.0));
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
        let (show, equal) = match elem {
            Type::Int => ("kza_int_to_str(x)".to_string(), "x == y".to_string()),
            Type::Float => ("kza_float_to_str(x)".into(), "x == y".into()),
            Type::Bool => ("kza_bool_to_str(x)".into(), "x == y".into()),
            Type::Null => ("kza_null_to_str()".into(), "x == y".into()),
            Type::Str => ("kza_str_debug(x)".into(), "kza_str_eq(x, y)".into()),
            Type::List(inner) => {
                let inner = self.list_name(inner);
                (
                    format!("kza_show_{inner}(x, depth + 1)"),
                    format!("kza_eq_{inner}(x, y)"),
                )
            }
            Type::Object(class) => (self.object_text("x", *class), "x == y".into()),
            Type::Function(_) => ("kza_fn_to_str(x)".into(), "kza_fn_eq(x, y)".into()),
            Type::Builtin(_) | Type::Class(_) => (self.unit_text(elem), "true".into()),
            Type::Error => unreachable!("checked modules have no error types"),
        };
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
                let ty = c_type(&locals[local.0].ty);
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
                span.line, span.col
            ));
        }
        slot
    }

    // ------------------------------------------------------------ statements

    fn stmts(&mut self, stmts: &[Stmt]) -> Result<()> {
        stmts.iter().try_for_each(|stmt| self.stmt(stmt))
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
                            let ty = c_type(&info.ty);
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
                self.scope(body, &[], false)?;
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
                self.scope(body, &[(Self::loop_local(*var), counter)], true)?;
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
                self.scope(body, &[(Self::loop_local(*var), item)], true)?;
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
                self.scope(body, &[(Self::loop_local(*var), char)], true)?;
                self.indent -= 1;
                self.line("}");
            }
            Stmt::Break => self.line("break;"),
            Stmt::Continue => self.line("continue;"),
            Stmt::Return(None) => self.line("return;"),
            Stmt::Return(Some(value)) => {
                let value = self.expr(value)?;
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
        }
        Ok(())
    }

    // ----------------------------------------------------------- expressions

    /// Emits the statements that compute `expr` and returns a C expression for its value:
    /// a literal or a temporary.
    fn expr(&mut self, expr: &Expr) -> Result<String> {
        let span = expr.span;
        let (line, col) = (span.line, span.col);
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
            ExprKind::Range(start, end) => {
                let a = self.expr(start)?;
                let b = self.expr(end)?;
                self.temp("kza_list *", format!("kza_range({a}, {b}, {line}, {col})"))
            }
            ExprKind::Index { object, index } => {
                let o = self.expr(object)?;
                let i = self.expr(index)?;
                let (il, ic) = (index.span.line, index.span.col);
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
                    Type::List(_) => self.temp("int64_t", format!("{o}->len")),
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
                let info = &module.class(object_class(&object.ty)).fields[field.0];
                let o = self.expr(object)?;
                self.null_check(&o, &format!("бос түрінде '{}' мүшесі жоқ", info.name), span);
                let ty = c_type(&info.ty);
                self.temp(&ty, format!("{o}->f{}", field.0))
            }
            ExprKind::Method { object, method } => {
                let o = self.expr(object)?;
                let name = &self.module.function(*method).name;
                self.null_check(&o, &format!("бос түрінде '{name}' мүшесі жоқ"), span);
                self.function_value(*method, Some(o))?
            }
            ExprKind::CallMethod {
                object,
                method,
                args,
            } => {
                let o = self.expr(object)?;
                let mut values = vec![o.clone()];
                values.extend(self.exprs(args)?);
                // As in the interpreter: the object and the arguments first, then the check.
                let name = &self.module.function(*method).name;
                self.null_check(&o, &format!("бос түрінде '{name}' әдісі жоқ"), span);
                self.emit_call(*method, values, span)?
            }
            ExprKind::CallField {
                object,
                field,
                args,
            } => {
                let module = self.module;
                let info = &module.class(object_class(&object.ty)).fields[field.0];
                let o = self.expr(object)?;
                let values = self.exprs(args)?;
                self.null_check(&o, &format!("бос түрінде '{}' әдісі жоқ", info.name), span);
                let function = self.temp("kza_fn *", format!("{o}->f{}", field.0));
                self.null_check(&function, "бос түрін шақыруға болмайды", span);
                self.call_value(&function, &info.ty, values, span)?
            }
        })
    }

    fn exprs(&mut self, exprs: &[Expr]) -> Result<Vec<String>> {
        exprs.iter().map(|e| self.expr(e)).collect()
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
                        g.0, span.line, span.col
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
        self.line(format!("kza_enter({}, {});", span.line, span.col));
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
            Type::Builtin(_) => "функция",
            Type::Class(_) => "сынып",
            // References may be empty: decided when the program runs.
            Type::Object(_) | Type::Function(_) => {
                let name = match &arg.ty {
                    Type::Object(class) => self.module.class(*class).name.clone(),
                    _ => "функция".to_string(),
                };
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
        let (line, col) = (span.line, span.col);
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
        let (line, col) = (expr.span.line, expr.span.col);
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
            Type::Object(class) => self.object_text(value, *class),
            Type::Function(_) => format!("kza_fn_to_str({value})"),
            Type::Builtin(_) | Type::Class(_) => self.unit_text(ty),
            Type::Error => unreachable!("checked modules have no error types"),
        }
    }

    /// An object as text: `<Адам нысаны>`, or `бос`.
    fn object_text(&self, value: &str, class: ClassId) -> String {
        let text = format!("<{} нысаны>", self.module.class(class).name);
        format!(
            "({value} == NULL ? kza_null_to_str() : {})",
            str_literal(&text)
        )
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
            span.line,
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
            format!("kza_c{} *", class.0),
            format!("(kza_c{0} *)kza_new_object(sizeof(kza_c{0}))", class.0),
        );
        let mut init_args = vec![object.clone()];
        if let Some(frame) = self.home.get(&info.field_init) {
            init_args.insert(0, self.frame_expr(*frame));
        }
        self.line(format!(
            "{}({});",
            fn_name(info.field_init),
            init_args.join(", ")
        ));
        if let Some(constructor) = info.constructor {
            values.insert(0, object.clone());
            self.emit_call(constructor, values, span)?;
        }
        Ok(object)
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
        };
        let module = self.module;
        let (name, var_ty) = match var {
            VarRef::Global(g) => {
                let global = &module.globals[g.0];
                if self.func != MAIN {
                    let message = c_string(&format!("белгісіз айнымалы '{}'", global.name));
                    self.line(format!(
                        "if (!g{}_set) kza_fail(KZA_TITLE_RUNTIME, {message}, {}, {});",
                        g.0, target_span.line, target_span.col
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
        let field_ty = &module.class(object_class(&object.ty)).fields[field].ty;
        let ty = c_type(field_ty);
        let o = self.expr(object)?;
        self.null_check(&o, "бос түрінің өрістері жоқ", target);
        let v = self.expr(value)?;
        let slot = format!("{o}->f{field}");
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
            index.span.line, index.span.col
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

    /// Calls a declared function with already computed arguments, counting the call depth.
    /// A function declared where frames exist also gets its environment.
    fn emit_call(&mut self, func: FnId, mut values: Vec<String>, span: Span) -> Result<String> {
        if let Some(frame) = self.home.get(&func) {
            values.insert(0, self.frame_expr(*frame));
        }
        let callee = self.module.function(func);
        let call = format!("{}({})", fn_name(func), values.join(", "));
        self.line(format!("kza_enter({}, {});", span.line, span.col));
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
