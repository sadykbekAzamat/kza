//! Modules (KZA 0.9): `жүкте "есеп.kza" ретінде есеп;` loads a file as a module. Its
//! top-level names are reached through the module's name — `есеп.қос(2, 3)`,
//! `жаңа есеп.Санауыш()`, the type `есеп.Санауыш` — instead of joining the program's own
//! (see `docs/SPEC.md`, «Programs of several files»).
//!
//! How: every top-level name a module declares is renamed, in the whole module, to
//! `<module>.<name>` — a name no program can write, as `.` is not part of an identifier —
//! wherever no local name hides it, by the rules the checker and the interpreter follow (a
//! nested function is seen in its whole block, a variable from its declaration on, parameters
//! and the names of `үшін` and `ұста` in their own block; classes are never hidden). A file
//! that uses the module has its `есеп.қос` turned into that same name ([`resolve_aliases`]).
//! So the checker, the interpreter and the C generator see one program with distinct names,
//! and need nothing new. A module sees only its own names and the built-in functions: any
//! other name in it is an error ([`make_module`]).

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::ast::{ClassDecl, Expr, ExprKind, FnDecl, Stmt, StmtKind, Type};
use crate::error::{ErrorKind, KzaError};
use crate::suggest::did_you_mean;
use crate::token::Span;

/// A module: the name it was first loaded as (its names are `<name>.<name>`), its
/// top-level names and those of them that are `жеке`.
#[derive(Debug)]
pub struct ModuleInfo {
    pub name: String,
    pub names: Vec<String>,
    pub private: HashSet<String>,
}

/// The names a file declares at its top level, in order: functions, classes and
/// interfaces, variables and constants.
pub fn top_level_names<'a>(program: impl IntoIterator<Item = &'a Stmt>) -> Vec<String> {
    program
        .into_iter()
        .filter_map(|stmt| match &stmt.kind {
            StmtKind::Var { name, .. } => Some(name.clone()),
            StmtKind::Function(f) => Some(f.name.clone()),
            StmtKind::Class(c) => Some(c.name.clone()),
            _ => None,
        })
        .collect()
}

/// A module's name for one of its own: `есеп.қос`.
pub fn qualified(module: &str, name: &str) -> String {
    format!("{module}.{name}")
}

/// Renames, in `program`, the uses of `names` (old name → new) where no local name hides
/// them, and their declarations at the top level.
pub fn rename<'a>(
    program: impl IntoIterator<Item = &'a mut Stmt>,
    names: &HashMap<String, String>,
) {
    Renamer::new(names, None, false).top(program);
}

/// Makes a module of a file's statements (those of its namespace: not those of the modules
/// it loads, renamed already): renames its names to `<name>.<…>`; any other name in it that
/// is not a built-in function is an error.
pub fn make_module(
    stmts: Vec<&mut Stmt>,
    name: &str,
    private: &[String],
) -> (Rc<ModuleInfo>, Vec<KzaError>) {
    let names = top_level_names(stmts.iter().map(|s| &**s));
    let map: HashMap<String, String> = names
        .iter()
        .map(|n| (n.clone(), qualified(name, n)))
        .collect();
    let mut renamer = Renamer::new(&map, None, true);
    renamer.top(stmts);
    let info = ModuleInfo {
        name: name.to_string(),
        names,
        private: private.iter().cloned().collect(),
    };
    (Rc::new(info), renamer.errors)
}

/// In a file that loads modules: `есеп.қос` (where no local `есеп` hides the module) becomes
/// the module's own name for it, in values, types, `жаңа` and parents; the errors of names
/// it has not, or keeps to itself, and of a module's name used as a value.
pub fn resolve_aliases<'a>(
    stmts: impl IntoIterator<Item = &'a mut Stmt>,
    aliases: &HashMap<String, Rc<ModuleInfo>>,
) -> Vec<KzaError> {
    let none = HashMap::new();
    let mut renamer = Renamer::new(&none, Some(aliases), false);
    for stmt in stmts {
        renamer.at = stmt.span;
        renamer.stmt(stmt);
    }
    renamer.errors
}

