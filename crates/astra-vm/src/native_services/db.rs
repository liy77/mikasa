//! Hosted SQLite and Postgres connectors for the native `Db` class.
//! Trusted host operations: the guest supplies a path or URL, not a sandbox.
use postgres::{types::ToSql, Client, NoTls};
use rusqlite::{types::ValueRef, Connection};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

const INVALID: i64 = -3;
const FAILED: i64 = -5;
const SMALL: i64 = -6;
const MISSING: i64 = -2;
const MAX_CONN: usize = 8;
const MAX_SQL: usize = 65536;
const MAX_PATH: usize = 4096;
const MAX_RESULT: usize = 4 * 1024 * 1024;

enum Engine {
    Sqlite(Connection),
    Postgres(Client),
}

struct Slot {
    engine: Engine,
    error: String,
}

#[derive(Default)]
pub(super) struct DbState {
    next: i64,
    last_error: String,
    slots: HashMap<i64, Slot>,
}

fn region(bank: &[u8], offset: i64, len: i64) -> Result<&[u8], i64> {
    let start = usize::try_from(offset).map_err(|_| INVALID)?;
    let len = usize::try_from(len).map_err(|_| INVALID)?;
    let end = start.checked_add(len).ok_or(INVALID)?;
    bank.get(start..end).ok_or(INVALID)
}

fn text(bank: &[u8], offset: i64, len: i64, max: usize) -> Result<&str, i64> {
    let bytes = region(bank, offset, len)?;
    if bytes.len() > max {
        return Err(INVALID);
    }
    std::str::from_utf8(bytes).map_err(|_| INVALID)
}

fn words(bank: &[u8], desc: i64, size: i64) -> Result<[i64; 8], i64> {
    if size != 64 {
        return Err(INVALID);
    }
    let mut out = [0i64; 8];
    for (word, bytes) in out
        .iter_mut()
        .zip(region(bank, desc, size)?.as_chunks::<8>().0)
    {
        *word = i64::from_le_bytes(*bytes);
    }
    Ok(out)
}

fn one_statement(sql: &str) -> bool {
    let trimmed = sql.trim();
    if trimmed.is_empty() {
        return false;
    }
    let mut in_single = false;
    let mut in_double = false;
    let bytes = trimmed.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if in_single {
            if b == b'\'' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                    i += 2;
                    continue;
                }
                in_single = false;
            }
        } else if in_double {
            if b == b'"' {
                in_double = false;
            }
        } else if b == b'\'' {
            in_single = true;
        } else if b == b'"' {
            in_double = true;
        } else if b == b';' && !trimmed[i + 1..].trim().is_empty() {
            return false;
        }
        i += 1;
    }
    true
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Placeholders {
    None,
    Dollar,
    Question,
}

fn skip_quoted(bytes: &[u8], mut i: usize, quote: u8) -> usize {
    i += 1;
    while i < bytes.len() {
        if bytes[i] == quote {
            if quote == b'\'' && i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                i += 2;
                continue;
            }
            return i + 1;
        }
        i += 1;
    }
    bytes.len()
}

fn skip_dollar_quote(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes.get(start) != Some(&b'$') {
        return None;
    }
    let mut i = start + 1;
    if bytes.get(i) == Some(&b'$') {
        i += 1;
    } else {
        if !bytes.get(i).is_some_and(u8::is_ascii_alphabetic) {
            return None;
        }
        i += 1;
        while bytes
            .get(i)
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
        {
            i += 1;
        }
        if bytes.get(i) != Some(&b'$') {
            return None;
        }
        i += 1;
    }
    let tag = &bytes[start..i];
    while i + tag.len() <= bytes.len() {
        if &bytes[i..i + tag.len()] == tag {
            return Some(i + tag.len());
        }
        i += 1;
    }
    Some(bytes.len())
}

fn placeholder_number(bytes: &[u8], start: usize) -> Option<(usize, usize)> {
    let mut i = start;
    if i >= bytes.len() || !bytes[i].is_ascii_digit() {
        return None;
    }
    let mut value = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        value = value
            .saturating_mul(10)
            .saturating_add((bytes[i] - b'0') as usize);
        if value > 256 {
            return Some((value, i + 1));
        }
        i += 1;
    }
    Some((value, i))
}

