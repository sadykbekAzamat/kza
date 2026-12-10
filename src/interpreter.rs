//! Tree-walking interpreter.
//!
//! This is the reference implementation of the language semantics. The native LLVM
//! backend (roadmap phase 3) must produce the same results for every program.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::rc::Rc;

use crate::ast::*;
use crate::error::KzaError;
use crate::files;
use crate::stdlib::{self, Rng};
use crate::token::Span;
use crate::value::{
    find_scope, lookup, new_env, Binding, Builtin, Class, Dict, Env, Function, Instance, Value,
};

type Result<T> = std::result::Result<T, KzaError>;

/// Deeper call chains are reported as an error instead of overflowing the native stack.
pub const MAX_CALL_DEPTH: usize = 3_000;

/// Run-time error messages shared with the native code generator, which must print the
/// same text.
pub const DIVISION_BY_ZERO: &str = "нөлге бөлуге болмайды";
pub const INTEGER_OVERFLOW: &str = "бүтін сан толып кетті";
pub const RANGE_TOO_LARGE: &str = "аралық тым үлкен";
/// `"{index}{INDEX_OUT_OF_RANGE}{length})"`
pub const INDEX_OUT_OF_RANGE: &str = " индексі шектен тыс (ұзындығы ";
/// `"{value}{NOT_AN_INTEGER}"`
pub const NOT_AN_INTEGER: &str = " мәнін бүтін санға түрлендіруге болмайды";
/// `"\"{text}{TEXT_NOT_AN_INTEGER}"`
pub const TEXT_NOT_AN_INTEGER: &str = "\" мәтінін бүтін санға түрлендіруге болмайды";
/// `"\"{text}{TEXT_NOT_A_FLOAT}"`
pub const TEXT_NOT_A_FLOAT: &str = "\" мәтінін бөлшек санға түрлендіруге болмайды";

pub fn call_depth_message() -> String {
    format!("шақырулар тым терең ({MAX_CALL_DEPTH}-нан асты): шексіз рекурсия болуы мүмкін")
}

/// Largest list a range expression (`0..n`) may produce outside of a `үшін` loop.
pub const MAX_RANGE_LIST: i64 = 10_000_000;

const THIS: &str = "бұл";
/// Holds the parent class inside methods and constructors; not a name a program can write.
const SUPER: &str = "#негіз";

/// How a statement finished.
enum Flow {
    Normal,
    Return(Value, Span),
    Break,
    Continue,
}

pub struct Interpreter<'a> {
    out: &'a mut dyn Write,
    /// Where `оқы` reads lines; standard input when `None`.
    input: Option<&'a mut dyn BufRead>,
    globals: Env,
    depth: usize,
    rng: Rng,
    /// The window, once `терезе(...)` has opened it.
    ui: Option<Box<crate::ui::session::Session>>,
    /// `терезе_жақтаусыз()` was called: the window will have no title bar of the system's.
    ui_frameless: bool,
}

impl<'a> Interpreter<'a> {
    pub fn new(out: &'a mut dyn Write) -> Self {
        // Built-in functions live in an outer scope, so programs may shadow them.
        let prelude = new_env(None);
        for builtin in Builtin::ALL {
            prelude.borrow_mut().vars.insert(
                builtin.name().to_string(),
                Binding {
                    value: Value::Builtin(builtin),
                    mutable: false,
                    ty: None,
                },
            );
        }
        Interpreter {
            out,
            input: None,
            globals: new_env(Some(&prelude)),
            depth: 0,
            rng: Rng::from_env(),
            ui: None,
            ui_frameless: false,
        }
    }

    /// Like [`Interpreter::new`], with `оқы` reading from `input` instead of standard input.
    pub fn with_input(out: &'a mut dyn Write, input: &'a mut dyn BufRead) -> Self {
        let mut interpreter = Interpreter::new(out);
        interpreter.input = Some(input);
        interpreter
    }

    /// The value of an expression, in the scope of the program's top level (for the REPL).
    pub fn evaluate(&mut self, expr: &Expr) -> Result<Value> {
        let globals = self.globals.clone();
        let value = self.eval(expr, &globals);
        let _ = self.out.flush();
        value
    }

    pub fn run(&mut self, program: &[Stmt]) -> Result<()> {
        let globals = self.globals.clone();
        let result = self.exec_block(program, &globals);
        let _ = self.out.flush();
        // A recording is written, a sound plays to its end, the cameras go off (0.10).
        crate::media::finish();
        result.map(|_| ())
    }

    // ------------------------------------------------------------- statements

    fn exec_block(&mut self, stmts: &[Stmt], env: &Env) -> Result<Flow> {
        // Functions and classes are hoisted: they can be used before their declaration.
        let declares = stmts
            .iter()
            .any(|s| matches!(s.kind, StmtKind::Function(_) | StmtKind::Class(_)));
        if declares {
            self.hoist(stmts, env)?;
        }
        for stmt in stmts {
            match self.exec_stmt(stmt, env)? {
                Flow::Normal => {}
                flow => return Ok(flow),
            }
        }
        Ok(Flow::Normal)
    }

    /// Declares the block's functions and classes before its statements run. (Kept out of
    /// `exec_block`, like the other rarely used parts below, so that the functions every
    /// call goes through stay small: recursion then goes deeper, in a browser most of all.)
    #[inline(never)]
    fn hoist(&mut self, stmts: &[Stmt], env: &Env) -> Result<()> {
        for stmt in stmts {
            if let StmtKind::Function(decl) = &stmt.kind {
                let func = Function {
                    decl: decl.clone(),
                    closure: env.clone(),
                    this: None,
                    class: None,
                };
                declare(
                    env,
                    &decl.name,
                    Value::Function(Rc::new(func)),
                    false,
                    None,
                    decl.span,
                )?;
            }
        }
        // Classes too; a parent class declared in the same block comes before its children.
        let mut classes: Vec<&Rc<ClassDecl>> = stmts
            .iter()
            .filter_map(|stmt| match &stmt.kind {
                StmtKind::Class(decl) => Some(decl),
                _ => None,
            })
            .collect();
        while !classes.is_empty() {
            let waiting = |name: &str| classes.iter().any(|c| c.name == name);
            let ready = classes
                .iter()
                .position(|c| !c.parents.iter().any(|(p, _)| waiting(p)))
                .unwrap_or(0); // a cycle: the checker has rejected it
            let decl = classes.remove(ready);
            let parent = decl
                .parents
                .iter()
                .find_map(|(name, _)| match lookup(env, name) {
                    Some(Value::Class(class)) if !class.decl.is_interface => Some(class),
                    _ => None,
                });
            let class = make_class(decl, env, parent);
            declare(
                env,
                &decl.name,
                Value::Class(Rc::new(class)),
                false,
                None,
                decl.span,
            )?;
        }
        Ok(())
    }

