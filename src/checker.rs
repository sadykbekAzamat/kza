//! Static type checker. Finds type and name errors before the program runs and, for a
//! correct program, builds its typed intermediate representation ([`crate::ir`]).
//!
//! Every expression of a correct program gets a precise type: lists carry their element type
//! (`тізім<бүтін>`) and functions their full signature (`функция(бүтін): бүтін`). The type
//! [`Type::Error`] only appears after an error, so that one mistake does not cause follow-up
//! errors.
//!
//! Scoping follows the interpreter: functions and classes are hoisted within their block,
//! and function bodies are checked at the end of the block that declares them, so they may
//! use variables declared later in that block.
//!
//! The type of an empty list literal comes from its context (the declared type of the
//! variable, parameter, field or return value it is stored into).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::ast::{self, ExprKind as A, LogicalOp, Program, StmtKind};
use crate::error::{ErrorKind, KzaError};
use crate::ir::{
    self, BinaryOp, ClassId, CmpKind, Comparison, Conversion, EqKind, Expr, ExprKind, FieldId,
    FnId, FnKind, FnType, GlobalId, LocalId, Module, Place, Stmt, Type, UnaryOp, VarRef, MAIN,
};
use crate::token::Span;
use crate::value::Builtin;

const THIS: &str = "бұл";

/// Checks a parsed program and builds its [`Module`]. Returns every error found, ordered by
/// position.
pub fn check(program: &Program) -> Result<Module, Vec<KzaError>> {
    let prelude = Scope::new(None);
    for builtin in Builtin::ALL {
        let binding = Binding {
            kind: BindingKind::Builtin(builtin),
            ty: Type::Builtin(builtin),
            mutable: false,
        };
        prelude.insert(builtin.name(), binding);
    }
    let globals = Scope::new(Some(&prelude));

    let mut checker = Checker::default();
    checker.module.functions.push(ir::Function {
        name: "main".into(),
        kind: FnKind::Main,
        parent: None,
        params: Vec::new(),
        ret: None,
        locals: Vec::new(),
        captures: Vec::new(),
        body: Vec::new(),
        span: Span::new(1, 1),
    });
    checker.sigs.push(Sig {
        name: "main".into(),
        ..Sig::default()
    });
    checker.fn_stack.push(MAIN);
    let body = checker.check_block(program, &globals, true);
    checker.module.functions[MAIN.0].body = body;

    if checker.errors.is_empty() {
        Ok(checker.module)
    } else {
        checker.errors.sort_by_key(|e| (e.span.line, e.span.col));
        Err(checker.errors)
    }
}

// -------------------------------------------------------------------- types

/// Whether two types are the same. Lists and function types compare structurally.
fn same(a: &Type, b: &Type) -> bool {
    match (a, b) {
        (Type::Error, _) | (_, Type::Error) => true,
        (Type::List(x), Type::List(y)) => same(x, y),
        (Type::Function(f), Type::Function(g)) => {
            f.params.len() == g.params.len()
                && f.params.iter().zip(&g.params).all(|(x, y)| same(x, y))
                && match (&f.ret, &g.ret) {
                    (None, None) => true,
                    (Some(x), Some(y)) => same(x, y),
                    _ => false,
                }
        }
        _ => a == b,
    }
}

/// Can a value of type `value` be stored where `target` is expected?
///
/// `widen` allows `бүтін` → `бөлшек`. It is used where the interpreter knows the target
/// type and converts the value (variables, parameters, fields, return values), but not for
/// list elements: a list does not know its element type at run time.
fn assignable(value: &Type, target: &Type, widen: bool) -> bool {
    match (value, target) {
        (Type::Int, Type::Float) => widen,
        // Object and function references may be empty.
        (Type::Null, Type::Object(_) | Type::Function(_)) => true,
        _ => same(value, target),
    }
}

/// The common type of two list elements, if they have one.
fn join(a: &Type, b: &Type) -> Option<Type> {
    match (a, b) {
        (Type::Null, Type::Object(_) | Type::Function(_)) | (Type::Error, _) => Some(b.clone()),
        (Type::Object(_) | Type::Function(_), Type::Null) => Some(a.clone()),
        _ if same(a, b) => Some(a.clone()),
        _ => None,
    }
}

fn is_numeric(ty: &Type) -> bool {
    matches!(ty, Type::Int | Type::Float)
}

fn is_reference(ty: &Type) -> bool {
    matches!(ty, Type::Object(_) | Type::Function(_) | Type::Null)
}

fn mk(kind: ExprKind, ty: Type, span: Span) -> Expr {
    Expr { kind, ty, span }
}

/// Stands in for an expression that has an error; the module is discarded anyway.
fn error_expr(span: Span) -> Expr {
    mk(ExprKind::Null, Type::Error, span)
}

fn int_to_float(expr: Expr) -> Expr {
    if matches!(expr.ty, Type::Int) {
        let span = expr.span;
        mk(
            ExprKind::Convert(Conversion::IntToFloat, Box::new(expr)),
            Type::Float,
            span,
        )
    } else {
        expr
    }
}

fn to_str(expr: Expr) -> Expr {
    if matches!(expr.ty, Type::Str) {
        expr
    } else {
        let span = expr.span;
        mk(
            ExprKind::Convert(Conversion::ToStr, Box::new(expr)),
            Type::Str,
            span,
        )
    }
}

/// Applies the conversion that storing `expr` as `target` needs, if any.
fn convert(expr: Expr, target: &Type, widen: bool) -> Expr {
    match (&expr.ty, target) {
        (Type::Int, Type::Float) if widen => int_to_float(expr),
        (Type::Null, Type::Object(_) | Type::Function(_)) => {
            if matches!(expr.kind, ExprKind::Null) {
                Expr {
                    ty: target.clone(),
                    ..expr
                }
            } else {
                let span = expr.span;
                mk(
                    ExprKind::Convert(Conversion::Null, Box::new(expr)),
                    target.clone(),
                    span,
                )
            }
        }
        _ => expr,
    }
}

/// The value a variable or field of type `ty` gets when none is given.
fn default_value(ty: &Type, span: Span) -> Expr {
    let kind = match ty {
        Type::Int => ExprKind::Int(0),
        Type::Float => ExprKind::Float(0.0),
        Type::Bool => ExprKind::Bool(false),
        Type::Str => ExprKind::Str(Rc::from("")),
        Type::List(_) => ExprKind::List(Vec::new()),
        _ => ExprKind::Null,
    };
    mk(kind, ty.clone(), span)
}

fn param_label(index: usize, name: &str) -> String {
    if name.is_empty() {
        format!("{}-аргумент", index + 1)
    } else {
        format!("'{name}' параметрі")
    }
}

/// A function's name and signature, as the checker needs it.
#[derive(Clone, Default)]
struct Sig {
    /// Empty for function values whose declaration is not known.
    name: String,
    /// Parameter names are empty for function types written in annotations.
    params: Vec<(String, Type)>,
    ret: Option<Type>,
}

impl Sig {
    fn anonymous(ty: &FnType) -> Sig {
        Sig {
            name: String::new(),
            params: ty
                .params
                .iter()
                .map(|t| (String::new(), t.clone()))
                .collect(),
            ret: ty.ret.clone(),
        }
    }

