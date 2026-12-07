//! Runtime values and scopes.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use crate::ast::{ClassDecl, FnDecl, Type};

#[derive(Clone)]
pub enum Value {
    Int(i64),
    Float(f64),
    Bool(bool),
    Null,
    Str(Rc<str>),
    List(Rc<RefCell<Vec<Value>>>),
    Function(Rc<Function>),
    Builtin(Builtin),
    Class(Rc<Class>),
    Instance(Rc<Instance>),
}

pub struct Function {
    pub decl: Rc<FnDecl>,
    pub closure: Env,
    /// Set for methods: the object that `бұл` refers to.
    pub this: Option<Rc<Instance>>,
}

pub struct Class {
    pub decl: Rc<ClassDecl>,
    pub methods: HashMap<String, Rc<FnDecl>>,
    pub field_types: HashMap<String, Type>,
    pub closure: Env,
}

pub struct Instance {
    pub class: Rc<Class>,
    pub fields: RefCell<HashMap<String, Value>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Builtin {
    Print,
    Read,
    Len,
    ToStr,
    ToInt,
    ToFloat,
    TypeOf,
}

impl Builtin {
    pub const ALL: [Builtin; 7] = [
        Builtin::Print,
        Builtin::Read,
        Builtin::Len,
        Builtin::ToStr,
        Builtin::ToInt,
        Builtin::ToFloat,
        Builtin::TypeOf,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Builtin::Print => "жаз",
            Builtin::Read => "оқы",
            Builtin::Len => "ұзындық",
            Builtin::ToStr => "мәтінге",
            Builtin::ToInt => "бүтінге",
            Builtin::ToFloat => "бөлшекке",
            Builtin::TypeOf => "түрі",
        }
    }
}

impl Value {
    pub fn str(s: &str) -> Value {
        Value::Str(Rc::from(s))
    }

    pub fn list(items: Vec<Value>) -> Value {
        Value::List(Rc::new(RefCell::new(items)))
    }

    /// The Kazakh name of the value's type, as shown in error messages and by `түрі()`.
    pub fn type_name(&self) -> String {
        match self {
            Value::Int(_) => "бүтін".into(),
            Value::Float(_) => "бөлшек".into(),
            Value::Bool(_) => "логикалық".into(),
            Value::Null => "бос".into(),
            Value::Str(_) => "мәтін".into(),
            Value::List(_) => "тізім".into(),
            Value::Function(_) | Value::Builtin(_) => "функция".into(),
            Value::Class(_) => "сынып".into(),
            Value::Instance(inst) => inst.class.decl.name.clone(),
        }
    }

    /// The type a variable gets when it is declared without an annotation.
    ///
    /// Lists and functions get no run-time constraint: their full types (element and
    /// parameter types) are enforced by the checker before the program runs.
    pub fn inferred_type(&self) -> Option<Type> {
        match self {
            Value::Int(_) => Some(Type::Int),
            Value::Float(_) => Some(Type::Float),
            Value::Bool(_) => Some(Type::Bool),
            Value::Str(_) => Some(Type::Str),
            Value::Instance(inst) => Some(Type::Class(inst.class.decl.name.clone())),
            Value::List(_)
            | Value::Null
            | Value::Function(_)
            | Value::Builtin(_)
            | Value::Class(_) => None,
        }
    }

    pub fn matches(&self, ty: &Type) -> bool {
        match (ty, self) {
            (Type::Int, Value::Int(_))
            | (Type::Float, Value::Float(_))
            | (Type::Str, Value::Str(_))
            | (Type::Bool, Value::Bool(_))
            // Element and parameter types are enforced by the checker.
            | (Type::List(_), Value::List(_))
            | (Type::Function { .. }, Value::Function(_) | Value::Builtin(_))
            | (Type::Void, Value::Null)
            // Object and function references may be empty.
            | (Type::Class(_) | Type::Function { .. }, Value::Null) => true,
            (Type::Class(name), Value::Instance(inst)) => inst.class.decl.name == *name,
            _ => false,
        }
    }

    /// Converts `self` to `ty` if allowed (`бүтін` widens to `бөлшек`); gives the value back otherwise.
    pub fn coerce(self, ty: &Type) -> Result<Value, Value> {
        match (ty, self) {
            (Type::Float, Value::Int(i)) => Ok(Value::Float(i as f64)),
            (ty, value) if value.matches(ty) => Ok(value),
            (_, value) => Err(value),
        }
    }