    fn exec_stmt(&mut self, stmt: &Stmt, env: &Env) -> Result<Flow> {
        match &stmt.kind {
            StmtKind::Var { .. } => self.exec_var(stmt, env),
            StmtKind::Function(_) | StmtKind::Class(_) => Ok(Flow::Normal), // hoisted
            StmtKind::Return(expr) => {
                let value = match expr {
                    Some(expr) => self.eval(expr, env)?,
                    None => Value::Null,
                };
                Ok(Flow::Return(value, stmt.span))
            }
            StmtKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                if self.eval_condition(cond, env)? {
                    self.exec_block(then_branch, &new_env(Some(env)))
                } else if let Some(else_branch) = else_branch {
                    self.exec_block(else_branch, &new_env(Some(env)))
                } else {
                    Ok(Flow::Normal)
                }
            }
            StmtKind::While { cond, body } => self.exec_while(cond, body, env),
            StmtKind::For {
                var,
                iterable,
                body,
            } => self.exec_for(var, iterable, body, env),
            StmtKind::Break => Ok(Flow::Break),
            StmtKind::Continue => Ok(Flow::Continue),
            StmtKind::Block(stmts) => self.exec_block(stmts, &new_env(Some(env))),
            StmtKind::Expr(expr) => {
                self.eval(expr, env)?;
                Ok(Flow::Normal)
            }
            StmtKind::Try { .. } | StmtKind::Throw(_) => self.exec_try_throw(stmt, env),
            // The loader has put the file's statements in its place.
            StmtKind::Use { .. } => Ok(Flow::Normal),
        }
    }

    #[inline(never)]
    fn exec_var(&mut self, stmt: &Stmt, env: &Env) -> Result<Flow> {
        let StmtKind::Var {
            name,
            ty,
            init,
            mutable,
        } = &stmt.kind
        else {
            unreachable!("a variable declaration")
        };
        {
            {
                let (value, value_span) = match (init, ty) {
                    (Some(expr), _) => (self.eval(expr, env)?, expr.span),
                    (None, Some(ty)) => (Value::default_for(ty), stmt.span),
                    (None, None) => unreachable!("rejected by the parser"),
                };
                let (value, ty) = match ty {
                    Some(ty) => {
                        let what = || format!("'{name}' айнымалысы");
                        (
                            check_type(value, ty, value_span, env, what)?,
                            Some(ty.clone()),
                        )
                    }
                    None => {
                        let inferred = value.inferred_type();
                        (value, inferred)
                    }
                };
                declare(env, name, value, *mutable, ty, stmt.span)?;
                Ok(Flow::Normal)
            }
        }
    }

    #[inline(never)]
    fn exec_while(&mut self, cond: &Expr, body: &[Stmt], env: &Env) -> Result<Flow> {
        while self.eval_condition(cond, env)? {
            match self.exec_block(body, &new_env(Some(env)))? {
                Flow::Break => break,
                flow @ Flow::Return(..) => return Ok(flow),
                Flow::Normal | Flow::Continue => {}
            }
        }
        Ok(Flow::Normal)
    }

    #[inline(never)]
    fn exec_try_throw(&mut self, stmt: &Stmt, env: &Env) -> Result<Flow> {
        match &stmt.kind {
            StmtKind::Try { body, var, handler } => {
                let depth = self.depth;
                match self.exec_block(body, &new_env(Some(env))) {
                    Ok(flow) => Ok(flow),
                    Err(error) => {
                        // The calls that were running when the error happened are over.
                        self.depth = depth;
                        let scope = new_env(Some(env));
                        if let Some(name) = var {
                            let message = Value::str(&error.message);
                            declare(&scope, name, message, false, Some(Type::Str), stmt.span)?;
                        }
                        self.exec_block(handler, &scope)
                    }
                }
            }
            StmtKind::Throw(value) => {
                let message = self.eval(value, env)?;
                Err(KzaError::runtime(message.to_string(), value.span))
            }
            _ => unreachable!("try or throw"),
        }
    }

    #[inline(never)]
    fn exec_for(&mut self, var: &str, iterable: &Expr, body: &[Stmt], env: &Env) -> Result<Flow> {
        // Ranges are iterated lazily instead of being turned into a list first.
        if let ExprKind::Range { start, end } = &iterable.kind {
            let (start, end) = self.eval_range_bounds(start, end, env)?;
            for i in start..end {
                match self.loop_iteration(var, Value::Int(i), body, env)? {
                    Flow::Break => break,
                    flow @ Flow::Return(..) => return Ok(flow),
                    Flow::Normal | Flow::Continue => {}
                }
            }
            return Ok(Flow::Normal);
        }

        let items: Vec<Value> = match self.eval(iterable, env)? {
            Value::List(list) => list.borrow().clone(),
            Value::Dict(dict) => dict.borrow().iter().map(|(k, _)| k.clone()).collect(),
            Value::Str(s) => s.chars().map(|c| Value::str(&c.to_string())).collect(),
            other => {
                return Err(KzaError::type_error(
                    format!("{} бойынша цикл жасауға болмайды", other.type_name()),
                    iterable.span,
                ))
            }
        };
        for item in items {
            match self.loop_iteration(var, item, body, env)? {
                Flow::Break => break,
                flow @ Flow::Return(..) => return Ok(flow),
                Flow::Normal | Flow::Continue => {}
            }
        }
        Ok(Flow::Normal)
    }

    fn loop_iteration(
        &mut self,
        var: &str,
        value: Value,
        body: &[Stmt],
        env: &Env,
    ) -> Result<Flow> {
        let scope = new_env(Some(env));
        scope.borrow_mut().vars.insert(
            var.to_string(),
            Binding {
                value,
                mutable: false,
                ty: None,
            },
        );
        self.exec_block(body, &scope)
    }

    // ------------------------------------------------------------ expressions

    fn eval(&mut self, expr: &Expr, env: &Env) -> Result<Value> {
        match &expr.kind {
            ExprKind::Int(v) => Ok(Value::Int(*v)),
            ExprKind::Float(v) => Ok(Value::Float(*v)),
            ExprKind::Str(s) => Ok(Value::str(s)),
            ExprKind::Bool(b) => Ok(Value::Bool(*b)),
            ExprKind::Null => Ok(Value::Null),
            ExprKind::Ident(name) => lookup(env, name)
                .ok_or_else(|| KzaError::runtime(format!("белгісіз атау '{name}'"), expr.span)),
            ExprKind::Unary { op, operand } => {
                let value = self.eval(operand, env)?;
                unary(*op, value, expr.span)
            }
            ExprKind::Binary { op, left, right } => {
                let left = self.eval(left, env)?;
                let right = self.eval(right, env)?;
                binary(*op, left, right, expr.span)
            }
            ExprKind::Call { callee, args } => {
                let is_super = |e: &Expr| matches!(e.kind, ExprKind::Super);
                match &callee.kind {
                    ExprKind::Super => self.eval_rare(expr, env),
                    ExprKind::Get { object, .. } if is_super(object) => self.eval_rare(expr, env),
                    // `obj.method(...)` is dispatched directly, without creating a bound
                    // method value.
                    ExprKind::Get { object, name } => {
                        let object = self.eval(object, env)?;
                        let args = self.eval_all(args, env)?;
                        self.call_method(object, name, args, callee.span)
                    }
                    _ => {
                        let callee_value = self.eval(callee, env)?;
                        let args = self.eval_all(args, env)?;
                        self.call_value(callee_value, args, callee.span)
                    }
                }
            }
            _ => self.eval_rare(expr, env),
        }
    }

    /// The other expressions (kept out of `eval`: see `hoist`).
    #[inline(never)]
    fn eval_rare(&mut self, expr: &Expr, env: &Env) -> Result<Value> {
        match &expr.kind {
            // A closure over the scope where it is written, like a nested named function.
            ExprKind::Lambda(decl) => Ok(Value::Function(Rc::new(Function {
                decl: decl.clone(),
                closure: env.clone(),
                this: None,
                class: None,
            }))),
            ExprKind::This => lookup(env, THIS)
                .ok_or_else(|| KzaError::runtime("'бұл' тек әдіс ішінде қолданылады", expr.span)),
            ExprKind::Super => Err(KzaError::type_error(
                "'негіз' тек шақыру үшін: негіз(...) не негіз.әдіс(...)",
                expr.span,
            )),
            ExprKind::Dict(entries) => {
                let mut dict = Dict::default();
                for (key, value) in entries {
                    let key = self.eval(key, env)?;
                    let value = self.eval(value, env)?;
                    dict.insert(key, value);
                }
                Ok(Value::dict(dict))
            }
            ExprKind::List(items) => {
                let values = self.eval_all(items, env)?;
                Ok(Value::list(values))
            }
            ExprKind::Logical { op, left, right } => {
                let left = self.eval_bool_operand(left, env, *op)?;
                let result = match (op, left) {
                    (LogicalOp::And, false) => false,
                    (LogicalOp::Or, true) => true,
                    _ => self.eval_bool_operand(right, env, *op)?,
                };
                Ok(Value::Bool(result))
            }
            ExprKind::Range { start, end } => {
                let (start, end) = self.eval_range_bounds(start, end, env)?;
                if end.saturating_sub(start) > MAX_RANGE_LIST {
                    return Err(KzaError::runtime(RANGE_TOO_LARGE, expr.span));
                }
                Ok(Value::list((start..end).map(Value::Int).collect()))
            }
            ExprKind::Assign { target, op, value } => {
                self.assign(target, *op, value, env, expr.span)
            }
            ExprKind::Call { callee, args } => {
                // `негіз(...)`: the parent's constructor; `негіз.әдіс(...)`: the parent's
                // method, both for `бұл`.
                let args = self.eval_all(args, env)?;
                match &callee.kind {
                    ExprKind::Get { name, .. } => {
                        self.call_super(env, Some(name), args, callee.span)
                    }
                    _ => self.call_super(env, None, args, callee.span),
                }
            }
            ExprKind::Get { object, name } => {
                let object = self.eval(object, env)?;
                get_member(&object, name, expr.span)
            }
            ExprKind::Index { object, index } => {
                let object = self.eval(object, env)?;
                let index_value = self.eval(index, env)?;
                match &object {
                    Value::List(list) => {
                        let list = list.borrow();
                        let i = list_index(list.len(), &index_value, index.span)?;
                        Ok(list[i].clone())
                    }
                    Value::Str(s) => {
                        let len = s.chars().count();
                        let i = list_index(len, &index_value, index.span)?;
                        let c = s.chars().nth(i).expect("index checked");
                        Ok(Value::str(&c.to_string()))
                    }
                    Value::Dict(dict) => dict_get(&dict.borrow(), &index_value, index.span),
                    other => Err(KzaError::type_error(
                        format!("{} түрін индекстеуге болмайды", other.type_name()),
                        expr.span,
                    )),
                }
            }
            ExprKind::New { class, args } => {
                let class_value = match lookup(env, class) {
                    Some(Value::Class(c)) => c,
                    Some(_) => {
                        return Err(KzaError::type_error(
                            format!("'{class}' сынып емес"),
                            expr.span,
                        ))
                    }
                    None => {
                        return Err(KzaError::runtime(
                            format!("белгісіз сынып '{class}'"),
                            expr.span,
                        ))
                    }
                };
                let args = self.eval_all(args, env)?;
                self.instantiate(class_value, args, expr.span)
            }
            _ => unreachable!("handled in eval"),
        }
    }

    fn eval_all(&mut self, exprs: &[Expr], env: &Env) -> Result<Vec<Value>> {
        exprs.iter().map(|e| self.eval(e, env)).collect()
    }

    fn eval_condition(&mut self, cond: &Expr, env: &Env) -> Result<bool> {
        match self.eval(cond, env)? {
            Value::Bool(b) => Ok(b),
            other => Err(KzaError::type_error(
                format!(
                    "шарт логикалық болуы керек, бірақ {} берілді",
                    other.type_name()
                ),
                cond.span,
            )),
        }
    }

    fn eval_bool_operand(&mut self, expr: &Expr, env: &Env, op: LogicalOp) -> Result<bool> {
        match self.eval(expr, env)? {
            Value::Bool(b) => Ok(b),
            other => {
                let word = match op {
                    LogicalOp::And => "және",
                    LogicalOp::Or => "немесе",
                };
                Err(KzaError::type_error(
                    format!(
                        "'{word}' логикалық мәндерді күтеді, бірақ {} берілді",
                        other.type_name()
                    ),
                    expr.span,
                ))
            }
        }
    }

    fn eval_range_bounds(&mut self, start: &Expr, end: &Expr, env: &Env) -> Result<(i64, i64)> {
        let mut bound = |expr: &Expr| match self.eval(expr, env)? {
            Value::Int(i) => Ok(i),
            other => Err(KzaError::type_error(
                format!(
                    "аралық шекаралары бүтін болуы керек, бірақ {} берілді",
                    other.type_name()
                ),
                expr.span,
            )),
        };
        Ok((bound(start)?, bound(end)?))
    }

    fn assign(
        &mut self,
        target: &Expr,
        op: Option<BinaryOp>,
        value_expr: &Expr,
        env: &Env,
        span: Span,
    ) -> Result<Value> {
        match &target.kind {
            ExprKind::Ident(name) => {
                let scope = find_scope(env, name).ok_or_else(|| {
                    KzaError::runtime(format!("белгісіз айнымалы '{name}'"), target.span)
                })?;
                if !scope.borrow().vars[name].mutable {
                    return Err(KzaError::runtime(
                        format!("'{name}' — тұрақты, оны өзгертуге болмайды"),
                        target.span,
                    ));
                }
                let mut value = self.eval(value_expr, env)?;
                if let Some(op) = op {
                    let current = scope.borrow().vars[name].value.clone();
                    value = binary(op, current, value, span)?;
                }
                let ty = scope.borrow().vars[name].ty.clone();
                if let Some(ty) = ty {
                    value = check_type(value, &ty, value_expr.span, env, || {
                        format!("'{name}' айнымалысы")
                    })?;
                }
                scope
                    .borrow_mut()
                    .vars
                    .get_mut(name)
                    .expect("found above")
                    .value = value.clone();
                Ok(value)
            }
            ExprKind::Get { object, name } => {
                let object = self.eval(object, env)?;
                let Value::Instance(inst) = &object else {
                    return Err(KzaError::type_error(
                        format!("{} түрінің өрістері жоқ", object.type_name()),
                        target.span,
                    ));
                };
                let Some((field_ty, _)) = inst.class.field_type(name) else {
                    return Err(KzaError::runtime(
                        format!("'{}' сыныбында '{name}' өрісі жоқ", inst.class.decl.name),
                        target.span,
                    ));
                };
                let mut value = self.eval(value_expr, env)?;
                if let Some(op) = op {
                    let current = inst.fields.borrow()[name].clone();
                    value = binary(op, current, value, span)?;
                }
                let value = check_type(
                    value,
                    &field_ty,
                    value_expr.span,
                    &inst.class.closure,
                    || format!("'{name}' өрісі"),
                )?;
                inst.fields.borrow_mut().insert(name.clone(), value.clone());
                Ok(value)
            }
            ExprKind::Index { object, index } => {
                let object = self.eval(object, env)?;
                let index_value = self.eval(index, env)?;
                if let Value::Dict(dict) = &object {
                    let mut value = self.eval(value_expr, env)?;
                    if let Some(op) = op {
                        let current = dict_get(&dict.borrow(), &index_value, index.span)?;
                        value = binary(op, current, value, span)?;
                    }
                    dict.borrow_mut().insert(index_value, value.clone());
                    return Ok(value);
                }
                let Value::List(list) = &object else {
                    return Err(KzaError::type_error(
                        format!(
                            "{} түрінің элементтерін өзгертуге болмайды",
                            object.type_name()
                        ),
                        target.span,
                    ));
                };
                let mut value = self.eval(value_expr, env)?;
                let i = list_index(list.borrow().len(), &index_value, index.span)?;
                if let Some(op) = op {
                    let current = list.borrow()[i].clone();
                    value = binary(op, current, value, span)?;
                }
                list.borrow_mut()[i] = value.clone();
                Ok(value)
            }
            _ => Err(KzaError::syntax(
                "бұл өрнекке мән меншіктеуге болмайды",
                target.span,
            )),
        }
    }

    // ------------------------------------------------------------------ calls

    fn call_value(&mut self, callee: Value, args: Vec<Value>, span: Span) -> Result<Value> {
        match callee {
            Value::Function(func) => self.call_function(&func, args, span),
            Value::Builtin(builtin) => self.call_builtin(builtin, args, span),
            other => Err(not_callable(&other, span)),
        }
    }

    /// Runs a function. Its parts that are not needed while a call is going on are in
    /// separate functions (`bind_call`, `finish_call`), so that each call of a KZA
    /// function takes little of the native stack.
    fn call_function(&mut self, func: &Function, args: Vec<Value>, span: Span) -> Result<Value> {
        if args.len() != func.decl.params.len() || self.depth >= MAX_CALL_DEPTH {
            return Err(call_error(func, args.len(), span));
        }
        let env = self.bind_call(func, args, span)?;
        self.depth += 1;
        let flow = self.exec_block(&func.decl.body, &env);
        self.depth -= 1;
        finish_call(&func.decl, flow?, &env)
    }

    /// A new scope for a call, with `негіз`, `бұл` and the parameters.
    #[inline(never)]
    fn bind_call(&mut self, func: &Function, args: Vec<Value>, span: Span) -> Result<Env> {
        let decl = &func.decl;
        let env = new_env(Some(&func.closure));
        if let Some(parent) = func.class.as_ref().and_then(|c| c.parent.clone()) {
            env.borrow_mut().vars.insert(
                SUPER.to_string(),
                Binding {
                    value: Value::Class(parent),
                    mutable: false,
                    ty: None,
                },
            );
        }
        if let Some(this) = &func.this {
            env.borrow_mut().vars.insert(
                THIS.to_string(),
                Binding {
                    value: Value::Instance(this.clone()),
                    mutable: false,
                    ty: None,
                },
            );
        }
        for (param, arg) in decl.params.iter().zip(args) {
            let arg = check_type(arg, &param.ty, span, &env, || {
                format!("'{}' параметрі", param.name)
            })?;
            env.borrow_mut().vars.insert(
                param.name.clone(),
                Binding {
                    value: arg,
                    mutable: true,
                    ty: Some(param.ty.clone()),
                },
            );
        }

        Ok(env)
    }

    fn call_method(
        &mut self,
        object: Value,
        name: &str,
        args: Vec<Value>,
        span: Span,
    ) -> Result<Value> {
        match &object {
            Value::Instance(inst) => {
                if let Some((decl, owner)) = inst.class.find_method(name) {
                    let method = Function {
                        decl,
                        closure: owner.closure.clone(),
                        this: Some(inst.clone()),
                        class: Some(owner),
                    };
                    return self.call_function(&method, args, span);
                }
                // A field holding a function can be called like a method.
                let field = inst.fields.borrow().get(name).cloned();
                match field {
                    Some(value) => self.call_value(value, args, span),
                    None => Err(KzaError::runtime(
                        format!("'{}' сыныбында '{name}' әдісі жоқ", inst.class.decl.name),
                        span,
                    )),
                }
            }
            Value::List(list) => match name {
                "қосу" => {
                    expect_args(name, &args, 1, span)?;
                    list.borrow_mut().extend(args);
                    Ok(Value::Null)
                }
                "ұзындық" => {
                    expect_args(name, &args, 0, span)?;
                    Ok(Value::Int(list.borrow().len() as i64))
                }
                _ => list_method(list, name, &args, span),
            },
            Value::Str(s) => match name {
                "ұзындық" => {
                    expect_args(name, &args, 0, span)?;
                    Ok(Value::Int(s.chars().count() as i64))
                }
                _ => str_method(s, name, &args, span),
            },
            Value::Dict(dict) => dict_method(dict, name, &args, span),
            Value::Class(class) => match class.find_static(name) {
                Some((decl, owner)) => {
                    let method = Function {
                        decl,
                        closure: owner.closure.clone(),
                        this: None,
                        class: Some(owner),
                    };
                    self.call_function(&method, args, span)
                }
                None => Err(KzaError::runtime(
                    format!("'{}' сыныбында '{name}' ортақ әдісі жоқ", class.decl.name),
                    span,
                )),
            },
            other => Err(KzaError::type_error(
                format!("{} түрінде '{name}' әдісі жоқ", other.type_name()),
                span,
            )),
        }
    }

    fn instantiate(&mut self, class: Rc<Class>, args: Vec<Value>, span: Span) -> Result<Value> {
        let inst = Rc::new(Instance {
            class: class.clone(),
            fields: RefCell::new(HashMap::new()),
        });

        // Every field has its type's default value until its initializer runs (as in a
        // compiled program), so an initializer may read a field declared after it.
        for owner in class.chain() {
            for field in &owner.decl.fields {
                let value = Value::default_for(&field.ty);
                inst.fields.borrow_mut().insert(field.name.clone(), value);
            }
        }
        // Field initializers run with `бұл` bound, before the constructor: the root
        // ancestor's first, each in the scope its class is declared in.
        for owner in class.chain().into_iter().rev() {
            let field_env = new_env(Some(&owner.closure));
            field_env.borrow_mut().vars.insert(
                THIS.to_string(),
                Binding {
                    value: Value::Instance(inst.clone()),
                    mutable: false,
                    ty: None,
                },
            );
            for field in &owner.decl.fields {
                let value = match &field.default {
                    Some(expr) => {
                        let value = self.eval(expr, &field_env)?;
                        check_type(value, &field.ty, expr.span, &field_env, || {
                            format!("'{}' өрісі", field.name)
                        })?
                    }
                    None => Value::default_for(&field.ty),
                };
                inst.fields.borrow_mut().insert(field.name.clone(), value);
            }
        }

        match class.find_constructor() {
            Some((ctor, owner)) => {
                let ctor = Function {
                    decl: ctor,
                    closure: owner.closure.clone(),
                    this: Some(inst.clone()),
                    class: Some(owner),
                };
                self.call_function(&ctor, args, span)?;
            }
            None if !args.is_empty() => {
                return Err(KzaError::runtime(
                    format!(
                        "'{}' сыныбында конструктор жоқ, бірақ {} аргумент берілді",
                        class.decl.name,
                        args.len()
                    ),
                    span,
                ))
            }
            None => {}
        }
        Ok(Value::Instance(inst))
    }

    /// `негіз(...)` (`method` is `None`) or `негіз.method(...)` inside a method or
    /// constructor: the parent class's constructor or method, run for `бұл`.
    fn call_super(
        &mut self,
        env: &Env,
        method: Option<&str>,
        args: Vec<Value>,
        span: Span,
    ) -> Result<Value> {
        let Some(Value::Class(parent)) = lookup(env, SUPER) else {
            return Err(KzaError::type_error("бұл сыныпта ата сынып жоқ", span));
        };
        let Some(Value::Instance(this)) = lookup(env, THIS) else {
            return Err(KzaError::type_error(
                "'негіз' тек әдіс ішінде қолданылады",
                span,
            ));
        };
        let found = match method {
            None => parent.find_constructor(),
            Some(name) => parent.find_method(name),
        };
        let Some((decl, owner)) = found else {
            let what = method.unwrap_or("конструктор");
            return Err(KzaError::runtime(
                format!("'{}' сыныбында '{what}' жоқ", parent.decl.name),
                span,
            ));
        };
        let function = Function {
            decl,
            closure: owner.closure.clone(),
            this: Some(this),
            class: Some(owner),
        };
        self.call_function(&function, args, span)
    }

    fn call_builtin(&mut self, builtin: Builtin, args: Vec<Value>, span: Span) -> Result<Value> {
        let name = builtin.name();
        let io_error = |e: io::Error| KzaError::runtime(format!("енгізу/шығару қатесі: {e}"), span);
        match builtin {
            Builtin::Print => {
                let line: Vec<String> = args.iter().map(Value::to_string).collect();
                writeln!(self.out, "{}", line.join(" ")).map_err(io_error)?;
                Ok(Value::Null)
            }
            Builtin::Read => {
                if args.len() > 1 {
                    return Err(KzaError::runtime(
                        format!(
                            "'{name}' ең көбі 1 аргумент күтеді, бірақ {} берілді",
                            args.len()
                        ),
                        span,
                    ));
                }
                if let Some(prompt) = args.first() {
                    write!(self.out, "{prompt}").map_err(io_error)?;
                }
                self.out.flush().map_err(io_error)?;
                let mut line = String::new();
                match &mut self.input {
                    Some(input) => input.read_line(&mut line),
                    None => io::stdin().lock().read_line(&mut line),
                }
                .map_err(io_error)?;
                let trimmed = line.trim_end_matches(['\n', '\r']);
                Ok(Value::str(trimmed))
            }
            Builtin::Len => {
                expect_args(name, &args, 1, span)?;
                match &args[0] {
                    Value::Str(s) => Ok(Value::Int(s.chars().count() as i64)),
                    Value::List(list) => Ok(Value::Int(list.borrow().len() as i64)),
                    Value::Dict(dict) => Ok(Value::Int(dict.borrow().len() as i64)),
                    other => Err(KzaError::type_error(
                        format!("{} түрінің ұзындығы жоқ", other.type_name()),
                        span,
                    )),
                }
            }
            Builtin::ToStr => {
                expect_args(name, &args, 1, span)?;
                Ok(Value::str(&args[0].to_string()))
            }
            Builtin::ToInt => {
                expect_args(name, &args, 1, span)?;
                match &args[0] {
                    Value::Int(i) => Ok(Value::Int(*i)),
                    Value::Bool(b) => Ok(Value::Int(i64::from(*b))),
                    Value::Float(f) if f.is_finite() && f.abs() < 9.2e18 => {
                        Ok(Value::Int(f.trunc() as i64))
                    }
                    Value::Str(s) => s.trim().parse::<i64>().map(Value::Int).map_err(|_| {
                        KzaError::runtime(format!("\"{s}{TEXT_NOT_AN_INTEGER}"), span)
                    }),
                    other => Err(KzaError::type_error(
                        format!("{other:?}{NOT_AN_INTEGER}"),
                        span,
                    )),
                }
            }
            Builtin::ToFloat => {
                expect_args(name, &args, 1, span)?;
                match &args[0] {
                    Value::Int(i) => Ok(Value::Float(*i as f64)),
                    Value::Float(f) => Ok(Value::Float(*f)),
                    Value::Str(s) => {
                        s.trim().parse::<f64>().map(Value::Float).map_err(|_| {
                            KzaError::runtime(format!("\"{s}{TEXT_NOT_A_FLOAT}"), span)
                        })
                    }
                    other => Err(KzaError::type_error(
                        format!("{other:?} мәнін бөлшек санға түрлендіруге болмайды"),
                        span,
                    )),
                }
            }
            Builtin::TypeOf => {
                expect_args(name, &args, 1, span)?;
                Ok(Value::str(&args[0].type_name()))
            }
            _ => {
                let (least, most) = builtin.arity().unwrap_or((0, 0));
                expect_arg_range(name, &args, least, most, span)?;
                if builtin.is_ui() {
                    return self.call_ui(builtin, &args, span);
                }
                self.call_library(builtin, &args, span)
            }
        }
    }

    /// The standard library's functions (`stdlib.rs` has the rules they share with the C
    /// runtime). The checker has already checked the arguments' types.
    fn call_library(&mut self, builtin: Builtin, args: &[Value], span: Span) -> Result<Value> {
        let runtime = |message: String| KzaError::runtime(message, span);
        Ok(match builtin {
            Builtin::IsInt => Value::Bool(stdlib::is_int(str_arg(&args[0], span)?)),
            Builtin::IsFloat => Value::Bool(stdlib::is_float(str_arg(&args[0], span)?)),
            Builtin::Random => {
                let (a, b) = (int_arg(&args[0], span)?, int_arg(&args[1], span)?);
                if a > b {
                    return Err(runtime(format!(
                        "кездейсоқ({a}, {b}{}",
                        stdlib::RANDOM_EMPTY_RANGE
                    )));
                }
                Value::Int(self.rng.range(a, b))
            }
            Builtin::Time => Value::Int(stdlib::now_millis()),
            Builtin::Sleep => {
                let ms = int_arg(&args[0], span)?;
                self.out
                    .flush()
                    .map_err(|e| runtime(format!("енгізу/шығару қатесі: {e}")))?;
                stdlib::sleep_millis(ms);
                crate::media::sound::slept(ms);
                Value::Null
            }
            Builtin::Sqrt => Value::Float(float_arg(&args[0], span)?.sqrt()),
            Builtin::Pow => match (&args[0], &args[1]) {
                (Value::Int(a), Value::Int(b)) => {
                    Value::Int(stdlib::pow_int(*a, *b).map_err(|m| runtime(m.to_string()))?)
                }
                (a, b) => Value::Float(float_arg(a, span)?.powf(float_arg(b, span)?)),
            },
            Builtin::Abs => match &args[0] {
                Value::Int(a) => Value::Int(
                    a.checked_abs()
                        .ok_or_else(|| runtime(INTEGER_OVERFLOW.to_string()))?,
                ),
                other => Value::Float(float_arg(other, span)?.abs()),
            },
            Builtin::Min | Builtin::Max => match (&args[0], &args[1]) {
                (Value::Int(a), Value::Int(b)) => Value::Int(if builtin == Builtin::Min {
                    *a.min(b)
                } else {
                    *a.max(b)
                }),
                (a, b) => {
                    let (a, b) = (float_arg(a, span)?, float_arg(b, span)?);
                    Value::Float(if builtin == Builtin::Min {
                        stdlib::min_float(a, b)
                    } else {
                        stdlib::max_float(a, b)
                    })
                }
            },
            Builtin::Round => match &args[0] {
                Value::Int(i) => Value::Int(*i),
                other => {
                    let x = float_arg(other, span)?;
                    Value::Int(stdlib::round(x).ok_or_else(|| {
                        KzaError::type_error(format!("{:?}{NOT_AN_INTEGER}", Value::Float(x)), span)
                    })?)
                }
            },
            Builtin::ReadFile => {
                Value::str(&files::read_text(str_arg(&args[0], span)?).map_err(runtime)?)
            }
            Builtin::WriteFile | Builtin::AppendFile => {
                let path = str_arg(&args[0], span)?;
                let text = str_arg(&args[1], span)?;
                files::write_text(path, text, builtin == Builtin::AppendFile).map_err(runtime)?;
                Value::Null
            }
            Builtin::FileExists => Value::Bool(files::exists(str_arg(&args[0], span)?)),
            Builtin::DataDir => {
                Value::str(&files::data_dir(str_arg(&args[0], span)?).map_err(runtime)?)
            }
            Builtin::MakeDir => {
                files::create_dir(str_arg(&args[0], span)?).map_err(runtime)?;
                Value::Null
            }
            Builtin::ListDir => {
                let names = files::list(str_arg(&args[0], span)?).map_err(runtime)?;
                Value::list(names.iter().map(|n| Value::str(n)).collect())
            }
            Builtin::IsDir => Value::Bool(files::is_dir(str_arg(&args[0], span)?)),
            Builtin::RemoveFile => {
                files::remove(str_arg(&args[0], span)?).map_err(runtime)?;
                Value::Null
            }
            Builtin::RenameFile => {
                let to = str_arg(&args[1], span)?;
                files::rename(str_arg(&args[0], span)?, to).map_err(runtime)?;
                Value::Null
            }
            Builtin::FileSize => {
                Value::Int(files::size(str_arg(&args[0], span)?).map_err(runtime)?)
            }
            Builtin::JoinPath => Value::str(&files::join(
                str_arg(&args[0], span)?,
                str_arg(&args[1], span)?,
            )),
            Builtin::ProgramDir => Value::str(&files::program_dir()),
            Builtin::OpenDialog | Builtin::SaveDialog | Builtin::FolderDialog => {
                use crate::dialogs::{self, Dialog};
                let dialog = match builtin {
                    Builtin::OpenDialog => Dialog::open(str_arg(&args[0], span)?),
                    Builtin::SaveDialog => Dialog::Save(str_arg(&args[0], span)?.to_string()),
                    _ => Dialog::Folder,
                };
                Value::str(&dialogs::ask(dialog).map_err(runtime)?)
            }
            Builtin::JsonTokens => {
                let tokens = crate::json::tokens(str_arg(&args[0], span)?).map_err(runtime)?;
                Value::list(tokens.iter().map(|t| Value::str(t)).collect())
            }
            Builtin::UrlEncode => Value::str(&crate::net::encode(str_arg(&args[0], span)?)),
            Builtin::JsonQuote => Value::str(&crate::json::quote(str_arg(&args[0], span)?)),
            Builtin::System => Value::str(crate::ui::system_name()),
            Builtin::ClipboardRead => Value::str(&crate::clipboard::read().map_err(runtime)?),
            Builtin::Battery => Value::Int(crate::system::battery_level().map_err(runtime)?),
            Builtin::OnPower => Value::Bool(crate::system::on_power().map_err(runtime)?),
            Builtin::Online => Value::Bool(crate::system::online().map_err(runtime)?),
            Builtin::Cameras => Value::list(
                crate::media::names()
                    .iter()
                    .map(|n| Value::str(n))
                    .collect(),
            ),
            Builtin::CameraOn => {
                let number = args.first().map_or(Ok(0), |v| int_arg(v, span))?;
                Value::str(&crate::media::open(number).map_err(runtime)?)
            }
            Builtin::CameraOff => {
                crate::media::close(str_arg(&args[0], span)?).map_err(runtime)?;
                Value::Null
            }
            Builtin::Record => {
                crate::media::sound::record(str_arg(&args[0], span)?).map_err(runtime)?;
                Value::Null
            }
            Builtin::StopRecording => {
                crate::media::sound::stop().map_err(runtime)?;
                Value::Null
            }
            Builtin::IsRecording => Value::Bool(crate::media::sound::recording()),
            Builtin::SoundLevel => Value::Int(crate::media::sound::level()),
            Builtin::PlaySound => {
                crate::media::sound::play(str_arg(&args[0], span)?).map_err(runtime)?;
                Value::Null
            }
            Builtin::StopSound => {
                crate::media::sound::stop_playing();
                Value::Null
            }
            Builtin::RecordVideo => {
                let (camera, path) = (str_arg(&args[0], span)?, str_arg(&args[1], span)?);
                crate::media::sound::record_video(camera, path).map_err(runtime)?;
                Value::Null
            }
            Builtin::CameraSnapshot => {
                let (camera, path) = (str_arg(&args[0], span)?, str_arg(&args[1], span)?);
                crate::media::snapshot(camera, path).map_err(runtime)?;
                Value::Null
            }
            Builtin::OsVersion => Value::str(&crate::system::os_version().map_err(runtime)?),
            Builtin::Language => Value::str(&crate::system::language().map_err(runtime)?),
            Builtin::ComputerName => Value::str(&crate::system::computer_name().map_err(runtime)?),
            Builtin::UserName => Value::str(&crate::system::user_name().map_err(runtime)?),
            Builtin::ScreenWidth => Value::Int(crate::system::screen_width().map_err(runtime)?),
            Builtin::ScreenHeight => Value::Int(crate::system::screen_height().map_err(runtime)?),
            Builtin::Cpus => Value::Int(crate::system::cpus().map_err(runtime)?),
            Builtin::Memory => Value::Int(crate::system::memory().map_err(runtime)?),
            Builtin::FreeSpace => {
                Value::Int(crate::system::free_space(str_arg(&args[0], span)?).map_err(runtime)?)
            }
            Builtin::Args => Value::list(
                crate::system::args()
                    .iter()
                    .map(|a| Value::str(a))
                    .collect(),
            ),
            Builtin::Env => Value::str(&crate::system::env(str_arg(&args[0], span)?)),
            Builtin::Open => {
                crate::system::open(str_arg(&args[0], span)?).map_err(runtime)?;
                Value::Null
            }
            Builtin::ClipboardWrite => {
                crate::clipboard::write(str_arg(&args[0], span)?).map_err(runtime)?;
                Value::Null
            }
            Builtin::NetRequest | Builtin::NetStart => {
                let headers = match &args[2] {
                    Value::Dict(d) => d
                        .borrow()
                        .iter()
                        .map(|(k, v)| (k.to_string(), v.to_string()))
                        .collect::<Vec<_>>(),
                    other => {
                        return Err(KzaError::type_error(
                            format!("сөздік күтілді, бірақ {} берілді", other.type_name()),
                            span,
                        ))
                    }
                };
                let timeout_ms = match args.get(4) {
                    Some(v) => int_arg(v, span)?,
                    None => crate::net::DEFAULT_TIMEOUT_MS,
                };
                let request = crate::net::Request {
                    method: str_arg(&args[0], span)?,
                    url: str_arg(&args[1], span)?,
                    headers: &headers,
                    body: str_arg(&args[3], span)?,
                    timeout_ms,
                };
                if builtin == Builtin::NetStart {
                    Value::Int(crate::net::start(&request).map_err(runtime)?)
                } else {
                    answer(crate::net::perform(&request).map_err(runtime)?)
                }
            }
            Builtin::NetDone => {
                Value::Bool(crate::net::is_done(int_arg(&args[0], span)?).map_err(runtime)?)
            }
            Builtin::NetResult => {
                answer(crate::net::result(int_arg(&args[0], span)?).map_err(runtime)?)
            }
            _ => unreachable!("handled in call_builtin or call_ui"),
        })
    }

    /// Drawing and windows (`ui::session` has the rules it shares with `runtime/kza_ui.c`).
    fn call_ui(&mut self, builtin: Builtin, args: &[Value], span: Span) -> Result<Value> {
        use crate::ui::{font, session};
        let err = |message: String| KzaError::runtime(message, span);
        let f = |i: usize| float_arg(&args[i], span);
        let s = |i: usize| str_arg(&args[i], span);
        let b = |i: usize| match args.get(i) {
            None => Ok(false),
            Some(Value::Bool(b)) => Ok(*b),
            Some(other) => Err(KzaError::type_error(
                format!("логикалық күтілді, бірақ {} берілді", other.type_name()),
                span,
            )),
        };
        // These need no window.
        match builtin {
            Builtin::UiImageWidth | Builtin::UiImageHeight => {
                let image = crate::ui::image::load(s(0)?).map_err(err)?;
                let side = if builtin == Builtin::UiImageWidth {
                    image.width
                } else {
                    image.height
                };
                return Ok(Value::Int(side as i64));
            }
            Builtin::UiTextWidth => {
                return Ok(Value::Float(font::text_width(s(0)?, f(1)?, b(2)?)));
            }
            Builtin::UiColor => {
                let alpha = args.get(3).map(|v| int_arg(v, span)).transpose()?;
                let (r, g, bl) = (
                    int_arg(&args[0], span)?,
                    int_arg(&args[1], span)?,
                    int_arg(&args[2], span)?,
                );
                return Ok(Value::str(&session::color_text(r, g, bl, alpha)));
            }
            Builtin::UiOpen => {
                if self.ui.is_some() {
                    return Err(err(session::WINDOW_TWICE.into()));
                }
                let window =
                    session::Session::open(f(0)?, f(1)?, s(2)?, self.ui_frameless).map_err(err)?;
                self.ui = Some(Box::new(window));
                return Ok(Value::Null);
            }
            Builtin::UiNewWindow => {
                let owner = args
                    .get(3)
                    .map(|v| int_arg(v, span))
                    .transpose()?
                    .unwrap_or(0);
                let (width, height, title) = (f(0)?, f(1)?, s(2)?);
                if let Some(ui) = &mut self.ui {
                    return Ok(Value::Int(
                        ui.open_another(width, height, title, owner).map_err(err)?,
                    ));
                }
                // The first window is window 1, as with терезе(...).
                if owner != 0 {
                    return Err(err(format!("{owner}{}", session::NO_SUCH_WINDOW)));
                }
                let window =
                    session::Session::open(width, height, title, self.ui_frameless).map_err(err)?;
                self.ui = Some(Box::new(window));
                return Ok(Value::Int(1));
            }
            Builtin::UiCurrent => {
                return Ok(Value::Int(self.ui.as_ref().map_or(0, |ui| ui.current())));
            }
            Builtin::UiFocused => {
                return Ok(Value::Int(self.ui.as_ref().map_or(0, |ui| ui.focused())));
            }
            Builtin::UiIsOpen => {
                let n = args
                    .first()
                    .map(|v| int_arg(v, span))
                    .transpose()?
                    .unwrap_or(0);
                return Ok(Value::Bool(
                    self.ui.as_ref().is_some_and(|ui| ui.is_open_number(n)),
                ));
            }
            Builtin::UiFrameless => {
                if self.ui.is_some() {
                    return Err(err(session::FRAMELESS_LATE.into()));
                }
                self.ui_frameless = true;
                return Ok(Value::Null);
            }
            Builtin::UiClose => {
                let n = args
                    .first()
                    .map(|v| int_arg(v, span))
                    .transpose()?
                    .unwrap_or(0);
                match &mut self.ui {
                    Some(ui) => ui.close_number(n).map_err(err)?,
                    None if n != 0 => return Err(err(format!("{n}{}", session::NO_SUCH_WINDOW))),
                    None => {}
                }
                return Ok(Value::Null);
            }
            _ => {}
        }
        let Some(ui) = self.ui.as_deref_mut() else {
            return Err(err(session::NO_WINDOW.into()));
        };
        let color = |i: usize| -> Result<u32> { session::color(s(i)?).map_err(err) };
        let key = |i: usize| -> Result<u32> { session::key_named(s(i)?).map_err(err) };
        let input = ui.input();
        Ok(match builtin {
            Builtin::UiFrame | Builtin::UiWait => {
                let wait = match (builtin, args.first()) {
                    (Builtin::UiFrame, _) => session::Wait::Frame,
                    (_, None) => session::Wait::Input,
                    (_, Some(ms)) => {
                        let ms = int_arg(ms, span)?;
                        if ms < 0 {
                            return Err(err(session::BAD_WAIT.into()));
                        }
                        session::Wait::Upto(ms as u64)
                    }
                };
                self.out
                    .flush()
                    .map_err(|e| err(format!("енгізу/шығару қатесі: {e}")))?;
                ui.frame(wait);
                Value::Null
            }
            Builtin::UiWidth => Value::Int(ui.size().0),
            Builtin::UiHeight => Value::Int(ui.size().1),
            Builtin::UiClear => {
                let c = color(0)?;
                ui.canvas().clear(c);
                Value::Null
            }
            Builtin::UiRect => {
                let c = color(4)?;
                let r = args.get(5).map_or(Ok(0.0), |v| float_arg(v, span))?;
                ui.canvas().rect(f(0)?, f(1)?, f(2)?, f(3)?, r, c);
                Value::Null
            }
            Builtin::UiOutline => {
                let c = color(5)?;
                let r = args.get(6).map_or(Ok(0.0), |v| float_arg(v, span))?;
                ui.canvas().frame(f(0)?, f(1)?, f(2)?, f(3)?, f(4)?, r, c);
                Value::Null
            }
            Builtin::UiCircle => {
                let c = color(3)?;
                ui.canvas().circle(f(0)?, f(1)?, f(2)?, c);
                Value::Null
            }
            Builtin::UiLine => {
                let c = color(5)?;
                ui.canvas().line(f(0)?, f(1)?, f(2)?, f(3)?, f(4)?, c);
                Value::Null
            }
            Builtin::UiText => {
                let c = color(4)?;
                let bold = b(5)?;
                ui.canvas().text(s(0)?, f(1)?, f(2)?, f(3)?, c, bold);
                Value::Null
            }
            Builtin::UiClip => {
                ui.canvas().clip(f(0)?, f(1)?, f(2)?, f(3)?);
                Value::Null
            }
            Builtin::UiSelect => {
                ui.select(int_arg(&args[0], span)?).map_err(err)?;
                Value::Null
            }
            Builtin::UiTitle => {
                ui.act(session::Action::Title(s(0)?.to_string()));
                Value::Null
            }
            Builtin::UiMinimize => {
                ui.act(session::Action::Minimize);
                Value::Null
            }
            Builtin::UiMaximize => {
                ui.act(session::Action::Maximize);
                Value::Null
            }
            Builtin::UiDrag => {
                ui.act(session::Action::Drag);
                Value::Null
            }
            Builtin::UiDark => {
                ui.act(session::Action::Dark(b(0)?));
                Value::Null
            }
            Builtin::UiSavePicture => {
                let path = s(0)?;
                let canvas = ui.canvas();
                let png = crate::ui::image::encode_png(canvas.width, canvas.height, &canvas.pixels);
                crate::files::write_bytes(path, &png).map_err(err)?;
                Value::Null
            }
            Builtin::UiUnclip => {
                ui.canvas().unclip();
                Value::Null
            }
            Builtin::UiImage => {
                let image = crate::ui::image::load(s(0)?).map_err(err)?;
                if image.width == 0 || image.height == 0 {
                    return Ok(Value::Null); // a camera before its first frame
                }
                let opt = |i: usize| args.get(i).map_or(Ok(-1.0), |v| float_arg(v, span));
                let (w, h) = crate::ui::image::size_of(&image, opt(3)?, opt(4)?);
                ui.canvas().image(&image, f(1)?, f(2)?, w, h);
                Value::Null
            }
            Builtin::UiMouseX => Value::Float(input.mouse_x),
            Builtin::UiMouseY => Value::Float(input.mouse_y),
            Builtin::UiMouseDown => Value::Bool(input.mouse_down),
            Builtin::UiMousePressed => Value::Bool(input.mouse_pressed),
            Builtin::UiMouseReleased => Value::Bool(input.mouse_released),
            Builtin::UiRightPressed => Value::Bool(input.right_pressed),
            Builtin::UiScroll => Value::Float(input.scroll),
            Builtin::UiKeyDown => Value::Bool(input.keys_down.contains(&key(0)?)),
            Builtin::UiKeyPressed => Value::Bool(input.keys_pressed.contains(&key(0)?)),
            Builtin::UiTypedText => Value::str(&input.text),
            _ => unreachable!("handled above"),
        })
    }
}