    fn fn_type(&self) -> Rc<FnType> {
        Rc::new(FnType {
            params: self.params.iter().map(|(_, t)| t.clone()).collect(),
            ret: self.ret.clone(),
        })
    }

    /// How the function is named in error messages.
    fn label(&self) -> String {
        if self.name.is_empty() {
            "функция".to_string()
        } else {
            format!("'{}'", self.name)
        }
    }
}

#[derive(Default)]
struct Members {
    fields: HashMap<String, FieldId>,
    methods: HashMap<String, FnId>,
}

/// Where an assignment stores its value.
struct Target {
    place: Place,
    ty: Type,
    widen: bool,
    /// Names the target in error messages.
    what: String,
}

// ------------------------------------------------------------------- scopes

#[derive(Clone, Copy)]
enum BindingKind {
    Var(VarRef),
    Function(FnId),
    Class(ClassId),
    Builtin(Builtin),
}

#[derive(Clone)]
struct Binding {
    kind: BindingKind,
    ty: Type,
    mutable: bool,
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

#[derive(Default)]
struct Checker {
    errors: Vec<KzaError>,
    module: Module,
    /// Indexed by [`FnId`].
    sigs: Vec<Sig>,
    /// Indexed by [`ClassId`].
    members: Vec<Members>,
    /// The functions being checked, innermost last.
    fn_stack: Vec<FnId>,
}

impl Checker {
    fn report(&mut self, kind: ErrorKind, message: impl Into<String>, span: Span) {
        self.errors.push(KzaError::new(kind, message, span));
    }

    /// Reports an error and gives an expression to continue with.
    fn fail(&mut self, kind: ErrorKind, message: impl Into<String>, span: Span) -> Expr {
        self.report(kind, message, span);
        error_expr(span)
    }

    fn current(&self) -> FnId {
        *self.fn_stack.last().expect("always inside a function")
    }

    /// A type as error messages show it.
    fn show(&self, ty: &Type) -> String {
        match ty {
            Type::Int => "бүтін".into(),
            Type::Float => "бөлшек".into(),
            Type::Str => "мәтін".into(),
            Type::Bool => "логикалық".into(),
            Type::List(elem) => format!("тізім<{}>", self.show(elem)),
            Type::Null => "бос".into(),
            Type::Error => "белгісіз".into(),
            Type::Object(class) => self.module.classes[class.0].name.clone(),
            Type::Class(_) => "сынып".into(),
            Type::Builtin(_) => "кірістірілген функция".into(),
            Type::Function(ft) => {
                let params: Vec<String> = ft.params.iter().map(|p| self.show(p)).collect();
                match &ft.ret {
                    Some(ret) => format!("функция({}): {}", params.join(", "), self.show(ret)),
                    None => format!("функция({})", params.join(", ")),
                }
            }
        }
    }

    /// Reports an error unless `expr` can be stored as `target`, and applies the conversion.
    fn coerce(
        &mut self,
        expr: Expr,
        target: &Type,
        widen: bool,
        what: impl FnOnce() -> String,
    ) -> Expr {
        if !assignable(&expr.ty, target, widen) {
            let message = format!(
                "{}: {} күтілді, бірақ {} берілді",
                what(),
                self.show(target),
                self.show(&expr.ty)
            );
            self.report(ErrorKind::Type, message, expr.span);
            return expr;
        }
        convert(expr, target, widen)
    }

    /// Checks `expr` against a known target type.
    fn check_into(
        &mut self,
        expr: &ast::Expr,
        scope: &Scope,
        target: &Type,
        widen: bool,
        what: impl FnOnce() -> String,
    ) -> Expr {
        let checked = self.check_expr_with(expr, scope, Some(target));
        self.coerce(checked, target, widen, what)
    }

    fn declare(&mut self, scope: &Scope, name: &str, binding: Binding, span: Span) {
        if scope.contains_local(name) {
            self.report(
                ErrorKind::Name,
                format!("'{name}' осы аймақта бұрыннан жарияланған"),
                span,
            );
        } else {
            scope.insert(name, binding);
        }
    }

    // ------------------------------------------------------------- module

    fn new_local(&mut self, name: &str, ty: Type, mutable: bool) -> VarRef {
        let func = self.current();
        let locals = &mut self.module.functions[func.0].locals;
        locals.push(ir::Local {
            name: name.to_string(),
            ty,
            mutable,
            captured: false,
        });
        VarRef::Local(func, LocalId(locals.len() - 1))
    }

    fn new_global(&mut self, name: &str, ty: Type) -> VarRef {
        self.module.globals.push(ir::Global {
            name: name.to_string(),
            ty,
        });
        VarRef::Global(GlobalId(self.module.globals.len() - 1))
    }

    /// Declares a variable: a global at the top level of the program, a local elsewhere.
    fn new_var(&mut self, name: &str, ty: Type, mutable: bool, top_level: bool) -> VarRef {
        if top_level {
            self.new_global(name, ty)
        } else {
            self.new_local(name, ty, mutable)
        }
    }

    fn new_function(&mut self, name: &str, kind: FnKind, span: Span) -> FnId {
        let parent = self.current();
        self.module.functions.push(ir::Function {
            name: name.to_string(),
            kind,
            parent: Some(parent),
            params: Vec::new(),
            ret: None,
            locals: Vec::new(),
            captures: Vec::new(),
            body: Vec::new(),
            span,
        });
        self.sigs.push(Sig::default());
        FnId(self.module.functions.len() - 1)
    }

    /// Records that the current function uses `var`; a local of an enclosing function
    /// becomes captured by every function between that one and the current one.
    fn note_use(&mut self, var: VarRef) {
        let VarRef::Local(owner, local) = var else {
            return;
        };
        if owner == self.current() {
            return;
        }
        self.module.functions[owner.0].locals[local.0].captured = true;
        if let Some(pos) = self.fn_stack.iter().position(|f| *f == owner) {
            for &func in &self.fn_stack[pos + 1..] {
                let captures = &mut self.module.functions[func.0].captures;
                if !captures.contains(&var) {
                    captures.push(var);
                }
            }
        }
    }

    fn binding_expr(&mut self, binding: Binding, span: Span) -> Expr {
        let kind = match binding.kind {
            BindingKind::Var(var) => {
                self.note_use(var);
                ExprKind::Var(var)
            }
            BindingKind::Function(func) => ExprKind::Function(func),
            BindingKind::Class(class) => ExprKind::Class(class),
            BindingKind::Builtin(builtin) => ExprKind::Builtin(builtin),
        };
        mk(kind, binding.ty, span)
    }

    // -------------------------------------------------------------- types

    fn resolve_type(&mut self, ty: &ast::Type, scope: &Scope, span: Span) -> Type {
        match ty {
            ast::Type::Int => Type::Int,
            ast::Type::Float => Type::Float,
            ast::Type::Str => Type::Str,
            ast::Type::Bool => Type::Bool,
            ast::Type::Void => Type::Null,
            ast::Type::List(elem) => Type::List(Box::new(self.resolve_type(elem, scope, span))),
            ast::Type::Function { params, ret } => {
                let params = params
                    .iter()
                    .map(|p| self.resolve_type(p, scope, span))
                    .collect();
                let ret = self.resolve_return_type(ret.as_deref(), scope, span);
                Type::Function(Rc::new(FnType { params, ret }))
            }
            ast::Type::Class(name) => match scope.lookup(name).map(|b| b.kind) {
                Some(BindingKind::Class(class)) => Type::Object(class),
                _ => {
                    self.report(ErrorKind::Name, format!("белгісіз түр '{name}'"), span);
                    Type::Error
                }
            },
        }
    }

