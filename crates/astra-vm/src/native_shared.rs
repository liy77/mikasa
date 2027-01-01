//! Classes are shared objects, but the static native backend copies records.
//! A function that changes an object it received would leave the caller's copy
//! untouched, so such a program is refused here and compiled another way.

use mikasa_syntax::program::{ClassMember, Item, Program};
use serde_json::Value;
use std::collections::HashSet;

/// The variable a place such as `a.b.c` starts at.
fn root(expr: &Value) -> Option<&str> {
    let kind = &expr["kind"];
    if let Some(name) = kind["Ident"].as_str() {
        return Some(name);
    }
    root(
        kind.get("Member")
            .or_else(|| kind.get("Index"))?
            .get("base")?,
    )
}

/// Whether `node` writes through one of `names`, directly or by a method in
/// `writers`.
fn writes(node: &Value, names: &HashSet<&str>, writers: &HashSet<String>) -> bool {
    match node {
        Value::Object(map) => {
            let assigned = map
                .get("Assign")
                .or_else(|| map.get("IncDec"))
                .and_then(|assign| assign.get("target"))
                .is_some_and(|target| {
                    target["kind"].get("Ident").is_none()
                        && root(target).is_some_and(|name| names.contains(name))
                });
            let called = map
                .get("Call")
                .and_then(|call| call["callee"]["kind"].get("Member"))
                .is_some_and(|member| {
                    member["field"]
                        .as_str()
                        .is_some_and(|name| writers.contains(name))
                        && root(&member["base"]).is_some_and(|name| names.contains(name))
                });
            assigned || called || map.values().any(|value| writes(value, names, writers))
        }
        Value::Array(items) => items.iter().any(|item| writes(item, names, writers)),
        _ => false,
    }
}

pub(crate) fn refuse(program: &Program) -> Result<(), String> {
    let mut classes = HashSet::new();
    let mut methods = Vec::new();
    for item in &program.items {
        let Item::Class { name, members, .. } = item else {
            continue;
        };
        classes.insert(name.as_str());
        for member in members {
            if let ClassMember::Method {
                name, params, body, ..
            } = member
            {
                let body = serde_json::to_value(body).map_err(|e| e.to_string())?;
                methods.push((name.clone(), params, body));
            }
        }
    }
    if classes.is_empty() {
        return Ok(());
    }
    // Methods that change `self`, including through another such method.
    let own = HashSet::from(["self"]);
    let mut writers = HashSet::new();
    loop {
        let before = writers.len();
        for (name, _, body) in &methods {
            if writes(body, &own, &writers) {
                writers.insert(name.clone());
            }
        }
        if writers.len() == before {
            break;
        }
    }
    let shared = |params: &[mikasa_syntax::program::Param], body: &Value| {
        let names: HashSet<&str> = params
            .iter()
            .filter(|param| {
                matches!(&param.ty, Some(mikasa_syntax::expr::Type::Named(ty, _))
                    if classes.contains(ty.as_str()))
            })
            .map(|param| param.name.as_str())
            .collect();
        !names.is_empty() && writes(body, &names, &writers)
    };
    let refusal = |name: &str| {
        Err(format!(
            "`{name}` changes an object it received; the static backend would change a copy"
        ))
    };
    for (name, params, body) in &methods {
        if shared(params, body) {
            return refusal(name);
        }
    }
    for item in &program.items {
        if let Item::Function {
            name, params, body, ..
        } = item
        {
            let body = serde_json::to_value(body).map_err(|e| e.to_string())?;
            if shared(params, &body) {
                return refusal(name);
            }
        }
    }
    Ok(())
}
