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
    Dict(Rc<RefCell<Dict>>),
    Function(Rc<Function>),
    Builtin(Builtin),
    Class(Rc<Class>),
    Instance(Rc<Instance>),
}

/// A dictionary (`сөздік`). Entries keep the order in which their keys were first added;
/// removing one moves the later ones up. Keys are `бүтін`, `мәтін` or `логикалық`.
#[derive(Default)]
pub struct Dict {
    entries: Vec<(Value, Value)>,
    index: HashMap<DictKey, usize>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum DictKey {
    Int(i64),
    Str(Rc<str>),
    Bool(bool),
}

impl DictKey {
    fn of(value: &Value) -> DictKey {
        match value {
            Value::Int(i) => DictKey::Int(*i),
            Value::Str(s) => DictKey::Str(s.clone()),
            Value::Bool(b) => DictKey::Bool(*b),
            _ => unreachable!("the checker allows only бүтін, мәтін and логикалық keys"),
        }
    }
}

impl Dict {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, key: &Value) -> Option<&Value> {
        self.index
            .get(&DictKey::of(key))
            .map(|&i| &self.entries[i].1)
    }

    /// Adds the entry, or changes the value of an existing key (which keeps its place).
    pub fn insert(&mut self, key: Value, value: Value) {
        match self.index.get(&DictKey::of(&key)) {
            Some(&i) => self.entries[i].1 = value,
            None => {
                self.index.insert(DictKey::of(&key), self.entries.len());
                self.entries.push((key, value));
            }
        }
    }

    /// Removes the entry and gives its value; the entries after it move up.
    pub fn remove(&mut self, key: &Value) -> Option<Value> {
        let i = self.index.remove(&DictKey::of(key))?;
        let (_, value) = self.entries.remove(i);
        for position in self.index.values_mut() {
            if *position > i {
                *position -= 1;
            }
        }
        Some(value)
    }

    pub fn iter(&self) -> impl Iterator<Item = &(Value, Value)> {
        self.entries.iter()
    }
}

pub struct Function {
    pub decl: Rc<FnDecl>,
    pub closure: Env,
    /// Set for methods: the object that `бұл` refers to.
    pub this: Option<Rc<Instance>>,
    /// For methods and constructors: the class they are declared in (`негіз` is its parent).
    pub class: Option<Rc<Class>>,
}

pub struct Class {
    pub decl: Rc<ClassDecl>,
    pub methods: HashMap<String, Rc<FnDecl>>,
    pub field_types: HashMap<String, Type>,
    pub closure: Env,
    pub parent: Option<Rc<Class>>,
}

impl Class {
    /// This class and its ancestors, nearest first.
    pub fn chain(self: &Rc<Self>) -> Vec<Rc<Class>> {
        let mut chain = vec![self.clone()];
        while let Some(parent) = chain.last().and_then(|c| c.parent.clone()) {
            chain.push(parent);
        }
        chain
    }

    /// The method `name` of this class or of the nearest ancestor that has one, with the
    /// class it is declared in.
    pub fn find_method(self: &Rc<Self>, name: &str) -> Option<(Rc<FnDecl>, Rc<Class>)> {
        self.chain()
            .into_iter()
            .find_map(|c| c.methods.get(name).cloned().map(|m| (m, c)))
    }

    /// An `ортақ` method, looked up the same way.
    pub fn find_static(self: &Rc<Self>, name: &str) -> Option<(Rc<FnDecl>, Rc<Class>)> {
        self.chain().into_iter().find_map(|c| {
            let method = c.decl.statics.iter().find(|m| m.name == name).cloned();
            method.map(|m| (m, c))
        })
    }

    /// The constructor a new object runs: its class's, or the nearest ancestor's.
    pub fn find_constructor(self: &Rc<Self>) -> Option<(Rc<FnDecl>, Rc<Class>)> {
        self.chain()
            .into_iter()
            .find_map(|c| c.decl.constructor.clone().map(|ctor| (ctor, c)))
    }

    pub fn field_type(self: &Rc<Self>, name: &str) -> Option<(Type, Rc<Class>)> {
        self.chain()
            .into_iter()
            .find_map(|c| c.field_types.get(name).cloned().map(|ty| (ty, c)))
    }