// ------------------------------------------------------------ library methods

fn dict_get(dict: &Dict, key: &Value, span: Span) -> Result<Value> {
    dict.get(key)
        .cloned()
        .ok_or_else(|| KzaError::runtime(format!("{key:?}{}", stdlib::DICT_NO_KEY), span))
}

fn dict_method(dict: &Rc<RefCell<Dict>>, name: &str, args: &[Value], span: Span) -> Result<Value> {
    let count = |n: usize| expect_args(name, args, n, span);
    Ok(match name {
        "ұзындық" => {
            count(0)?;
            Value::Int(dict.borrow().len() as i64)
        }
        "бар_ма" => {
            count(1)?;
            Value::Bool(dict.borrow().get(&args[0]).is_some())
        }
        "жой" => {
            count(1)?;
            let removed = dict.borrow_mut().remove(&args[0]);
            removed.ok_or_else(|| {
                KzaError::runtime(format!("{:?}{}", args[0], stdlib::DICT_NO_KEY), span)
            })?
        }
        "кілттер" => {
            count(0)?;
            Value::list(dict.borrow().iter().map(|(k, _)| k.clone()).collect())
        }
        "мәндер" => {
            count(0)?;
            Value::list(dict.borrow().iter().map(|(_, v)| v.clone()).collect())
        }
        "алу" => {
            count(2)?;
            let found = dict.borrow().get(&args[0]).cloned();
            found.unwrap_or_else(|| args[1].clone())
        }
        _ => {
            return Err(KzaError::runtime(
                format!("сөздікте '{name}' әдісі жоқ"),
                span,
            ))
        }
    })
}

