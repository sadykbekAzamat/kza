//! Static type checker: finds type and name errors before the program runs.
//!
//! Every expression of a correct program gets a precise type: lists carry their element type
//! (`тізім<бүтін>`) and functions their full signature (`функция(бүтін): бүтін`). The type
//! [`Ty::Any`] only appears after an error, so that one mistake does not cause follow-up errors.
//!
//! Scoping follows the interpreter: functions and classes are hoisted within their block,
//! and function bodies are checked at the end of the block that declares them, so they may
//! use variables declared later in that block.
//!
//! The type of an empty list literal comes from its context (the declared type of the
//! variable, parameter, field or return value it is stored into).

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use crate::ast::*;
use crate::error::{ErrorKind, KzaError};
use crate::token::Span;
use crate::value::Builtin;

const THIS: &str = "бұл";

/// Checks a parsed program. Returns every error found, ordered by position.
pub fn check(program: &Program) -> Result<(), Vec<KzaError>> {
    let prelude = Scope::new(None);
    for builtin in Builtin::ALL {
        prelude.insert(builtin.name(), Binding::typed(Ty::Builtin(builtin), false));
    }
    let globals = Scope::new(Some(&prelude));

    let mut checker = Checker::default();
    checker.check_block(program, &globals);
    if checker.errors.is_empty() {
        Ok(())
    } else {
        checker.errors.sort_by_key(|e| (e.span.line, e.span.col));
        Err(checker.errors)
    }
}

// -------------------------------------------------------------------- types

/// A type as the checker sees it.
#[derive(Clone)]
pub enum Ty {
    Int,
    Float,
    Str,
    Bool,
    List(Box<Ty>),
    /// `бос` used as a declared type.
    Void,
    /// The type of the value `бос`.
    Null,
    /// Unknown because of an earlier error; compatible with everything.
    Any,
    /// An object of a class.
    Object(Rc<ClassInfo>),
    /// A class itself, as a value (`Адам` in `жаңа Адам()`).
    Class(Rc<ClassInfo>),
    Function(Rc<FnSig>),
    Builtin(Builtin),
}

impl Ty {
    fn is_numeric(&self) -> bool {
        matches!(self, Ty::Int | Ty::Float)
    }
}

impl fmt::Display for Ty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Ty::Int => write!(f, "бүтін"),
            Ty::Float => write!(f, "бөлшек"),
            Ty::Str => write!(f, "мәтін"),
            Ty::Bool => write!(f, "логикалық"),
            Ty::List(elem) => write!(f, "тізім<{elem}>"),
            Ty::Void | Ty::Null => write!(f, "бос"),
            Ty::Any => write!(f, "белгісіз"),
            Ty::Object(class) => write!(f, "{}", class.name),
            Ty::Class(_) => write!(f, "сынып"),
            Ty::Function(sig) => {
                write!(f, "функция(")?;
                for (i, (_, param)) in sig.params.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{param}")?;
                }
                write!(f, ")")?;
                match &sig.ret {
                    Some(ret) => write!(f, ": {ret}"),
                    None => Ok(()),
                }
            }
            Ty::Builtin(_) => write!(f, "кірістірілген функция"),
        }
    }
}

pub struct ClassInfo {
    pub name: String,
    fields: RefCell<HashMap<String, Ty>>,
    methods: RefCell<HashMap<String, Rc<FnSig>>>,
    constructor: RefCell<Option<Rc<FnSig>>>,
}

pub struct FnSig {
    /// Empty for function types written in annotations (`функция(бүтін)`).
    pub name: String,
    /// Parameter names are empty for function types written in annotations.
    pub params: Vec<(String, Ty)>,
    /// `None` when the function returns nothing.
    pub ret: Option<Ty>,
}

impl FnSig {
    /// How the function is named in error messages.
    fn label(&self) -> String {
        if self.name.is_empty() {
            "функция".to_string()
        } else {
            format!("'{}'", self.name)
        }
    }
}

/// Whether two types are the same. Lists and function types compare structurally.
fn same(a: &Ty, b: &Ty) -> bool {
    use Ty::*;
    match (a, b) {
        (Any, _) | (_, Any) => true,
        (Int, Int) | (Float, Float) | (Str, Str) | (Bool, Bool) | (Void, Void) | (Null, Null) => {
            true
        }
        (List(x), List(y)) => same(x, y),
        (Object(x), Object(y)) | (Class(x), Class(y)) => Rc::ptr_eq(x, y),
        (Function(f), Function(g)) => {
            f.params.len() == g.params.len()
                && f.params
                    .iter()
                    .zip(&g.params)
                    .all(|((_, x), (_, y))| same(x, y))
                && match (&f.ret, &g.ret) {
                    (None, None) => true,
                    (Some(x), Some(y)) => same(x, y),
                    _ => false,
                }
        }
        (Builtin(x), Builtin(y)) => x == y,
        _ => false,
    }
}

