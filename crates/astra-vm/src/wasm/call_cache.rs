//! Reuse Wasmi handles and buffers inside one runtime. A handle must never
//! be called against another instance's Store.
#![forbid(unsafe_code)]

use std::collections::HashMap;
use wasmi::{Func, FuncType, Instance, Store, TypedFunc, Val, ValType};

#[derive(Clone)]
pub(super) struct Export {
    func: Func,
    pub(super) signature: FuncType,
    fast: FastCall,
}

#[derive(Clone, Copy)]
enum FastCall {
    Fallback,
    Void(TypedFunc<(), ()>),
    GetI32(TypedFunc<(), i32>),
    GetI64(TypedFunc<(), i64>),
    I32ToI32(TypedFunc<i32, i32>),
    I64ToI32(TypedFunc<i64, i32>),
    I64ToI64(TypedFunc<i64, i64>),
    TwoI64(TypedFunc<(i64, i64), i64>),
    TwoI32Void(TypedFunc<(i32, i32), ()>),
    TwoI32ToI32(TypedFunc<(i32, i32), i32>),
}

impl Export {
    fn new(func: Func, store: &Store<()>) -> Self {
        let signature = func.ty(store);
        use ValType::{I32, I64};
        let fast = match (signature.params(), signature.results()) {
            ([], []) => func.typed(store).map(FastCall::Void),
            ([], [I32]) => func.typed(store).map(FastCall::GetI32),
            ([], [I64]) => func.typed(store).map(FastCall::GetI64),
            ([I32], [I32]) => func.typed(store).map(FastCall::I32ToI32),
            ([I64], [I32]) => func.typed(store).map(FastCall::I64ToI32),
            ([I64], [I64]) => func.typed(store).map(FastCall::I64ToI64),
            ([I64, I64], [I64]) => func.typed(store).map(FastCall::TwoI64),
            ([I32, I32], []) => func.typed(store).map(FastCall::TwoI32Void),
            ([I32, I32], [I32]) => func.typed(store).map(FastCall::TwoI32ToI32),
            _ => Ok(FastCall::Fallback),
        }
        .unwrap_or(FastCall::Fallback);
        Self {
            func,
            signature,
            fast,
        }
    }

    pub(super) fn call(
        &self,
        store: &mut Store<()>,
        scratch: &mut Vec<Val>,
        name: &str,
        args: &[Val],
    ) -> Result<Option<Val>, String> {
        use Val::{I32, I64};
        let result = match (self.fast, args) {
            (FastCall::Void(f), []) => f.call(store, ()).map(|()| None),
            (FastCall::GetI32(f), []) => f.call(store, ()).map(|n| Some(I32(n))),
            (FastCall::GetI64(f), []) => f.call(store, ()).map(|n| Some(I64(n))),
            (FastCall::I32ToI32(f), [I32(a)]) => f.call(store, *a).map(|n| Some(I32(n))),
            (FastCall::I64ToI32(f), [I64(a)]) => f.call(store, *a).map(|n| Some(I32(n))),
            (FastCall::I64ToI64(f), [I64(a)]) => f.call(store, *a).map(|n| Some(I64(n))),
            (FastCall::TwoI64(f), [I64(a), I64(b)]) => {
                f.call(store, (*a, *b)).map(|n| Some(I64(n)))
            }
            (FastCall::TwoI32Void(f), [I32(a), I32(b)]) => f.call(store, (*a, *b)).map(|()| None),
            (FastCall::TwoI32ToI32(f), [I32(a), I32(b)]) => {
                f.call(store, (*a, *b)).map(|n| Some(I32(n)))
            }
            _ => {
                // Wasmi initializes all output slots for the declared
                // signature. We only manage the required count, not types.
                scratch.resize(self.signature.results().len(), Val::I32(0));
                self.func
                    .call(store, args, scratch)
                    .map(|()| scratch.first().cloned())
            }
        };
        result.map_err(|e| format!("wasm call `{name}` failed: {e}"))
    }
}

#[derive(Default)]
pub(super) struct ExportCache {
    found: HashMap<Box<str>, Export>,
    // Most loops call the same bridge function over and over. Avoid hashing
    // that name, with no unbounded cache growth for missing names.
    last: Option<(String, Export)>,
}

impl ExportCache {
    pub(super) fn resolve(
        &mut self,
        store: &Store<()>,
        instance: Instance,
        name: &str,
    ) -> Result<Export, String> {
        if let Some((key, export)) = &self.last {
            if key == name {
                return Ok(export.clone());
            }
        }
        let export = match self.found.get(name) {
            Some(export) => export.clone(),
            None => {
                let func = instance
                    .get_func(store, name)
                    .ok_or_else(|| format!("wasm export `{name}` not found"))?;
                let export = Export::new(func, store);
                self.found.insert(name.into(), export.clone());
                export
            }
        };
        if let Some((key, last)) = &mut self.last {
            key.clear();
            key.push_str(name);
            *last = export.clone();
        } else {
            self.last = Some((name.to_owned(), export.clone()));
        }
        Ok(export)
    }
}

pub(super) struct Abi {
    pub(super) reset: Option<Export>,
    pub(super) alloc: Option<Export>,
    pub(super) return_helpers: Option<ReturnHelpers>,
}

pub(super) struct ReturnHelpers {
    pub(super) ptr: Export,
    pub(super) len: Export,
    pub(super) kind: Option<Export>,
    pub(super) num: Option<Export>,
    pub(super) clear: Option<Export>,
}

impl Abi {
    pub(super) fn new(instance: Instance, store: &Store<()>) -> Self {
        let find = |name| {
            instance
                .get_func(store, name)
                .map(|func| Export::new(func, store))
        };
        Self {
            reset: find("__astra_reset"),
            alloc: find("__astra_alloc"),
            return_helpers: find("__astra_ret_ptr").zip(find("__astra_ret_len")).map(
                |(ptr, len)| ReturnHelpers {
                    ptr,
                    len,
                    kind: find("__astra_ret_kind"),
                    num: find("__astra_ret_num"),
                    clear: find("__astra_ret_clear"),
                },
            ),
        }
    }
}

pub(super) fn result_as_i64(name: &str, value: Option<Val>) -> Result<i64, String> {
    match value {
        Some(Val::I64(n)) => Ok(n),
        Some(Val::I32(n)) => Ok(n as i64),
        Some(Val::F64(n)) => Ok(n.to_float() as i64),
        Some(Val::F32(n)) => Ok(n.to_float() as i64),
        None => Ok(0),
        other => Err(format!("wasm call `{name}`: unexpected result {other:?}")),
    }
}