    /// Whether its objects are also of type `name`: the class itself, an ancestor, or an
    /// interface that it or an ancestor implements.
    pub fn is_a(&self, name: &str) -> bool {
        self.decl.name == name
            || self.decl.parents.iter().any(|(parent, _)| parent == name)
            || self.parent.as_ref().is_some_and(|p| p.is_a(name))
    }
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
    IsInt,
    IsFloat,
    Random,
    Time,
    Sleep,
    Sqrt,
    Pow,
    Abs,
    Min,
    Max,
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
    // Drawing and windows (docs/UI.md).
    UiOpen,
    UiIsOpen,
    UiFrame,
    UiWait,
    UiClose,
    UiWidth,
    UiHeight,
    UiClear,
    UiRect,
    UiOutline,
    UiCircle,
    UiLine,
    UiText,
    UiTextWidth,
    UiColor,
    UiMouseX,
    UiMouseY,
    UiMouseDown,
    UiMousePressed,
    UiMouseReleased,
    UiScroll,
    UiKeyDown,
    UiKeyPressed,
    UiTypedText,
    UiImage,
    UiImageWidth,
    UiImageHeight,
    UiClip,
    UiUnclip,
    UiRightPressed,
    UiTitle,
    UiMinimize,
    UiMaximize,
    UiDrag,
    UiDark,
    // Several windows (0.10).
    UiNewWindow,
    UiSelect,
    UiCurrent,
    UiFocused,
    // Camera, microphone and video (0.10, docs/MEDIA.md).
    UiSavePicture,
    UiFrameless,
    // Cameras (0.10, docs/MEDIA.md): work without a window.
    Cameras,
    CameraOn,
    CameraOff,
    CameraSnapshot,
    // Sound (0.10, docs/MEDIA.md).
    Record,
    StopRecording,
    IsRecording,
    SoundLevel,
    PlaySound,
    StopSound,
    RecordVideo,
    // Networking (docs/NET.md).
    NetRequest,
    NetStart,
    NetDone,
    NetResult,
    UrlEncode,
    // For the @json library.
    JsonTokens,
    JsonQuote,
    System,
    // The clipboard (0.9).
    ClipboardRead,
    ClipboardWrite,
    // The system (0.9).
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
    Args,
    Env,
    Open,
}

