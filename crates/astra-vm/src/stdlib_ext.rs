//! Native stdlib that depends on external crates: `crypto` (sha2/hmac + pure),
//! `json` (serde_json) and `http` (ureq). Kept separate from [`crate::stdlib`]
//! to isolate pure-Rust code from dependency-pulling code.

use crate::error::RuntimeError;
use crate::value::Value;
use mikasa_syntax::ast::Span;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

pub fn handles(module: &str) -> bool {
    matches!(
        module,
        "crypto" | "json" | "http" | "http_guarded" | "zlib_bytes" | "csv_text" | "text_data"
    )
}

pub fn dispatch(
    module: &str,
    name: &str,
    args: &[Value],
    span: Span,
) -> Option<Result<Value, RuntimeError>> {
    // The lean runtime carries none of these: no JSON, HTTP, TLS or codecs.
    if cfg!(feature = "lean") {
        return None;
    }
    let r = match module {
        "crypto" => crypto(name, args, span),
        "json" => {
            crate::stdlib_data::json(name, args, span).unwrap_or_else(|| json(name, args, span))
        }
        "csv_text" => crate::stdlib_data::csv(name, args, span),
        "http" => http(name, args, span),
        "text_data" => crate::stdlib_text_data::dispatch(name, args, span),
        "zlib_bytes" => zlib_bytes(name, args, span),
        _ => return None,
    };
    Some(r)
}

fn arg_str(args: &[Value], i: usize, span: Span) -> Result<String, RuntimeError> {
    args.get(i)
        .map(|v| v.to_string())
        .ok_or_else(|| RuntimeError::new(format!("argument {i} missing"), span))
}

fn zlib_bytes(name: &str, args: &[Value], span: Span) -> Result<Value, RuntimeError> {
    use crate::zlib_bytes::{zlib_compress_bytes, zlib_decompress_bytes, ENCODED_LIMIT, RAW_LIMIT};
    let result =
        (|| -> Result<Vec<u8>, String> {
            let (bytes, output_limit, input_limit) = match (name, args) {
                ("zlib_compress_bytes", [Value::Vec(bytes)]) => (bytes, None, RAW_LIMIT),
                ("zlib_decompress_bytes", [Value::Vec(bytes), Value::Int(limit)]) => {
                    (bytes, Some(*limit), ENCODED_LIMIT)
                }
                _ => return Err(
                    "zlib_bytes: expected a byte vector and, for decoding, an integer output limit"
                        .into(),
                ),
            };
            let input = {
                let bytes = bytes
                    .try_borrow()
                    .map_err(|_| "zlib_bytes: byte vector is in use")?;
                if bytes.len() > input_limit {
                    return Err(format!("zlib_bytes: input exceeds {input_limit} bytes"));
                }
                bytes
                    .iter()
                    .map(|value| match value {
                        Value::Int(byte) => u8::try_from(*byte)
                            .map_err(|_| "zlib_bytes: each byte must be in 0..=255"),
                        _ => Err("zlib_bytes: each byte must be an integer"),
                    })
                    .collect::<Result<Vec<_>, _>>()?
            };
            match output_limit {
                Some(limit) => zlib_decompress_bytes(input, limit),
                None => zlib_compress_bytes(input),
            }
        })();
    match name {
        "zlib_compress_bytes" | "zlib_decompress_bytes" => Ok(match result {
            Ok(output) => Value::ok(Value::Vec(Rc::new(RefCell::new(
                output
                    .into_iter()
                    .map(|byte| Value::Int(i64::from(byte)))
                    .collect(),
            )))),
            Err(error) => Value::err(Value::Str(error)),
        }),
        _ => Err(RuntimeError::new(
            format!("zlib_bytes::{name} not implemented"),
            span,
        )),
    }
}

// ===========================================================================
// crypto
// ===========================================================================