    /// `None` and `бос` both mean "returns nothing".
    fn resolve_return_type(
        &mut self,
        ret: Option<&ast::Type>,
        scope: &Scope,
        span: Span,
    ) -> Option<Type> {
        match ret {
            None | Some(ast::Type::Void) => None,
            Some(ty) => Some(self.resolve_type(ty, scope, span)),
        }
    }

    fn signature(&mut self, decl: &ast::FnDecl, scope: &Scope) -> Sig {
        let params = decl
            .params
            .iter()
            .map(|p| (p.name.clone(), self.resolve_type(&p.ty, scope, p.span)))
            .collect();
        let ret = self.resolve_return_type(decl.ret.as_ref(), scope, decl.span);
        Sig {
            name: decl.name.clone(),
            params,
            ret,
        }
    }

    // --------------------------------------------------------- statements

    fn check_block(&mut self, stmts: &[ast::Stmt], scope: &Scope, top_level: bool) -> Vec<Stmt> {
        // 1. Class names first, so that any type annotation in the block can refer to them.
        let mut classes = Vec::new();
        for stmt in stmts {
            if let StmtKind::Class(decl) = &stmt.kind {
                let id = ClassId(self.module.classes.len());
                self.module.classes.push(ir::Class {
                    name: decl.name.clone(),
                    fields: Vec::new(),
                    methods: Vec::new(),
                    constructor: None,
                    field_init: MAIN, // set by resolve_class_members
                });
                self.members.push(Members::default());
                let binding = Binding {
                    kind: BindingKind::Class(id),
                    ty: Type::Class(id),
                    mutable: false,
                };
                self.declare(scope, &decl.name, binding, decl.span);
                classes.push((decl.clone(), id));
            }
        }
        // 2. Class members and function signatures (hoisted).
        for (decl, id) in &classes {
            self.resolve_class_members(decl, *id, scope);
        }
        let mut functions = Vec::new();
        for stmt in stmts {
            if let StmtKind::Function(decl) = &stmt.kind {
                let id = self.new_function(&decl.name, FnKind::Function, decl.span);
                let sig = self.signature(decl, scope);
                let binding = Binding {
                    kind: BindingKind::Function(id),
                    ty: Type::Function(sig.fn_type()),
                    mutable: false,
                };
                self.sigs[id.0] = sig;
                self.declare(scope, &decl.name, binding, decl.span);
                functions.push((decl.clone(), id));
            }
        }
        // 3. Statements in order, after a list of the functions declared here.
        let mut declared = Vec::new();
        for (_, id) in &classes {
            let class = &self.module.classes[id.0];
            declared.push(class.field_init);
            declared.extend(class.constructor);
            declared.extend(class.methods.iter().copied());
        }
        declared.extend(functions.iter().map(|(_, id)| *id));
        let mut body = Vec::new();
        if !declared.is_empty() {
            body.push(Stmt::Declare(declared));
        }
        body.extend(
            stmts
                .iter()
                .filter_map(|stmt| self.check_stmt(stmt, scope, top_level)),
        );
        // 4. Bodies, now that every name of the block is known.
        for (decl, id) in &classes {
            self.check_class_bodies(decl, *id, scope);
        }
        for (decl, id) in &functions {
            self.check_function_body(decl, *id, scope, None);
        }
        body
    }

    fn resolve_class_members(&mut self, decl: &ast::ClassDecl, id: ClassId, scope: &Scope) {
        for field in &decl.fields {
            let ty = self.resolve_type(&field.ty, scope, field.span);
            let class = &mut self.module.classes[id.0];
            let field_id = FieldId(class.fields.len());
            class.fields.push(ir::Field {
                name: field.name.clone(),
                ty,
            });
            self.members[id.0]
                .fields
                .insert(field.name.clone(), field_id);
        }

        let init = self.new_function("init", FnKind::FieldInit(id), decl.span);
        self.sigs[init.0].name = "init".into();
        self.module.classes[id.0].field_init = init;

        for method in &decl.methods {
            let func = self.new_function(&method.name, FnKind::Method(id), method.span);
            let sig = self.signature(method, scope);
            self.sigs[func.0] = sig;
            self.module.classes[id.0].methods.push(func);
            self.members[id.0].methods.insert(method.name.clone(), func);
        }
        if let Some(ctor) = &decl.constructor {
            let func = self.new_function(&ctor.name, FnKind::Constructor(id), ctor.span);
            let sig = self.signature(ctor, scope);
            self.sigs[func.0] = sig;
            self.module.classes[id.0].constructor = Some(func);
        }
    }

    fn check_class_bodies(&mut self, decl: &ast::ClassDecl, id: ClassId, scope: &Scope) {
        // The field initializer: a function of `бұл` that gives every field its first value.
        let init = self.module.classes[id.0].field_init;
        self.fn_stack.push(init);
        let this = self.new_local(THIS, Type::Object(id), false);
        let field_scope = scope.child();
        let this_binding = Binding {
            kind: BindingKind::Var(this),
            ty: Type::Object(id),
            mutable: false,
        };
        field_scope.insert(THIS, this_binding);
        let mut body = Vec::new();
        for (i, field) in decl.fields.iter().enumerate() {
            let ty = self.module.classes[id.0].fields[i].ty.clone();
            let value = match &field.default {
                Some(expr) => self.check_into(expr, &field_scope, &ty, true, || {
                    format!("'{}' өрісі", field.name)
                }),
                None => default_value(&ty, field.span),
            };
            let place = Place::Field {
                object: mk(ExprKind::Var(this), Type::Object(id), field.span),
                field: FieldId(i),
                span: field.span,
            };
            let assign = ExprKind::Assign {
                place: Box::new(place),
                op: None,
                value: Box::new(value),
            };
            body.push(Stmt::Expr(mk(assign, ty, field.span)));
        }
        let func = &mut self.module.functions[init.0];
        func.params = vec![local_id(this)];
        func.body = body;
        self.fn_stack.pop();

        if let (Some(ctor), Some(func)) = (&decl.constructor, self.module.classes[id.0].constructor)
        {
            self.check_function_body(ctor, func, scope, Some(id));
        }
        let methods = self.module.classes[id.0].methods.clone();
        for (method, func) in decl.methods.iter().zip(methods) {
            self.check_function_body(method, func, scope, Some(id));
        }
    }

