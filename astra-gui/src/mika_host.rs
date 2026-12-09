//! Generic Mikasa GUI host: UI `.mika` + sibling `backend.mika` via Astra.
//!
//! Contract (all optional except that at least `gui_seed` or UI defaults exist):
//! - `gui_seed() -> String` JSON object of initial signal values
//! - `gui_watch() -> String` comma-separated int signal names to watch
//! - `gui_on(event, state_json) -> String` JSON patch (signal updates)
//! - `gui_poll(state_json) -> String` JSON patch each tick
//!
//! Host-only actions in a patch:
//! `{"__host":"pick_folder","__into":"cwd"}` — OS folder dialog via `rfd`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use astra_vm::interp::Interpreter;
use astra_vm::loader;
use astra_vm::value::Value;
use mui_runtime::Reactive;

pub struct MikaBackend {
    interp: Interpreter,
    backend_path: PathBuf,
}

impl MikaBackend {
    pub fn load(backend_path: &Path) -> Result<Self, String> {
        let resolved = loader::resolve_runnable_wasm(backend_path).map_err(|e| e.to_string())?;
        let mut interp = Interpreter::new();
        for m in &resolved.wasm_modules {
            interp
                .register_wasm_bytes(&m.names, &m.bytes)
                .map_err(|e| e.to_string())?;
        }
        for imp in &resolved.rs_imports {
            let rt = astra_vm::wasm::WasmRuntime::from_rs_named(&imp.rs_path, &imp.names)
                .map_err(|e| e.to_string())?;
            interp.register_wasm(&imp.names, Rc::new(RefCell::new(rt)));
        }
        interp
            .run_program(&resolved.program)
            .map_err(|e| e.message.clone())?;
        Ok(Self {
            interp,
            backend_path: backend_path.to_path_buf(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.backend_path
    }

    fn call_str(&mut self, name: &str, args: Vec<Value>) -> Result<String, String> {
        if !self.interp.has_fn(name) {
            return Ok(String::new());
        }
        match self.interp.call_fn(name, args) {
            Ok(Value::Str(s)) => Ok(s),
            Ok(other) => Ok(other.to_string()),
            Err(e) => Err(e.message),
        }
    }

    pub fn gui_seed(&mut self) -> HashMap<String, String> {
        match self.call_str("gui_seed", vec![]) {
            Ok(s) if !s.is_empty() => parse_flat_json_object(&s),
            _ => HashMap::new(),
        }
    }

    pub fn gui_watch(&mut self) -> Vec<String> {
        match self.call_str("gui_watch", vec![]) {
            Ok(s) if !s.is_empty() => s
                .split(',')
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect(),
            _ => Vec::new(),
        }
    }

    pub fn gui_on(&mut self, event: &str, state_json: &str) -> Result<String, String> {
        self.call_str(
            "gui_on",
            vec![Value::Str(event.into()), Value::Str(state_json.into())],
        )
    }

    pub fn gui_poll(&mut self, state_json: &str) -> Result<String, String> {
        self.call_str("gui_poll", vec![Value::Str(state_json.into())])
    }
}

/// Resolve `backend.mika` next to the UI document (or `ASTRA_BACKEND_PATH`).
pub fn sibling_backend(ui_path: &Path) -> PathBuf {
    if let Ok(p) = std::env::var("ASTRA_BACKEND_PATH") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    ui_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("backend.mika")
}

pub fn state_json(r: &Reactive) -> String {
    let vals = r.values();
    let mut parts = Vec::with_capacity(vals.len());
    for (k, v) in vals {
        let escaped = escape_json(&v);
        // Prefer bare numbers when the signal is an int.
        if r.get(&k).is_some() && v.parse::<i64>().is_ok() {
            parts.push(format!("\"{k}\":{v}"));
        } else if v == "true" || v == "false" {
            parts.push(format!("\"{k}\":{v}"));
        } else {
            parts.push(format!("\"{k}\":\"{escaped}\""));
        }
    }
    format!("{{{}}}", parts.join(","))
}

pub fn apply_patch(r: &Reactive, patch: &str) -> Option<HostAction> {
    let map = parse_flat_json_object(patch);
    let mut action = None;
    if let (Some(host), into) = (map.get("__host"), map.get("__into")) {
        if host == "pick_folder" {
            action = Some(HostAction::PickFolder {
                into: into.cloned().unwrap_or_else(|| "cwd".into()),
            });
        }
    }
    for (k, v) in &map {
        if k.starts_with("__") {
            continue;
        }
        if let Ok(n) = v.parse::<i32>() {
            // Prefer int slot when the signal exists as int.
            if r.get(k).is_some() {
                r.set_int(k, n);
                continue;
            }
        }
        if v == "true" || v == "false" {
            if r.get(k).is_some() {
                r.set_int(k, if v == "true" { 1 } else { 0 });
                continue;
            }
        }
        r.set_str(k, v);
    }
    action
}

#[derive(Debug, Clone)]
pub enum HostAction {
    PickFolder { into: String },
}

pub fn run_host_action(r: &Reactive, action: HostAction) {
    match action {
        HostAction::PickFolder { into } => {
            if let Some(path) = rfd::FileDialog::new().pick_folder() {
                r.set_str(&into, &path.to_string_lossy());
            }
        }
    }
}

fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out
}

/// Minimal flat JSON object parser (`{"a":1,"b":"x"}`) — enough for gui patches.
pub fn parse_flat_json_object(s: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let t = s.trim();
    if !t.starts_with('{') {
        return out;
    }
    let mut i = 1;
    let b = t.as_bytes();
    while i < b.len() {
        while i < b.len()
            && ((b[i] as char).is_whitespace() || b[i] == b',')
        {
            i += 1;
        }
        if i >= b.len() || b[i] == b'}' {
            break;
        }
        if b[i] != b'"' {
            break;
        }
        i += 1;
        let key_start = i;
        while i < b.len() && b[i] != b'"' {
            if b[i] == b'\\' {
                i += 2;
                continue;
            }
            i += 1;
        }
        let key = t[key_start..i].to_string();
        i += 1;
        while i < b.len() && (b[i] as char).is_whitespace() {
            i += 1;
        }
        if i >= b.len() || b[i] != b':' {
            break;
        }
        i += 1;
        while i < b.len() && (b[i] as char).is_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            break;
        }
        let val = if b[i] == b'"' {
            i += 1;
            let mut v = String::new();
            while i < b.len() {
                if b[i] == b'\\' && i + 1 < b.len() {
                    match b[i + 1] as char {
                        'n' => v.push('\n'),
                        't' => v.push('\t'),
                        'r' => v.push('\r'),
                        c => v.push(c),
                    }
                    i += 2;
                    continue;
                }
                if b[i] == b'"' {
                    i += 1;
                    break;
                }
                v.push(b[i] as char);
                i += 1;
            }
            v
        } else {
            let start = i;
            while i < b.len() && b[i] != b',' && b[i] != b'}' {
                i += 1;
            }
            t[start..i].trim().to_string()
        };
        out.insert(key, val);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_flat_object() {
        let m = parse_flat_json_object(r#"{"status":"idle","acp_handle":3,"flag":true}"#);
        assert_eq!(m.get("status").map(String::as_str), Some("idle"));
        assert_eq!(m.get("acp_handle").map(String::as_str), Some("3"));
        assert_eq!(m.get("flag").map(String::as_str), Some("true"));
    }
}