fn crypto(name: &str, args: &[Value], span: Span) -> Result<Value, RuntimeError> {
    match name {
        "base64_encode" => Ok(Value::Str(base64_encode(
            arg_str(args, 0, span)?.as_bytes(),
        ))),
        "base64_decode" => Ok(Value::Str(
            String::from_utf8_lossy(&base64_decode(&arg_str(args, 0, span)?)).into_owned(),
        )),
        "hex_encode" => Ok(Value::Str(hex_encode(arg_str(args, 0, span)?.as_bytes()))),
        "crc32" => Ok(Value::Str(format!(
            "{:08x}",
            crc32(arg_str(args, 0, span)?.as_bytes())
        ))),
        "sha256" => {
            use sha2::{Digest, Sha256};
            let mut h = Sha256::new();
            h.update(arg_str(args, 0, span)?.as_bytes());
            Ok(Value::Str(hex_encode(&h.finalize())))
        }
        "sha512" => {
            use sha2::{Digest, Sha512};
            let mut h = Sha512::new();
            h.update(arg_str(args, 0, span)?.as_bytes());
            Ok(Value::Str(hex_encode(&h.finalize())))
        }
        "hmac_sha256" => {
            use hmac::{Hmac, Mac};
            use sha2::Sha256;
            let key = arg_str(args, 0, span)?;
            let msg = arg_str(args, 1, span)?;
            let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes())
                .map_err(|e| RuntimeError::new(format!("hmac: {e}"), span))?;
            mac.update(msg.as_bytes());
            Ok(Value::Str(hex_encode(&mac.finalize().into_bytes())))
        }
        _ => Err(RuntimeError::new(
            format!("crypto::{name} not implemented"),
            span,
        )),
    }
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(data: &[u8]) -> String {
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(B64[((n >> 18) & 63) as usize] as char);
        out.push(B64[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            B64[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            B64[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn base64_decode(s: &str) -> Vec<u8> {
    let val = |c: u8| -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let clean: Vec<u8> = s
        .bytes()
        .filter(|&c| c != b'=' && !c.is_ascii_whitespace())
        .collect();
    let mut out = Vec::new();
    for chunk in clean.chunks(4) {
        let mut n = 0u32;
        let mut bits = 0;
        for &c in chunk {
            if let Some(v) = val(c) {
                n = (n << 6) | v;
                bits += 6;
            }
        }
        n <<= 24 - bits;
        let nbytes = (bits) / 8;
        for i in 0..nbytes {
            out.push((n >> (16 - i * 8)) as u8);
        }
    }
    out
}

fn hex_encode(data: &[u8]) -> String {
    let mut s = String::with_capacity(data.len() * 2);
    for b in data {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

// ===========================================================================
// json
// ===========================================================================

/// Converts a `serde_json::Value` into an Astra [`Value`] (object→Struct,
/// array→Vec, etc.). Objects become `Struct{name:"object"}` indexable by key.
pub fn json_to_value(j: &serde_json::Value) -> Value {
    match j {
        serde_json::Value::Null => Value::Unit,
        serde_json::Value::Bool(b) => Value::Bool(*b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Int(i)
            } else {
                Value::Float(n.as_f64().unwrap_or(0.0))
            }
        }
        serde_json::Value::String(s) => Value::Str(s.clone()),
        serde_json::Value::Array(a) => {
            Value::Vec(Rc::new(RefCell::new(a.iter().map(json_to_value).collect())))
        }
        serde_json::Value::Object(o) => {
            let mut m = HashMap::new();
            for (k, v) in o {
                m.insert(k.clone(), json_to_value(v));
            }
            Value::Struct {
                name: "object".into(),
                fields: Rc::new(RefCell::new(m)),
            }
        }
    }
}

/// Navigates a dotted path (`user.name`, `tags.0`) in a JSON value.
fn json_path<'a>(root: &'a serde_json::Value, path: &str) -> Option<&'a serde_json::Value> {
    let mut cur = root;
    for seg in path.split('.') {
        cur = if let Ok(idx) = seg.parse::<usize>() {
            cur.get(idx)?
        } else {
            cur.get(seg)?
        };
    }
    Some(cur)
}

/// Converts an Astra [`Value`] back into JSON.
pub fn value_to_json(v: &Value) -> serde_json::Value {
    use serde_json::Value as Json;
    match v {
        Value::Unit => Json::Null,
        Value::Bool(b) => Json::Bool(*b),
        Value::Int(i) => Json::from(*i),
        Value::Float(f) => serde_json::Number::from_f64(*f).map_or(Json::Null, Json::Number),
        Value::Str(s) => Json::String(s.clone()),
        Value::Vec(xs) => Json::Array(xs.borrow().iter().map(value_to_json).collect()),
        Value::Tuple(xs) => Json::Array(xs.iter().map(value_to_json).collect()),
        Value::Struct { fields, .. } => Json::Object(
            fields
                .borrow()
                .iter()
                .map(|(k, v)| (k.clone(), value_to_json(v)))
                .collect(),
        ),
        Value::JsonDocument(doc) => {
            serde_json::from_str(&crate::stdlib_data::json_checked::encode(doc)).unwrap_or_default()
        }
        Value::Enum {
            ty,
            variant,
            payload,
        } => match (ty.as_str(), variant.as_str(), payload.as_slice()) {
            ("Option", "None", _) => Json::Null,
            ("Option", "Some", [inner]) | ("Result", "Ok", [inner]) => value_to_json(inner),
            (_, _, []) => Json::String(variant.clone()),
            (_, _, [inner]) => serde_json::json!({ variant.as_str(): value_to_json(inner) }),
            (_, _, many) => serde_json::json!({
                variant.as_str(): many.iter().map(value_to_json).collect::<Vec<_>>()
            }),
        },
        _ => Json::Null,
    }
}

fn json_at<'a>(root: &'a serde_json::Value, path: &str) -> Option<&'a serde_json::Value> {
    if path.is_empty() {
        return Some(root);
    }
    root.pointer(&format!("/{}", path.replace('.', "/")))
}

fn json_keys(v: &serde_json::Value) -> Value {
    let keys = v
        .as_object()
        .map(|o| o.keys().cloned().map(Value::Str).collect())
        .unwrap_or_default();
    Value::Vec(Rc::new(RefCell::new(keys)))
}

/// The `json` value API of `std/json.mika`.
fn json_value(name: &str, args: &[Value], span: Span) -> Option<Result<Value, RuntimeError>> {
    use serde_json::Value as Json;
    let arg = |i: usize| {
        args.get(i)
            .ok_or_else(|| RuntimeError::new(format!("argument {i} missing"), span))
    };
    let text = |i: usize| arg_str(args, i, span);
    let root = || arg(0).map(value_to_json);
    let node = || -> Result<Json, RuntimeError> {
        Ok(json_at(&root()?, &text(1)?).cloned().unwrap_or(Json::Null))
    };
    let run = || -> Result<Value, RuntimeError> {
        Ok(match name {
            "parse" => json_to_value(&serde_json::from_str(&text(0)?).unwrap_or(Json::Null)),
            "try_parse" => match serde_json::from_str::<Json>(&text(0)?) {
                Ok(v) => Value::ok(json_to_value(&v)),
                Err(e) => Value::err(Value::Str(e.to_string())),
            },
            "stringify" => Value::Str(root()?.to_string()),
            "stringify_pretty" => {
                Value::Str(serde_json::to_string_pretty(&root()?).unwrap_or_default())
            }
            "object" => json_to_value(&serde_json::json!({})),
            "array" => json_to_value(&serde_json::json!([])),
            "null" => Value::Unit,
            "from_int" | "from_float" | "from_bool" | "from_str" | "from" => {
                json_to_value(&root()?)
            }
            "at" => json_to_value(&node()?),
            "at_str" => Value::Str(match node()? {
                Json::String(s) => s,
                Json::Null => String::new(),
                other => other.to_string(),
            }),
            "at_int" => Value::Int(match node()? {
                Json::Number(n) => n
                    .as_i64()
                    .or_else(|| n.as_f64().map(|f| f as i64))
                    .unwrap_or(0),
                Json::String(s) => s.trim().parse().unwrap_or(0),
                _ => 0,
            }),
            "at_float" => Value::Float(match node()? {
                Json::Number(n) => n.as_f64().unwrap_or(0.0),
                Json::String(s) => s.trim().parse().unwrap_or(0.0),
                _ => 0.0,
            }),
            "at_bool" => Value::Bool(match node()? {
                Json::Bool(b) => b,
                Json::String(s) => s.eq_ignore_ascii_case("true"),
                Json::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
                _ => false,
            }),
            "has_path" => Value::Bool(!node()?.is_null()),
            "len_at" => Value::Int(match node()? {
                Json::Array(a) => a.len() as i64,
                Json::Object(o) => o.len() as i64,
                _ => 0,
            }),
            "keys_of" => json_keys(&root()?),
            "is_object" => Value::Bool(root()?.is_object()),
            "is_array" => Value::Bool(root()?.is_array()),
            "is_null" => Value::Bool(root()?.is_null()),
            "is_valid" => Value::Bool(serde_json::from_str::<Json>(&text(0)?).is_ok()),
            "keys" => {
                let doc = serde_json::from_str(&text(0)?).unwrap_or(Json::Null);
                json_keys(json_at(&doc, &text(1)?).unwrap_or(&Json::Null))
            }
            "locate" => {
                let doc = serde_json::from_str::<Json>(&text(0)?).ok();
                let path = text(1)?;
                match doc.as_ref().and_then(|d| json_at(d, &path)) {
                    Some(found) => Value::some(Value::Str(found.to_string())),
                    None => Value::none(),
                }
            }
            _ => unreachable!(),
        })
    };
    matches!(
        name,
        "parse"
            | "try_parse"
            | "stringify"
            | "stringify_pretty"
            | "object"
            | "array"
            | "null"
            | "from_int"
            | "from_float"
            | "from_bool"
            | "from_str"
            | "from"
            | "at"
            | "at_str"
            | "at_int"
            | "at_float"
            | "at_bool"
            | "has_path"
            | "len_at"
            | "keys_of"
            | "is_object"
            | "is_array"
            | "is_null"
            | "is_valid"
            | "keys"
            | "locate"
    )
    .then(run)
}

fn json(name: &str, args: &[Value], span: Span) -> Result<Value, RuntimeError> {
    if let Some(result) = json_value(name, args, span) {
        return result;
    }
    let doc = arg_str(args, 0, span)?;
    let root: serde_json::Value = serde_json::from_str(&doc)
        .map_err(|e| RuntimeError::new(format!("invalid json: {e}"), span))?;
    let path = |i| arg_str(args, i, span);
    match name {
        // Keep JSON fragments encoded (including strings and u64 numbers).
        // Selection, indexing and stream expansion live in std/jq.mika.
        "json_members" => {
            use serde_json::Value as Json;
            let pair =
                |key, v: &Json| Value::Tuple(vec![Value::Str(key), Value::Str(v.to_string())]);
            let (kind, members) = match &root {
                Json::Object(obj) => (
                    "object",
                    obj.iter().map(|(k, v)| pair(k.clone(), v)).collect(),
                ),
                Json::Array(arr) => (
                    "array",
                    arr.iter()
                        .enumerate()
                        .map(|(i, v)| pair(i.to_string(), v))
                        .collect(),
                ),
                Json::Null => ("null", Vec::new()),
                _ => ("scalar", Vec::new()),
            };
            Ok(Value::Tuple(vec![
                Value::Str(kind.into()),
                Value::Vec(Rc::new(RefCell::new(members))),
            ]))
        }
        "json_compact" => Ok(Value::Str(root.to_string())),
        "json_raw" => Ok(Value::Str(match root {
            serde_json::Value::String(s) => s,
            v => v.to_string(),
        })),
        "get" => Ok(Value::Str(match json_path(&root, &path(1)?) {
            Some(serde_json::Value::String(s)) => s.clone(),
            Some(v) => v.to_string(),
            None => String::new(),
        })),
        "get_int" => Ok(Value::Int(
            json_path(&root, &path(1)?)
                .and_then(|v| v.as_i64())
                .unwrap_or(0),
        )),
        "get_float" => Ok(Value::Float(
            json_path(&root, &path(1)?)
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0),
        )),
        "get_bool" => Ok(Value::Bool(
            json_path(&root, &path(1)?)
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        )),
        "has" => Ok(Value::Bool(json_path(&root, &path(1)?).is_some())),
        "len" => Ok(Value::Int(
            json_path(&root, &path(1)?)
                .and_then(|v| v.as_array().map(|a| a.len() as i64))
                .unwrap_or(0),
        )),
        "pretty" => Ok(Value::Str(
            serde_json::to_string_pretty(&root).unwrap_or_default(),
        )),
        "minify" => Ok(Value::Str(serde_json::to_string(&root).unwrap_or_default())),
        _ => Err(RuntimeError::new(
            format!("json::{name} not implemented"),
            span,
        )),
    }
}

// ===========================================================================
// http
// ===========================================================================

fn response_value(status: i64, body: String) -> Value {
    let mut m = HashMap::new();
    m.insert("status".into(), Value::Int(status));
    m.insert("ok".into(), Value::Bool((200..300).contains(&status)));
    m.insert("body".into(), Value::Str(body));
    Value::Struct {
        name: "Response".into(),
        fields: Rc::new(RefCell::new(m)),
    }
}

fn do_request(req: ureq::Request, body: Option<&str>) -> (i64, String) {
    let resp = match body {
        Some(b) => req.set("Content-Type", "application/json").send_string(b),
        None => req.call(),
    };
    match resp {
        Ok(r) => {
            let status = r.status() as i64;
            (status, r.into_string().unwrap_or_default())
        }
        // ureq returns Err for status >= 400; extract the status when possible.
        Err(ureq::Error::Status(code, r)) => (code as i64, r.into_string().unwrap_or_default()),
        Err(e) => (0, format!("network error: {e}")),
    }
}

fn http(name: &str, args: &[Value], span: Span) -> Result<Value, RuntimeError> {
    match name {
        "get" => {
            let url = arg_str(args, 0, span)?;
            let (s, b) = do_request(ureq::get(&url), None);
            Ok(response_value(s, b))
        }
        "post_json" | "post" => {
            let url = arg_str(args, 0, span)?;
            let body = arg_str(args, 1, span)?;
            let (s, b) = do_request(ureq::post(&url), Some(&body));
            Ok(response_value(s, b))
        }
        "download" => {
            let url = arg_str(args, 0, span)?;
            let dest = arg_str(args, 1, span)?;
            let (s, b) = do_request(ureq::get(&url), None);
            let ok = (200..300).contains(&s) && std::fs::write(&dest, b).is_ok();
            Ok(Value::Bool(ok))
        }
        _ => Err(RuntimeError::new(
            format!("http::{name} not implemented"),
            span,
        )),
    }
}