    fn check_function_body(
        &mut self,
        decl: &ast::FnDecl,
        id: FnId,
        scope: &Scope,
        this: Option<ClassId>,
    ) {
        self.fn_stack.push(id);
        // Parameters and the body share one scope, as in the interpreter.
        let body_scope = scope.child();
        let mut params = Vec::new();
        if let Some(class) = this {
            let var = self.new_local(THIS, Type::Object(class), false);
            let binding = Binding {
                kind: BindingKind::Var(var),
                ty: Type::Object(class),
                mutable: false,
            };
            body_scope.insert(THIS, binding);
            params.push(local_id(var));
        }
        let sig = self.sigs[id.0].clone();
        for (name, ty) in &sig.params {
            let var = self.new_local(name, ty.clone(), true);
            let binding = Binding {
                kind: BindingKind::Var(var),
                ty: ty.clone(),
                mutable: true,
            };
            body_scope.insert(name, binding);
            params.push(local_id(var));
        }

        let body = self.check_block(&decl.body, &body_scope, false);
        let func = &mut self.module.functions[id.0];
        func.params = params;
        func.ret = sig.ret.clone();
        func.body = body;

        if let Some(ret) = &sig.ret {
            if !always_returns(&decl.body) {
                let message = format!(
                    "'{}' {} түрінде мән қайтаруы керек, бірақ кейбір жолдарда қайтармайды",
                    decl.name,
                    self.show(ret)
                );
                self.report(ErrorKind::Type, message, decl.span);
            }
        }
        self.fn_stack.pop();
    }

    /// Returns `None` for declarations, which are handled by `check_block`.
    fn check_stmt(&mut self, stmt: &ast::Stmt, scope: &Scope, top_level: bool) -> Option<Stmt> {
        let span = stmt.span;
        Some(match &stmt.kind {
            StmtKind::Var {
                name,
                ty,
                init,
                mutable,
            } => {
                // The initializer is checked before the name exists, as in the interpreter.
                let declared = ty.as_ref().map(|t| self.resolve_type(t, scope, span));
                let init = match (&declared, init) {
                    (Some(declared), Some(init)) => {
                        self.check_into(init, scope, declared, true, || {
                            format!("'{name}' айнымалысы")
                        })
                    }
                    (Some(declared), None) => default_value(declared, span),
                    (None, Some(init)) => {
                        let init = self.check_expr(init, scope);
                        if matches!(init.ty, Type::Null) {
                            self.report(
                                ErrorKind::Type,
                                format!(
                                    "'{name}' түрін көрсетіңіз: бос мәнінен түрді анықтау мүмкін емес"
                                ),
                                init.span,
                            );
                            Expr {
                                ty: Type::Error,
                                ..init
                            }
                        } else {
                            init
                        }
                    }
                    (None, None) => error_expr(span), // the parser rejects this
                };
                let ty = declared.unwrap_or_else(|| init.ty.clone());
                let var = self.new_var(name, ty.clone(), *mutable, top_level);
                let binding = Binding {
                    kind: BindingKind::Var(var),
                    ty,
                    mutable: *mutable,
                };
                self.declare(scope, name, binding, span);
                Stmt::Let { var, init }
            }
            StmtKind::Function(_) | StmtKind::Class(_) => return None,
            StmtKind::Return(value) => {
                let sig = self.sigs[self.current().0].clone();
                let what = || format!("'{}' қайтаратын мән", sig.name);
                match (&sig.ret, value) {
                    (Some(ret), Some(value)) => {
                        Stmt::Return(Some(self.check_into(value, scope, ret, true, what)))
                    }
                    (Some(ret), None) => {
                        let null = mk(ExprKind::Null, Type::Null, span);
                        Stmt::Return(Some(self.coerce(null, ret, true, what)))
                    }
                    (None, Some(value)) => {
                        let value = self.check_expr(value, scope);
                        if !matches!(value.ty, Type::Null | Type::Error) {
                            let message = format!(
                                "'{}' мән қайтармауы керек (қайтару түрі көрсетілмеген), бірақ {} қайтарылды",
                                sig.name,
                                self.show(&value.ty)
                            );
                            self.report(ErrorKind::Type, message, span);
                        }
                        Stmt::Return(Some(value))
                    }
                    (None, None) => Stmt::Return(None),
                }
            }
            StmtKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                let cond = self.check_condition(cond, scope);
                let then_body = self.check_block(then_branch, &scope.child(), false);
                let else_body = match else_branch {
                    Some(else_branch) => self.check_block(else_branch, &scope.child(), false),
                    None => Vec::new(),
                };
                Stmt::If {
                    cond,
                    then_body,
                    else_body,
                }
            }
            StmtKind::While { cond, body } => {
                let cond = self.check_condition(cond, scope);
                let body = self.check_block(body, &scope.child(), false);
                Stmt::While { cond, body }
            }
            StmtKind::For {
                var,
                iterable,
                body,
            } => self.check_for(var, iterable, body, scope),
            StmtKind::Break => Stmt::Break,
            StmtKind::Continue => Stmt::Continue,
            StmtKind::Block(stmts) => Stmt::Block(self.check_block(stmts, &scope.child(), false)),
            StmtKind::Expr(expr) => Stmt::Expr(self.check_expr(expr, scope)),
        })
    }

    fn check_for(
        &mut self,
        var: &str,
        iterable: &ast::Expr,
        body: &[ast::Stmt],
        scope: &Scope,
    ) -> Stmt {
        enum Iteration {
            Range(Expr, Expr),
            List(Expr),
            Str(Expr),
        }
        let (iteration, item) = match &iterable.kind {
            A::Range { start, end } => {
                let (start, end) = self.check_range_bounds(start, end, scope);
                (Iteration::Range(start, end), Type::Int)
            }
            _ => {
                let iterable_ir = self.check_expr(iterable, scope);
                match iterable_ir.ty.clone() {
                    Type::List(elem) => (Iteration::List(iterable_ir), *elem),
                    Type::Str => (Iteration::Str(iterable_ir), Type::Str),
                    Type::Error => (Iteration::List(iterable_ir), Type::Error),
                    other => {
                        let message =
                            format!("{} бойынша цикл жасауға болмайды", self.show(&other));
                        let fallback = self.fail(ErrorKind::Type, message, iterable.span);
                        (Iteration::List(fallback), Type::Error)
                    }
                }
            }
        };
        let loop_scope = scope.child();
        let var_ref = self.new_local(var, item.clone(), false);
        let binding = Binding {
            kind: BindingKind::Var(var_ref),
            ty: item,
            mutable: false,
        };
        loop_scope.insert(var, binding);
        let body = self.check_block(body, &loop_scope, false);
        match iteration {
            Iteration::Range(start, end) => Stmt::ForRange {
                var: var_ref,
                start,
                end,
                body,
            },
            Iteration::List(list) => Stmt::ForList {
                var: var_ref,
                list,
                body,
            },
            Iteration::Str(string) => Stmt::ForStr {
                var: var_ref,
                string,
                body,
            },
        }
    }

    fn check_condition(&mut self, cond: &ast::Expr, scope: &Scope) -> Expr {
        let cond = self.check_expr(cond, scope);
        if !matches!(cond.ty, Type::Bool | Type::Error) {
            let message = format!(
                "шарт логикалық болуы керек, бірақ {} берілді",
                self.show(&cond.ty)
            );
            self.report(ErrorKind::Type, message, cond.span);
        }
        cond
    }

    fn check_range_bounds(
        &mut self,
        start: &ast::Expr,
        end: &ast::Expr,
        scope: &Scope,
    ) -> (Expr, Expr) {
        let mut bound = |expr: &ast::Expr| {
            let bound = self.check_expr(expr, scope);
            if !matches!(bound.ty, Type::Int | Type::Error) {
                let message = format!(
                    "аралық шекаралары бүтін болуы керек, бірақ {} берілді",
                    self.show(&bound.ty)
                );
                self.report(ErrorKind::Type, message, bound.span);
            }
            bound
        };
        (bound(start), bound(end))
    }