struct Renamer<'a> {
    names: &'a HashMap<String, String>,
    /// The modules a file loads, by the names it gives them (resolving a file's uses).
    aliases: Option<&'a HashMap<String, Rc<ModuleInfo>>>,
    /// A module: names that are neither its own nor built-in functions are errors.
    closed: bool,
    /// The local names around the code being renamed, innermost last.
    scopes: Vec<HashSet<String>>,
    /// Where a type (which has no place of its own) is.
    at: Span,
    errors: Vec<KzaError>,
    /// Names already reported (once each).
    reported: HashSet<String>,
}

/// A declaration parsed a moment ago: no one else holds it yet.
fn own<T>(rc: &mut Rc<T>) -> &mut T {
    Rc::get_mut(rc).expect("a declaration is renamed before anything else holds it")
}

fn is_builtin(name: &str) -> bool {
    crate::value::Builtin::ALL.iter().any(|b| b.name() == name)
}

impl<'a> Renamer<'a> {
    fn new(
        names: &'a HashMap<String, String>,
        aliases: Option<&'a HashMap<String, Rc<ModuleInfo>>>,
        closed: bool,
    ) -> Self {
        Renamer {
            names,
            aliases,
            closed,
            scopes: Vec::new(),
            at: Span::default(),
            errors: Vec::new(),
            reported: HashSet::new(),
        }
    }

    fn hidden(&self, name: &str) -> bool {
        self.scopes.iter().any(|scope| scope.contains(name))
    }

    fn error(&mut self, message: String, span: Span) {
        if self.reported.insert(format!("{message}@{span:?}")) {
            self.errors
                .push(KzaError::new(ErrorKind::Name, message, span));
        }
    }

    /// The module a name stands for here (a local of that name hides it).
    fn alias(&self, name: &str) -> Option<Rc<ModuleInfo>> {
        if self.hidden(name) {
            return None;
        }
        self.aliases?.get(name).cloned()
    }

    /// `есеп.атау`: the module's own name for it, or an error.
    fn member(
        &mut self,
        module: &str,
        info: &ModuleInfo,
        name: &str,
        span: Span,
    ) -> Option<String> {
        if info.private.contains(name) {
            self.error(
                format!("'{module}.{name}': '{name}' — жеке, ол тек өз файлында көрінеді"),
                span,
            );
            None
        } else if info.names.iter().any(|n| n == name) {
            Some(qualified(&info.name, name))
        } else {
            let public = info.names.iter().filter(|n| !info.private.contains(*n));
            let hint = did_you_mean(name, public.map(String::as_str));
            self.error(format!("'{module}' модулінде '{name}' жоқ{hint}"), span);
            None
        }
    }

    /// A name used as a value: renamed unless a local hides it.
    fn value(&mut self, name: &mut String, span: Span) {
        if self.hidden(name) {
            return;
        }
        if let Some(new) = self.names.get(name.as_str()) {
            *name = new.clone();
        } else if self.alias(name).is_some() {
            self.error(
                format!("'{name}' — модуль: оның ішіндегісін {name}.атау деп жазыңыз"),
                span,
            );
        } else if self.closed && !name.contains('.') && !is_builtin(name) {
            let hint = did_you_mean(name, self.names.keys().map(String::as_str));
            self.error(
                format!("белгісіз атау '{name}': модуль тек өз атауларын және кірістірілген функцияларды көреді{hint}"),
                span,
            );
        }
    }

    /// A class's name (in a type, `жаңа`, a parent): `есеп.Санауыш` through its module, or
    /// one of this module's own. Locals never hide a class.
    fn class_name(&mut self, name: &mut String, span: Span) {
        if let Some((module, member)) = name.split_once('.') {
            let Some(aliases) = self.aliases else {
                return; // a module's own name already
            };
            match aliases.get(module).cloned() {
                Some(info) => {
                    if let Some(new) = self.member(module, &info, member, span) {
                        *name = new;
                    }
                }
                None => {
                    let module = module.to_string();
                    self.error(format!("'{module}' — бұл файлда модуль емес"), span);
                }
            }
        } else if let Some(new) = self.names.get(name.as_str()) {
            *name = new.clone();
        } else if self.closed {
            let hint = did_you_mean(name, self.names.keys().map(String::as_str));
            self.error(
                format!("белгісіз түр '{name}': модуль тек өз атауларын көреді{hint}"),
                span,
            );
        }
    }

