//! Abstract syntax tree.

use crate::token::Span;
use std::fmt;
use std::rc::Rc;

pub type Program = Vec<Stmt>;

/// A type annotation such as `бүтін`, `тізім<мәтін>` or `Адам`.
#[derive(Debug, Clone, PartialEq)]
pub enum Type {
    /// `бүтін` — 64-bit signed integer
    Int,
    /// `бөлшек` — 64-bit float
    Float,
    /// `мәтін` — string
    Str,
    /// `логикалық` — boolean
    Bool,
    /// `тізім<T>` — list of `T`
    List(Box<Type>),
    /// `сөздік<K, V>` — dictionary from `K` to `V`
    Dict(Box<Type>, Box<Type>),
    /// `функция(T1, T2): R` — a function; `ret` is `None` when it returns nothing
    Function {
        params: Vec<Type>,
        ret: Option<Box<Type>>,
    },
    /// `бос` — no value
    Void,
    /// A user-defined class
    Class(String),
}

impl Type {
    /// Name of the list type; it must be followed by `<element type>`.
    pub const LIST_NAME: &'static str = "тізім";
    /// Name of the dictionary type: `сөздік<K, V>`.
    pub const DICT_NAME: &'static str = "сөздік";

    /// Resolves a simple (non-generic) type name.
    pub fn from_name(name: &str) -> Type {
        match name {
            "бүтін" => Type::Int,
            "бөлшек" => Type::Float,
            "мәтін" => Type::Str,
            "логикалық" => Type::Bool,
            other => Type::Class(other.to_string()),
        }
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Type::Int => write!(f, "бүтін"),
            Type::Float => write!(f, "бөлшек"),
            Type::Str => write!(f, "мәтін"),
            Type::Bool => write!(f, "логикалық"),
            Type::List(elem) => write!(f, "тізім<{elem}>"),
            Type::Dict(key, value) => write!(f, "сөздік<{key}, {value}>"),
            Type::Function { params, ret } => {
                write!(f, "функция(")?;
                for (i, param) in params.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{param}")?;
                }
                write!(f, ")")?;
                match ret {
                    Some(ret) => write!(f, ": {ret}"),
                    None => Ok(()),
                }
            }
            Type::Void => write!(f, "бос"),
            Type::Class(name) => write!(f, "{name}"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum StmtKind {
    /// `айнымалы x: бүтін = 1;` (mutable) or `тұрақты x = 1;` (immutable)
    Var {
        name: String,
        ty: Option<Type>,
        init: Option<Expr>,
        mutable: bool,
    },
    Function(Rc<FnDecl>),
    Class(Rc<ClassDecl>),
    Return(Option<Expr>),
    If {
        cond: Expr,
        then_branch: Vec<Stmt>,
        else_branch: Option<Vec<Stmt>>,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
    },
    /// `үшін x ішінде <iterable> { ... }`
    For {
        var: String,
        iterable: Expr,
        body: Vec<Stmt>,
    },
    Break,
    Continue,
    Block(Vec<Stmt>),
    Expr(Expr),
    /// `байқа { ... } ұста (қате) { ... }`: an error while running `body` runs `handler`,
    /// with the error's message in `var` (a `мәтін`).
    Try {
        body: Vec<Stmt>,
        var: Option<String>,
        handler: Vec<Stmt>,
    },
    /// `лақтыр "хабар";`: a run-time error with this message.
    Throw(Expr),
    /// `жүкте "көмекші.kza";`: the statements of that file, loaded in its place (see
    /// `kza::load`); `жүкте "есеп.kza" ретінде есеп;` (0.9) loads it as a module whose names
    /// are reached as `есеп.атау` (see `kza::modules`). Left in a program only where it is
    /// not allowed.
    Use {
        path: String,
        alias: Option<String>,
    },
}

/// The name an anonymous function goes by in messages.
pub const ANONYMOUS: &str = "анонимді функция";

#[derive(Debug)]
pub struct FnDecl {
    pub name: String,
    pub params: Vec<Param>,
    /// `None` means the function returns nothing (`бос`).
    pub ret: Option<Type>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub ty: Type,
    pub span: Span,
}

#[derive(Debug)]
pub struct ClassDecl {
    pub name: String,
    /// After `:`: the parent class and the interfaces it implements, in any order.
    pub parents: Vec<(String, Span)>,
    /// `интерфейс`: only method signatures (bodies are empty), no fields.
    pub is_interface: bool,
    pub fields: Vec<Field>,
    pub constructor: Option<Rc<FnDecl>>,
    pub methods: Vec<Rc<FnDecl>>,
    /// `ортақ` methods: called on the class, without `бұл`.
    pub statics: Vec<Rc<FnDecl>>,
    /// Names of the `жеке` fields and methods: used only inside this class.
    pub private: Vec<String>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Field {
    pub name: String,
    pub ty: Type,
    pub default: Option<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    /// `функция(х: бүтін): бүтін { ... }`: an anonymous function, a closure like a nested
    /// named one (its name is [`ANONYMOUS`]).
    Lambda(Rc<FnDecl>),
    Int(i64),
    Float(f64),
    Str(String),
    Bool(bool),
    Null,
    Ident(String),
    /// `бұл`
    This,
    /// `негіз`: the parent class, in `негіз(...)` (its constructor) and `негіз.әдіс(...)`.
    Super,
    List(Vec<Expr>),
    /// `{кілт: мән, ...}`
    Dict(Vec<(Expr, Expr)>),
    Unary {
        op: UnaryOp,
        operand: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    /// `және` / `немесе` — short-circuiting
    Logical {
        op: LogicalOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    /// `start..end` (end is exclusive)
    Range {
        start: Box<Expr>,
        end: Box<Expr>,
    },
    /// `target = value`, or `target += value` when `op` is set
    Assign {
        target: Box<Expr>,
        op: Option<BinaryOp>,
        value: Box<Expr>,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
    /// `object.name`
    Get {
        object: Box<Expr>,
        name: String,
    },
    /// `object[index]`
    Index {
        object: Box<Expr>,
        index: Box<Expr>,
    },
    /// `жаңа Класс(args)`
    New {
        class: String,
        args: Vec<Expr>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
}

impl BinaryOp {
    pub fn symbol(self) -> &'static str {
        match self {
            BinaryOp::Add => "+",
            BinaryOp::Sub => "-",
            BinaryOp::Mul => "*",
            BinaryOp::Div => "/",
            BinaryOp::Rem => "%",
            BinaryOp::Eq => "==",
            BinaryOp::NotEq => "!=",
            BinaryOp::Lt => "<",
            BinaryOp::LtEq => "<=",
            BinaryOp::Gt => ">",
            BinaryOp::GtEq => ">=",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogicalOp {
    And,
    Or,
}
