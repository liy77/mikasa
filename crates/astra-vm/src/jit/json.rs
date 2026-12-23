//! Bounded JSON document storage for the ordinary checked JIT.
use super::{
    text::{charge, get, TextResult},
    Host,
};
use crate::{native_ir::typed::TextOp, stdlib_data::json_checked as checked};
use wasmtime::Caller;

// Count input-byte weights pessimistically when retaining a subtree. A
// subtree is never assigned a smaller budget than its parsed root input.
const MAX_DOCUMENTS: usize = 32;
const MAX_WEIGHT: usize = 1024 * 1024;

pub(super) struct Document {
    value: checked::JsonDocument,
    weight: usize,
}

pub(super) struct KeyList {
    pub(super) names: Vec<String>,
    pub(super) weight: usize,
}

#[derive(Default)]
pub(super) struct Documents {
    values: Vec<Document>,
    keys: Vec<KeyList>,
    weight: usize,
}

impl Documents {
    fn get(&self, id: i64) -> wasmtime::Result<&Document> {
        usize::try_from(id)
            .ok()
            .and_then(|id| self.values.get(id))
            .ok_or_else(|| wasmtime::format_err!("invalid JIT JSON document handle"))
    }

    pub(super) fn get_keys(&self, id: i64) -> wasmtime::Result<&[String]> {
        usize::try_from(id)
            .ok()
            .and_then(|id| self.keys.get(id))
            .map(|list| list.names.as_slice())
            .ok_or_else(|| wasmtime::format_err!("invalid JIT JSON key list handle"))
    }

    pub(super) fn key(&self, list: i64, index: i64) -> wasmtime::Result<&str> {
        let keys = self.get_keys(list)?;
        usize::try_from(index)
            .ok()
            .and_then(|i| keys.get(i))
            .map(String::as_str)
            .ok_or_else(|| wasmtime::format_err!("JSON key index out of bounds"))
    }

    pub(super) fn own_keys(&mut self, list: KeyList) -> wasmtime::Result<i64> {
        let weight = self.new_weight(list.weight)?;
        if self.keys.len() >= MAX_DOCUMENTS {
            wasmtime::bail!("JIT JSON key list arena exceeds 32 lists");
        }
        let id = self.keys.len() as i64;
        self.keys.push(list);
        self.weight = weight;
        Ok(id)
    }

    fn new_weight(&self, amount: usize) -> wasmtime::Result<usize> {
        self.weight
            .checked_add(amount)
            .filter(|sum| *sum <= MAX_WEIGHT)
            .ok_or_else(|| wasmtime::format_err!("JIT JSON arena exceeds input-byte budget"))
    }

    pub(super) fn own(&mut self, doc: Document) -> wasmtime::Result<i64> {
        let weight = self.new_weight(doc.weight)?;
        if self.values.len() >= MAX_DOCUMENTS {
            wasmtime::bail!("JIT JSON document arena exceeds 32 documents");
        }
        let id = self.values.len() as i64;
        self.values.push(doc);
        self.weight = weight;
        Ok(id)
    }
}

pub(super) fn call(
    mut caller: Caller<'_, Host>,
    op: TextOp,
    first: i64,
    second: i64,
) -> wasmtime::Result<i64> {
    if op == TextOp::JsonDecode {
        let size = get(caller.data(), first)?.len();
        charge(&mut caller, size.min(checked::JSON_DOCUMENT_LIMIT) * 8)?;
        let source = get(caller.data(), first)?;
        let result = checked::decode(source).map(|value| Document {
            value,
            weight: size.max(1),
        });
        return caller.data_mut().text.save_result(TextResult::Doc(result));
    }
    if op == TextOp::JsonKeysLen {
        return Ok(caller.data().docs.get_keys(first)?.len() as i64);
    }
    if op == TextOp::JsonKeyGet {
        let size = caller.data().docs.key(first, second)?.len();
        charge(&mut caller, size)?;
        let name = caller.data().docs.key(first, second)?.to_owned();
        return caller.data_mut().text.own(name);
    }
    let weight = caller.data().docs.get(first)?.weight;
    if op == TextOp::JsonLookup {
        let pointer_len = get(caller.data(), second)?.len();
        charge(
            &mut caller,
            weight.saturating_add(pointer_len.min(4096) * 4),
        )?;
        let document = caller.data().docs.get(first)?;
        let pointer = get(caller.data(), second)?;
        let result = checked::lookup(&document.value, pointer)
            .map(|selected| selected.map(|value| Document { value, weight }));
        return caller
            .data_mut()
            .text
            .save_result(TextResult::DocOption(result));
    }
    let cost = match op {
        TextOp::JsonString | TextOp::JsonEncode => weight,
        // Key materialization and sorting are both bounded by the original
        // JSON byte cap; charge a conservative n * log2(bytes) host budget.
        TextOp::JsonKeys => weight.saturating_mul(weight.ilog2() as usize + 1),
        _ => 1,
    };
    charge(&mut caller, cost)?;
    let document = &caller.data().docs.get(first)?.value;
    let result = match op {
        TextOp::JsonKind => {
            let value = checked::kind(document);
            return caller.data_mut().text.own(value);
        }
        TextOp::JsonEncode => {
            let value = checked::encode(document);
            return caller.data_mut().text.own(value);
        }
        TextOp::JsonInt => TextResult::Count(checked::as_int(document)),
        TextOp::JsonFloat => TextResult::Float(checked::as_float(document)),
        TextOp::JsonKeys => {
            TextResult::Keys(checked::object_keys(document).map(|names| KeyList { names, weight }))
        }
        TextOp::JsonBool => TextResult::Bool(checked::as_bool(document)),
        TextOp::JsonString => TextResult::Text(checked::as_string(document)),
        TextOp::JsonLen => TextResult::Count(checked::array_len(document)),
        _ => wasmtime::bail!("invalid JIT JSON operation"),
    };
    caller.data_mut().text.save_result(result)
}