/// Can a value of type `value` be stored where `target` is expected?
///
/// `widen` allows `бүтін` → `бөлшек`. It is used where the interpreter knows the target
/// type and converts the value (variables, parameters, fields, return values), but not for
/// list elements: a list does not know its element type at run time.
fn assignable(value: &Ty, target: &Ty, widen: bool) -> bool {
    match (value, target) {
        (Ty::Int, Ty::Float) => widen,
        // Object and function references may be empty.
        (Ty::Null, Ty::Void | Ty::Object(_) | Ty::Function(_)) => true,
        _ => same(value, target),
    }
}

/// The common type of two list elements, if they have one.
fn join(a: &Ty, b: &Ty) -> Option<Ty> {
    match (a, b) {
        (Ty::Null, Ty::Object(_) | Ty::Function(_)) | (Ty::Any, _) => Some(b.clone()),
        (Ty::Object(_) | Ty::Function(_), Ty::Null) => Some(a.clone()),
        _ if same(a, b) => Some(a.clone()),
        _ => None,
    }
}

/// The type a variable of declared type `ty` has when it is read.
fn value_ty(ty: &Ty) -> Ty {
    match ty {
        Ty::Void => Ty::Null,
        other => other.clone(),
    }
}

fn param_label(index: usize, name: &str) -> String {
    if name.is_empty() {
        format!("{}-аргумент", index + 1)
    } else {
        format!("'{name}' параметрі")
    }
}

// ------------------------------------------------------------------- scopes

#[derive(Clone)]
struct Binding {
    /// The type of the value when the name is read.
    ty: Ty,
    mutable: bool,
    /// What may be assigned to the name.
    constraint: Ty,
}

impl Binding {
    fn typed(ty: Ty, mutable: bool) -> Self {
        Binding {
            ty: value_ty(&ty),
            mutable,
            constraint: ty,
        }
    }
}

#[derive(Clone)]
struct Scope(Rc<RefCell<ScopeData>>);

struct ScopeData {
    vars: HashMap<String, Binding>,
    parent: Option<Scope>,
}

impl Scope {
    fn new(parent: Option<&Scope>) -> Scope {
        Scope(Rc::new(RefCell::new(ScopeData {
            vars: HashMap::new(),
            parent: parent.cloned(),
        })))
    }

    fn child(&self) -> Scope {
        Scope::new(Some(self))
    }

    fn insert(&self, name: &str, binding: Binding) {
        self.0.borrow_mut().vars.insert(name.to_string(), binding);
    }

    fn contains_local(&self, name: &str) -> bool {
        self.0.borrow().vars.contains_key(name)
    }

    fn lookup(&self, name: &str) -> Option<Binding> {
        let data = self.0.borrow();
        match data.vars.get(name) {
            Some(binding) => Some(binding.clone()),
            None => data.parent.as_ref()?.lookup(name),
        }
    }
}

// ------------------------------------------------------------------ checker

#[derive(Clone)]
struct FnContext {
    name: String,
    ret: Option<Ty>,
}

#[derive(Default)]
struct Checker {
    errors: Vec<KzaError>,
    /// The function whose body is being checked.
    current_fn: Option<FnContext>,
}

impl Checker {
    /// Records an error. Returns `Any` so that checking continues without follow-up errors.
    fn error(&mut self, kind: ErrorKind, message: impl Into<String>, span: Span) -> Ty {
        self.errors.push(KzaError::new(kind, message, span));
        Ty::Any
    }

    fn type_error(&mut self, message: impl Into<String>, span: Span) -> Ty {
        self.error(ErrorKind::Type, message, span)
    }

    fn name_error(&mut self, message: impl Into<String>, span: Span) -> Ty {
        self.error(ErrorKind::Name, message, span)
    }

    fn expect_assignable(
        &mut self,
        value: &Ty,
        target: &Ty,
        span: Span,
        widen: bool,
        what: impl FnOnce() -> String,
    ) {
        if !assignable(value, target, widen) {
            self.type_error(
                format!("{}: {target} күтілді, бірақ {value} берілді", what()),
                span,
            );
        }
    }

    /// Checks `expr` against a known target type and reports a mismatch.
    fn check_into(
        &mut self,
        expr: &Expr,
        scope: &Scope,
        target: &Ty,
        widen: bool,
        what: impl FnOnce() -> String,
    ) -> Ty {
        let ty = self.check_expr_with(expr, scope, Some(target));
        self.expect_assignable(&ty, target, expr.span, widen, what);
        ty
    }

    fn declare(&mut self, scope: &Scope, name: &str, binding: Binding, span: Span) {
        if scope.contains_local(name) {
            self.name_error(format!("'{name}' осы аймақта бұрыннан жарияланған"), span);
        } else {
            scope.insert(name, binding);
        }
    }

