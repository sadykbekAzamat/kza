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
    /// Indexed by [`FieldId`].
    pub fields: Vec<Field>,
    pub methods: Vec<FnId>,
    pub constructor: Option<FnId>,
    pub field_init: FnId,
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
    /// `object.method(args)`; an error if `object` is `бос`.
    CallMethod {
        object: Box<Expr>,
        method: FnId,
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
    /// `object.method` as a value; an error if `object` is `бос`.
    Method {
        object: Box<Expr>,
        method: FnId,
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
            self.line(&format!("class c{i} {} {{", class.name));
            for (j, field) in class.fields.iter().enumerate() {
                let line = format!("  field .{j} {}: {}", field.name, self.ty(&field.ty));
                self.line(&line);
            }
            let mut fns = vec![format!("init {}", class.field_init)];
            if let Some(ctor) = class.constructor {
                fns.push(format!("constructor {ctor}"));
            }
            fns.extend(class.methods.iter().map(|m| format!("method {m}")));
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
                method,
                args,
            } => write!(
                s,
                "{}.{method}:{}({})",
                self.expr(object),
                self.module.function(*method).name,
                self.exprs(args)
            ),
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
            ExprKind::Method { object, method } => write!(
                s,
                "{}.{method}:{}",
                self.expr(object),
                self.module.function(*method).name
            ),
            ExprKind::Index { object, index } => {
                write!(s, "{}[{}]", self.expr(object), self.expr(index))
            }
            ExprKind::Push { list, value } => {
                write!(s, "push({}, {})", self.expr(list), self.expr(value))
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