/// The dictionary a request gives back: `мәртебе`, `тақырыптар`, `дене`.
fn answer(response: crate::net::Response) -> Value {
    let mut dict = Dict::default();
    let values = [response.status.to_string(), response.headers, response.body];
    for (key, value) in crate::net::KEYS.iter().zip(values) {
        dict.insert(Value::str(key), Value::str(&value));
    }
    Value::dict(dict)
}

fn str_arg(value: &Value, span: Span) -> Result<&str> {
    match value {
        Value::Str(s) => Ok(s),
        other => Err(KzaError::type_error(
            format!("мәтін күтілді, бірақ {} берілді", other.type_name()),
            span,
        )),
    }
}

fn int_arg(value: &Value, span: Span) -> Result<i64> {
    match value {
        Value::Int(i) => Ok(*i),
        other => Err(KzaError::type_error(
            format!("бүтін күтілді, бірақ {} берілді", other.type_name()),
            span,
        )),
    }
}

fn float_arg(value: &Value, span: Span) -> Result<f64> {
    value.as_f64().ok_or_else(|| {
        KzaError::type_error(
            format!("сан күтілді, бірақ {} берілді", value.type_name()),
            span,
        )
    })
}

fn str_list(items: Vec<String>) -> Value {
    Value::list(items.iter().map(|s| Value::str(s)).collect())
}