    fn resolve_type(&mut self, ty: &Type, scope: &Scope, span: Span) -> Ty {
        match ty {
            Type::Int => Ty::Int,
            Type::Float => Ty::Float,
            Type::Str => Ty::Str,
            Type::Bool => Ty::Bool,
            Type::Void => Ty::Void,
            Type::List(elem) => Ty::List(Box::new(self.resolve_type(elem, scope, span))),
            Type::Function { params, ret } => {
                let params = params
                    .iter()
                    .map(|p| (String::new(), self.resolve_type(p, scope, span)))
                    .collect();
                let ret = self.resolve_return_type(ret.as_deref(), scope, span);
                Ty::Function(Rc::new(FnSig {
                    name: String::new(),
                    params,
                    ret,
                }))
            }
            Type::Class(name) => match scope.lookup(name).map(|b| b.ty) {
                Some(Ty::Class(class)) => Ty::Object(class),
                _ => self.name_error(format!("белгісіз түр '{name}'"), span),
            },
        }
    }

    /// `None` and `бос` both mean "returns nothing".
    fn resolve_return_type(&mut self, ret: Option<&Type>, scope: &Scope, span: Span) -> Option<Ty> {
        match ret {
            None | Some(Type::Void) => None,
            Some(ty) => Some(self.resolve_type(ty, scope, span)),
        }
    }

    fn signature(&mut self, decl: &FnDecl, scope: &Scope) -> FnSig {
        let params = decl
            .params
            .iter()
            .map(|p| (p.name.clone(), self.resolve_type(&p.ty, scope, p.span)))
            .collect();
        let ret = self.resolve_return_type(decl.ret.as_ref(), scope, decl.span);
        FnSig {
            name: decl.name.clone(),
            params,
            ret,
        }
    }

    // ----------------------------------------------------------- statements

    fn check_block(&mut self, stmts: &[Stmt], scope: &Scope) {
        // 1. Class names first, so that any type annotation in the block can refer to them.
        let mut classes = Vec::new();
        for stmt in stmts {
            if let StmtKind::Class(decl) = &stmt.kind {
                let class = Rc::new(ClassInfo {
                    name: decl.name.clone(),
                    fields: RefCell::default(),
                    methods: RefCell::default(),
                    constructor: RefCell::default(),
                });
                let binding = Binding::typed(Ty::Class(class.clone()), false);
                self.declare(scope, &decl.name, binding, decl.span);
                classes.push((decl.clone(), class));
            }
        }
        // 2. Class members and function signatures (hoisted).
        for (decl, class) in &classes {
            self.resolve_class_members(decl, class, scope);
        }
        let mut functions = Vec::new();
        for stmt in stmts {
            if let StmtKind::Function(decl) = &stmt.kind {
                let sig = Rc::new(self.signature(decl, scope));
                let binding = Binding::typed(Ty::Function(sig.clone()), false);
                self.declare(scope, &decl.name, binding, decl.span);
                functions.push((decl.clone(), sig));
            }
        }
        // 3. Statements in order.
        for stmt in stmts {
            self.check_stmt(stmt, scope);
        }
        // 4. Bodies, now that every name of the block is known.
        for (decl, class) in &classes {
            self.check_class_bodies(decl, class, scope);
        }
        for (decl, sig) in &functions {
            self.check_function_body(decl, sig, scope, None);
        }
    }

    fn resolve_class_members(&mut self, decl: &ClassDecl, class: &ClassInfo, scope: &Scope) {
        for field in &decl.fields {
            let ty = self.resolve_type(&field.ty, scope, field.span);
            class.fields.borrow_mut().insert(field.name.clone(), ty);
        }
        for method in &decl.methods {
            let sig = Rc::new(self.signature(method, scope));
            class.methods.borrow_mut().insert(method.name.clone(), sig);
        }
        if let Some(ctor) = &decl.constructor {
            let sig = Rc::new(self.signature(ctor, scope));
            *class.constructor.borrow_mut() = Some(sig);
        }
    }

    fn check_class_bodies(&mut self, decl: &ClassDecl, class: &Rc<ClassInfo>, scope: &Scope) {
        let field_scope = scope.child();
        field_scope.insert(THIS, Binding::typed(Ty::Object(class.clone()), false));
        for field in &decl.fields {
            if let Some(expr) = &field.default {
                let target = class.fields.borrow()[&field.name].clone();
                self.check_into(expr, &field_scope, &target, true, || {
                    format!("'{}' өрісі", field.name)
                });
            }
        }
        if let Some(ctor) = &decl.constructor {
            let sig = class
                .constructor
                .borrow()
                .clone()
                .expect("resolved with the class");
            self.check_function_body(ctor, &sig, scope, Some(class));
        }
        for method in &decl.methods {
            let sig = class.methods.borrow()[&method.name].clone();
            self.check_function_body(method, &sig, scope, Some(class));
        }
    }