    /// A top-level declaration's own name.
    fn declared(&self, name: &mut String) {
        if let Some(new) = self.names.get(name.as_str()) {
            *name = new.clone();
        }
    }

    fn ty(&mut self, ty: &mut Type) {
        match ty {
            Type::Class(name) => {
                let at = self.at;
                self.class_name(name, at);
            }
            Type::List(element) => self.ty(element),
            Type::Dict(key, value) => {
                self.ty(key);
                self.ty(value);
            }
            Type::Function { params, ret } => {
                for param in params {
                    self.ty(param);
                }
                if let Some(ret) = ret {
                    self.ty(ret);
                }
            }
            Type::Int | Type::Float | Type::Str | Type::Bool | Type::Void => {}
        }
    }

    fn declare(&mut self, name: &str) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_string());
        }
    }

    /// The top level: its declarations are the module's names; other statements as anywhere.
    fn top<'s>(&mut self, program: impl IntoIterator<Item = &'s mut Stmt>) {
        for stmt in program {
            self.at = stmt.span;
            match &mut stmt.kind {
                StmtKind::Var { name, ty, init, .. } => {
                    if let Some(ty) = ty {
                        self.ty(ty);
                    }
                    if let Some(init) = init {
                        self.expr(init);
                    }
                    self.declared(name);
                }
                StmtKind::Function(f) => self.function(own(f), true),
                StmtKind::Class(c) => self.class(own(c), true),
                _ => self.stmt(stmt),
            }
        }
    }

    /// A block: a scope of its own, where nested functions (and classes) are seen from its
    /// start.
    fn block(&mut self, stmts: &mut [Stmt]) {
        let mut scope = HashSet::new();
        for stmt in stmts.iter() {
            match &stmt.kind {
                StmtKind::Function(f) => {
                    scope.insert(f.name.clone());
                }
                StmtKind::Class(c) => {
                    scope.insert(c.name.clone());
                }
                _ => {}
            }
        }
        self.scopes.push(scope);
        for stmt in stmts {
            self.stmt(stmt);
        }
        self.scopes.pop();
    }

    /// A block with names of its own first (`үшін`, `ұста`).
    fn block_with(&mut self, name: Option<&str>, stmts: &mut [Stmt]) {
        self.scopes
            .push(name.map(str::to_string).into_iter().collect());
        self.block(stmts);
        self.scopes.pop();
    }

    fn stmt(&mut self, stmt: &mut Stmt) {
        self.at = stmt.span;
        match &mut stmt.kind {
            StmtKind::Var { name, ty, init, .. } => {
                if let Some(ty) = ty {
                    self.ty(ty);
                }
                if let Some(init) = init {
                    self.expr(init);
                }
                let name = name.clone();
                self.declare(&name);
            }
            StmtKind::Function(f) => self.function(own(f), false),
            StmtKind::Class(c) => self.class(own(c), false),
            StmtKind::Return(value) => {
                if let Some(value) = value {
                    self.expr(value);
                }
            }
            StmtKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                self.expr(cond);
                self.block(then_branch);
                if let Some(else_branch) = else_branch {
                    self.block(else_branch);
                }
            }
            StmtKind::While { cond, body } => {
                self.expr(cond);
                self.block(body);
            }
            StmtKind::For {
                var,
                iterable,
                body,
            } => {
                self.expr(iterable);
                let var = var.clone();
                self.block_with(Some(&var), body);
            }
            StmtKind::Block(body) => self.block(body),
            StmtKind::Expr(e) | StmtKind::Throw(e) => self.expr(e),
            StmtKind::Try { body, var, handler } => {
                self.block(body);
                let var = var.clone();
                self.block_with(var.as_deref(), handler);
            }
            StmtKind::Break | StmtKind::Continue | StmtKind::Use { .. } => {}
        }
    }

    /// A function: its parameters are its own names. `top`: its name is the module's.
    fn function(&mut self, f: &mut FnDecl, top: bool) {
        if top {
            self.declared(&mut f.name);
        }
        for param in &mut f.params {
            self.at = param.span;
            self.ty(&mut param.ty);
        }
        self.at = f.span;
        if let Some(ret) = &mut f.ret {
            self.ty(ret);
        }
        self.scopes
            .push(f.params.iter().map(|p| p.name.clone()).collect());
        self.block(&mut f.body);
        self.scopes.pop();
    }

    fn class(&mut self, c: &mut ClassDecl, top: bool) {
        if top {
            self.declared(&mut c.name);
        }
        for (parent, span) in &mut c.parents {
            self.class_name(parent, *span);
        }
        for field in &mut c.fields {
            self.at = field.span;
            self.ty(&mut field.ty);
            if let Some(default) = &mut field.default {
                self.expr(default);
            }
        }
        if let Some(constructor) = &mut c.constructor {
            self.function(own(constructor), false);
        }
        for method in c.methods.iter_mut().chain(c.statics.iter_mut()) {
            self.function(own(method), false);
        }
    }

    fn expr(&mut self, e: &mut Expr) {
        // `есеп.атау`: the module's own name for it.
        if let ExprKind::Get { object, name } = &e.kind {
            if let ExprKind::Ident(module) = &object.kind {
                if let Some(info) = self.alias(module) {
                    let (module, name) = (module.clone(), name.clone());
                    if let Some(own) = self.member(&module, &info, &name, e.span) {
                        e.kind = ExprKind::Ident(own);
                    }
                    return;
                }
            }
        }
        let span = e.span;
        match &mut e.kind {
            ExprKind::Lambda(f) => self.function(own(f), false),
            ExprKind::Ident(name) => self.value(name, span),
            ExprKind::List(items) => {
                for item in items {
                    self.expr(item);
                }
            }
            ExprKind::Dict(entries) => {
                for (key, value) in entries {
                    self.expr(key);
                    self.expr(value);
                }
            }
            ExprKind::Unary { operand, .. } => self.expr(operand),
            ExprKind::Binary { left, right, .. } | ExprKind::Logical { left, right, .. } => {
                self.expr(left);
                self.expr(right);
            }
            ExprKind::Range { start, end } => {
                self.expr(start);
                self.expr(end);
            }
            ExprKind::Assign { target, value, .. } => {
                self.expr(target);
                self.expr(value);
            }
            ExprKind::Call { callee, args } => {
                self.expr(callee);
                for arg in args {
                    self.expr(arg);
                }
            }
            ExprKind::Get { object, .. } => self.expr(object),
            ExprKind::Index { object, index } => {
                self.expr(object);
                self.expr(index);
            }
            ExprKind::New { class, args } => {
                self.class_name(class, span);
                for arg in args {
                    self.expr(arg);
                }
            }
            ExprKind::Int(_)
            | ExprKind::Float(_)
            | ExprKind::Str(_)
            | ExprKind::Bool(_)
            | ExprKind::Null
            | ExprKind::This
            | ExprKind::Super => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Vec<Stmt> {
        let tokens = crate::lexer::tokenize(text).unwrap();
        crate::parser::Parser::new(tokens).parse_program().unwrap()
    }

    fn run(program: &[Stmt]) -> String {
        crate::checker::check(&program.to_vec()).unwrap_or_else(|e| panic!("{e:?}"));
        let mut out = Vec::new();
        let mut input: &[u8] = &[];
        crate::interpreter::Interpreter::with_input(&mut out, &mut input)
            .run(program)
            .unwrap();
        String::from_utf8(out).unwrap()
    }

    /// Every name used as a value, in order.
    fn values(stmts: &[Stmt], out: &mut Vec<String>) {
        fn expr(e: &Expr, out: &mut Vec<String>) {
            match &e.kind {
                ExprKind::Ident(n) => out.push(n.clone()),
                ExprKind::New { class, args } => {
                    out.push(format!("жаңа {class}"));
                    args.iter().for_each(|a| expr(a, out));
                }
                ExprKind::Lambda(f) => values(&f.body, out),
                ExprKind::List(items) => items.iter().for_each(|a| expr(a, out)),
                ExprKind::Binary { left, right, .. } => {
                    expr(left, out);
                    expr(right, out);
                }
                ExprKind::Call { callee, args } => {
                    expr(callee, out);
                    args.iter().for_each(|a| expr(a, out));
                }
                ExprKind::Get { object, .. } => expr(object, out),
                _ => {}
            }
        }
        for s in stmts {
            match &s.kind {
                StmtKind::Var { init: Some(e), .. }
                | StmtKind::Expr(e)
                | StmtKind::Return(Some(e))
                | StmtKind::Throw(e) => expr(e, out),
                StmtKind::Function(f) => values(&f.body, out),
                StmtKind::For { iterable, body, .. } => {
                    expr(iterable, out);
                    values(body, out);
                }
                StmtKind::Try { body, handler, .. } => {
                    values(body, out);
                    values(handler, out);
                }
                StmtKind::Class(c) => {
                    for m in c.statics.iter().chain(c.methods.iter()) {
                        values(&m.body, out);
                    }
                }
                _ => {}
            }
        }
    }

    const MODULE: &str = r#"айнымалы х = 1;
функция ф(а: бүтін): бүтін { қайтар а + х; }
сынып С {
    сан: бүтін;
    конструктор(с: бүтін) { бұл.сан = с + х; }
    ортақ жаса(): С { қайтар жаңа С(ф(1)); }
}
функция ішкі(): бүтін {
    жаз(ф(1));
    функция ф(а: бүтін): бүтін { қайтар а * 10; }
    жаз(х);
    айнымалы х = 5;
    жаз(х);
    тұрақты г = функция(х: бүтін): бүтін { қайтар х + 1; };
    жаз(г(1));
    үшін ф ішінде [7] { жаз(ф); }
    байқа { лақтыр "қате"; } ұста (х) { жаз(х); }
    қайтар 0;
}
тұрақты с: С = С.жаса();
жаз(ф(2), с.сан, жаңа С(3).сан);
ішкі();
"#;

    #[test]
    fn names_are_renamed_where_nothing_hides_them() {
        let original = parse(MODULE);
        assert_eq!(top_level_names(&original), ["х", "ф", "С", "ішкі", "с"]);
        let names: HashMap<String, String> = top_level_names(&original)
            .into_iter()
            .map(|n| (n.clone(), qualified("м", &n)))
            .collect();
        let mut renamed = parse(MODULE);
        rename(&mut renamed, &names);
        assert_eq!(
            top_level_names(&renamed),
            ["м.х", "м.ф", "м.С", "м.ішкі", "м.с"]
        );
        // The same program, with other names.
        let out = run(&original);
        assert_eq!(out, "3 3 4\n10\n1\n5\n2\n7\nқате\n");
        assert_eq!(run(&renamed), out);
        let mut used = Vec::new();
        values(&renamed, &mut used);
        assert_eq!(
            used,
            [
                // ф (its parameter stays), С.жаса
                "а",
                "м.х",
                "жаңа м.С",
                "м.ф",
                // ішкі: the nested ф hides from the block's start, х from its declaration,
                // a parameter, a loop's and a handler's name in their blocks
                "жаз",
                "ф",
                "а",
                "жаз",
                "м.х",
                "жаз",
                "х",
                "х",
                "жаз",
                "г",
                "жаз",
                "ф",
                "жаз",
                "х",
                // the top level
                "м.С",
                "жаз",
                "м.ф",
                "м.с",
                "жаңа м.С",
                "м.ішкі",
            ]
        );
    }
}