fn str_method(s: &str, name: &str, args: &[Value], span: Span) -> Result<Value> {
    let count = |n: usize| expect_args(name, args, n, span);
    Ok(match name {
        "бөл" if args.is_empty() => str_list(stdlib::split_whitespace(s)),
        "бөл" => {
            count(1)?;
            str_list(stdlib::split(s, str_arg(&args[0], span)?))
        }
        "ауыстыр" => {
            count(2)?;
            let (old, new) = (str_arg(&args[0], span)?, str_arg(&args[1], span)?);
            Value::str(&stdlib::replace(s, old, new))
        }
        "бар_ма" => {
            count(1)?;
            Value::Bool(s.contains(str_arg(&args[0], span)?))
        }
        "басталады" => {
            count(1)?;
            Value::Bool(s.starts_with(str_arg(&args[0], span)?))
        }
        "аяқталады" => {
            count(1)?;
            Value::Bool(s.ends_with(str_arg(&args[0], span)?))
        }
        "бас_әріп" => {
            count(0)?;
            Value::str(&stdlib::upper(s))
        }
        "кіші_әріп" => {
            count(0)?;
            Value::str(&stdlib::lower(s))
        }
        "кесінді" => {
            count(2)?;
            let (a, b) = (int_arg(&args[0], span)?, int_arg(&args[1], span)?);
            Value::str(&stdlib::slice(s, a, b).map_err(|m| KzaError::runtime(m, span))?)
        }
        "тазала" => {
            count(0)?;
            Value::str(s.trim())
        }
        "орны" => {
            count(1)?;
            Value::Int(stdlib::find(s, str_arg(&args[0], span)?))
        }
        _ => {
            return Err(KzaError::runtime(
                format!("мәтінде '{name}' әдісі жоқ"),
                span,
            ))
        }
    })
}