    fn check_function_body(
        &mut self,
        decl: &FnDecl,
        sig: &FnSig,
        scope: &Scope,
        this: Option<&Rc<ClassInfo>>,
    ) {
        // Parameters and the body share one scope, as in the interpreter.
        let body_scope = scope.child();
        if let Some(class) = this {
            body_scope.insert(THIS, Binding::typed(Ty::Object(class.clone()), false));
        }
        for (name, ty) in &sig.params {
            body_scope.insert(name, Binding::typed(ty.clone(), true));
        }

        let context = FnContext {
            name: decl.name.clone(),
            ret: sig.ret.clone(),
        };
        let saved = self.current_fn.replace(context);
        self.check_block(&decl.body, &body_scope);
        self.current_fn = saved;

        if let Some(ret) = &sig.ret {
            if !always_returns(&decl.body) {
                self.type_error(
                    format!(
                        "'{}' {ret} түрінде мән қайтаруы керек, бірақ кейбір жолдарда қайтармайды",
                        decl.name
                    ),
                    decl.span,
                );
            }
        }
    }

    fn check_stmt(&mut self, stmt: &Stmt, scope: &Scope) {
        match &stmt.kind {
            StmtKind::Var {
                name,
                ty,
                init,
                mutable,
            } => {
                // The initializer is checked before the name exists, as in the interpreter.
                let declared = ty.as_ref().map(|t| self.resolve_type(t, scope, stmt.span));
                let ty = match (declared, init) {
                    (Some(declared), Some(init)) => {
                        self.check_into(init, scope, &declared, true, || {
                            format!("'{name}' айнымалысы")
                        });
                        declared
                    }
                    (Some(declared), None) => declared,
                    (None, Some(init)) => match self.check_expr(init, scope) {
                        Ty::Null => self.type_error(
                            format!(
                                "'{name}' түрін көрсетіңіз: бос мәнінен түрді анықтау мүмкін емес"
                            ),
                            init.span,
                        ),
                        ty => ty,
                    },
                    (None, None) => Ty::Any, // the parser rejects this
                };
                self.declare(scope, name, Binding::typed(ty, *mutable), stmt.span);
            }
            StmtKind::Function(_) | StmtKind::Class(_) => {} // handled by check_block
            StmtKind::Return(value) => {
                let Some(context) = self.current_fn.clone() else {
                    return; // the parser rejects `қайтар` outside functions
                };
                match (&context.ret, value) {
                    (Some(ret), Some(value)) => {
                        self.check_into(value, scope, ret, true, || {
                            format!("'{}' қайтаратын мән", context.name)
                        });
                    }
                    (Some(ret), None) => {
                        self.expect_assignable(&Ty::Null, ret, stmt.span, true, || {
                            format!("'{}' қайтаратын мән", context.name)
                        });
                    }
                    (None, Some(value)) => {
                        let ty = self.check_expr(value, scope);
                        if !matches!(ty, Ty::Null | Ty::Any) {
                            self.type_error(
                                format!(
                                    "'{}' мән қайтармауы керек (қайтару түрі көрсетілмеген), бірақ {ty} қайтарылды",
                                    context.name
                                ),
                                stmt.span,
                            );
                        }
                    }
                    (None, None) => {}
                }
            }
            StmtKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                self.check_condition(cond, scope);
                self.check_block(then_branch, &scope.child());
                if let Some(else_branch) = else_branch {
                    self.check_block(else_branch, &scope.child());
                }
            }
            StmtKind::While { cond, body } => {
                self.check_condition(cond, scope);
                self.check_block(body, &scope.child());
            }
            StmtKind::For {
                var,
                iterable,
                body,
            } => {
                let item = match &iterable.kind {
                    ExprKind::Range { start, end } => {
                        self.check_range_bounds(start, end, scope);
                        Ty::Int
                    }
                    _ => match self.check_expr(iterable, scope) {
                        Ty::List(elem) => *elem,
                        Ty::Str => Ty::Str,
                        Ty::Any => Ty::Any,
                        other => self.type_error(
                            format!("{other} бойынша цикл жасауға болмайды"),
                            iterable.span,
                        ),
                    },
                };
                let loop_scope = scope.child();
                loop_scope.insert(var, Binding::typed(item, false));
                self.check_block(body, &loop_scope);
            }
            StmtKind::Break | StmtKind::Continue => {}
            StmtKind::Block(stmts) => self.check_block(stmts, &scope.child()),
            StmtKind::Expr(expr) => {
                self.check_expr(expr, scope);
            }
        }
    }

    fn check_condition(&mut self, cond: &Expr, scope: &Scope) {
        let ty = self.check_expr(cond, scope);
        if !matches!(ty, Ty::Bool | Ty::Any) {
            self.type_error(
                format!("шарт логикалық болуы керек, бірақ {ty} берілді"),
                cond.span,
            );
        }
    }

    fn check_range_bounds(&mut self, start: &Expr, end: &Expr, scope: &Scope) {
        for bound in [start, end] {
            let ty = self.check_expr(bound, scope);
            if !matches!(ty, Ty::Int | Ty::Any) {
                self.type_error(
                    format!("аралық шекаралары бүтін болуы керек, бірақ {ty} берілді"),
                    bound.span,
                );
            }
        }
    }

    // ---------------------------------------------------------- expressions

    fn check_expr(&mut self, expr: &Expr, scope: &Scope) -> Ty {
        self.check_expr_with(expr, scope, None)
    }

    /// `expected` is the type the context wants; it gives empty lists their type.
    fn check_expr_with(&mut self, expr: &Expr, scope: &Scope, expected: Option<&Ty>) -> Ty {
        match &expr.kind {
            ExprKind::Int(_) => Ty::Int,
            ExprKind::Float(_) => Ty::Float,
            ExprKind::Str(_) => Ty::Str,
            ExprKind::Bool(_) => Ty::Bool,
            ExprKind::Null => Ty::Null,
            ExprKind::Ident(name) => match scope.lookup(name) {
                Some(binding) => binding.ty,
                None => self.name_error(format!("белгісіз атау '{name}'"), expr.span),
            },
            ExprKind::This => scope.lookup(THIS).map_or(Ty::Any, |b| b.ty),
            ExprKind::List(items) => self.check_list(items, scope, expected, expr.span),
            ExprKind::Unary { op, operand } => {
                let ty = self.check_expr(operand, scope);
                self.unary(*op, &ty, expr.span)
            }
            ExprKind::Binary { op, left, right } => {
                let left = self.check_expr(left, scope);
                // `т + []` and `т == []`: the right list gets the type of the left one.
                let hint = matches!(left, Ty::List(_)).then(|| left.clone());
                let right = self.check_expr_with(right, scope, hint.as_ref());
                self.binary(*op, &left, &right, expr.span)
            }
            ExprKind::Logical { op, left, right } => {
                for operand in [left, right] {
                    let ty = self.check_expr(operand, scope);
                    if !matches!(ty, Ty::Bool | Ty::Any) {
                        let word = match op {
                            LogicalOp::And => "және",
                            LogicalOp::Or => "немесе",
                        };
                        self.type_error(
                            format!("'{word}' логикалық мәндерді күтеді, бірақ {ty} берілді"),
                            operand.span,
                        );
                    }
                }
                Ty::Bool
            }
            ExprKind::Range { start, end } => {
                self.check_range_bounds(start, end, scope);
                Ty::List(Box::new(Ty::Int))
            }
            ExprKind::Assign { target, op, value } => {
                self.check_assign(target, *op, value, scope, expr.span)
            }
            ExprKind::Call { callee, args } => {
                // `obj.method(...)` is a method call, as in the interpreter.
                if let ExprKind::Get { object, name } = &callee.kind {
                    let object = self.check_expr(object, scope);
                    return self.method_call(&object, name, args, scope, callee.span);
                }
                let callee_ty = self.check_expr(callee, scope);
                self.call(&callee_ty, args, scope, callee.span)
            }
            ExprKind::Get { object, name } => {
                let object = self.check_expr(object, scope);
                self.member(&object, name, expr.span)
            }
            ExprKind::Index { object, index } => {
                let object = self.check_expr(object, scope);
                self.check_index(index, scope);
                match object {
                    Ty::List(elem) => *elem,
                    Ty::Str => Ty::Str,
                    Ty::Any => Ty::Any,
                    other => {
                        self.type_error(format!("{other} түрін индекстеуге болмайды"), expr.span)
                    }
                }
            }
            ExprKind::New { class, args } => match scope.lookup(class).map(|b| b.ty) {
                Some(Ty::Class(info)) => {
                    let ctor = info.constructor.borrow().clone();
                    match ctor {
                        Some(sig) => self.check_args(&sig, args, scope, expr.span),
                        None if !args.is_empty() => {
                            self.check_all(args, scope);
                            self.type_error(
                                format!(
                                    "'{}' сыныбында конструктор жоқ, бірақ {} аргумент берілді",
                                    info.name,
                                    args.len()
                                ),
                                expr.span,
                            );
                        }
                        None => {}
                    }
                    Ty::Object(info)
                }
                Some(_) => {
                    self.check_all(args, scope);
                    self.type_error(format!("'{class}' сынып емес"), expr.span)
                }
                None => {
                    self.check_all(args, scope);
                    self.name_error(format!("белгісіз сынып '{class}'"), expr.span)
                }
            },
        }
    }

    /// A list literal. All elements must have the same type; with an expected list type,
    /// every element must match its element type exactly.
    fn check_list(
        &mut self,
        items: &[Expr],
        scope: &Scope,
        expected: Option<&Ty>,
        span: Span,
    ) -> Ty {
        if let Some(Ty::List(elem)) = expected {
            for item in items {
                self.check_into(item, scope, elem, false, || "тізім элементі".to_string());
            }
            return Ty::List(elem.clone());
        }
        if items.is_empty() {
            return self.type_error(
                "бос тізімнің түрін көрсетіңіз, мысалы: айнымалы т: тізім<бүтін> = [];",
                span,
            );
        }

        let mut elem = Ty::Any;
        for (i, item) in items.iter().enumerate() {
            // Later elements are checked against the type found so far, so `[[1], []]` works.
            let hint = (i > 0).then(|| elem.clone());
            let ty = self.check_expr_with(item, scope, hint.as_ref());
            elem = match join(&elem, &ty) {
                Some(joined) => joined,
                None => {
                    self.type_error(
                        format!("тізім элементтерінің түрлері әртүрлі: {elem} және {ty}"),
                        item.span,
                    );
                    elem
                }
            };
        }
        if matches!(elem, Ty::Null) {
            return self.type_error(
                "тізім элементтерінің түрін көрсетіңіз: бос мәнінен түрді анықтау мүмкін емес",
                span,
            );
        }
        Ty::List(Box::new(elem))
    }

    fn check_all(&mut self, exprs: &[Expr], scope: &Scope) -> Vec<Ty> {
        exprs.iter().map(|e| self.check_expr(e, scope)).collect()
    }

    fn check_index(&mut self, index: &Expr, scope: &Scope) {
        let ty = self.check_expr(index, scope);
        if !matches!(ty, Ty::Int | Ty::Any) {
            self.type_error(
                format!("индекс бүтін болуы керек, бірақ {ty} берілді"),
                index.span,
            );
        }
    }

    /// Checks `target = value`, or `target op= value` when `op` (with its position) is given,
    /// where the target has type `target_ty`.
    fn check_store(
        &mut self,
        target_ty: &Ty,
        op: Option<(BinaryOp, Span)>,
        value: &Expr,
        scope: &Scope,
        widen: bool,
        what: impl FnOnce() -> String,
    ) -> Ty {
        match op {
            None => {
                self.check_into(value, scope, target_ty, widen, what);
            }
            Some((op, span)) => {
                let rhs = self.check_expr(value, scope);
                let result = self.binary(op, &value_ty(target_ty), &rhs, span);
                self.expect_assignable(&result, target_ty, value.span, widen, what);
            }
        }
        value_ty(target_ty)
    }

    fn check_assign(
        &mut self,
        target: &Expr,
        op: Option<BinaryOp>,
        value: &Expr,
        scope: &Scope,
        span: Span,
    ) -> Ty {
        match &target.kind {
            ExprKind::Ident(name) => {
                let Some(binding) = scope.lookup(name) else {
                    self.check_expr(value, scope);
                    return self.name_error(format!("белгісіз айнымалы '{name}'"), target.span);
                };
                if !binding.mutable {
                    self.type_error(
                        format!("'{name}' — тұрақты, оны өзгертуге болмайды"),
                        target.span,
                    );
                }
                self.check_store(
                    &binding.constraint,
                    op.map(|op| (op, span)),
                    value,
                    scope,
                    true,
                    || format!("'{name}' айнымалысы"),
                )
            }
            ExprKind::Get { object, name } => match self.check_expr(object, scope) {
                Ty::Object(class) => {
                    let field = class.fields.borrow().get(name).cloned();
                    let Some(field_ty) = field else {
                        self.check_expr(value, scope);
                        return self.type_error(
                            format!("'{}' сыныбында '{name}' өрісі жоқ", class.name),
                            target.span,
                        );
                    };
                    self.check_store(
                        &field_ty,
                        op.map(|op| (op, span)),
                        value,
                        scope,
                        true,
                        || format!("'{name}' өрісі"),
                    )
                }
                Ty::Any => {
                    self.check_expr(value, scope);
                    Ty::Any
                }
                other => {
                    self.check_expr(value, scope);
                    self.type_error(format!("{other} түрінің өрістері жоқ"), target.span)
                }
            },
            ExprKind::Index { object, index } => {
                let object = self.check_expr(object, scope);
                self.check_index(index, scope);
                match object {
                    Ty::List(elem) => self.check_store(
                        &elem,
                        op.map(|op| (op, span)),
                        value,
                        scope,
                        false,
                        || "тізім элементі".to_string(),
                    ),
                    Ty::Any => {
                        self.check_expr(value, scope);
                        Ty::Any
                    }
                    other => {
                        self.check_expr(value, scope);
                        self.type_error(
                            format!("{other} түрінің элементтерін өзгертуге болмайды"),
                            target.span,
                        )
                    }
                }
            }
            _ => Ty::Any, // the parser rejects other targets
        }
    }

    // ---------------------------------------------------------------- calls

    fn check_args(&mut self, sig: &FnSig, args: &[Expr], scope: &Scope, span: Span) {
        if args.len() != sig.params.len() {
            self.check_all(args, scope);
            self.type_error(
                format!(
                    "{} {} аргумент күтеді, бірақ {} берілді",
                    sig.label(),
                    sig.params.len(),
                    args.len()
                ),
                span,
            );
            return;
        }
        for (i, (arg, (name, param))) in args.iter().zip(&sig.params).enumerate() {
            self.check_into(arg, scope, param, true, || param_label(i, name));
        }
    }

    fn expect_arg_count(&mut self, name: &str, count: usize, expected: usize, span: Span) -> bool {
        if count == expected {
            return true;
        }
        self.type_error(
            format!("'{name}' {expected} аргумент күтеді, бірақ {count} берілді"),
            span,
        );
        false
    }

    fn call(&mut self, callee: &Ty, args: &[Expr], scope: &Scope, span: Span) -> Ty {
        match callee {
            Ty::Function(sig) => {
                self.check_args(sig, args, scope, span);
                sig.ret.clone().unwrap_or(Ty::Null)
            }
            Ty::Builtin(builtin) => {
                let arg_tys = self.check_all(args, scope);
                self.builtin_call(*builtin, &arg_tys, args, span)
            }
            Ty::Any => {
                self.check_all(args, scope);
                Ty::Any
            }
            Ty::Class(class) => {
                self.check_all(args, scope);
                self.type_error(
                    format!(
                        "нысан жасау үшін 'жаңа' сөзін қолданыңыз: жаңа {}(...)",
                        class.name
                    ),
                    span,
                )
            }
            other => {
                self.check_all(args, scope);
                self.type_error(format!("{other} түрін шақыруға болмайды"), span)
            }
        }
    }

    fn method_call(
        &mut self,
        object: &Ty,
        name: &str,
        args: &[Expr],
        scope: &Scope,
        span: Span,
    ) -> Ty {
        match object {
            Ty::Object(class) => {
                let method = class.methods.borrow().get(name).cloned();
                if let Some(sig) = method {
                    self.check_args(&sig, args, scope, span);
                    return sig.ret.clone().unwrap_or(Ty::Null);
                }
                // A field holding a function can be called like a method.
                let field = class.fields.borrow().get(name).cloned();
                match field {
                    Some(ty) => self.call(&value_ty(&ty), args, scope, span),
                    None => {
                        self.check_all(args, scope);
                        self.type_error(
                            format!("'{}' сыныбында '{name}' әдісі жоқ", class.name),
                            span,
                        )
                    }
                }
            }
            Ty::List(elem) => match name {
                "қосу" => {
                    if self.expect_arg_count(name, args.len(), 1, span) {
                        self.check_into(&args[0], scope, elem, false, || {
                            "тізім элементі".to_string()
                        });
                    } else {
                        self.check_all(args, scope);
                    }
                    Ty::Null
                }
                "ұзындық" => {
                    self.check_all(args, scope);
                    self.expect_arg_count(name, args.len(), 0, span);
                    Ty::Int
                }
                _ => {
                    self.check_all(args, scope);
                    self.type_error(format!("тізімде '{name}' әдісі жоқ"), span)
                }
            },
            Ty::Str => {
                self.check_all(args, scope);
                match name {
                    "ұзындық" => {
                        self.expect_arg_count(name, args.len(), 0, span);
                        Ty::Int
                    }
                    _ => self.type_error(format!("мәтінде '{name}' әдісі жоқ"), span),
                }
            }
            Ty::Any => {
                self.check_all(args, scope);
                Ty::Any
            }
            other => {
                self.check_all(args, scope);
                self.type_error(format!("{other} түрінде '{name}' әдісі жоқ"), span)
            }
        }
    }

    fn member(&mut self, object: &Ty, name: &str, span: Span) -> Ty {
        match object {
            Ty::Object(class) => {
                let field = class.fields.borrow().get(name).cloned();
                if let Some(ty) = field {
                    return value_ty(&ty);
                }
                let method = class.methods.borrow().get(name).cloned();
                match method {
                    Some(sig) => Ty::Function(sig),
                    None => self.type_error(
                        format!("'{}' сыныбында '{name}' мүшесі жоқ", class.name),
                        span,
                    ),
                }
            }
            Ty::Any => Ty::Any,
            other => self.type_error(format!("{other} түрінде '{name}' мүшесі жоқ"), span),
        }
    }

    fn builtin_call(&mut self, builtin: Builtin, arg_tys: &[Ty], args: &[Expr], span: Span) -> Ty {
        let name = builtin.name();
        let count = arg_tys.len();
        match builtin {
            Builtin::Print => Ty::Null,
            Builtin::Read => {
                if count > 1 {
                    self.type_error(
                        format!("'{name}' ең көбі 1 аргумент күтеді, бірақ {count} берілді"),
                        span,
                    );
                }
                Ty::Str
            }
            Builtin::Len => {
                if self.expect_arg_count(name, count, 1, span)
                    && !matches!(arg_tys[0], Ty::Str | Ty::List(_) | Ty::Any)
                {
                    self.type_error(format!("{} түрінің ұзындығы жоқ", arg_tys[0]), args[0].span);
                }
                Ty::Int
            }
            Builtin::ToStr | Builtin::TypeOf => {
                self.expect_arg_count(name, count, 1, span);
                Ty::Str
            }
            Builtin::ToInt => {
                if self.expect_arg_count(name, count, 1, span)
                    && !matches!(
                        arg_tys[0],
                        Ty::Int | Ty::Float | Ty::Bool | Ty::Str | Ty::Any
                    )
                {
                    self.type_error(
                        format!("{} мәнін бүтін санға түрлендіруге болмайды", arg_tys[0]),
                        args[0].span,
                    );
                }
                Ty::Int
            }
            Builtin::ToFloat => {
                if self.expect_arg_count(name, count, 1, span)
                    && !matches!(arg_tys[0], Ty::Int | Ty::Float | Ty::Str | Ty::Any)
                {
                    self.type_error(
                        format!("{} мәнін бөлшек санға түрлендіруге болмайды", arg_tys[0]),
                        args[0].span,
                    );
                }
                Ty::Float
            }
        }
    }

    // ------------------------------------------------------------ operators

    fn unary(&mut self, op: UnaryOp, ty: &Ty, span: Span) -> Ty {
        match (op, ty) {
            (UnaryOp::Neg, Ty::Int | Ty::Float | Ty::Any) => ty.clone(),
            (UnaryOp::Not, Ty::Bool | Ty::Any) => Ty::Bool,
            (UnaryOp::Neg, other) => self.type_error(
                format!("'-' амалын {other} түріне қолдануға болмайды"),
                span,
            ),
            (UnaryOp::Not, other) => self.type_error(
                format!("'емес' логикалық мәнді күтеді, бірақ {other} берілді"),
                span,
            ),
        }
    }

    /// Mirrors `binary` in the interpreter.
    fn binary(&mut self, op: BinaryOp, left: &Ty, right: &Ty, span: Span) -> Ty {
        use BinaryOp::*;
        let result = match op {
            Eq | NotEq => Some(Ty::Bool),
            Lt | LtEq | Gt | GtEq => {
                // Numbers compare with numbers, strings with strings.
                let kind = |t: &Ty| match t {
                    Ty::Any => Some(0),
                    Ty::Int | Ty::Float => Some(1),
                    Ty::Str => Some(2),
                    _ => None,
                };
                match (kind(left), kind(right)) {
                    (Some(a), Some(b)) if a == 0 || b == 0 || a == b => Some(Ty::Bool),
                    _ => None,
                }
            }
            Add => match (left, right) {
                (Ty::Int, Ty::Int) => Some(Ty::Int),
                (Ty::Str, _) | (_, Ty::Str) => Some(Ty::Str),
                (Ty::List(a), Ty::List(b)) if same(a, b) => Some(left.clone()),
                (Ty::Any, _) | (_, Ty::Any) => Some(Ty::Any),
                (a, b) if a.is_numeric() && b.is_numeric() => Some(Ty::Float),
                _ => None,
            },
            Sub | Mul | Div | Rem => match (left, right) {
                (Ty::Int, Ty::Int) => Some(Ty::Int),
                (Ty::Float, Ty::Int | Ty::Float) | (Ty::Int, Ty::Float) => Some(Ty::Float),
                (Ty::Any, Ty::Int | Ty::Float | Ty::Any) | (Ty::Int | Ty::Float, Ty::Any) => {
                    Some(Ty::Any)
                }
                _ => None,
            },
        };
        result.unwrap_or_else(|| {
            self.type_error(
                format!(
                    "'{}' амалын {left} және {right} түрлеріне қолдануға болмайды",
                    op.symbol()
                ),
                span,
            )
        })
    }
}

/// Whether every path through `stmts` ends in `қайтар` (or never finishes).
fn always_returns(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|stmt| match &stmt.kind {
        StmtKind::Return(_) => true,
        StmtKind::Block(body) => always_returns(body),
        StmtKind::If {
            then_branch,
            else_branch: Some(else_branch),
            ..
        } => always_returns(then_branch) && always_returns(else_branch),
        // `әзірге ақиқат { ... }` without `тоқта` never finishes.
        StmtKind::While { cond, body } => {
            matches!(cond.kind, ExprKind::Bool(true)) && !breaks(body)
        }
        _ => false,
    })
}

/// Whether `stmts` contain a `тоқта` that leaves the loop they belong to.
fn breaks(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|stmt| match &stmt.kind {
        StmtKind::Break => true,
        StmtKind::Block(body) => breaks(body),
        StmtKind::If {
            then_branch,
            else_branch,
            ..
        } => breaks(then_branch) || else_branch.as_deref().is_some_and(breaks),
        // A `тоқта` inside a nested loop leaves that loop, not this one.
        _ => false,
    })
}
