//! KIR — the typed intermediate representation of a checked program.
//!
//! The checker builds a [`Module`] while it checks a program; backends (the C code generator)
//! work from KIR, never from the AST. Everything a backend needs is explicit:
//!
//! - every expression carries its type;
//! - names are resolved to globals, locals, functions and classes;
//! - methods and constructors are functions whose first parameter is `бұл`;
//! - implicit conversions (`бүтін` → `бөлшек`, values joined to text with `+`) are
//!   [`ExprKind::Convert`] nodes, and every operator is resolved for its operand types;
//! - every node keeps its source position for run-time error messages.
//!
//! Semantics backends must preserve (the interpreter is the reference):
//!
//! - Evaluation is left to right: operands, arguments, list elements. C does not fix this
//!   order, so the C backend must sequence side effects itself.
//! - Variables declared at the top level of the program are [`Global`]s. A function may read
//!   a global before its declaration has run; that is a run-time error ("белгісіз атау").
//! - `Function::captures` lists variables of enclosing functions that a function uses
//!   directly. A function that calls a capturing function must also provide its environment.
//! - `FnKind::FieldInit` functions do not count toward the call-depth limit.

use std::collections::BTreeMap;
use std::fmt::{self, Write as _};
use std::rc::Rc;

use crate::token::Span;
use crate::value::Builtin;

macro_rules! id {
    ($name:ident, $prefix:literal) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub usize);

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!($prefix, "{}"), self.0)
            }
        }
    };
}

id!(FnId, "f");
id!(ClassId, "c");
id!(GlobalId, "g");
id!(LocalId, "l");
id!(FieldId, "");

/// The function that runs the top-level statements of the program.
pub const MAIN: FnId = FnId(0);

#[derive(Debug, Default)]
pub struct Module {
    /// Indexed by [`FnId`]; `functions[0]` is [`MAIN`].
    pub functions: Vec<Function>,
    /// Indexed by [`ClassId`].
    pub classes: Vec<Class>,
    /// Indexed by [`GlobalId`].
    pub globals: Vec<Global>,
}

impl Module {
    pub fn function(&self, id: FnId) -> &Function {
        &self.functions[id.0]
    }

    pub fn class(&self, id: ClassId) -> &Class {
        &self.classes[id.0]
    }
}

#[derive(Debug)]
pub struct Global {
    pub name: String,
    pub ty: Type,
}

