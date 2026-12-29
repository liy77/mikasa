use super::{Compiler, Sym};
use crate::abi::Default;
use mikasa_syntax::expr::Type;

#[derive(Clone, Debug, PartialEq)]
pub enum Ty {
    Any,
    Int,
    Float,
    Bool,
    Str,
    Unit,
    Json,
    List(Box<Ty>),
    Opt(Box<Ty>),
    Res(Box<Ty>, Box<Ty>),
    Map(Box<Ty>, Box<Ty>),
    Set(Box<Ty>),
    Tuple(Vec<Ty>),
    Class(usize),
    Enum(usize),
    Closure,
    Bytes,
    Native,
}

pub fn split_args(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut d, mut st) = (0i32, 0);
    for (i, c) in s.char_indices() {
        match c {
            '<' | '(' | '[' => d += 1,
            '>' | ')' | ']' => d -= 1,
            ',' if d == 0 => {
                out.push(s[st..i].trim());
                st = i + 1;
            }
            _ => {}
        }
    }
    let last = s[st..].trim();
    if !last.is_empty() {
        out.push(last);
    }
    out
}

fn b(t: Ty) -> Box<Ty> {
    Box::new(t)
}

pub fn resolve(c: &Compiler, m: usize, t: &Type) -> Ty {
    match t {
        Type::Int => Ty::Int,
        Type::Float | Type::Float32 => Ty::Float,
        Type::Bool => Ty::Bool,
        Type::Str => Ty::Str,
        Type::Unit => Ty::Unit,
        Type::Unknown => Ty::Any,
        Type::Option(i) => Ty::Opt(b(resolve(c, m, i))),
        Type::Vec(i) => Ty::List(b(resolve(c, m, i))),
        Type::Fn(..) => Ty::Closure,
        Type::Named(n, args) if !args.is_empty() && !n.contains('<') => {
            if let Some((o, a)) = c.alias(m, n) {
                return resolve(c, o, a);
            }
            let arg = |i: usize| b(args.get(i).map_or(Ty::Any, |a| resolve(c, m, a)));
            match n
                .trim()
                .trim_start_matches('&')
                .trim_start_matches("mut ")
                .trim()
            {
                "Result" => Ty::Res(arg(0), arg(1)),
                "Map" | "HashMap" | "BTreeMap" => Ty::Map(arg(0), arg(1)),
                "Set" | "HashSet" | "BTreeSet" => Ty::Set(arg(0)),
                "Vec" | "VecDeque" => Ty::List(arg(0)),
                "Option" => Ty::Opt(arg(0)),
                "Arc" | "Box" | "Rc" => *arg(0),
                "Mutex" | "RwLock" | "MutexGuard" | "RwLockReadGuard" | "RwLockWriteGuard" => {
                    Ty::Native
                }
                _ => named(c, m, n),
            }
        }
        Type::Named(n, _) => named(c, m, n),
    }
}

pub fn parse(c: &Compiler, m: usize, s: &str) -> Ty {
    resolve(c, m, &mikasa_syntax::expr::type_from_source(s))
}

fn named(c: &Compiler, m: usize, n: &str) -> Ty {
    let n = n
        .trim()
        .trim_start_matches('&')
        .trim_start_matches("mut ")
        .trim();
    if let Some(inner) = n.strip_prefix('(').and_then(|x| x.strip_suffix(')')) {
        let parts = split_args(inner);
        return if parts.is_empty() {
            Ty::Unit
        } else {
            Ty::Tuple(parts.into_iter().map(|p| parse(c, m, p)).collect())
        };
    }
    if let Some(inner) = n.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
        return Ty::List(b(parse(c, m, inner.split(';').next().unwrap())));
    }
    let (head, args) = match n.find('<') {
        Some(i) => (&n[..i], split_args(n[i + 1..].trim_end_matches('>'))),
        None => (n, Vec::new()),
    };
    let arg = |i: usize| b(args.get(i).map_or(Ty::Any, |a| parse(c, m, a)));
    if let Some((o, a)) = c.alias(m, head) {
        return resolve(c, o, a);
    }
    match head {
        "JsonValue" | "json" => return Ty::Json,
        "Result" => return Ty::Res(arg(0), arg(1)),
        "Map" | "HashMap" | "BTreeMap" => return Ty::Map(arg(0), arg(1)),
        "Set" | "HashSet" | "BTreeSet" => return Ty::Set(arg(0)),
        "Vec" | "VecDeque" => return Ty::List(arg(0)),
        "Option" => return Ty::Opt(arg(0)),
        "Closure" | "Fn" | "fn" => return Ty::Closure,
        "Bytes" => return Ty::Bytes,
        "char" | "str" | "String" => return Ty::Str,
        "int" => return Ty::Int,
        "float" => return Ty::Float,
        "void" => return Ty::Unit,
        "Any" | "any" => return Ty::Any,
        "Arc" | "Box" | "Rc" => return *arg(0),
        "i8" | "i16" | "i32" | "i64" | "i128" | "isize" | "u8" | "u16" | "u32" | "u64" | "u128"
        | "usize" => return Ty::Int,
        "f32" | "f64" => return Ty::Float,
        "bool" => return Ty::Bool,
        "string" => return Ty::Str,
        _ => {}
    }
    let sym = match head.split_once("::") {
        Some((md, rest)) => match c.modules[m].scope.get(md) {
            Some(Sym::Module(t)) => c.modules[*t].scope.get(rest).cloned(),
            Some(Sym::Lib(l)) => c.lib_sym(l, rest),
            _ => None,
        },
        None => c.lookup(m, head),
    };
    match sym.as_ref() {
        Some(Sym::Class(i)) => Ty::Class(*i),
        Some(Sym::Enum(i)) => Ty::Enum(*i),
        Some(Sym::LibItem(_)) => Ty::Native,
        _ => Ty::Any,
    }
}

impl Ty {
    pub fn default(&self) -> Default {
        match self {
            Ty::Int => Default::Int,
            Ty::Float => Default::Float,
            Ty::Bool => Default::Bool,
            Ty::Str => Default::Str,
            Ty::List(_) => Default::List,
            Ty::Map(..) => Default::Map,
            Ty::Set(_) => Default::Set,
            Ty::Bytes => Default::Bytes,
            _ => Default::Null,
        }
    }
    pub fn inner(&self) -> Ty {
        match self {
            Ty::Opt(i) | Ty::Res(i, _) | Ty::List(i) | Ty::Set(i) => (**i).clone(),
            _ => Ty::Any,
        }
    }
    pub fn opt(t: Ty) -> Ty {
        Ty::Opt(b(t))
    }
    pub fn list(t: Ty) -> Ty {
        Ty::List(b(t))
    }
    pub fn res(t: Ty, e: Ty) -> Ty {
        Ty::Res(b(t), b(e))
    }
}
