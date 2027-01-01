//! Calls the same host stdlib that Astra uses.

use super::*;
use astra_vm::value::Value;
use std::cell::RefCell;
use std::rc::Rc;

pub const CSTD_NATIVE: &[&str] = &[
    "run",
    "list_dir",
    "append_file",
    "rand_int",
    "proc_spawn",
    "proc_write_line",
    "proc_try_stdout",
    "proc_try_stderr",
    "proc_alive",
    "proc_kill",
    "which",
    "env",
    "split_once",
    "split_words",
    "strip_prefix",
    "strip_suffix",
];

/// A host function already checked by the compiler.
pub fn linked(name: &str) -> Option<(&str, &str)> {
    let (module, f) = name.split_once("::")?;
    if f.contains("::") {
        return None;
    }
    let known = match module {
        "mika" => CSTD_NATIVE.contains(&f),
        "fs" | "time" | "url" | "net" | "ws" | "kv" | "crypto" | "json" | "http" | "zlib_bytes"
        | "csv_text" | "text_data" => true,
        _ => false,
    };
    known.then_some((module, f))
}

pub fn split(name: &str) -> Option<(&str, &str)> {
    let (module, f) = linked(name)?;
    let known = module == "mika"
        || matches!(
            f,
            "fs_entry" | "fs_children" | "json_members" | "json_compact" | "json_raw"
        )
        || mikasa_syntax::builtin_catalog::get(module).is_some_and(|l| l.symbols.contains_key(f));
    known.then_some((module, f))
}

struct Opaque(Value);
impl Native for Opaque {
    fn kind(&self) -> &'static str {
        "document"
    }
    fn call(&mut self, _: &str, _: &[V]) -> Option<V> {
        None
    }
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

fn to_host(v: V) -> Value {
    match v {
        NULL => return Value::Unit,
        TRUE => return Value::Bool(true),
        FALSE => return Value::Bool(false),
        _ => {}
    }
    if let Some(i) = as_int(v) {
        return Value::Int(i);
    }
    if !is_ptr(v) {
        return Value::Unit;
    }
    match obj(v) {
        Obj::Str(s) => Value::Str(s.clone()),
        Obj::Float(f) => Value::Float(*f),
        Obj::List(xs) => Value::Vec(Rc::new(RefCell::new(
            xs.iter().map(|x| to_host(*x)).collect(),
        ))),
        Obj::Tuple(xs) => Value::Tuple(xs.iter().map(|x| to_host(*x)).collect()),
        Obj::Map(m) => Value::Struct {
            name: "object".into(),
            fields: Rc::new(RefCell::new(
                m.entries
                    .iter()
                    .map(|(k, x)| (show(*k), to_host(*x)))
                    .collect(),
            )),
        },
        Obj::Record(c, xs) => {
            let info = &rt().meta.classes[*c as usize];
            Value::Struct {
                name: info.name.clone(),
                fields: Rc::new(RefCell::new(
                    info.fields
                        .iter()
                        .cloned()
                        .zip(xs.iter().map(|x| to_host(*x)))
                        .collect(),
                )),
            }
        }
        Obj::Variant(i, xs) => {
            let info = &rt().meta.variants[*i as usize];
            Value::Enum {
                ty: info.owner.clone(),
                variant: info.name.clone(),
                payload: xs.iter().map(|x| to_host(*x)).collect(),
            }
        }
        Obj::Err(e) => Value::err(to_host(*e)),
        Obj::Okay(v) => to_host(*v),
        Obj::Bytes(b) => Value::Vec(Rc::new(RefCell::new(
            b.iter().map(|x| Value::Int(*x as i64)).collect(),
        ))),
        Obj::Native(n) => match n.as_any().downcast_mut::<Opaque>() {
            Some(o) => o.0.clone(),
            None => Value::Unit,
        },
        _ => Value::Unit,
    }
}

fn from_host(v: Value) -> V {
    match v {
        Value::Int(i) => int(i),
        Value::Float(f) => float(f),
        Value::Bool(b) => boolean(b),
        Value::Str(s) => string(s),
        Value::Unit => NULL,
        Value::Vec(xs) => list(xs.borrow().iter().cloned().map(from_host).collect()),
        Value::Tuple(xs) => tuple(xs.into_iter().map(from_host).collect()),
        Value::Struct { fields, .. } => {
            let mut m = Map::default();
            let mut entries: Vec<_> = fields
                .borrow()
                .iter()
                .map(|(k, x)| (k.clone(), x.clone()))
                .collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            for (k, x) in entries {
                m.insert(string(k), from_host(x));
            }
            alloc(Obj::Map(m))
        }
        Value::Enum {
            ty,
            variant,
            mut payload,
        } => {
            let mut first = || {
                if payload.is_empty() {
                    NULL
                } else {
                    from_host(payload.remove(0))
                }
            };
            match (ty.as_str(), variant.as_str()) {
                ("Option", "None") => NULL,
                ("Option", _) | ("Result", "Ok") => first(),
                ("Result", _) => err(first()),
                _ => {
                    let id = rt()
                        .meta
                        .variants
                        .iter()
                        .position(|x| x.owner == ty && x.name == variant);
                    match id {
                        Some(i) => alloc(Obj::Variant(
                            i as u32,
                            payload.into_iter().map(from_host).collect(),
                        )),
                        None => string(variant),
                    }
                }
            }
        }
        other => native(Opaque(other)),
    }
}

pub fn call(module: &str, name: &str, args: &[V]) -> V {
    let args: Vec<Value> = args.iter().map(|a| to_host(*a)).collect();
    let span = mikasa_syntax::ast::Span::default();
    let run = || {
        astra_vm::stdlib::dispatch(module, name, &args, span)
            .or_else(|| astra_vm::stdlib_ext::dispatch(module, name, &args, span))
    };
    let out = if matches!(
        (module, name),
        ("fs" | "net" | "ws" | "http" | "kv", _)
            | ("mika", "run" | "which" | "proc_spawn" | "proc_kill")
    ) {
        blocking(run)
    } else {
        run()
    };
    match out {
        Some(Ok(v)) => from_host(v),
        Some(Err(e)) => fail(e.message),
        None => fail(format!("{module} has no {name}")),
    }
}