#[derive(Debug)]
pub struct Function {
    pub name: String,
    pub kind: FnKind,
    /// The function this one is declared in; `None` only for [`MAIN`].
    pub parent: Option<FnId>,
    /// Parameters in order; for methods, constructors and field initializers the first one
    /// is `бұл`.
    pub params: Vec<LocalId>,
    /// `None` when the function returns nothing.
    pub ret: Option<Type>,
    /// Indexed by [`LocalId`]: parameters and every variable declared in the body.
    pub locals: Vec<Local>,
    /// Variables of enclosing functions used directly by this function.
    pub captures: Vec<VarRef>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FnKind {
    Main,
    Function,
    Method(ClassId),
    Constructor(ClassId),
    /// Sets the fields of a new object to their initial values, before the constructor.
    FieldInit(ClassId),
}

#[derive(Debug)]
pub struct Local {
    pub name: String,
    pub ty: Type,
    pub mutable: bool,
    /// Used by a nested function, so it must outlive the call (closures).
    pub captured: bool,
}

#[derive(Debug)]
pub struct Class {
    pub name: String,
    /// Indexed by [`FieldId`]: the parent's fields first (same ids), then this class's own.
    pub fields: Vec<Field>,
    /// This class's own methods.
    pub methods: Vec<FnId>,
    /// This class's own constructor; without one, a new object runs its parent's.
    pub constructor: Option<FnId>,
    /// Sets this class's own fields, after calling the parent's field initializer.
    pub field_init: FnId,
    pub parent: Option<ClassId>,
    /// The interfaces it says it implements (not counting its parent's).
    pub interfaces: Vec<ClassId>,
    /// An `интерфейс`: no fields, no objects of its own; its methods have no bodies.
    pub is_interface: bool,
    /// Every method its objects have, its own and inherited: name → the function that runs.
    pub dispatch: BTreeMap<String, FnId>,
    /// `ортақ` methods (functions without `бұл`).
    pub statics: Vec<FnId>,
}

#[derive(Debug)]
pub struct Field {
    pub name: String,
    pub ty: Type,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VarRef {
    Global(GlobalId),
    /// A local of the given function (possibly an enclosing one: a captured variable).
    Local(FnId, LocalId),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Type {
    Int,
    Float,
    Bool,
    Str,
    List(Box<Type>),
    /// `сөздік<K, V>`; keys are `бүтін`, `мәтін` or `логикалық`.
    Dict(Box<Type>, Box<Type>),
    /// A reference to an object; may be `бос`.
    Object(ClassId),
    /// A function value; may be `бос`.
    Function(Rc<FnType>),
    /// The type of `бос`, and of variables declared with type `бос`.
    Null,
    /// A built-in function used as a value.
    Builtin(Builtin),
    /// A class used as a value.
    Class(ClassId),
    /// Only in programs with errors; never in a module returned by the checker.
    Error,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FnType {
    pub params: Vec<Type>,
    pub ret: Option<Type>,
}

#[derive(Debug)]
pub enum Stmt {
    /// The functions declared in this block (hoisted, so it comes first), including the
    /// field initializers, constructors and methods of classes declared here. A closure's
    /// environment is the block it is declared in.
    Declare(Vec<FnId>),
    /// Declares a variable and gives it its first value.
    Let {
        var: VarRef,
        init: Expr,
    },
    Expr(Expr),
    If {
        cond: Expr,
        then_body: Vec<Stmt>,
        else_body: Vec<Stmt>,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
    },
    /// `үшін i ішінде a..b`; the bounds are evaluated once, the end is excluded.
    ForRange {
        var: VarRef,
        start: Expr,
        end: Expr,
        body: Vec<Stmt>,
    },
    /// Iterates over a copy of the list taken when the loop starts.
    ForList {
        var: VarRef,
        list: Expr,
        body: Vec<Stmt>,
    },
    /// Iterates over the characters of a string.
    ForStr {
        var: VarRef,
        string: Expr,
        body: Vec<Stmt>,
    },
    Break,
    Continue,
    /// In a function without a return type, the expression (of type `бос`) is evaluated
    /// for its effects only.
    Return(Option<Expr>),
    /// A nested scope.
    Block(Vec<Stmt>),
    /// `байқа`: an error while running `body` (or a function it calls) stops it and runs
    /// `handler`, with the message in `var`. The handler is not protected by this `байқа`.
    Try {
        body: Vec<Stmt>,
        var: Option<VarRef>,
        handler: Vec<Stmt>,
    },
    /// `лақтыр`: a run-time error whose message is the `мәтін` value.
    Throw(Expr),
}

#[derive(Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub ty: Type,
    pub span: Span,
}

#[derive(Debug)]
pub enum ExprKind {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(Rc<str>),
    Null,
    Var(VarRef),
    /// A declared function used as a value.
    Function(FnId),
    /// A built-in function used as a value.
    Builtin(Builtin),
    /// A class used as a value.
    Class(ClassId),
    List(Vec<Expr>),
    /// `{кілт: мән, ...}`: keys and values in order; a repeated key keeps its first place
    /// and its last value.
    Dict(Vec<(Expr, Expr)>),
    /// `с[кілт]`; an error if the key is not there.
    DictGet {
        dict: Box<Expr>,
        key: Box<Expr>,
    },
    /// `a..b` used as a value: the list of integers from `a` to `b - 1`.
    Range(Box<Expr>, Box<Expr>),
    Unary(UnaryOp, Box<Expr>),
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
    /// Short-circuit `және`.
    And(Box<Expr>, Box<Expr>),
    /// Short-circuit `немесе`.
    Or(Box<Expr>, Box<Expr>),
    Convert(Conversion, Box<Expr>),
    /// Stores into `place` and gives the stored value. The place's object and index are
    /// evaluated first, then `value`. With `op`, the stored value is `current op value`,
    /// where the current value is read after `value` is evaluated.
    Assign {
        place: Box<Place>,
        op: Option<BinaryOp>,
        value: Box<Expr>,
    },
    /// A direct call of a declared function.
    Call {
        func: FnId,
        args: Vec<Expr>,
    },
    /// `object.name(args)`; an error if `object` is `бос`. The method that runs is the one
    /// of the object's class when the program runs (a subclass may override it); `method`
    /// is the one the object's type has (`None` for an interface).
    CallMethod {
        object: Box<Expr>,
        name: String,
        method: Option<FnId>,
        args: Vec<Expr>,
    },
    /// `object.field(args)` where the field holds a function; an error if `object` is `бос`.
    CallField {
        object: Box<Expr>,
        field: FieldId,
        args: Vec<Expr>,
    },
    /// Calls a function value; an error if it is `бос`.
    CallValue {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
    /// `жаз`: prints the values separated by spaces, then a newline.
    Print(Vec<Expr>),
    /// `оқы`: prints the optional prompt, reads a line.
    Read(Option<Box<Expr>>),
    /// `түрі`: the type name of the value (`бос` for an empty reference).
    TypeName(Box<Expr>),
    /// Length of a string (in characters) or a list.
    Len(Box<Expr>),
    /// A new object: field initializers run, then the constructor.
    New {
        class: ClassId,
        args: Vec<Expr>,
    },
    /// An error if `object` is `бос`.
    Field {
        object: Box<Expr>,
        field: FieldId,
    },
    /// `object.name` as a value; an error if `object` is `бос`. As for `CallMethod`, the
    /// method is the object's class's.
    Method {
        object: Box<Expr>,
        name: String,
        method: Option<FnId>,
    },
    /// A list element or a string character; an error if the index is out of range.
    Index {
        object: Box<Expr>,
        index: Box<Expr>,
    },
    /// `тізім.қосу(value)`.
    Push {
        list: Box<Expr>,
        value: Box<Expr>,
    },
    /// A function of the standard library. For a method, the object is the first argument.
    /// The arguments are evaluated in order, then the operation runs.
    Lib {
        op: LibOp,
        args: Vec<Expr>,
    },
}

/// Standard library operations, each for one combination of argument types (the checker
/// inserts conversions, so `дәреже(2, 0.5)` is `PowFloat(2.0, 0.5)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibOp {
    /// `бүтін_бе(м)`: whether `бүтінге(м)` would succeed.
    IsInt,
    /// `бөлшек_пе(м)`: whether `бөлшекке(м)` would succeed.
    IsFloat,
    /// `кездейсоқ(а, б)`: a random integer from `а` to `б`, both included.
    Random,
    /// `уақыт()`: milliseconds since 1970-01-01 UTC.
    Time,
    /// `күт(мс)`: pauses for that many milliseconds.
    Sleep,
    Sqrt,
    PowInt,
    PowFloat,
    AbsInt,
    AbsFloat,
    MinInt,
    MaxInt,
    MinFloat,
    MaxFloat,
    /// `дөңгелекте(x)` of a float: the nearest integer, halves away from zero.
    Round,
    ReadFile,
    WriteFile,
    AppendFile,
    FileExists,
    DataDir,
    MakeDir,
    ListDir,
    IsDir,
    RemoveFile,
    RenameFile,
    FileSize,
    JoinPath,
    ProgramDir,
    OpenDialog,
    SaveDialog,
    FolderDialog,
    /// `м.бөл(бөлгіш)`
    StrSplit,
    /// `м.бөл()`: the words between whitespace.
    StrSplitWhitespace,
    StrReplace,
    StrContains,
    StrStartsWith,
    StrEndsWith,
    StrUpper,
    StrLower,
    StrSlice,
    StrTrim,
    StrFind,
    ListRemove,
    ListInsert,
    ListSort,
    ListReverse,
    ListSlice,
    ListContains,
    ListFind,
    ListJoin,
    /// `с.бар_ма(кілт)`
    DictContains,
    /// `с.жой(кілт)`: the value; an error if the key is not there.
    DictRemove,
    /// `с.кілттер()`: a new list, in order.
    DictKeys,
    /// `с.мәндер()`
    DictValues,
    /// `с.алу(кілт, әдепкі)`: the value, or `әдепкі` when the key is not there.
    DictGetOr,
    /// A drawing or window built-in (docs/UI.md), with every argument: the checker fills in
    /// the optional ones (radius 0.0, bold `жалған`), except `түс`'s transparency (3 or 4).
    Ui(Builtin),
    /// `желі_сұрау(әдіс, адрес, тақырыптар, дене, күту_мс)`: the checker fills in the timeout.
    NetRequest,
    /// `желі_бастау(...)`: like `NetRequest`, in the background; the request's number.
    NetStart,
    /// `желі_дайын_ба(нөмір)`
    NetDone,
    /// `желі_нәтиже(нөмір)`
    NetResult,
    /// `адрес_кодта(мәтін)`: percent-encoding of the UTF-8 bytes (net::encode).
    UrlEncode,
    /// `json_бөлшектер(мәтін)`: tokens and their places (json::tokens).
    JsonTokens,
    /// `json_тырнақта(мәтін)`: the text as a JSON string (json::quote).
    JsonQuote,
    /// `жүйе()`: the system the program runs on.
    System,
    /// `буферден_оқы()`: the clipboard's text (clipboard::read).
    ClipboardRead,
    /// `буферге_жаз(мәтін)` (clipboard::write).
    ClipboardWrite,
    /// The system (0.9, see `system`): `батарея_деңгейі()`, `қуатқа_қосулы_ма()`,
    /// `желі_бар_ма()`, `жүйе_нұсқасы()`, `жүйе_тілі()`, `компьютер_аты()`,
    /// `пайдаланушы_аты()`, `экран_ені()`, `экран_биіктігі()`, `процессор_саны()`,
    /// `жад_көлемі()`, `бос_орын(жол)`.
    Battery,
    OnPower,
    Online,
    OsVersion,
    Language,
    ComputerName,
    UserName,
    ScreenWidth,
    ScreenHeight,
    Cpus,
    Memory,
    FreeSpace,
    /// `аргументтер()`, `орта_айнымалысы(атау)`, `жүйеде_аш(адрес_не_жол)`.
    Args,
    Env,
    Open,
    /// Cameras (0.10, see `media`): `камералар()`, `камера_қос(нөмір)`,
    /// `камера_тоқтат(камера)`, `суретке_түсір(камера, жол)`.
    Cameras,
    CameraOn,
    CameraOff,
    CameraSnapshot,
    /// Sound (0.10, see `media::sound`): `микрофон_жазу(жол)`, `жазуды_тоқтат()`,
    /// `жазып_жатыр_ма()`, `дыбыс_деңгейі()`, `дыбыс_ойнат(жол)`, `дыбысты_тоқтат()`.
    Record,
    StopRecording,
    IsRecording,
    SoundLevel,
    PlaySound,
    StopSound,
    /// `бейне_жазу(камера, жол)` (0.10, see `media::video`).
    RecordVideo,
}

impl LibOp {
    /// The name as the program writes it.
    pub fn name(self) -> &'static str {
        match self {
            LibOp::Ui(builtin) => builtin.name(),
            LibOp::IsInt => "бүтін_бе",
            LibOp::IsFloat => "бөлшек_пе",
            LibOp::Random => "кездейсоқ",
            LibOp::Time => "уақыт",
            LibOp::Sleep => "күт",
            LibOp::Sqrt => "түбір",
            LibOp::PowInt | LibOp::PowFloat => "дәреже",
            LibOp::AbsInt | LibOp::AbsFloat => "модуль",
            LibOp::MinInt | LibOp::MinFloat => "ең_кіші",
            LibOp::MaxInt | LibOp::MaxFloat => "ең_үлкен",
            LibOp::Round => "дөңгелекте",
            LibOp::ReadFile => "файл_оқы",
            LibOp::NetRequest => "желі_сұрау",
            LibOp::NetStart => "желі_бастау",
            LibOp::NetDone => "желі_дайын_ба",
            LibOp::NetResult => "желі_нәтиже",
            LibOp::UrlEncode => "адрес_кодта",
            LibOp::JsonTokens => "json_бөлшектер",
            LibOp::JsonQuote => "json_тырнақта",
            LibOp::System => "жүйе",
            LibOp::ClipboardRead => "буферден_оқы",
            LibOp::ClipboardWrite => "буферге_жаз",
            LibOp::Battery => "батарея_деңгейі",
            LibOp::OnPower => "қуатқа_қосулы_ма",
            LibOp::Online => "желі_бар_ма",
            LibOp::OsVersion => "жүйе_нұсқасы",
            LibOp::Language => "жүйе_тілі",
            LibOp::ComputerName => "компьютер_аты",
            LibOp::UserName => "пайдаланушы_аты",
            LibOp::ScreenWidth => "экран_ені",
            LibOp::ScreenHeight => "экран_биіктігі",
            LibOp::Cpus => "процессор_саны",
            LibOp::Memory => "жад_көлемі",
            LibOp::FreeSpace => "бос_орын",
            LibOp::Args => "аргументтер",
            LibOp::Env => "орта_айнымалысы",
            LibOp::Open => "жүйеде_аш",
            LibOp::Cameras => "камералар",
            LibOp::CameraOn => "камера_қос",
            LibOp::CameraOff => "камера_тоқтат",
            LibOp::CameraSnapshot => "суретке_түсір",
            LibOp::Record => "микрофон_жазу",
            LibOp::StopRecording => "жазуды_тоқтат",
            LibOp::IsRecording => "жазып_жатыр_ма",
            LibOp::SoundLevel => "дыбыс_деңгейі",
            LibOp::PlaySound => "дыбыс_ойнат",
            LibOp::StopSound => "дыбысты_тоқтат",
            LibOp::RecordVideo => "бейне_жазу",
            LibOp::WriteFile => "файл_жаз",
            LibOp::AppendFile => "файл_қос",
            LibOp::FileExists => "файл_бар_ма",
            LibOp::DataDir => "деректер_бумасы",
            LibOp::MakeDir => "бума_жаса",
            LibOp::ListDir => "бума_тізімі",
            LibOp::IsDir => "бума_ма",
            LibOp::RemoveFile => "файл_жой",
            LibOp::RenameFile => "файл_атын_өзгерт",
            LibOp::FileSize => "файл_өлшемі",
            LibOp::JoinPath => "жол_біріктір",
            LibOp::ProgramDir => "бағдарлама_бумасы",
            LibOp::OpenDialog => "файл_ашу_терезесі",
            LibOp::SaveDialog => "файл_сақтау_терезесі",
            LibOp::FolderDialog => "бума_таңдау_терезесі",
            LibOp::StrSplit | LibOp::StrSplitWhitespace => "бөл",
            LibOp::StrReplace => "ауыстыр",
            LibOp::StrContains | LibOp::ListContains => "бар_ма",
            LibOp::StrStartsWith => "басталады",
            LibOp::StrEndsWith => "аяқталады",
            LibOp::StrUpper => "бас_әріп",
            LibOp::StrLower => "кіші_әріп",
            LibOp::StrSlice | LibOp::ListSlice => "кесінді",
            LibOp::StrTrim => "тазала",
            LibOp::StrFind | LibOp::ListFind => "орны",
            LibOp::ListRemove => "жой",
            LibOp::ListInsert => "кірістір",
            LibOp::ListSort => "сұрыпта",
            LibOp::ListReverse => "кері",
            LibOp::ListJoin => "біріктір",
            LibOp::DictContains => "бар_ма",
            LibOp::DictRemove => "жой",
            LibOp::DictKeys => "кілттер",
            LibOp::DictValues => "мәндер",
            LibOp::DictGetOr => "алу",
        }
    }
}

#[derive(Debug)]
pub enum Place {
    /// `span` is where the variable is named (for "unknown variable" errors).
    Var { var: VarRef, span: Span },
    /// An error if `object` is `бос`; `span` is where the field is named.
    Field {
        object: Expr,
        field: FieldId,
        span: Span,
    },
    /// An error if the index is out of range.
    Index { list: Expr, index: Expr },
    /// `с[кілт] = мән` adds or changes the entry; `с[кілт] += мән` needs the key.
    DictEntry { dict: Expr, key: Expr },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    /// An error on overflow.
    NegInt,
    NegFloat,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    /// Integer operations are errors on overflow and on division by zero.
    AddInt,
    SubInt,
    MulInt,
    DivInt,
    RemInt,
    AddFloat,
    SubFloat,
    MulFloat,
    DivFloat,
    RemFloat,
    /// `мәтін + мәтін`.
    Concat,
    /// `тізім + тізім`: a new list.
    ConcatList,
    Cmp(Comparison, CmpKind),
    Eq(EqKind),
    NotEq(EqKind),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comparison {
    Lt,
    LtEq,
    Gt,
    GtEq,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmpKind {
    Int,
    Float,
    Str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EqKind {
    Int,
    Float,
    Bool,
    Str,
    /// Element by element; both lists have the same type.
    List,
    /// The same keys with equal values; both dictionaries have the same type.
    Dict,
    /// The same object; for functions, the same function of the same object or closure.
    Ref,
    /// Two values of the same built-in function or class type: always equal.
    Always,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conversion {
    IntToFloat,
    /// Any value to its text, as `жаз` prints it.
    ToStr,
    /// `бүтінге`: truncates; an error for NaN, infinity and values out of range.
    FloatToInt,
    BoolToInt,
    /// `бүтінге`: an error if the text is not an integer.
    StrToInt,
    /// `бөлшекке`: an error if the text is not a number.
    StrToFloat,
    /// Evaluates a `бос`-typed expression and gives `бос` of the target type.
    Null,
}

// ------------------------------------------------------------------ printing

impl fmt::Display for Module {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut p = Printer {
            module: self,
            out: String::new(),
            func: MAIN,
            indent: 0,
        };
        p.module();
        f.write_str(&p.out)
    }
}

struct Printer<'a> {
    module: &'a Module,
    out: String,
    func: FnId,
    indent: usize,
}

impl Printer<'_> {
    fn line(&mut self, text: &str) {
        for _ in 0..self.indent {
            self.out.push_str("  ");
        }
        self.out.push_str(text);
        self.out.push('\n');
    }

    fn ty(&self, ty: &Type) -> String {
        match ty {
            Type::Int => "бүтін".into(),
            Type::Float => "бөлшек".into(),
            Type::Bool => "логикалық".into(),
            Type::Str => "мәтін".into(),
            Type::List(elem) => format!("тізім<{}>", self.ty(elem)),
            Type::Dict(key, value) => format!("сөздік<{}, {}>", self.ty(key), self.ty(value)),
            Type::Object(class) => self.module.class(*class).name.clone(),
            Type::Function(ft) => {
                let params: Vec<String> = ft.params.iter().map(|p| self.ty(p)).collect();
                let ret = ft.ret.as_ref().map(|r| format!(": {}", self.ty(r)));
                format!("функция({}){}", params.join(", "), ret.unwrap_or_default())
            }
            Type::Null => "бос".into(),
            Type::Builtin(b) => format!("<{}>", b.name()),
            Type::Class(class) => format!("<сынып {}>", self.module.class(*class).name),
            Type::Error => "<қате>".into(),
        }
    }

    fn var(&self, var: VarRef) -> String {
        match var {
            VarRef::Global(g) => format!("{}#{g}", self.module.globals[g.0].name),
            VarRef::Local(func, l) => {
                let name = &self.module.function(func).locals[l.0].name;
                if func == self.func {
                    format!("{name}#{l}")
                } else {
                    format!("{name}#{func}.{l}")
                }
            }
        }
    }

    fn module(&mut self) {
        for (i, global) in self.module.globals.iter().enumerate() {
            let line = format!("global {}#g{i}: {}", global.name, self.ty(&global.ty));
            self.line(&line);
        }
        for (i, class) in self.module.classes.iter().enumerate() {
            let mut head = format!("class c{i} {}", class.name);
            if class.is_interface {
                head = format!("interface c{i} {}", class.name);
            }
            let parents: Vec<String> = class
                .parent
                .iter()
                .chain(&class.interfaces)
                .map(|c| c.to_string())
                .collect();
            if !parents.is_empty() {
                head = format!("{head}: {}", parents.join(", "));
            }
            self.line(&format!("{head} {{"));
            for (j, field) in class.fields.iter().enumerate() {
                let line = format!("  field .{j} {}: {}", field.name, self.ty(&field.ty));
                self.line(&line);
            }
            let mut fns = vec![format!("init {}", class.field_init)];
            if let Some(ctor) = class.constructor {
                fns.push(format!("constructor {ctor}"));
            }
            fns.extend(class.methods.iter().map(|m| format!("method {m}")));
            fns.extend(class.statics.iter().map(|m| format!("static {m}")));
            self.line(&format!("  {}", fns.join(", ")));
            self.line("}");
        }
        for i in 0..self.module.functions.len() {
            self.function(FnId(i));
        }
    }

    fn function(&mut self, id: FnId) {
        self.func = id;
        let func = self.module.function(id);
        let params: Vec<String> = func
            .params
            .iter()
            .map(|l| {
                format!(
                    "{}: {}",
                    self.var(VarRef::Local(id, *l)),
                    self.ty(&func.locals[l.0].ty)
                )
            })
            .collect();
        let ret = func.ret.as_ref().map(|r| format!(": {}", self.ty(r)));
        let kind = match func.kind {
            FnKind::Main => "main".to_string(),
            FnKind::Function => "fn".to_string(),
            FnKind::Method(c) => format!("method {c}"),
            FnKind::Constructor(c) => format!("constructor {c}"),
            FnKind::FieldInit(c) => format!("init {c}"),
        };
        self.out.push('\n');
        self.line(&format!(
            "{kind} {id} {}({}){} {{",
            func.name,
            params.join(", "),
            ret.unwrap_or_default()
        ));
        self.indent += 1;
        if !func.captures.is_empty() {
            let caps: Vec<String> = func.captures.iter().map(|v| self.var(*v)).collect();
            self.line(&format!("captures {}", caps.join(", ")));
        }
        let captured: Vec<String> = func
            .locals
            .iter()
            .enumerate()
            .filter(|(_, l)| l.captured)
            .map(|(i, _)| self.var(VarRef::Local(id, LocalId(i))))
            .collect();
        if !captured.is_empty() {
            self.line(&format!("captured {}", captured.join(", ")));
        }
        self.stmts(&func.body);
        self.indent -= 1;
        self.line("}");
    }

    fn stmts(&mut self, stmts: &[Stmt]) {
        for stmt in stmts {
            self.stmt(stmt);
        }
    }

    fn block(&mut self, head: &str, body: &[Stmt]) {
        if head.is_empty() {
            self.line("{");
        } else {
            self.line(&format!("{head} {{"));
        }
        self.indent += 1;
        self.stmts(body);
        self.indent -= 1;
        self.line("}");
    }

    fn stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Let { var, init } => {
                let line = format!(
                    "let {}: {} = {}",
                    self.var(*var),
                    self.ty(&init.ty),
                    self.expr(init)
                );
                self.line(&line);
            }
            Stmt::Expr(expr) => {
                let line = self.expr(expr);
                self.line(&line);
            }
            Stmt::If {
                cond,
                then_body,
                else_body,
            } => {
                let head = format!("if {}", self.expr(cond));
                self.block(&head, then_body);
                if !else_body.is_empty() {
                    self.block("else", else_body);
                }
            }
            Stmt::While { cond, body } => {
                let head = format!("while {}", self.expr(cond));
                self.block(&head, body);
            }
            Stmt::ForRange {
                var,
                start,
                end,
                body,
            } => {
                let head = format!(
                    "for {} in {}..{}",
                    self.var(*var),
                    self.expr(start),
                    self.expr(end)
                );
                self.block(&head, body);
            }
            Stmt::ForList { var, list, body } => {
                let head = format!("for {} in list {}", self.var(*var), self.expr(list));
                self.block(&head, body);
            }
            Stmt::ForStr { var, string, body } => {
                let head = format!("for {} in chars {}", self.var(*var), self.expr(string));
                self.block(&head, body);
            }
            Stmt::Declare(functions) => {
                let names: Vec<String> = functions.iter().map(|f| f.to_string()).collect();
                self.line(&format!("declare {}", names.join(", ")));
            }
            Stmt::Break => self.line("break"),
            Stmt::Continue => self.line("continue"),
            Stmt::Return(None) => self.line("return"),
            Stmt::Return(Some(expr)) => {
                let line = format!("return {}", self.expr(expr));
                self.line(&line);
            }
            Stmt::Block(body) => self.block("", body),
            Stmt::Try { body, var, handler } => {
                self.block("try", body);
                let head = match var {
                    Some(var) => format!("catch {}", self.var(*var)),
                    None => "catch".to_string(),
                };
                self.block(&head, handler);
            }
            Stmt::Throw(value) => {
                let line = format!("throw {}", self.expr(value));
                self.line(&line);
            }
        }
    }