impl Builtin {
    pub const ALL: [Builtin; 111] = [
        Builtin::Print,
        Builtin::Read,
        Builtin::Len,
        Builtin::ToStr,
        Builtin::ToInt,
        Builtin::ToFloat,
        Builtin::TypeOf,
        Builtin::IsInt,
        Builtin::IsFloat,
        Builtin::Random,
        Builtin::Time,
        Builtin::Sleep,
        Builtin::Sqrt,
        Builtin::Pow,
        Builtin::Abs,
        Builtin::Min,
        Builtin::Max,
        Builtin::Round,
        Builtin::ReadFile,
        Builtin::WriteFile,
        Builtin::AppendFile,
        Builtin::FileExists,
        Builtin::DataDir,
        Builtin::MakeDir,
        Builtin::ListDir,
        Builtin::IsDir,
        Builtin::RemoveFile,
        Builtin::RenameFile,
        Builtin::FileSize,
        Builtin::JoinPath,
        Builtin::ProgramDir,
        Builtin::OpenDialog,
        Builtin::SaveDialog,
        Builtin::FolderDialog,
        Builtin::UiOpen,
        Builtin::UiIsOpen,
        Builtin::UiFrame,
        Builtin::UiWait,
        Builtin::UiClose,
        Builtin::UiWidth,
        Builtin::UiHeight,
        Builtin::UiClear,
        Builtin::UiRect,
        Builtin::UiOutline,
        Builtin::UiCircle,
        Builtin::UiLine,
        Builtin::UiText,
        Builtin::UiTextWidth,
        Builtin::UiColor,
        Builtin::UiMouseX,
        Builtin::UiMouseY,
        Builtin::UiMouseDown,
        Builtin::UiMousePressed,
        Builtin::UiMouseReleased,
        Builtin::UiScroll,
        Builtin::UiKeyDown,
        Builtin::UiKeyPressed,
        Builtin::UiTypedText,
        Builtin::UiImage,
        Builtin::UiImageWidth,
        Builtin::UiImageHeight,
        Builtin::UiClip,
        Builtin::UiUnclip,
        Builtin::UiRightPressed,
        Builtin::UiTitle,
        Builtin::UiMinimize,
        Builtin::UiMaximize,
        Builtin::UiDrag,
        Builtin::UiDark,
        Builtin::UiNewWindow,
        Builtin::UiSelect,
        Builtin::UiCurrent,
        Builtin::UiFocused,
        Builtin::UiSavePicture,
        Builtin::UiFrameless,
        Builtin::Cameras,
        Builtin::CameraOn,
        Builtin::CameraOff,
        Builtin::CameraSnapshot,
        Builtin::Record,
        Builtin::StopRecording,
        Builtin::IsRecording,
        Builtin::SoundLevel,
        Builtin::PlaySound,
        Builtin::StopSound,
        Builtin::RecordVideo,
        Builtin::NetRequest,
        Builtin::NetStart,
        Builtin::NetDone,
        Builtin::NetResult,
        Builtin::UrlEncode,
        Builtin::JsonTokens,
        Builtin::JsonQuote,
        Builtin::System,
        Builtin::ClipboardRead,
        Builtin::ClipboardWrite,
        Builtin::Battery,
        Builtin::OnPower,
        Builtin::Online,
        Builtin::OsVersion,
        Builtin::Language,
        Builtin::ComputerName,
        Builtin::UserName,
        Builtin::ScreenWidth,
        Builtin::ScreenHeight,
        Builtin::Cpus,
        Builtin::Memory,
        Builtin::FreeSpace,
        Builtin::Args,
        Builtin::Env,
        Builtin::Open,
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
            Builtin::IsInt => "бүтін_бе",
            Builtin::IsFloat => "бөлшек_пе",
            Builtin::Random => "кездейсоқ",
            Builtin::Time => "уақыт",
            Builtin::Sleep => "күт",
            Builtin::Sqrt => "түбір",
            Builtin::Pow => "дәреже",
            Builtin::Abs => "модуль",
            Builtin::Min => "ең_кіші",
            Builtin::Max => "ең_үлкен",
            Builtin::Round => "дөңгелекте",
            Builtin::ReadFile => "файл_оқы",
            Builtin::WriteFile => "файл_жаз",
            Builtin::AppendFile => "файл_қос",
            Builtin::FileExists => "файл_бар_ма",
            Builtin::DataDir => "деректер_бумасы",
            Builtin::MakeDir => "бума_жаса",
            Builtin::ListDir => "бума_тізімі",
            Builtin::IsDir => "бума_ма",
            Builtin::RemoveFile => "файл_жой",
            Builtin::RenameFile => "файл_атын_өзгерт",
            Builtin::FileSize => "файл_өлшемі",
            Builtin::JoinPath => "жол_біріктір",
            Builtin::ProgramDir => "бағдарлама_бумасы",
            Builtin::OpenDialog => "файл_ашу_терезесі",
            Builtin::SaveDialog => "файл_сақтау_терезесі",
            Builtin::FolderDialog => "бума_таңдау_терезесі",
            Builtin::UiOpen => "терезе",
            Builtin::UiIsOpen => "терезе_ашық_па",
            Builtin::UiFrame => "кадр",
            Builtin::UiWait => "оқиға_күт",
            Builtin::UiClose => "терезе_жап",
            Builtin::UiWidth => "терезе_ені",
            Builtin::UiHeight => "терезе_биіктігі",
            Builtin::UiClear => "фон",
            Builtin::UiRect => "тіктөртбұрыш",
            Builtin::UiOutline => "жиек",
            Builtin::UiCircle => "шеңбер",
            Builtin::UiLine => "сызық",
            Builtin::UiText => "мәтін_сал",
            Builtin::UiTextWidth => "мәтін_ені",
            Builtin::UiColor => "түс",
            Builtin::UiMouseX => "тінтуір_х",
            Builtin::UiMouseY => "тінтуір_у",
            Builtin::UiMouseDown => "тінтуір_басулы",
            Builtin::UiMousePressed => "тінтуір_басылды",
            Builtin::UiMouseReleased => "тінтуір_жіберілді",
            Builtin::UiScroll => "айналдыру",
            Builtin::UiKeyDown => "перне_басулы",
            Builtin::UiKeyPressed => "перне_басылды",
            Builtin::UiTypedText => "енгізілген_мәтін",
            Builtin::UiImage => "сурет_сал",
            Builtin::UiImageWidth => "сурет_ені",
            Builtin::UiImageHeight => "сурет_биіктігі",
            Builtin::UiClip => "қию",
            Builtin::UiUnclip => "қиюды_тоқтат",
            Builtin::UiRightPressed => "тінтуір_оң_басылды",
            Builtin::UiTitle => "терезе_атауы",
            Builtin::UiMinimize => "терезе_кішірейт",
            Builtin::UiMaximize => "терезе_үлкейт",
            Builtin::UiDrag => "терезе_сүйре",
            Builtin::UiDark => "терезе_қараңғы",
            Builtin::UiNewWindow => "терезе_аш",
            Builtin::UiSelect => "терезені_таңда",
            Builtin::UiCurrent => "таңдалған_терезе",
            Builtin::UiFocused => "белсенді_терезе",
            Builtin::UiSavePicture => "терезе_суретін_сақта",
            Builtin::UiFrameless => "терезе_жақтаусыз",
            Builtin::Cameras => "камералар",
            Builtin::CameraOn => "камера_қос",
            Builtin::CameraOff => "камера_тоқтат",
            Builtin::CameraSnapshot => "суретке_түсір",
            Builtin::Record => "микрофон_жазу",
            Builtin::StopRecording => "жазуды_тоқтат",
            Builtin::IsRecording => "жазып_жатыр_ма",
            Builtin::SoundLevel => "дыбыс_деңгейі",
            Builtin::PlaySound => "дыбыс_ойнат",
            Builtin::StopSound => "дыбысты_тоқтат",
            Builtin::RecordVideo => "бейне_жазу",
            Builtin::NetRequest => "желі_сұрау",
            Builtin::NetStart => "желі_бастау",
            Builtin::NetDone => "желі_дайын_ба",
            Builtin::NetResult => "желі_нәтиже",
            Builtin::UrlEncode => "адрес_кодта",
            Builtin::JsonTokens => "json_бөлшектер",
            Builtin::JsonQuote => "json_тырнақта",
            Builtin::System => "жүйе",
            Builtin::ClipboardRead => "буферден_оқы",
            Builtin::ClipboardWrite => "буферге_жаз",
            Builtin::Battery => "батарея_деңгейі",
            Builtin::OnPower => "қуатқа_қосулы_ма",
            Builtin::Online => "желі_бар_ма",
            Builtin::OsVersion => "жүйе_нұсқасы",
            Builtin::Language => "жүйе_тілі",
            Builtin::ComputerName => "компьютер_аты",
            Builtin::UserName => "пайдаланушы_аты",
            Builtin::ScreenWidth => "экран_ені",
            Builtin::ScreenHeight => "экран_биіктігі",
            Builtin::Cpus => "процессор_саны",
            Builtin::Memory => "жад_көлемі",
            Builtin::FreeSpace => "бос_орын",
            Builtin::Args => "аргументтер",
            Builtin::Env => "орта_айнымалысы",
            Builtin::Open => "жүйеде_аш",
        }
    }

    /// Whether it draws or reads the window (and needs the UI runtime in a native program).
    pub fn is_ui(self) -> bool {
        (Builtin::UiOpen as usize..=Builtin::UiFrameless as usize).contains(&(self as usize))
    }

    /// The least and the most arguments it takes; `None` for `жаз` (any number) and `оқы`
    /// (0 or 1, checked by itself).
    pub fn arity(self) -> Option<(usize, usize)> {
        match self {
            Builtin::Print | Builtin::Read => None,
            Builtin::Time => Some((0, 0)),
            Builtin::Random
            | Builtin::Pow
            | Builtin::Min
            | Builtin::Max
            | Builtin::WriteFile
            | Builtin::AppendFile => Some((2, 2)),
            Builtin::UiFrame
            | Builtin::UiWidth
            | Builtin::UiHeight
            | Builtin::UiMouseX
            | Builtin::UiMouseY
            | Builtin::UiMouseDown
            | Builtin::UiMousePressed
            | Builtin::UiMouseReleased
            | Builtin::UiScroll
            | Builtin::UiTypedText => Some((0, 0)),
            Builtin::UiTextWidth => Some((2, 3)),
            Builtin::UiOpen => Some((3, 3)),
            Builtin::UiImage => Some((3, 5)),
            Builtin::UiImageWidth | Builtin::UiImageHeight => Some((1, 1)),
            Builtin::UiClip => Some((4, 4)),
            Builtin::UiUnclip
            | Builtin::UiRightPressed
            | Builtin::UiMinimize
            | Builtin::UiMaximize
            | Builtin::UiDrag
            | Builtin::UiFrameless
            | Builtin::System
            | Builtin::ClipboardRead
            | Builtin::Battery
            | Builtin::OnPower
            | Builtin::Online
            | Builtin::OsVersion
            | Builtin::Language
            | Builtin::ComputerName
            | Builtin::UserName
            | Builtin::ScreenWidth
            | Builtin::ScreenHeight
            | Builtin::Cpus
            | Builtin::Memory
            | Builtin::Args => Some((0, 0)),
            Builtin::UiTitle | Builtin::UiDark | Builtin::UiSavePicture => Some((1, 1)),
            Builtin::UiWait | Builtin::UiIsOpen | Builtin::UiClose => Some((0, 1)),
            Builtin::UiNewWindow => Some((3, 4)),
            Builtin::UiSelect => Some((1, 1)),
            Builtin::Cameras => Some((0, 0)),
            Builtin::CameraOn => Some((0, 1)),
            Builtin::CameraOff => Some((1, 1)),
            Builtin::CameraSnapshot | Builtin::RecordVideo => Some((2, 2)),
            Builtin::Record | Builtin::PlaySound => Some((1, 1)),
            Builtin::StopRecording
            | Builtin::IsRecording
            | Builtin::SoundLevel
            | Builtin::StopSound => Some((0, 0)),
            Builtin::UiCurrent | Builtin::UiFocused => Some((0, 0)),
            Builtin::DataDir
            | Builtin::MakeDir
            | Builtin::ListDir
            | Builtin::IsDir
            | Builtin::RemoveFile
            | Builtin::FileSize => Some((1, 1)),
            Builtin::RenameFile | Builtin::JoinPath => Some((2, 2)),
            Builtin::ProgramDir | Builtin::FolderDialog => Some((0, 0)),
            Builtin::OpenDialog | Builtin::SaveDialog => Some((1, 1)),
            Builtin::NetRequest | Builtin::NetStart => Some((4, 5)),
            Builtin::UiColor => Some((3, 4)),
            Builtin::UiCircle => Some((4, 4)),
            Builtin::UiRect | Builtin::UiText => Some((5, 6)),
            Builtin::UiLine => Some((6, 6)),
            Builtin::UiOutline => Some((6, 7)),
            _ => Some((1, 1)),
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

    pub fn dict(dict: Dict) -> Value {
        Value::Dict(Rc::new(RefCell::new(dict)))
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
            Value::Dict(_) => "сөздік".into(),
            Value::Function(_) | Value::Builtin(_) => "функция".into(),
            Value::Class(_) => "класс".into(),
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
            | Value::Dict(_)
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
            | (Type::Dict(..), Value::Dict(_))
            | (Type::Function { .. }, Value::Function(_) | Value::Builtin(_))
            | (Type::Void, Value::Null)
            // Object and function references may be empty.
            | (Type::Class(_) | Type::Function { .. }, Value::Null) => true,
            (Type::Class(name), Value::Instance(inst)) => inst.class.is_a(name),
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
            Type::Dict(..) => Value::dict(Dict::default()),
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
            // The same keys with equal values, in any order.
            (Value::Dict(a), Value::Dict(b)) => {
                if Rc::ptr_eq(a, b) {
                    return true;
                }
                let (a, b) = (a.borrow(), b.borrow());
                a.len() == b.len() && a.iter().all(|(k, v)| b.get(k) == Some(v))
            }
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
        Value::Str(s) if quoted => f.write_str(&crate::stdlib::quote(s)),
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
        Value::Dict(_) if depth >= MAX_DISPLAY_DEPTH => write!(f, "{{...}}"),
        Value::Dict(dict) => {
            write!(f, "{{")?;
            for (i, (key, value)) in dict.borrow().iter().enumerate() {
                if i > 0 {
                    write!(f, ", ")?;
                }
                write_value(f, key, depth + 1, true)?;
                write!(f, ": ")?;
                write_value(f, value, depth + 1, true)?;
            }
            write!(f, "}}")
        }
        Value::Function(func) => write!(f, "<функция {}>", func.decl.name),
        Value::Builtin(b) => write!(f, "<кірістірілген функция {}>", b.name()),
        Value::Class(class) => write!(f, "<класс {}>", class.decl.name),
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