fn bind_sql(sql: &str, sqlite: bool, params: usize) -> Result<String, String> {
    let bytes = sql.as_bytes();
    let mut style = Placeholders::None;
    let mut seen = [false; 257];
    let mut max = 0usize;
    let mut out = String::with_capacity(sql.len());
    let mut i = 0;
    let mut copied = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\'' || b == b'"' {
            i = skip_quoted(bytes, i, b);
            continue;
        }
        if b == b'-' && bytes.get(i + 1) == Some(&b'-') {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        if b == b'$' {
            if let Some(end) = skip_dollar_quote(bytes, i) {
                i = end;
                continue;
            }
        }
        let marker = if b == b'$' {
            Some(Placeholders::Dollar)
        } else if b == b'?' {
            Some(Placeholders::Question)
        } else {
            None
        };
        if let Some(found) = marker {
            let Some((number, end)) = placeholder_number(bytes, i + 1) else {
                if b == b'?' {
                    return Err("use numbered placeholders such as $1".into());
                }
                i += 1;
                continue;
            };
            if number == 0 || number > 256 {
                return Err("placeholder index must be from 1 to 256".into());
            }
            if style == Placeholders::None {
                style = found;
            } else if style != found {
                return Err("mix $1 and ?1 placeholders in one statement".into());
            }
            seen[number] = true;
            max = max.max(number);
            if sqlite && found == Placeholders::Dollar {
                out.push_str(&sql[copied..i]);
                out.push('?');
                out.push_str(&sql[i + 1..end]);
                copied = end;
            } else if !sqlite && found == Placeholders::Question {
                out.push_str(&sql[copied..i]);
                out.push('$');
                out.push_str(&sql[i + 1..end]);
                copied = end;
            }
            i = end;
            continue;
        }
        i += 1;
    }
    out.push_str(&sql[copied..]);
    if max != params {
        return Err(format!(
            "statement expects {max} bound values, received {params}"
        ));
    }
    for index in 1..=max {
        if !seen[index] {
            return Err(format!("placeholder ${index} is missing"));
        }
    }
    Ok(out)
}

fn parse_params(raw: &str) -> Result<Vec<Value>, String> {
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    match serde_json::from_str::<Value>(raw) {
        Ok(Value::Array(items)) => Ok(items),
        Ok(_) => Err("parameters must be a JSON array".into()),
        Err(error) => Err(error.to_string()),
    }
}

fn sqlite_value(value: &Value) -> rusqlite::types::Value {
    match value {
        Value::Null => rusqlite::types::Value::Null,
        Value::Bool(flag) => rusqlite::types::Value::Integer(i64::from(*flag)),
        Value::Number(number) => {
            if let Some(int) = number.as_i64() {
                rusqlite::types::Value::Integer(int)
            } else {
                rusqlite::types::Value::Real(number.as_f64().unwrap_or(0.0))
            }
        }
        Value::String(text) => rusqlite::types::Value::Text(text.clone()),
        other => rusqlite::types::Value::Text(other.to_string()),
    }
}

enum PgValue {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
}

impl PgValue {
    fn from_json(value: &Value) -> Self {
        match value {
            Value::Null => Self::Null,
            Value::Bool(flag) => Self::Bool(*flag),
            Value::Number(number) => {
                if let Some(int) = number.as_i64() {
                    Self::Int(int)
                } else {
                    Self::Float(number.as_f64().unwrap_or(0.0))
                }
            }
            Value::String(text) => Self::Text(text.clone()),
            other => Self::Text(other.to_string()),
        }
    }

    fn as_sql(&self) -> &(dyn ToSql + Sync) {
        match self {
            Self::Null => &Option::<String>::None,
            Self::Bool(flag) => flag,
            Self::Int(int) => int,
            Self::Float(float) => float,
            Self::Text(text) => text,
        }
    }
}