/// The order `сұрыпта` puts numbers and strings in: integers and strings as usual, floats
/// by [`float_order`].
fn sort_order(a: &Value, b: &Value) -> std::cmp::Ordering {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x.cmp(y),
        (Value::Float(x), Value::Float(y)) => float_order(*x, *y),
        (Value::Str(x), Value::Str(y)) => x.cmp(y),
        _ => std::cmp::Ordering::Equal,
    }
}

/// Floats by IEEE 754 total order (`-0.0` before `0.0`), except that every NaN is one value,
/// after all numbers. The sign of a NaN is not the program's: `0.0 / 0` is negative on x86
/// and positive on ARM or when the C compiler works it out, so it must not move the NaN.
fn float_order(x: f64, y: f64) -> std::cmp::Ordering {
    match (x.is_nan(), y.is_nan()) {
        (true, true) => std::cmp::Ordering::Equal,
        (true, false) => std::cmp::Ordering::Greater,
        (false, true) => std::cmp::Ordering::Less,
        (false, false) => x.total_cmp(&y),
    }
}

fn list_method(
    list: &Rc<RefCell<Vec<Value>>>,
    name: &str,
    args: &[Value],
    span: Span,
) -> Result<Value> {
    let count = |n: usize| expect_args(name, args, n, span);
    let len = list.borrow().len();
    let index_error = |i: i64| KzaError::runtime(format!("{i}{INDEX_OUT_OF_RANGE}{len})"), span);
    Ok(match name {
        "жой" => {
            count(1)?;
            let i = int_arg(&args[0], span)?;
            let index = usize::try_from(i)
                .ok()
                .filter(|&i| i < len)
                .ok_or_else(|| index_error(i))?;
            list.borrow_mut().remove(index)
        }
        "кірістір" => {
            count(2)?;
            let i = int_arg(&args[0], span)?;
            let index = usize::try_from(i)
                .ok()
                .filter(|&i| i <= len)
                .ok_or_else(|| index_error(i))?;
            list.borrow_mut().insert(index, args[1].clone());
            Value::Null
        }
        "сұрыпта" => {
            count(0)?;
            list.borrow_mut().sort_by(sort_order);
            Value::Null
        }
        "кері" => {
            count(0)?;
            list.borrow_mut().reverse();
            Value::Null
        }
        "кесінді" => {
            count(2)?;
            let (a, b) = (int_arg(&args[0], span)?, int_arg(&args[1], span)?);
            let (a, b) = stdlib::check_range(a, b, len).map_err(|m| KzaError::runtime(m, span))?;
            Value::list(list.borrow()[a..b].to_vec())
        }
        "бар_ма" => {
            count(1)?;
            Value::Bool(list.borrow().iter().any(|v| v == &args[0]))
        }
        "орны" => {
            count(1)?;
            let position = list.borrow().iter().position(|v| v == &args[0]);
            Value::Int(position.map_or(-1, |i| i as i64))
        }
        "біріктір" => {
            count(1)?;
            let separator = str_arg(&args[0], span)?;
            let items = list.borrow();
            let mut parts = Vec::with_capacity(items.len());
            for item in items.iter() {
                parts.push(str_arg(item, span)?.to_string());
            }
            Value::str(&parts.join(separator))
        }
        _ => {
            return Err(KzaError::runtime(
                format!("тізімде '{name}' әдісі жоқ"),
                span,
            ))
        }
    })
}