    pub fn default_for(ty: &Type) -> Value {
        match ty {
            Type::Int => Value::Int(0),
            Type::Float => Value::Float(0.0),
            Type::Str => Value::str(""),
            Type::Bool => Value::Bool(false),
            Type::List(_) => Value::list(Vec::new()),
            Type::Void | Type::Class(_) | Type::Function { .. } => Value::Null,
        }
    }

    pub fn is_numeric(&self) -> bool {
        matches!(self, Value::Int(_) | Value::Float(_))
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Int(i) => Some(*i as f64),
            Value::Float(f) => Some(*f),
            _ => None,
        }
    }
}

impl PartialEq for Value {
    fn eq(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Float(a), Value::Float(b)) => a == b,
            (Value::Int(a), Value::Float(b)) | (Value::Float(b), Value::Int(a)) => *a as f64 == *b,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Null, Value::Null) => true,
            (Value::Str(a), Value::Str(b)) => a == b,
            (Value::List(a), Value::List(b)) => Rc::ptr_eq(a, b) || *a.borrow() == *b.borrow(),
            // The same function of the same object (for methods) or closure.
            (Value::Function(a), Value::Function(b)) => {
                Rc::ptr_eq(&a.decl, &b.decl)
                    && Rc::ptr_eq(&a.closure, &b.closure)
                    && match (&a.this, &b.this) {
                        (None, None) => true,
                        (Some(x), Some(y)) => Rc::ptr_eq(x, y),
                        _ => false,
                    }
            }
            (Value::Builtin(a), Value::Builtin(b)) => a == b,
            (Value::Class(a), Value::Class(b)) => Rc::ptr_eq(a, b),
            (Value::Instance(a), Value::Instance(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_value(f, self, 0, false)
    }
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_value(f, self, 0, true)
    }
}

/// Lists nested deeper than this are printed as `[...]` (also protects against self-containing lists).
pub const MAX_DISPLAY_DEPTH: usize = 16;

fn write_value(
    f: &mut fmt::Formatter<'_>,
    value: &Value,
    depth: usize,
    quoted: bool,
) -> fmt::Result {
    match value {
        Value::Int(i) => write!(f, "{i}"),
        Value::Float(x) => {
            let text = x.to_string();
            if text.contains(['.', 'e', 'i', 'N']) {
                write!(f, "{text}")
            } else {
                write!(f, "{text}.0")
            }
        }
        Value::Bool(true) => write!(f, "ақиқат"),
        Value::Bool(false) => write!(f, "жалған"),
        Value::Null => write!(f, "бос"),
        Value::Str(s) if quoted => write!(f, "{s:?}"),
        Value::Str(s) => write!(f, "{s}"),
        Value::List(_) if depth >= MAX_DISPLAY_DEPTH => write!(f, "[...]"),
        Value::List(items) => {
            write!(f, "[")?;
            for (i, item) in items.borrow().iter().enumerate() {
                if i > 0 {
                    write!(f, ", ")?;
                }
                write_value(f, item, depth + 1, true)?;
            }
            write!(f, "]")
        }
        Value::Function(func) => write!(f, "<функция {}>", func.decl.name),
        Value::Builtin(b) => write!(f, "<кірістірілген функция {}>", b.name()),
        Value::Class(class) => write!(f, "<сынып {}>", class.decl.name),
        Value::Instance(inst) => write!(f, "<{} нысаны>", inst.class.decl.name),
    }
}

// ------------------------------------------------------------------ scopes

pub type Env = Rc<RefCell<Scope>>;

pub struct Binding {
    pub value: Value,
    pub mutable: bool,
    /// Declared or inferred type; assignments must keep to it.
    pub ty: Option<Type>,
}

#[derive(Default)]
pub struct Scope {
    pub vars: HashMap<String, Binding>,
    pub parent: Option<Env>,
}

pub fn new_env(parent: Option<&Env>) -> Env {
    Rc::new(RefCell::new(Scope {
        vars: HashMap::new(),
        parent: parent.cloned(),
    }))
}

/// Finds the innermost scope that declares `name`.
pub fn find_scope(env: &Env, name: &str) -> Option<Env> {
    let mut current = env.clone();
    loop {
        if current.borrow().vars.contains_key(name) {
            return Some(current);
        }
        let parent = current.borrow().parent.clone()?;
        current = parent;
    }
}

pub fn lookup(env: &Env, name: &str) -> Option<Value> {
    let scope = find_scope(env, name)?;
    let value = scope.borrow().vars.get(name).map(|b| b.value.clone());
    value
}