fn json_from_sqlite(value: ValueRef<'_>) -> Value {
    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(int) => json!(int),
        ValueRef::Real(float) => json!(float),
        ValueRef::Text(text) => Value::String(String::from_utf8_lossy(text).into_owned()),
        ValueRef::Blob(bytes) => Value::String(format!("\\x{}", hex(bytes))),
    }
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 15) as usize] as char);
    }
    out
}

fn json_from_pg(row: &postgres::Row, index: usize) -> Value {
    if let Ok(value) = row.try_get::<_, Option<bool>>(index) {
        return value.map(Value::Bool).unwrap_or(Value::Null);
    }
    if let Ok(value) = row.try_get::<_, Option<i16>>(index) {
        return value.map(|n| json!(n)).unwrap_or(Value::Null);
    }
    if let Ok(value) = row.try_get::<_, Option<i32>>(index) {
        return value.map(|n| json!(n)).unwrap_or(Value::Null);
    }
    if let Ok(value) = row.try_get::<_, Option<i64>>(index) {
        return value.map(|n| json!(n)).unwrap_or(Value::Null);
    }
    if let Ok(value) = row.try_get::<_, Option<f32>>(index) {
        return value.map(|n| json!(n)).unwrap_or(Value::Null);
    }
    if let Ok(value) = row.try_get::<_, Option<f64>>(index) {
        return value.map(|n| json!(n)).unwrap_or(Value::Null);
    }
    if let Ok(value) = row.try_get::<_, Option<String>>(index) {
        return value.map(Value::String).unwrap_or(Value::Null);
    }
    Value::Null
}

fn write_out(bank: &mut [u8], out: i64, capacity: i64, bytes: &[u8]) -> Result<i64, i64> {
    if bytes.len() > MAX_RESULT {
        return Err(FAILED);
    }
    region(bank, out, capacity)?;
    if bytes.len() > capacity as usize {
        return Err(SMALL);
    }
    let at = usize::try_from(out).map_err(|_| INVALID)?;
    bank[at..at + bytes.len()].copy_from_slice(bytes);
    Ok(bytes.len() as i64)
}

impl DbState {
    fn fail(&mut self, handle: i64, message: impl Into<String>) -> i64 {
        let message = message.into();
        if let Some(slot) = self.slots.get_mut(&handle) {
            slot.error = message;
        } else {
            self.last_error = message;
        }
        FAILED
    }

    fn open_sqlite(&mut self, path: &str) -> i64 {
        if self.slots.len() >= MAX_CONN {
            self.last_error = "too many database connections".into();
            return FAILED;
        }
        if path.is_empty() || path.contains('\0') {
            self.last_error = "invalid sqlite path".into();
            return INVALID;
        }
        let path = path.strip_prefix("sqlite:").unwrap_or(path);
        if path.is_empty() {
            self.last_error = "invalid sqlite path".into();
            return INVALID;
        }
        match Connection::open(path) {
            Ok(connection) => {
                let _ = connection.execute_batch("PRAGMA foreign_keys = ON;");
                self.next += 1;
                let handle = self.next;
                self.slots.insert(
                    handle,
                    Slot {
                        engine: Engine::Sqlite(connection),
                        error: String::new(),
                    },
                );
                self.last_error.clear();
                handle
            }
            Err(error) => {
                self.last_error = error.to_string();
                FAILED
            }
        }
    }

    fn open_postgres(&mut self, url: &str) -> i64 {
        if self.slots.len() >= MAX_CONN {
            self.last_error = "too many database connections".into();
            return FAILED;
        }
        if url.is_empty() || url.contains('\0') {
            self.last_error = "invalid postgres url".into();
            return INVALID;
        }
        match Client::connect(url, NoTls) {
            Ok(client) => {
                self.next += 1;
                let handle = self.next;
                self.slots.insert(
                    handle,
                    Slot {
                        engine: Engine::Postgres(client),
                        error: String::new(),
                    },
                );
                self.last_error.clear();
                handle
            }
            Err(error) => {
                self.last_error = error.to_string();
                FAILED
            }
        }
    }

