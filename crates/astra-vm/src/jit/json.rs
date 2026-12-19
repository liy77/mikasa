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

#[derive(Default)]
pub(super) struct Documents {
    values: Vec<Document>,
    weight: usize,
}

impl Documents {
    fn get(&self, id: i64) -> wasmtime::Result<&Document> {
        usize::try_from(id)
            .ok()
            .and_then(|id| self.values.get(id))
            .ok_or_else(|| wasmtime::format_err!("invalid JIT JSON document handle"))
    }

    pub(super) fn own(&mut self, doc: Document) -> wasmtime::Result<i64> {
        let weight = self
            .weight
            .checked_add(doc.weight)
            .filter(|sum| *sum <= MAX_WEIGHT)
            .ok_or_else(|| {
                wasmtime::format_err!("JIT JSON document arena exceeds input-byte budget")
            })?;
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
    let cost = if matches!(op, TextOp::JsonString | TextOp::JsonEncode) {
        weight
    } else {
        1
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
        TextOp::JsonBool => TextResult::Bool(checked::as_bool(document)),
        TextOp::JsonString => TextResult::Text(checked::as_string(document)),
        TextOp::JsonLen => TextResult::Count(checked::array_len(document)),
        _ => wasmtime::bail!("invalid JIT JSON operation"),
    };
    caller.data_mut().text.save_result(result)
}
