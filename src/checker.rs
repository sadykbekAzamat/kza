//! Static type checker: finds type and name errors before the program runs.
//!
//! The checker is *gradual*. Values whose type cannot be known before running — list
//! elements (until generics arrive) and untyped variables initialised with `бос` — get the
//! type [`Ty::Any`]. Anything is allowed on `Any`; the interpreter still checks those
//! operations when the program runs.
//!
//! Scoping follows the interpreter: functions and classes are hoisted within their block,
//! and function bodies are checked at the end of the block that declares them, so they may
//! use variables declared later in that block.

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
        prelude.insert(builtin.name(), Binding::constant(Ty::Builtin(builtin)));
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
    List,
    /// `бос` used as a declared type.
    Void,
    /// The type of the value `бос`.
    Null,
    /// Not known until the program runs.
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
            Ty::List => write!(f, "тізім"),
            Ty::Void | Ty::Null => write!(f, "бос"),
            Ty::Any => write!(f, "кез келген"),
            Ty::Object(class) => write!(f, "{}", class.name),
            Ty::Class(_) => write!(f, "сынып"),
            Ty::Function(_) | Ty::Builtin(_) => write!(f, "функция"),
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
    pub name: String,
    pub params: Vec<(String, Ty)>,
    /// `None` when the function returns nothing.
    pub ret: Option<Ty>,
}

/// Can a value of type `value` be stored where `target` is expected?
/// Mirrors the interpreter's run-time rule, including `бүтін` → `бөлшек` widening.
fn assignable(value: &Ty, target: &Ty) -> bool {
    use Ty::*;
    match (value, target) {
        (Any, _) | (_, Any) => true,
        (Int, Int | Float) | (Float, Float) | (Str, Str) | (Bool, Bool) | (List, List) => true,
        // Object references may be empty.
        (Null, Void | Object(_)) => true,
        (Object(a), Object(b)) => Rc::ptr_eq(a, b),
        _ => false,
    }
}

/// The type a variable of declared type `ty` has when it is read.
fn value_ty(ty: &Ty) -> Ty {
    match ty {
        Ty::Void => Ty::Null,
        other => other.clone(),
    }
}

// ------------------------------------------------------------------- scopes

#[derive(Clone)]
struct Binding {
    /// The type of the value when the name is read.
    ty: Ty,
    mutable: bool,
    /// What may be assigned to the name; `None` means anything.
    constraint: Option<Ty>,
}

impl Binding {
    fn constant(ty: Ty) -> Self {
        Binding {
            ty,
            mutable: false,
            constraint: None,
        }
    }

    fn typed(ty: Ty, mutable: bool) -> Self {
        Binding {
            ty: value_ty(&ty),
            mutable,
            constraint: Some(ty),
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
        what: impl FnOnce() -> String,
    ) {
        if !assignable(value, target) {
            self.type_error(
                format!("{}: {target} күтілді, бірақ {value} берілді", what()),
                span,
            );
        }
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
            Type::List => Ty::List,
            Type::Void => Ty::Void,
            Type::Class(name) => match scope.lookup(name).map(|b| b.ty) {
                Some(Ty::Class(class)) => Ty::Object(class),
                _ => self.name_error(format!("белгісіз түр '{name}'"), span),
            },
        }
    }