    fn exec(&mut self, handle: i64, sql: &str, params: &str) -> i64 {
        if !one_statement(sql) {
            return self.fail(handle, "only one SQL statement is allowed");
        }
        let values = match parse_params(params) {
            Ok(values) => values,
            Err(error) => return self.fail(handle, error),
        };
        let Some(slot) = self.slots.get_mut(&handle) else {
            self.last_error = "unknown database handle".into();
            return MISSING;
        };
        let sqlite = matches!(slot.engine, Engine::Sqlite(_));
        let sql = match bind_sql(sql, sqlite, values.len()) {
            Ok(sql) => sql,
            Err(error) => {
                slot.error = error;
                return FAILED;
            }
        };
        let result = match &mut slot.engine {
            Engine::Sqlite(connection) => {
                let bound: Vec<rusqlite::types::Value> = values.iter().map(sqlite_value).collect();
                connection
                    .execute(&sql, rusqlite::params_from_iter(bound.iter()))
                    .map(|n| n as i64)
                    .map_err(|error| error.to_string())
            }
            Engine::Postgres(client) => {
                let bound: Vec<PgValue> = values.iter().map(PgValue::from_json).collect();
                let refs: Vec<&(dyn ToSql + Sync)> = bound.iter().map(PgValue::as_sql).collect();
                client
                    .execute(&sql, &refs)
                    .map(|n| n as i64)
                    .map_err(|error| error.to_string())
            }
        };
        match result {
            Ok(changed) => {
                slot.error.clear();
                changed
            }
            Err(error) => {
                slot.error = error;
                FAILED
            }
        }
    }

    fn query(&mut self, handle: i64, sql: &str, params: &str) -> Result<String, i64> {
        if !one_statement(sql) {
            self.fail(handle, "only one SQL statement is allowed");
            return Err(FAILED);
        }
        let values = match parse_params(params) {
            Ok(values) => values,
            Err(error) => {
                self.fail(handle, error);
                return Err(FAILED);
            }
        };
        let Some(slot) = self.slots.get_mut(&handle) else {
            self.last_error = "unknown database handle".into();
            return Err(MISSING);
        };
        let sqlite = matches!(slot.engine, Engine::Sqlite(_));
        let sql = match bind_sql(sql, sqlite, values.len()) {
            Ok(sql) => sql,
            Err(error) => {
                slot.error = error;
                return Err(FAILED);
            }
        };
        let result = match &mut slot.engine {
            Engine::Sqlite(connection) => sqlite_query(connection, &sql, &values),
            Engine::Postgres(client) => postgres_query(client, &sql, &values),
        };
        match result {
            Ok(body) => {
                slot.error.clear();
                Ok(body)
            }
            Err(error) => {
                slot.error = error;
                Err(FAILED)
            }
        }
    }
}

fn sqlite_query(connection: &Connection, sql: &str, values: &[Value]) -> Result<String, String> {
    let bound: Vec<rusqlite::types::Value> = values.iter().map(sqlite_value).collect();
    let mut statement = connection.prepare(sql).map_err(|error| error.to_string())?;
    let names: Vec<String> = statement
        .column_names()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let mut rows = statement
        .query(rusqlite::params_from_iter(bound.iter()))
        .map_err(|error| error.to_string())?;
    let mut out = Vec::new();
    while let Some(row) = rows.next().map_err(|error| error.to_string())? {
        let mut object = Map::new();
        for (index, name) in names.iter().enumerate() {
            let value = row.get_ref(index).map_err(|error| error.to_string())?;
            object.insert(name.clone(), json_from_sqlite(value));
        }
        out.push(Value::Object(object));
    }
    serde_json::to_string(&out).map_err(|error| error.to_string())
}

fn postgres_query(client: &mut Client, sql: &str, values: &[Value]) -> Result<String, String> {
    let bound: Vec<PgValue> = values.iter().map(PgValue::from_json).collect();
    let refs: Vec<&(dyn ToSql + Sync)> = bound.iter().map(PgValue::as_sql).collect();
    let rows = client
        .query(sql, &refs)
        .map_err(|error| error.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        let mut object = Map::new();
        for (index, column) in row.columns().iter().enumerate() {
            object.insert(column.name().to_owned(), json_from_pg(&row, index));
        }
        out.push(Value::Object(object));
    }
    serde_json::to_string(&out).map_err(|error| error.to_string())
}