    fn exprs(&self, exprs: &[Expr]) -> String {
        exprs
            .iter()
            .map(|e| self.expr(e))
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn expr(&self, expr: &Expr) -> String {
        let mut s = String::new();
        match &expr.kind {
            ExprKind::Int(v) => write!(s, "{v}"),
            ExprKind::Float(v) => write!(s, "{v:?}"),
            ExprKind::Bool(v) => write!(s, "{}", if *v { "ақиқат" } else { "жалған" }),
            ExprKind::Str(v) => write!(s, "{v:?}"),
            ExprKind::Null => write!(s, "бос:{}", self.ty(&expr.ty)),
            ExprKind::Var(var) => write!(s, "{}", self.var(*var)),
            ExprKind::Function(f) => write!(s, "{f}:{}", self.module.function(*f).name),
            ExprKind::Builtin(b) => write!(s, "<{}>", b.name()),
            ExprKind::Class(c) => write!(s, "<сынып {}>", self.module.class(*c).name),
            ExprKind::List(items) => write!(s, "[{}]:{}", self.exprs(items), self.ty(&expr.ty)),
            ExprKind::Dict(entries) => {
                let entries: Vec<String> = entries
                    .iter()
                    .map(|(k, v)| format!("{}: {}", self.expr(k), self.expr(v)))
                    .collect();
                write!(s, "{{{}}}:{}", entries.join(", "), self.ty(&expr.ty))
            }
            ExprKind::DictGet { dict, key } => {
                write!(s, "{}[{}]", self.expr(dict), self.expr(key))
            }
            ExprKind::Range(a, b) => write!(s, "range({}, {})", self.expr(a), self.expr(b)),
            ExprKind::Unary(op, a) => write!(s, "{}({})", unary_name(*op), self.expr(a)),
            ExprKind::Binary(op, a, b) => {
                write!(
                    s,
                    "{}({}, {})",
                    binary_name(*op),
                    self.expr(a),
                    self.expr(b)
                )
            }
            ExprKind::And(a, b) => write!(s, "and({}, {})", self.expr(a), self.expr(b)),
            ExprKind::Or(a, b) => write!(s, "or({}, {})", self.expr(a), self.expr(b)),
            ExprKind::Convert(conv, a) => {
                write!(s, "{}({})", conversion_name(*conv), self.expr(a))
            }
            ExprKind::Assign { place, op, value } => {
                let op = op.map(binary_name).unwrap_or_default();
                write!(s, "{} {op}= {}", self.place(place), self.expr(value))
            }
            ExprKind::Call { func, args } => write!(
                s,
                "call {func}:{}({})",
                self.module.function(*func).name,
                self.exprs(args)
            ),
            ExprKind::CallMethod {
                object,
                name,
                method,
                args,
            } => match method {
                Some(method) => write!(
                    s,
                    "{}.{method}:{name}({})",
                    self.expr(object),
                    self.exprs(args)
                ),
                None => write!(s, "{}.{name}({})", self.expr(object), self.exprs(args)),
            },
            ExprKind::CallField {
                object,
                field,
                args,
            } => write!(
                s,
                "{}.{}({})",
                self.expr(object),
                self.field(&object.ty, *field),
                self.exprs(args)
            ),
            ExprKind::CallValue { callee, args } => {
                write!(s, "call_value {}({})", self.expr(callee), self.exprs(args))
            }
            ExprKind::Print(args) => write!(s, "print({})", self.exprs(args)),
            ExprKind::Read(None) => write!(s, "read()"),
            ExprKind::Read(Some(prompt)) => write!(s, "read({})", self.expr(prompt)),
            ExprKind::TypeName(a) => write!(s, "type_name({})", self.expr(a)),
            ExprKind::Len(a) => write!(s, "len({})", self.expr(a)),
            ExprKind::New { class, args } => write!(
                s,
                "new {}({})",
                self.module.class(*class).name,
                self.exprs(args)
            ),
            ExprKind::Field { object, field } => {
                write!(
                    s,
                    "{}.{}",
                    self.expr(object),
                    self.field(&object.ty, *field)
                )
            }
            ExprKind::Method {
                object,
                name,
                method,
            } => match method {
                Some(method) => write!(s, "{}.{method}:{name}", self.expr(object)),
                None => write!(s, "{}.{name}", self.expr(object)),
            },
            ExprKind::Index { object, index } => {
                write!(s, "{}[{}]", self.expr(object), self.expr(index))
            }
            ExprKind::Push { list, value } => {
                write!(s, "push({}, {})", self.expr(list), self.expr(value))
            }
            ExprKind::Lib { op, args } => {
                let args: Vec<String> = args.iter().map(|a| self.expr(a)).collect();
                write!(s, "lib {op:?}({})", args.join(", "))
            }
        }
        .expect("writing to a String cannot fail");
        s
    }

    fn field(&self, object: &Type, field: FieldId) -> String {
        match object {
            Type::Object(class) => self.module.class(*class).fields[field.0].name.clone(),
            _ => format!(".{field}"),
        }
    }

    fn place(&self, place: &Place) -> String {
        match place {
            Place::Var { var, .. } => self.var(*var),
            Place::Field { object, field, .. } => {
                format!("{}.{}", self.expr(object), self.field(&object.ty, *field))
            }
            Place::Index { list, index } => format!("{}[{}]", self.expr(list), self.expr(index)),
            Place::DictEntry { dict, key } => format!("{}[{}]", self.expr(dict), self.expr(key)),
        }
    }
}

fn unary_name(op: UnaryOp) -> &'static str {
    match op {
        UnaryOp::NegInt => "neg.int",
        UnaryOp::NegFloat => "neg.float",
        UnaryOp::Not => "not",
    }
}

fn binary_name(op: BinaryOp) -> String {
    let kind = |k: CmpKind| match k {
        CmpKind::Int => "int",
        CmpKind::Float => "float",
        CmpKind::Str => "str",
    };
    let eq = |k: EqKind| match k {
        EqKind::Int => "int",
        EqKind::Float => "float",
        EqKind::Bool => "bool",
        EqKind::Str => "str",
        EqKind::List => "list",
        EqKind::Dict => "dict",
        EqKind::Ref => "ref",
        EqKind::Always => "always",
    };
    match op {
        BinaryOp::AddInt => "add.int".into(),
        BinaryOp::SubInt => "sub.int".into(),
        BinaryOp::MulInt => "mul.int".into(),
        BinaryOp::DivInt => "div.int".into(),
        BinaryOp::RemInt => "rem.int".into(),
        BinaryOp::AddFloat => "add.float".into(),
        BinaryOp::SubFloat => "sub.float".into(),
        BinaryOp::MulFloat => "mul.float".into(),
        BinaryOp::DivFloat => "div.float".into(),
        BinaryOp::RemFloat => "rem.float".into(),
        BinaryOp::Concat => "concat".into(),
        BinaryOp::ConcatList => "concat.list".into(),
        BinaryOp::Cmp(c, k) => {
            let c = match c {
                Comparison::Lt => "lt",
                Comparison::LtEq => "le",
                Comparison::Gt => "gt",
                Comparison::GtEq => "ge",
            };
            format!("{c}.{}", kind(k))
        }
        BinaryOp::Eq(k) => format!("eq.{}", eq(k)),
        BinaryOp::NotEq(k) => format!("ne.{}", eq(k)),
    }
}

fn conversion_name(conv: Conversion) -> &'static str {
    match conv {
        Conversion::IntToFloat => "int_to_float",
        Conversion::ToStr => "to_str",
        Conversion::FloatToInt => "float_to_int",
        Conversion::BoolToInt => "bool_to_int",
        Conversion::StrToInt => "str_to_int",
        Conversion::StrToFloat => "str_to_float",
        Conversion::Null => "null",
    }
}