    // -------------------------------------------------------- expressions

    fn check_expr(&mut self, expr: &ast::Expr, scope: &Scope) -> Expr {
        self.check_expr_with(expr, scope, None)
    }

    fn check_all(&mut self, exprs: &[ast::Expr], scope: &Scope) -> Vec<Expr> {
        exprs.iter().map(|e| self.check_expr(e, scope)).collect()
    }

    /// `expected` is the type the context wants; it gives empty lists their type.
    fn check_expr_with(
        &mut self,
        expr: &ast::Expr,
        scope: &Scope,
        expected: Option<&Type>,
    ) -> Expr {
        let span = expr.span;
        match &expr.kind {
            A::Int(v) => mk(ExprKind::Int(*v), Type::Int, span),
            A::Float(v) => mk(ExprKind::Float(*v), Type::Float, span),
            A::Str(s) => mk(ExprKind::Str(Rc::from(s.as_str())), Type::Str, span),
            A::Bool(b) => mk(ExprKind::Bool(*b), Type::Bool, span),
            A::Null => mk(ExprKind::Null, Type::Null, span),
            A::Ident(name) => match scope.lookup(name) {
                Some(binding) => self.binding_expr(binding, span),
                None => self.fail(ErrorKind::Name, format!("белгісіз атау '{name}'"), span),
            },
            A::This => match scope.lookup(THIS) {
                Some(binding) => self.binding_expr(binding, span),
                None => error_expr(span), // the parser rejects `бұл` outside classes
            },
            A::List(items) => self.check_list(items, scope, expected, span),
            A::Unary { op, operand } => {
                let operand = self.check_expr(operand, scope);
                self.unary(*op, operand, span)
            }
            A::Binary { op, left, right } => {
                let left = self.check_expr(left, scope);
                // `т + []` and `т == []`: the right list gets the type of the left one.
                let hint = matches!(left.ty, Type::List(_)).then(|| left.ty.clone());
                let right = self.check_expr_with(right, scope, hint.as_ref());
                self.binary(*op, left, right, span)
            }
            A::Logical { op, left, right } => {
                let left = self.check_logical_operand(left, *op, scope);
                let right = self.check_logical_operand(right, *op, scope);
                let kind = match op {
                    LogicalOp::And => ExprKind::And(Box::new(left), Box::new(right)),
                    LogicalOp::Or => ExprKind::Or(Box::new(left), Box::new(right)),
                };
                mk(kind, Type::Bool, span)
            }
            A::Range { start, end } => {
                let (start, end) = self.check_range_bounds(start, end, scope);
                mk(
                    ExprKind::Range(Box::new(start), Box::new(end)),
                    Type::List(Box::new(Type::Int)),
                    span,
                )
            }
            A::Assign { target, op, value } => self.check_assign(target, *op, value, scope, span),
            A::Call { callee, args } => {
                // `obj.method(...)` is a method call, as in the interpreter.
                if let A::Get { object, name } = &callee.kind {
                    let object = self.check_expr(object, scope);
                    return self.method_call(object, name, args, scope, callee.span);
                }
                let callee_ir = self.check_expr(callee, scope);
                self.call(callee_ir, args, scope, callee.span)
            }
            A::Get { object, name } => {
                let object = self.check_expr(object, scope);
                self.member(object, name, span)
            }
            A::Index { object, index } => {
                let object = self.check_expr(object, scope);
                let index = self.check_index(index, scope);
                let ty = match &object.ty {
                    Type::List(elem) => (**elem).clone(),
                    Type::Str => Type::Str,
                    Type::Error => return error_expr(span),
                    other => {
                        let message = format!("{} түрін индекстеуге болмайды", self.show(other));
                        return self.fail(ErrorKind::Type, message, span);
                    }
                };
                let kind = ExprKind::Index {
                    object: Box::new(object),
                    index: Box::new(index),
                };
                mk(kind, ty, span)
            }
            A::New { class, args } => self.check_new(class, args, scope, span),
        }
    }

    /// A list literal. All elements must have the same type; with an expected list type,
    /// every element must match its element type exactly.
    fn check_list(
        &mut self,
        items: &[ast::Expr],
        scope: &Scope,
        expected: Option<&Type>,
        span: Span,
    ) -> Expr {
        if let Some(Type::List(elem)) = expected {
            let elem = (**elem).clone();
            let items = items
                .iter()
                .map(|item| {
                    self.check_into(item, scope, &elem, false, || "тізім элементі".to_string())
                })
                .collect();
            return mk(ExprKind::List(items), Type::List(Box::new(elem)), span);
        }
        if items.is_empty() {
            return self.fail(
                ErrorKind::Type,
                "бос тізімнің түрін көрсетіңіз, мысалы: айнымалы т: тізім<бүтін> = [];",
                span,
            );
        }

        let mut elem = Type::Error;
        let mut checked = Vec::new();
        for (i, item) in items.iter().enumerate() {
            // Later elements are checked against the type found so far, so `[[1], []]` works.
            let hint = (i > 0).then(|| elem.clone());
            let item = self.check_expr_with(item, scope, hint.as_ref());
            elem = match join(&elem, &item.ty) {
                Some(joined) => joined,
                None => {
                    let message = format!(
                        "тізім элементтерінің түрлері әртүрлі: {} және {}",
                        self.show(&elem),
                        self.show(&item.ty)
                    );
                    self.report(ErrorKind::Type, message, item.span);
                    elem
                }
            };
            checked.push(item);
        }
        if matches!(elem, Type::Null) {
            return self.fail(
                ErrorKind::Type,
                "тізім элементтерінің түрін көрсетіңіз: бос мәнінен түрді анықтау мүмкін емес",
                span,
            );
        }
        let items = checked
            .into_iter()
            .map(|item| convert(item, &elem, false))
            .collect();
        mk(ExprKind::List(items), Type::List(Box::new(elem)), span)
    }

    fn check_index(&mut self, index: &ast::Expr, scope: &Scope) -> Expr {
        let index = self.check_expr(index, scope);
        if !matches!(index.ty, Type::Int | Type::Error) {
            let message = format!(
                "индекс бүтін болуы керек, бірақ {} берілді",
                self.show(&index.ty)
            );
            self.report(ErrorKind::Type, message, index.span);
        }
        index
    }

    fn check_logical_operand(&mut self, operand: &ast::Expr, op: LogicalOp, scope: &Scope) -> Expr {
        let operand = self.check_expr(operand, scope);
        if !matches!(operand.ty, Type::Bool | Type::Error) {
            let word = match op {
                LogicalOp::And => "және",
                LogicalOp::Or => "немесе",
            };
            let message = format!(
                "'{word}' логикалық мәндерді күтеді, бірақ {} берілді",
                self.show(&operand.ty)
            );
            self.report(ErrorKind::Type, message, operand.span);
        }
        operand
    }

