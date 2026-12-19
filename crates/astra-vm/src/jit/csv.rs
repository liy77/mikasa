//! Checked immutable materialized CSV in the ordinary JIT.
use super::{
    text::{charge, get, TextResult},
    Host,
};
use crate::{native_ir::typed::TextOp, stdlib_data::csv_text as checked};
use wasmtime::Caller;

const MAX_TABLES: usize = 16;
const MAX_INPUT_WEIGHT: usize = 1024 * 1024;

pub(super) struct Table {
    records: Vec<Vec<String>>,
    saved_input_bytes: usize,
}

#[derive(Default)]
pub(super) struct Tables {
    values: Vec<Table>,
    input_weight: usize,
}

impl Tables {
    pub(super) fn own(&mut self, table: Table) -> wasmtime::Result<i64> {
        let sum = self
            .input_weight
            .checked_add(table.saved_input_bytes)
            .filter(|sum| *sum <= MAX_INPUT_WEIGHT)
            .ok_or_else(|| {
                wasmtime::format_err!("JIT CSV table arena exceeds input-byte budget")
            })?;
        if self.values.len() >= MAX_TABLES {
            wasmtime::bail!("JIT CSV table arena exceeds 16 tables");
        }
        let id = self.values.len() as i64;
        self.values.push(table);
        self.input_weight = sum;
        Ok(id)
    }

    fn get(&self, id: i64) -> wasmtime::Result<&Table> {
        usize::try_from(id)
            .ok()
            .and_then(|id| self.values.get(id))
            .ok_or_else(|| wasmtime::format_err!("invalid JIT CSV table handle"))
    }

    fn row(&self, key: i64) -> wasmtime::Result<&[String]> {
        let key =
            u64::try_from(key).map_err(|_| wasmtime::format_err!("invalid JIT CSV row handle"))?;
        let table = (key >> 32) as i64;
        let row = (key & u64::from(u32::MAX)) as usize;
        self.get(table)?
            .records
            .get(row)
            .map(Vec::as_slice)
            .ok_or_else(|| wasmtime::format_err!("invalid JIT CSV row handle"))
    }

    fn cell(&self, key: i64, index: i64) -> wasmtime::Result<&str> {
        let row = self.row(key)?;
        usize::try_from(index)
            .ok()
            .and_then(|index| row.get(index))
            .map(String::as_str)
            .ok_or_else(|| wasmtime::format_err!("CSV column index out of bounds"))
    }
}

pub(super) fn call(
    mut caller: Caller<'_, Host>,
    op: TextOp,
    first: i64,
    second: i64,
) -> wasmtime::Result<i64> {
    match op {
        TextOp::CsvParse => {
            let size = get(caller.data(), first)?.len();
            charge(&mut caller, size.min(checked::CSV_TEXT_LIMIT) * 4)?;
            let value = get(caller.data(), first)?;
            let result = checked::parse(value).map(|records| Table {
                records,
                saved_input_bytes: size.max(1),
            });
            caller.data_mut().text.save_result(TextResult::Csv(result))
        }
        TextOp::CsvStringify => {
            let size = caller.data().csv.get(first)?.saved_input_bytes;
            charge(&mut caller, size * 4)?;
            let result = checked::stringify(&caller.data().csv.get(first)?.records);
            caller.data_mut().text.save_result(TextResult::Text(result))
        }
        TextOp::CsvRowsLen => Ok(caller.data().csv.get(first)?.records.len() as i64),
        TextOp::CsvRowLen => Ok(caller.data().csv.row(first)?.len() as i64),
        TextOp::CsvRowGet => {
            let rows = &caller.data().csv.get(first)?.records;
            let row = u32::try_from(second)
                .ok()
                .filter(|index| (*index as usize) < rows.len())
                .ok_or_else(|| wasmtime::format_err!("CSV row index out of bounds"))?;
            // The table is already bounded to 16 and the row to 4,096. A row
            // view is just this pair; checking both prevents stale/forged IDs.
            Ok((first << 32) | i64::from(row))
        }
        TextOp::CsvCellGet => {
            let size = caller.data().csv.cell(first, second)?.len();
            charge(&mut caller, size)?;
            let value = caller.data().csv.cell(first, second)?.to_owned();
            caller.data_mut().text.own(value)
        }
        _ => wasmtime::bail!("invalid JIT CSV operation"),
    }
}