pub(super) fn invoke(state: &mut DbState, op: i64, args: [i64; 4], bank: &mut [u8]) -> i64 {
    match call(state, op, args, bank) {
        Ok(value) => value,
        Err(code) => code,
    }
}

fn call(state: &mut DbState, op: i64, [a, b, c, d]: [i64; 4], bank: &mut [u8]) -> Result<i64, i64> {
    match op {
        1560 | 1561 => {
            if c != 0 || d != 0 {
                return Err(INVALID);
            }
            let [handle, sql_at, sql_len, params_at, params_len, ..] = words(bank, a, b)?;
            if handle != 0 || params_len != 0 {
                return Err(INVALID);
            }
            let _ = params_at;
            let path = text(bank, sql_at, sql_len, MAX_PATH)?.to_owned();
            Ok(if op == 1560 {
                state.open_sqlite(&path)
            } else {
                state.open_postgres(&path)
            })
        }
        1562 => {
            if b != 0 || c != 0 || d != 0 {
                return Err(INVALID);
            }
            if state.slots.remove(&a).is_some() {
                Ok(0)
            } else {
                Err(MISSING)
            }
        }
        1563 => {
            if c != 0 || d != 0 {
                return Err(INVALID);
            }
            let [handle, sql_at, sql_len, params_at, params_len, ..] = words(bank, a, b)?;
            let sql = text(bank, sql_at, sql_len, MAX_SQL)?.to_owned();
            let params = text(bank, params_at, params_len, MAX_SQL)?.to_owned();
            Ok(state.exec(handle, &sql, &params))
        }
        1564 => {
            let [handle, sql_at, sql_len, params_at, params_len, ..] = words(bank, a, b)?;
            let sql = text(bank, sql_at, sql_len, MAX_SQL)?.to_owned();
            let params = text(bank, params_at, params_len, MAX_SQL)?.to_owned();
            let body = state.query(handle, &sql, &params)?;
            write_out(bank, c, d, body.as_bytes())
        }
        1565 => {
            if b != 0 {
                return Err(INVALID);
            }
            let message = if a == 0 {
                state.last_error.clone()
            } else {
                state
                    .slots
                    .get(&a)
                    .map(|slot| slot.error.clone())
                    .unwrap_or_default()
            };
            write_out(bank, c, d, message.as_bytes())
        }
        _ => Err(INVALID),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn scratch() -> (std::path::PathBuf, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "mikasa-db-service-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("test.sqlite");
        (dir, path)
    }

    #[test]
    fn sqlite_exec_query_and_bound_params() {
        let (dir, path) = scratch();
        let mut state = DbState::default();
        let handle = state.open_sqlite(path.to_str().unwrap());
        assert!(handle > 0, "{}", state.last_error);
        assert_eq!(
            state.exec(
                handle,
                "CREATE TABLE records (k TEXT PRIMARY KEY, v TEXT NOT NULL)",
                "[]"
            ),
            0
        );
        assert_eq!(
            state.exec(
                handle,
                "INSERT INTO records(k, v) VALUES ($1, $2)",
                r#"["user:1","sealed"]"#
            ),
            1
        );
        let body = state
            .query(
                handle,
                "SELECT v FROM records WHERE k = $1",
                r#"["user:1"]"#,
            )
            .unwrap();
        assert!(body.contains("sealed"), "{body}");
        assert_eq!(
            state.exec(
                handle,
                "INSERT INTO records(k, v) VALUES ($1, $2)",
                r#"["user:2"]"#
            ),
            FAILED
        );
        assert_eq!(
            state.exec(
                handle,
                "INSERT INTO records(k, v) VALUES (?1, ?2); DROP TABLE records",
                "[]"
            ),
            FAILED
        );
        assert!(bind_sql("SELECT '$1', $1", true, 1).unwrap().contains("?1"));
        assert!(bind_sql("SELECT '$1'", true, 0).is_ok());
        assert!(state.slots.remove(&handle).is_some());
        let _ = fs::remove_dir_all(dir);
    }
}