    fn signature(&mut self, decl: &FnDecl, scope: &Scope) -> FnSig {
        let params = decl
            .params
            .iter()
            .map(|p| (p.name.clone(), self.resolve_type(&p.ty, scope, p.span)))
            .collect();
        let ret = match &decl.ret {
            None | Some(Type::Void) => None,
            Some(ty) => Some(self.resolve_type(ty, scope, decl.span)),
        };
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
                self.declare(
                    scope,
                    &decl.name,
                    Binding::constant(Ty::Class(class.clone())),
                    decl.span,
                );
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
                self.declare(
                    scope,
                    &decl.name,
                    Binding::constant(Ty::Function(sig.clone())),
                    decl.span,
                );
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
        field_scope.insert(THIS, Binding::constant(Ty::Object(class.clone())));
        for field in &decl.fields {
            if let Some(expr) = &field.default {
                let target = class.fields.borrow()[&field.name].clone();
                let ty = self.check_expr(expr, &field_scope);
                self.expect_assignable(&ty, &target, expr.span, || {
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
            body_scope.insert(THIS, Binding::constant(Ty::Object(class.clone())));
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
                let init = init.as_ref().map(|e| (self.check_expr(e, scope), e.span));
                let binding = match (declared, init) {
                    (Some(declared), Some((ty, span))) => {
                        self.expect_assignable(&ty, &declared, span, || {
                            format!("'{name}' айнымалысы")
                        });
                        Binding::typed(declared, *mutable)
                    }
                    (Some(declared), None) => Binding::typed(declared, *mutable),
                    (None, Some((ty, _))) => inferred_binding(ty, *mutable),
                    (None, None) => inferred_binding(Ty::Any, *mutable),
                };
                self.declare(scope, name, binding, stmt.span);
            }
            StmtKind::Function(_) | StmtKind::Class(_) => {} // handled by check_block
            StmtKind::Return(value) => {
                let ty = match value {
                    Some(expr) => self.check_expr(expr, scope),
                    None => Ty::Null,
                };
                let Some(context) = self.current_fn.clone() else {
                    return; // the parser rejects `қайтар` outside functions
                };
                match &context.ret {
                    None if !matches!(ty, Ty::Null | Ty::Any) => {
                        self.type_error(
                            format!(
                                "'{}' мән қайтармауы керек (қайтару түрі көрсетілмеген), бірақ {ty} қайтарылды",
                                context.name
                            ),
                            stmt.span,
                        );
                    }
                    None => {}
                    Some(ret) => self.expect_assignable(&ty, ret, stmt.span, || {
                        format!("'{}' қайтаратын мән", context.name)
                    }),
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
                        Ty::List | Ty::Any => Ty::Any,
                        Ty::Str => Ty::Str,
                        other => self.type_error(
                            format!("{other} бойынша цикл жасауға болмайды"),
                            iterable.span,
                        ),
                    },
                };
                let loop_scope = scope.child();
                loop_scope.insert(var, Binding::constant(item));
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
            ExprKind::List(items) => {
                for item in items {
                    self.check_expr(item, scope);
                }
                Ty::List
            }
            ExprKind::Unary { op, operand } => {
                let ty = self.check_expr(operand, scope);
                self.unary(*op, &ty, expr.span)
            }
            ExprKind::Binary { op, left, right } => {
                let left = self.check_expr(left, scope);
                let right = self.check_expr(right, scope);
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
                Ty::List
            }
            ExprKind::Assign { target, op, value } => {
                self.check_assign(target, *op, value, scope, expr.span)
            }
            ExprKind::Call { callee, args } => {
                // `obj.method(...)` is a method call, as in the interpreter.
                if let ExprKind::Get { object, name } = &callee.kind {
                    let object = self.check_expr(object, scope);
                    let arg_tys = self.check_all(args, scope);
                    return self.method_call(&object, name, &arg_tys, args, callee.span);
                }
                let callee_ty = self.check_expr(callee, scope);
                let arg_tys = self.check_all(args, scope);
                self.call(&callee_ty, &arg_tys, args, callee.span)
            }
            ExprKind::Get { object, name } => {
                let object = self.check_expr(object, scope);
                self.member(&object, name, expr.span)
            }
            ExprKind::Index { object, index } => {
                let object = self.check_expr(object, scope);
                self.check_index(index, scope);
                match object {
                    Ty::List | Ty::Any => Ty::Any,
                    Ty::Str => Ty::Str,
                    other => {
                        self.type_error(format!("{other} түрін индекстеуге болмайды"), expr.span)
                    }
                }
            }
            ExprKind::New { class, args } => {
                let arg_tys = self.check_all(args, scope);
                match scope.lookup(class).map(|b| b.ty) {
                    Some(Ty::Class(info)) => {
                        let ctor = info.constructor.borrow().clone();
                        match ctor {
                            Some(sig) => self.check_args(&sig, &arg_tys, args, expr.span),
                            None if !args.is_empty() => {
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
                    Some(_) => self.type_error(format!("'{class}' сынып емес"), expr.span),
                    None => self.name_error(format!("белгісіз сынып '{class}'"), expr.span),
                }
            }
        }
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
                let mut ty = self.check_expr(value, scope);
                if let Some(op) = op {
                    ty = self.binary(op, &binding.ty, &ty, span);
                }
                match &binding.constraint {
                    Some(constraint) => {
                        self.expect_assignable(&ty, constraint, value.span, || {
                            format!("'{name}' айнымалысы")
                        });
                        value_ty(constraint)
                    }
                    None => ty,
                }
            }
            ExprKind::Get { object, name } => {
                let object = self.check_expr(object, scope);
                let mut ty = self.check_expr(value, scope);
                match &object {
                    Ty::Object(class) => {
                        let field = class.fields.borrow().get(name).cloned();
                        let Some(field_ty) = field else {
                            return self.type_error(
                                format!("'{}' сыныбында '{name}' өрісі жоқ", class.name),
                                target.span,
                            );
                        };
                        if let Some(op) = op {
                            ty = self.binary(op, &field_ty, &ty, span);
                        }
                        self.expect_assignable(&ty, &field_ty, value.span, || {
                            format!("'{name}' өрісі")
                        });
                        value_ty(&field_ty)
                    }
                    Ty::Any => match op {
                        Some(op) => self.binary(op, &Ty::Any, &ty, span),
                        None => ty,
                    },
                    other => self.type_error(format!("{other} түрінің өрістері жоқ"), target.span),
                }
            }
            ExprKind::Index { object, index } => {
                let object = self.check_expr(object, scope);
                self.check_index(index, scope);
                let ty = self.check_expr(value, scope);
                match object {
                    Ty::List | Ty::Any => match op {
                        Some(op) => self.binary(op, &Ty::Any, &ty, span),
                        None => ty,
                    },
                    other => self.type_error(
                        format!("{other} түрінің элементтерін өзгертуге болмайды"),
                        target.span,
                    ),
                }
            }
            _ => Ty::Any, // the parser rejects other targets
        }
    }

    // ---------------------------------------------------------------- calls

    fn check_args(&mut self, sig: &FnSig, arg_tys: &[Ty], args: &[Expr], span: Span) {
        if arg_tys.len() != sig.params.len() {
            self.type_error(
                format!(
                    "'{}' {} аргумент күтеді, бірақ {} берілді",
                    sig.name,
                    sig.params.len(),
                    arg_tys.len()
                ),
                span,
            );
            return;
        }
        for ((ty, (name, param)), arg) in arg_tys.iter().zip(&sig.params).zip(args) {
            self.expect_assignable(ty, param, arg.span, || format!("'{name}' параметрі"));
        }
    }

    fn expect_arg_count(
        &mut self,
        name: &str,
        arg_tys: &[Ty],
        expected: usize,
        span: Span,
    ) -> bool {
        if arg_tys.len() == expected {
            return true;
        }
        self.type_error(
            format!(
                "'{name}' {expected} аргумент күтеді, бірақ {} берілді",
                arg_tys.len()
            ),
            span,
        );
        false
    }

    fn call(&mut self, callee: &Ty, arg_tys: &[Ty], args: &[Expr], span: Span) -> Ty {
        match callee {
            Ty::Function(sig) => {
                self.check_args(sig, arg_tys, args, span);
                sig.ret.clone().unwrap_or(Ty::Null)
            }
            Ty::Builtin(builtin) => self.builtin_call(*builtin, arg_tys, args, span),
            Ty::Any => Ty::Any,
            Ty::Class(class) => self.type_error(
                format!(
                    "нысан жасау үшін 'жаңа' сөзін қолданыңыз: жаңа {}(...)",
                    class.name
                ),
                span,
            ),
            other => self.type_error(format!("{other} түрін шақыруға болмайды"), span),
        }
    }

    fn method_call(
        &mut self,
        object: &Ty,
        name: &str,
        arg_tys: &[Ty],
        args: &[Expr],
        span: Span,
    ) -> Ty {
        match object {
            Ty::Object(class) => {
                let method = class.methods.borrow().get(name).cloned();
                if let Some(sig) = method {
                    self.check_args(&sig, arg_tys, args, span);
                    return sig.ret.clone().unwrap_or(Ty::Null);
                }
                let field = class.fields.borrow().get(name).cloned();
                match field {
                    Some(ty) => self.call(&ty, arg_tys, args, span),
                    None => self.type_error(
                        format!("'{}' сыныбында '{name}' әдісі жоқ", class.name),
                        span,
                    ),
                }
            }
            Ty::List => match name {
                "қосу" => {
                    self.expect_arg_count(name, arg_tys, 1, span);
                    Ty::Null
                }
                "ұзындық" => {
                    self.expect_arg_count(name, arg_tys, 0, span);
                    Ty::Int
                }
                _ => self.type_error(format!("тізімде '{name}' әдісі жоқ"), span),
            },
            Ty::Str => match name {
                "ұзындық" => {
                    self.expect_arg_count(name, arg_tys, 0, span);
                    Ty::Int
                }
                _ => self.type_error(format!("мәтінде '{name}' әдісі жоқ"), span),
            },
            Ty::Any => Ty::Any,
            other => self.type_error(format!("{other} түрінде '{name}' әдісі жоқ"), span),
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
        match builtin {
            Builtin::Print => Ty::Null,
            Builtin::Read => {
                if arg_tys.len() > 1 {
                    self.type_error(
                        format!(
                            "'{name}' ең көбі 1 аргумент күтеді, бірақ {} берілді",
                            arg_tys.len()
                        ),
                        span,
                    );
                }
                Ty::Str
            }
            Builtin::Len => {
                if self.expect_arg_count(name, arg_tys, 1, span)
                    && !matches!(arg_tys[0], Ty::Str | Ty::List | Ty::Any)
                {
                    self.type_error(format!("{} түрінің ұзындығы жоқ", arg_tys[0]), args[0].span);
                }
                Ty::Int
            }
            Builtin::ToStr | Builtin::TypeOf => {
                self.expect_arg_count(name, arg_tys, 1, span);
                Ty::Str
            }
            Builtin::ToInt => {
                if self.expect_arg_count(name, arg_tys, 1, span)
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
                if self.expect_arg_count(name, arg_tys, 1, span)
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
                let class = |t: &Ty| match t {
                    Ty::Any => Some(0),
                    Ty::Int | Ty::Float => Some(1),
                    Ty::Str => Some(2),
                    _ => None,
                };
                match (class(left), class(right)) {
                    (Some(a), Some(b)) if a == 0 || b == 0 || a == b => Some(Ty::Bool),
                    _ => None,
                }
            }
            Add => match (left, right) {
                (Ty::Int, Ty::Int) => Some(Ty::Int),
                (Ty::Str, _) | (_, Ty::Str) => Some(Ty::Str),
                (Ty::List, Ty::List) => Some(Ty::List),
                (Ty::Any, _) | (_, Ty::Any) => Some(Ty::Any),
                (a, b) if a.is_numeric() && b.is_numeric() => Some(Ty::Float),
                _ => None,
            },
            Sub | Mul | Div | Rem => match (left, right) {
                (Ty::Int, Ty::Int) => Some(Ty::Int),
                (Ty::Float, Ty::Int | Ty::Float | Ty::Any) | (Ty::Int | Ty::Any, Ty::Float) => {
                    Some(Ty::Float)
                }
                (Ty::Any, Ty::Int | Ty::Any) | (Ty::Int, Ty::Any) => Some(Ty::Any),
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

/// The type a variable gets when declared without an annotation (mirrors the interpreter).
fn inferred_binding(ty: Ty, mutable: bool) -> Binding {
    match ty {
        Ty::Int | Ty::Float | Ty::Bool | Ty::Str | Ty::List | Ty::Object(_) => {
            Binding::typed(ty, mutable)
        }
        // Constants keep the exact type of a function or class, so calls through them are checked.
        Ty::Function(_) | Ty::Builtin(_) | Ty::Class(_) if !mutable => Binding::constant(ty),
        // Everything else may hold any value later.
        _ => Binding {
            ty: Ty::Any,
            mutable,
            constraint: None,
        },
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