    fn check_new(&mut self, class: &str, args: &[ast::Expr], scope: &Scope, span: Span) -> Expr {
        match scope.lookup(class).map(|b| b.kind) {
            Some(BindingKind::Class(id)) => {
                let args = match self.module.classes[id.0].constructor {
                    Some(ctor) => {
                        let sig = self.sigs[ctor.0].clone();
                        self.check_args(&sig, args, scope, span)
                    }
                    None if !args.is_empty() => {
                        self.check_all(args, scope);
                        let message = format!(
                            "'{}' сыныбында конструктор жоқ, бірақ {} аргумент берілді",
                            self.module.classes[id.0].name,
                            args.len()
                        );
                        self.report(ErrorKind::Type, message, span);
                        Vec::new()
                    }
                    None => Vec::new(),
                };
                mk(ExprKind::New { class: id, args }, Type::Object(id), span)
            }
            Some(_) => {
                self.check_all(args, scope);
                self.fail(ErrorKind::Type, format!("'{class}' сынып емес"), span)
            }
            None => {
                self.check_all(args, scope);
                self.fail(ErrorKind::Name, format!("белгісіз сынып '{class}'"), span)
            }
        }
    }

    // ---------------------------------------------------------- assignment

    fn check_assign(
        &mut self,
        target: &ast::Expr,
        op: Option<ast::BinaryOp>,
        value: &ast::Expr,
        scope: &Scope,
        span: Span,
    ) -> Expr {
        match &target.kind {
            A::Ident(name) => {
                let Some(binding) = scope.lookup(name) else {
                    self.check_expr(value, scope);
                    return self.fail(
                        ErrorKind::Name,
                        format!("белгісіз айнымалы '{name}'"),
                        target.span,
                    );
                };
                let const_error = format!("'{name}' — тұрақты, оны өзгертуге болмайды");
                let BindingKind::Var(var) = binding.kind else {
                    self.check_expr(value, scope);
                    return self.fail(ErrorKind::Type, const_error, target.span);
                };
                if !binding.mutable {
                    self.report(ErrorKind::Type, const_error, target.span);
                }
                self.note_use(var);
                let target = Target {
                    place: Place::Var {
                        var,
                        span: target.span,
                    },
                    ty: binding.ty,
                    widen: true,
                    what: format!("'{name}' айнымалысы"),
                };
                self.store(target, op, value, scope, span)
            }
            A::Get { object, name } => {
                let object = self.check_expr(object, scope);
                match object.ty.clone() {
                    Type::Object(class) => {
                        let Some(field) = self.members[class.0].fields.get(name).copied() else {
                            self.check_expr(value, scope);
                            let message = format!(
                                "'{}' сыныбында '{name}' өрісі жоқ",
                                self.module.classes[class.0].name
                            );
                            return self.fail(ErrorKind::Type, message, target.span);
                        };
                        let target = Target {
                            ty: self.module.classes[class.0].fields[field.0].ty.clone(),
                            place: Place::Field {
                                object,
                                field,
                                span: target.span,
                            },
                            widen: true,
                            what: format!("'{name}' өрісі"),
                        };
                        self.store(target, op, value, scope, span)
                    }
                    Type::Error => {
                        self.check_expr(value, scope);
                        error_expr(span)
                    }
                    other => {
                        self.check_expr(value, scope);
                        let message = format!("{} түрінің өрістері жоқ", self.show(&other));
                        self.fail(ErrorKind::Type, message, target.span)
                    }
                }
            }
            A::Index { object, index } => {
                let object = self.check_expr(object, scope);
                let index = self.check_index(index, scope);
                match object.ty.clone() {
                    Type::List(elem) => {
                        let target = Target {
                            place: Place::Index {
                                list: object,
                                index,
                            },
                            ty: *elem,
                            widen: false,
                            what: "тізім элементі".to_string(),
                        };
                        self.store(target, op, value, scope, span)
                    }
                    Type::Error => {
                        self.check_expr(value, scope);
                        error_expr(span)
                    }
                    other => {
                        self.check_expr(value, scope);
                        let message = format!(
                            "{} түрінің элементтерін өзгертуге болмайды",
                            self.show(&other)
                        );
                        self.fail(ErrorKind::Type, message, target.span)
                    }
                }
            }
            _ => error_expr(span), // the parser rejects other targets
        }
    }

    /// `target = value`, or `target op= value` when `op` is given.
    fn store(
        &mut self,
        target: Target,
        op: Option<ast::BinaryOp>,
        value: &ast::Expr,
        scope: &Scope,
        span: Span,
    ) -> Expr {
        let Target {
            place,
            ty,
            widen,
            what,
        } = target;
        let (op, value) = match op {
            None => (None, self.check_into(value, scope, &ty, widen, || what)),
            Some(op) => {
                // Resolve `current op value` with a stand-in for the current value.
                let rhs = self.check_expr(value, scope);
                let current = mk(ExprKind::Null, ty.clone(), span);
                let combined = self.binary(op, current, rhs, span);
                if !assignable(&combined.ty, &ty, widen) {
                    let message = format!(
                        "{what}: {} күтілді, бірақ {} берілді",
                        self.show(&ty),
                        self.show(&combined.ty)
                    );
                    self.report(ErrorKind::Type, message, value.span);
                }
                match combined.kind {
                    ExprKind::Binary(op, _, rhs) => (Some(op), *rhs),
                    _ => return error_expr(span),
                }
            }
        };
        let kind = ExprKind::Assign {
            place: Box::new(place),
            op,
            value: Box::new(value),
        };
        mk(kind, ty, span)
    }

    // --------------------------------------------------------------- calls

    fn check_args(
        &mut self,
        sig: &Sig,
        args: &[ast::Expr],
        scope: &Scope,
        span: Span,
    ) -> Vec<Expr> {
        if args.len() != sig.params.len() {
            self.check_all(args, scope);
            let message = format!(
                "{} {} аргумент күтеді, бірақ {} берілді",
                sig.label(),
                sig.params.len(),
                args.len()
            );
            self.report(ErrorKind::Type, message, span);
            return Vec::new();
        }
        args.iter()
            .zip(&sig.params)
            .enumerate()
            .map(|(i, (arg, (name, ty)))| {
                self.check_into(arg, scope, ty, true, || param_label(i, name))
            })
            .collect()
    }

    fn expect_arg_count(&mut self, name: &str, count: usize, expected: usize, span: Span) -> bool {
        if count == expected {
            return true;
        }
        self.report(
            ErrorKind::Type,
            format!("'{name}' {expected} аргумент күтеді, бірақ {count} берілді"),
            span,
        );
        false
    }

    fn call(&mut self, callee: Expr, args: &[ast::Expr], scope: &Scope, span: Span) -> Expr {
        match callee.ty.clone() {
            Type::Function(ft) => {
                let direct = match callee.kind {
                    ExprKind::Function(func) => Some(func),
                    _ => None,
                };
                let sig = match direct {
                    Some(func) => self.sigs[func.0].clone(),
                    None => Sig::anonymous(&ft),
                };
                let args = self.check_args(&sig, args, scope, span);
                let ty = sig.ret.unwrap_or(Type::Null);
                let kind = match direct {
                    Some(func) => ExprKind::Call { func, args },
                    None => ExprKind::CallValue {
                        callee: Box::new(callee),
                        args,
                    },
                };
                mk(kind, ty, span)
            }
            Type::Builtin(builtin) => self.builtin_call(builtin, args, scope, span),
            Type::Error => {
                self.check_all(args, scope);
                error_expr(span)
            }
            Type::Class(class) => {
                self.check_all(args, scope);
                let message = format!(
                    "нысан жасау үшін 'жаңа' сөзін қолданыңыз: жаңа {}(...)",
                    self.module.classes[class.0].name
                );
                self.fail(ErrorKind::Type, message, span)
            }
            other => {
                self.check_all(args, scope);
                let message = format!("{} түрін шақыруға болмайды", self.show(&other));
                self.fail(ErrorKind::Type, message, span)
            }
        }
    }