// ------------------------------------------------------------------ helpers

fn declare(
    env: &Env,
    name: &str,
    value: Value,
    mutable: bool,
    ty: Option<Type>,
    span: Span,
) -> Result<()> {
    let mut scope = env.borrow_mut();
    if scope.vars.contains_key(name) {
        return Err(KzaError::runtime(
            format!("'{name}' осы аймақта бұрыннан жарияланған"),
            span,
        ));
    }
    scope
        .vars
        .insert(name.to_string(), Binding { value, mutable, ty });
    Ok(())
}

fn make_class(decl: &Rc<ClassDecl>, env: &Env, parent: Option<Rc<Class>>) -> Class {
    Class {
        parent,
        decl: decl.clone(),
        methods: decl
            .methods
            .iter()
            .map(|m| (m.name.clone(), m.clone()))
            .collect(),
        field_types: decl
            .fields
            .iter()
            .map(|f| (f.name.clone(), f.ty.clone()))
            .collect(),
        closure: env.clone(),
    }
}

/// Checks `value` against `ty`, applying allowed conversions. `what` names the target in the error.
fn check_type(
    value: Value,
    ty: &Type,
    span: Span,
    env: &Env,
    what: impl FnOnce() -> String,
) -> Result<Value> {
    if let Type::Class(name) = ty {
        if !matches!(lookup(env, name), Some(Value::Class(_))) {
            return Err(KzaError::type_error(format!("белгісіз түр '{name}'"), span));
        }
    }
    value.coerce(ty).map_err(|value| {
        KzaError::type_error(
            format!(
                "{}: {ty} күтілді, бірақ {} берілді",
                what(),
                value.type_name()
            ),
            span,
        )
    })
}