    fn method_call(
        &mut self,
        object: Expr,
        name: &str,
        args: &[ast::Expr],
        scope: &Scope,
        span: Span,
    ) -> Expr {
        match object.ty.clone() {
            Type::Object(class) => {
                if let Some(method) = self.members[class.0].methods.get(name).copied() {
                    let sig = self.sigs[method.0].clone();
                    let args = self.check_args(&sig, args, scope, span);
                    let kind = ExprKind::CallMethod {
                        object: Box::new(object),
                        method,
                        args,
                    };
                    return mk(kind, sig.ret.unwrap_or(Type::Null), span);
                }
                // A field holding a function can be called like a method.
                if let Some(field) = self.members[class.0].fields.get(name).copied() {
                    let field_ty = self.module.classes[class.0].fields[field.0].ty.clone();
                    return match field_ty {
                        Type::Function(ft) => {
                            let sig = Sig::anonymous(&ft);
                            let args = self.check_args(&sig, args, scope, span);
                            let kind = ExprKind::CallField {
                                object: Box::new(object),
                                field,
                                args,
                            };
                            mk(kind, sig.ret.unwrap_or(Type::Null), span)
                        }
                        Type::Error => {
                            self.check_all(args, scope);
                            error_expr(span)
                        }
                        other => {
                            self.check_all(args, scope);
                            let message = format!("{} түрін шақыруға болмайды", self.show(&other));
                            self.fail(ErrorKind::Type, message, span)
                        }
                    };
                }
                self.check_all(args, scope);
                let message = format!(
                    "'{}' сыныбында '{name}' әдісі жоқ",
                    self.module.classes[class.0].name
                );
                self.fail(ErrorKind::Type, message, span)
            }
            Type::List(elem) => match name {
                "қосу" => {
                    if !self.expect_arg_count(name, args.len(), 1, span) {
                        self.check_all(args, scope);
                        return error_expr(span);
                    }
                    let value = self.check_into(&args[0], scope, &elem, false, || {
                        "тізім элементі".to_string()
                    });
                    let kind = ExprKind::Push {
                        list: Box::new(object),
                        value: Box::new(value),
                    };
                    mk(kind, Type::Null, span)
                }
                "ұзындық" => {
                    self.check_all(args, scope);
                    self.expect_arg_count(name, args.len(), 0, span);
                    mk(ExprKind::Len(Box::new(object)), Type::Int, span)
                }
                _ => {
                    self.check_all(args, scope);
                    self.fail(ErrorKind::Type, format!("тізімде '{name}' әдісі жоқ"), span)
                }
            },
            Type::Str => {
                self.check_all(args, scope);
                match name {
                    "ұзындық" => {
                        self.expect_arg_count(name, args.len(), 0, span);
                        mk(ExprKind::Len(Box::new(object)), Type::Int, span)
                    }
                    _ => self.fail(ErrorKind::Type, format!("мәтінде '{name}' әдісі жоқ"), span),
                }
            }
            Type::Error => {
                self.check_all(args, scope);
                error_expr(span)
            }
            other => {
                self.check_all(args, scope);
                let message = format!("{} түрінде '{name}' әдісі жоқ", self.show(&other));
                self.fail(ErrorKind::Type, message, span)
            }
        }
    }

    fn member(&mut self, object: Expr, name: &str, span: Span) -> Expr {
        match object.ty.clone() {
            Type::Object(class) => {
                if let Some(field) = self.members[class.0].fields.get(name).copied() {
                    let ty = self.module.classes[class.0].fields[field.0].ty.clone();
                    let kind = ExprKind::Field {
                        object: Box::new(object),
                        field,
                    };
                    return mk(kind, ty, span);
                }
                if let Some(method) = self.members[class.0].methods.get(name).copied() {
                    let ty = Type::Function(self.sigs[method.0].fn_type());
                    let kind = ExprKind::Method {
                        object: Box::new(object),
                        method,
                    };
                    return mk(kind, ty, span);
                }
                let message = format!(
                    "'{}' сыныбында '{name}' мүшесі жоқ",
                    self.module.classes[class.0].name
                );
                self.fail(ErrorKind::Type, message, span)
            }
            Type::Error => error_expr(span),
            other => {
                let message = format!("{} түрінде '{name}' мүшесі жоқ", self.show(&other));
                self.fail(ErrorKind::Type, message, span)
            }
        }
    }

    fn builtin_call(
        &mut self,
        builtin: Builtin,
        args: &[ast::Expr],
        scope: &Scope,
        span: Span,
    ) -> Expr {
        let name = builtin.name();
        let mut args = self.check_all(args, scope);
        let count = args.len();
        match builtin {
            Builtin::Print => mk(ExprKind::Print(args), Type::Null, span),
            Builtin::Read => {
                if count > 1 {
                    let message =
                        format!("'{name}' ең көбі 1 аргумент күтеді, бірақ {count} берілді");
                    return self.fail(ErrorKind::Type, message, span);
                }
                mk(ExprKind::Read(args.pop().map(Box::new)), Type::Str, span)
            }
            _ if !self.expect_arg_count(name, count, 1, span) => error_expr(span),
            Builtin::Len => {
                let arg = args.remove(0);
                if !matches!(arg.ty, Type::Str | Type::List(_) | Type::Error) {
                    let message = format!("{} түрінің ұзындығы жоқ", self.show(&arg.ty));
                    self.report(ErrorKind::Type, message, arg.span);
                }
                mk(ExprKind::Len(Box::new(arg)), Type::Int, span)
            }
            Builtin::ToStr => to_str(args.remove(0)),
            Builtin::TypeOf => mk(
                ExprKind::TypeName(Box::new(args.remove(0))),
                Type::Str,
                span,
            ),
            Builtin::ToInt => {
                let arg = args.remove(0);
                let conversion = match arg.ty {
                    Type::Int | Type::Error => {
                        return Expr {
                            ty: Type::Int,
                            ..arg
                        }
                    }
                    Type::Float => Conversion::FloatToInt,
                    Type::Bool => Conversion::BoolToInt,
                    Type::Str => Conversion::StrToInt,
                    _ => {
                        let message = format!(
                            "{} мәнін бүтін санға түрлендіруге болмайды",
                            self.show(&arg.ty)
                        );
                        return self.fail(ErrorKind::Type, message, arg.span);
                    }
                };
                mk(
                    ExprKind::Convert(conversion, Box::new(arg)),
                    Type::Int,
                    span,
                )
            }
            Builtin::ToFloat => {
                let arg = args.remove(0);
                let conversion = match arg.ty {
                    Type::Float | Type::Error => {
                        return Expr {
                            ty: Type::Float,
                            ..arg
                        }
                    }
                    Type::Int => Conversion::IntToFloat,
                    Type::Str => Conversion::StrToFloat,
                    _ => {
                        let message = format!(
                            "{} мәнін бөлшек санға түрлендіруге болмайды",
                            self.show(&arg.ty)
                        );
                        return self.fail(ErrorKind::Type, message, arg.span);
                    }
                };
                mk(
                    ExprKind::Convert(conversion, Box::new(arg)),
                    Type::Float,
                    span,
                )
            }
        }
    }

    // ----------------------------------------------------------- operators

    fn unary(&mut self, op: ast::UnaryOp, operand: Expr, span: Span) -> Expr {
        let (op, ty) = match (op, &operand.ty) {
            (_, Type::Error) => return error_expr(span),
            (ast::UnaryOp::Neg, Type::Int) => (UnaryOp::NegInt, Type::Int),
            (ast::UnaryOp::Neg, Type::Float) => (UnaryOp::NegFloat, Type::Float),
            (ast::UnaryOp::Not, Type::Bool) => (UnaryOp::Not, Type::Bool),
            (ast::UnaryOp::Neg, other) => {
                let message = format!("'-' амалын {} түріне қолдануға болмайды", self.show(other));
                return self.fail(ErrorKind::Type, message, span);
            }
            (ast::UnaryOp::Not, other) => {
                let message = format!(
                    "'емес' логикалық мәнді күтеді, бірақ {} берілді",
                    self.show(other)
                );
                return self.fail(ErrorKind::Type, message, span);
            }
        };
        mk(ExprKind::Unary(op, Box::new(operand)), ty, span)
    }

    /// Resolves a binary operator for its operand types (mirrors `binary` in the interpreter,
    /// except that `==` only compares values of compatible types).
    fn binary(&mut self, op: ast::BinaryOp, left: Expr, right: Expr, span: Span) -> Expr {
        use ast::BinaryOp as B;
        if matches!(left.ty, Type::Error) || matches!(right.ty, Type::Error) {
            return error_expr(span);
        }
        let (lt, rt) = (left.ty.clone(), right.ty.clone());
        let resolved = match op {
            B::Eq | B::NotEq => {
                let kind = match (&lt, &rt) {
                    (Type::Int, Type::Int) => Some(EqKind::Int),
                    (a, b) if is_numeric(a) && is_numeric(b) => Some(EqKind::Float),
                    (Type::Bool, Type::Bool) => Some(EqKind::Bool),
                    (Type::Str, Type::Str) => Some(EqKind::Str),
                    (Type::List(_), Type::List(_)) if same(&lt, &rt) => Some(EqKind::List),
                    (a, b)
                        if is_reference(a)
                            && is_reference(b)
                            && (same(a, b)
                                || matches!(a, Type::Null)
                                || matches!(b, Type::Null)) =>
                    {
                        Some(EqKind::Ref)
                    }
                    (Type::Builtin(_) | Type::Class(_), _) if same(&lt, &rt) => {
                        Some(EqKind::Always)
                    }
                    _ => None,
                };
                kind.map(|kind| {
                    let (left, right) = if kind == EqKind::Float {
                        (int_to_float(left), int_to_float(right))
                    } else {
                        (left, right)
                    };
                    let op = if op == B::Eq {
                        BinaryOp::Eq(kind)
                    } else {
                        BinaryOp::NotEq(kind)
                    };
                    (op, left, right, Type::Bool)
                })
            }
            B::Lt | B::LtEq | B::Gt | B::GtEq => {
                let cmp = match op {
                    B::Lt => Comparison::Lt,
                    B::LtEq => Comparison::LtEq,
                    B::Gt => Comparison::Gt,
                    _ => Comparison::GtEq,
                };
                match (&lt, &rt) {
                    (Type::Int, Type::Int) => {
                        Some((BinaryOp::Cmp(cmp, CmpKind::Int), left, right, Type::Bool))
                    }
                    (a, b) if is_numeric(a) && is_numeric(b) => Some((
                        BinaryOp::Cmp(cmp, CmpKind::Float),
                        int_to_float(left),
                        int_to_float(right),
                        Type::Bool,
                    )),
                    (Type::Str, Type::Str) => {
                        Some((BinaryOp::Cmp(cmp, CmpKind::Str), left, right, Type::Bool))
                    }
                    _ => None,
                }
            }
            B::Add => match (&lt, &rt) {
                (Type::Int, Type::Int) => Some((BinaryOp::AddInt, left, right, Type::Int)),
                (Type::Str, _) | (_, Type::Str) => {
                    Some((BinaryOp::Concat, to_str(left), to_str(right), Type::Str))
                }
                (Type::List(_), Type::List(_)) if same(&lt, &rt) => {
                    Some((BinaryOp::ConcatList, left, right, lt.clone()))
                }
                (a, b) if is_numeric(a) && is_numeric(b) => Some((
                    BinaryOp::AddFloat,
                    int_to_float(left),
                    int_to_float(right),
                    Type::Float,
                )),
                _ => None,
            },
            B::Sub | B::Mul | B::Div | B::Rem => {
                let (int_op, float_op) = match op {
                    B::Sub => (BinaryOp::SubInt, BinaryOp::SubFloat),
                    B::Mul => (BinaryOp::MulInt, BinaryOp::MulFloat),
                    B::Div => (BinaryOp::DivInt, BinaryOp::DivFloat),
                    _ => (BinaryOp::RemInt, BinaryOp::RemFloat),
                };
                match (&lt, &rt) {
                    (Type::Int, Type::Int) => Some((int_op, left, right, Type::Int)),
                    (a, b) if is_numeric(a) && is_numeric(b) => Some((
                        float_op,
                        int_to_float(left),
                        int_to_float(right),
                        Type::Float,
                    )),
                    _ => None,
                }
            }
        };
        match resolved {
            Some((op, left, right, ty)) => mk(
                ExprKind::Binary(op, Box::new(left), Box::new(right)),
                ty,
                span,
            ),
            None => {
                let message = format!(
                    "'{}' амалын {} және {} түрлеріне қолдануға болмайды",
                    op.symbol(),
                    self.show(&lt),
                    self.show(&rt)
                );
                self.fail(ErrorKind::Type, message, span)
            }
        }
    }
}

fn local_id(var: VarRef) -> LocalId {
    match var {
        VarRef::Local(_, id) => id,
        VarRef::Global(_) => unreachable!("parameters are locals"),
    }
}

/// Whether every path through `stmts` ends in `қайтар` (or never finishes).
fn always_returns(stmts: &[ast::Stmt]) -> bool {
    stmts.iter().any(|stmt| match &stmt.kind {
        StmtKind::Return(_) => true,
        StmtKind::Block(body) => always_returns(body),
        StmtKind::If {
            then_branch,
            else_branch: Some(else_branch),
            ..
        } => always_returns(then_branch) && always_returns(else_branch),
        // `әзірге ақиқат { ... }` without `тоқта` never finishes.
        StmtKind::While { cond, body } => matches!(cond.kind, A::Bool(true)) && !breaks(body),
        _ => false,
    })
}

/// Whether `stmts` contain a `тоқта` that leaves the loop they belong to.
fn breaks(stmts: &[ast::Stmt]) -> bool {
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