fn get_member(object: &Value, name: &str, span: Span) -> Result<Value> {
    if let Value::Class(class) = object {
        if let Some((decl, owner)) = class.find_static(name) {
            return Ok(Value::Function(Rc::new(Function {
                decl,
                closure: owner.closure.clone(),
                this: None,
                class: Some(owner),
            })));
        }
    }
    let Value::Instance(inst) = object else {
        return Err(KzaError::type_error(
            format!("{} түрінде '{name}' мүшесі жоқ", object.type_name()),
            span,
        ));
    };
    let field = inst.fields.borrow().get(name).cloned();
    if let Some(value) = field {
        return Ok(value);
    }
    if let Some((decl, owner)) = inst.class.find_method(name) {
        return Ok(Value::Function(Rc::new(Function {
            decl,
            closure: owner.closure.clone(),
            this: Some(inst.clone()),
            class: Some(owner),
        })));
    }
    Err(KzaError::runtime(
        format!("'{}' сыныбында '{name}' мүшесі жоқ", inst.class.decl.name),
        span,
    ))
}

/// `least..=most` arguments; with the checker's words.
fn expect_arg_range(
    name: &str,
    args: &[Value],
    least: usize,
    most: usize,
    span: Span,
) -> Result<()> {
    if least == most {
        return expect_args(name, args, least, span);
    }
    if (least..=most).contains(&args.len()) {
        return Ok(());
    }
    Err(KzaError::runtime(
        crate::checker::arg_range_message(name, least, most, args.len()),
        span,
    ))
}

fn expect_args(name: &str, args: &[Value], expected: usize, span: Span) -> Result<()> {
    if args.len() == expected {
        Ok(())
    } else {
        Err(KzaError::runtime(
            format!(
                "'{name}' {expected} аргумент күтеді, бірақ {} берілді",
                args.len()
            ),
            span,
        ))
    }
}

fn list_index(len: usize, index: &Value, span: Span) -> Result<usize> {
    let Value::Int(i) = index else {
        return Err(KzaError::type_error(
            format!(
                "индекс бүтін болуы керек, бірақ {} берілді",
                index.type_name()
            ),
            span,
        ));
    };
    usize::try_from(*i)
        .ok()
        .filter(|&i| i < len)
        .ok_or_else(|| KzaError::runtime(format!("{i}{INDEX_OUT_OF_RANGE}{len})"), span))
}

fn unary(op: UnaryOp, value: Value, span: Span) -> Result<Value> {
    match (op, value) {
        (UnaryOp::Neg, Value::Int(i)) => i
            .checked_neg()
            .map(Value::Int)
            .ok_or_else(|| KzaError::runtime(INTEGER_OVERFLOW, span)),
        (UnaryOp::Neg, Value::Float(f)) => Ok(Value::Float(-f)),
        (UnaryOp::Not, Value::Bool(b)) => Ok(Value::Bool(!b)),
        (UnaryOp::Neg, other) => Err(KzaError::type_error(
            format!("'-' амалын {} түріне қолдануға болмайды", other.type_name()),
            span,
        )),
        (UnaryOp::Not, other) => Err(KzaError::type_error(
            format!(
                "'емес' логикалық мәнді күтеді, бірақ {} берілді",
                other.type_name()
            ),
            span,
        )),
    }
}

fn binary(op: BinaryOp, left: Value, right: Value, span: Span) -> Result<Value> {
    use BinaryOp::*;
    let mismatch = |left: &Value, right: &Value| {
        KzaError::type_error(
            format!(
                "'{}' амалын {} және {} түрлеріне қолдануға болмайды",
                op.symbol(),
                left.type_name(),
                right.type_name()
            ),
            span,
        )
    };
    let overflow = || KzaError::runtime(INTEGER_OVERFLOW, span);

    match op {
        Eq => Ok(Value::Bool(left == right)),
        NotEq => Ok(Value::Bool(left != right)),
        Lt | LtEq | Gt | GtEq => {
            let ordering = match (&left, &right) {
                (Value::Str(a), Value::Str(b)) => Some(a.cmp(b)),
                (a, b) if a.is_numeric() && b.is_numeric() => match (a, b) {
                    (Value::Int(x), Value::Int(y)) => Some(x.cmp(y)),
                    _ => a.as_f64().partial_cmp(&b.as_f64()),
                },
                _ => return Err(mismatch(&left, &right)),
            };
            let result = match ordering {
                None => false, // NaN
                Some(o) => match op {
                    Lt => o.is_lt(),
                    LtEq => o.is_le(),
                    Gt => o.is_gt(),
                    _ => o.is_ge(),
                },
            };
            Ok(Value::Bool(result))
        }
        Add => match (&left, &right) {
            (Value::Int(a), Value::Int(b)) => {
                a.checked_add(*b).map(Value::Int).ok_or_else(overflow)
            }
            (Value::Str(_), _) | (_, Value::Str(_)) => Ok(Value::str(&format!("{left}{right}"))),
            (Value::List(a), Value::List(b)) => {
                let mut items = a.borrow().clone();
                items.extend(b.borrow().iter().cloned());
                Ok(Value::list(items))
            }
            (a, b) if a.is_numeric() && b.is_numeric() => {
                Ok(Value::Float(a.as_f64().unwrap() + b.as_f64().unwrap()))
            }
            _ => Err(mismatch(&left, &right)),
        },
        Sub | Mul | Div | Rem => match (&left, &right) {
            (Value::Int(a), Value::Int(b)) => {
                if matches!(op, Div | Rem) && *b == 0 {
                    return Err(KzaError::runtime(DIVISION_BY_ZERO, span));
                }
                let result = match op {
                    Sub => a.checked_sub(*b),
                    Mul => a.checked_mul(*b),
                    Div => a.checked_div(*b),
                    _ => a.checked_rem(*b),
                };
                result.map(Value::Int).ok_or_else(overflow)
            }
            (a, b) if a.is_numeric() && b.is_numeric() => {
                let (x, y) = (a.as_f64().unwrap(), b.as_f64().unwrap());
                Ok(Value::Float(match op {
                    Sub => x - y,
                    Mul => x * y,
                    Div => x / y,
                    _ => x % y,
                }))
            }
            _ => Err(mismatch(&left, &right)),
        },
    }
}

/// The result of a call: the returned value, checked against the return type.
#[inline(never)]
fn finish_call(decl: &FnDecl, flow: Flow, env: &Env) -> Result<Value> {
    let returned = match flow {
        Flow::Return(value, ret_span) => Some((value, ret_span)),
        _ => None,
    };
    match (&decl.ret, returned) {
        (None | Some(Type::Void), None) => Ok(Value::Null),
        (None | Some(Type::Void), Some((Value::Null, _))) => Ok(Value::Null),
        (None | Some(Type::Void), Some((value, ret_span))) => Err(KzaError::type_error(
            format!(
                "'{}' мән қайтармауы керек (қайтару түрі көрсетілмеген), бірақ {} қайтарылды",
                decl.name,
                value.type_name()
            ),
            ret_span,
        )),
        (Some(ty), Some((value, ret_span))) => check_type(value, ty, ret_span, env, || {
            format!("'{}' қайтаратын мән", decl.name)
        }),
        (Some(ty), None) => Err(KzaError::type_error(
            format!("'{}' {ty} түрінде мән қайтаруы керек", decl.name),
            decl.span,
        )),
    }
}

/// Why a function cannot be called with these arguments now.
#[cold]
#[inline(never)]
fn call_error(func: &Function, count: usize, span: Span) -> KzaError {
    let decl = &func.decl;
    if count != decl.params.len() {
        return KzaError::runtime(
            format!(
                "'{}' {} аргумент күтеді, бірақ {} берілді",
                decl.name,
                decl.params.len(),
                count
            ),
            span,
        );
    }
    KzaError::runtime(call_depth_message(), span)
}

#[cold]
#[inline(never)]
fn not_callable(callee: &Value, span: Span) -> KzaError {
    match callee {
        Value::Class(class) => KzaError::runtime(
            format!(
                "нысан жасау үшін 'жаңа' сөзін қолданыңыз: жаңа {}(...)",
                class.decl.name
            ),
            span,
        ),
        other => KzaError::type_error(
            format!("{} түрін шақыруға болмайды", other.type_name()),
            span,
        ),
    }
}
