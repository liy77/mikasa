//! Link the concrete checked time API and seal OS calls for direct AOT.
use crate::native_ir::Scalar;
use crate::native_time::TimeOp;
use mikasa_syntax::{
    expr::{Expr, ExprKind, Stmt},
    program::{parse_program, ImportKind, Item, Program},
};
use std::collections::HashSet;

const SOURCE: &str = include_str!("../../../../std/time_native.mika");

// Only selected exports and their dependencies are appended; unused clocks
// and sleeps therefore do not add OS imports.
const EXPORTS: &[(&str, &[&str])] = &[
    ("Duration", &[]),
    ("Instant", &[]),
    ("SystemTime", &[]),
    (
        "duration_from_nanos",
        &["Duration", "__astra_time_nonnegative"],
    ),
    (
        "duration_from_millis",
        &["Duration", "__astra_time_nonnegative"],
    ),
    (
        "duration_from_secs",
        &["Duration", "__astra_time_nonnegative"],
    ),
    (
        "duration_as_nanos",
        &["Duration", "__astra_time_nonnegative"],
    ),
    (
        "duration_as_millis",
        &["Duration", "__astra_time_nonnegative"],
    ),
    (
        "duration_as_secs",
        &["Duration", "__astra_time_nonnegative"],
    ),
    ("duration_add", &["Duration", "__astra_time_nonnegative"]),
    ("duration_sub", &["Duration", "__astra_time_nonnegative"]),
    ("instant_now", &["Instant", "mono_nanos"]),
    (
        "instant_elapsed",
        &[
            "Instant",
            "Duration",
            "mono_nanos",
            "__astra_time_nonnegative",
        ],
    ),
    (
        "instant_duration_since",
        &["Instant", "Duration", "__astra_time_nonnegative"],
    ),
    (
        "instant_add",
        &["Instant", "Duration", "__astra_time_nonnegative"],
    ),
    ("system_time_now", &["SystemTime", "now_nanos"]),
    (
        "system_time_since_epoch",
        &["SystemTime", "Duration", "__astra_time_nonnegative"],
    ),
    (
        "system_time_duration_since",
        &["SystemTime", "Duration", "__astra_time_nonnegative"],
    ),
    (
        "sleep_duration",
        &["Duration", "sleep_nanos", "__astra_time_nonnegative"],
    ),
    (
        "iso8601",
        &[
            "__astra_time_pad4",
            "__astra_time_pad2",
            "__astra_time_nonnegative",
        ],
    ),
    ("now_iso", &["iso8601", "now_secs"]),
    ("__astra_time_digit", &["__astra_time_nonnegative"]),
    ("__astra_time_pad2", &["__astra_time_digit"]),
    ("__astra_time_pad4", &["__astra_time_pad2"]),
];

const TYPES: &[(&str, &[&str])] = &[
    (
        "Duration",
        &[
            "duration_from_nanos",
            "duration_from_millis",
            "duration_from_secs",
            "duration_as_nanos",
            "duration_as_millis",
            "duration_as_secs",
        ],
    ),
    (
        "Instant",
        &["instant_now", "instant_elapsed", "instant_duration_since"],
    ),
    (
        "SystemTime",
        &["system_time_now", "system_time_since_epoch"],
    ),
];

fn is_time(item: &Item) -> bool {
    matches!(item, Item::Import {path, kind, ..}
        if !matches!(kind, ImportKind::File) && path.trim_matches(['\'', '"']) == "time")
}

fn is_public(name: &str) -> bool {
    !name.starts_with("__astra_time_")
        && (TimeOp::ALL.iter().any(|op| op.export() == name)
            || EXPORTS.iter().any(|(export, _)| *export == name))
}

fn add_deps(name: &str, selected: &mut HashSet<String>) {
    if !selected.insert(name.to_owned()) {
        return;
    }
    if let Some((_, dependencies)) = EXPORTS.iter().find(|(export, _)| *export == name) {
        for dependency in *dependencies {
            add_deps(dependency, selected);
        }
    }
}

pub(super) fn link(program: &mut Program, locked: bool) -> Result<bool, String> {
    link_for(program, locked, false)
}

pub(crate) fn link_host(program: &mut Program, jit: bool) -> Result<bool, String> {
    // Keep virtual clocks, fixtures and guarded VM time dispatch intact.
    if !jit && !program.items.iter().filter(|item|is_time(item)).any(|item|
        matches!(item, Item::Import {kind:ImportKind::Items(names),..} if names.iter().any(|name|!matches!(name.as_str(),"now_ms"|"now_nanos"|"now_secs"|"mono_ms"|"sleep_ms"|"sleep_secs"|"iso8601"|"now_iso")))) {return Ok(false)}
    link_for(program, false, true)
}
fn link_for(program: &mut Program, locked: bool, host: bool) -> Result<bool, String> {
    let imports: Vec<_> = program.items.iter().filter(|item| is_time(item)).collect();
    if imports.is_empty() {
        return Ok(false);
    }
    if locked {
        return Err(
            "time bundled native operations are not supported by native source locks".into(),
        );
    }
    let mut selected = HashSet::new();
    let mut explicit_types = HashSet::new();
    for item in imports {
        let Item::Import {
            kind: ImportKind::Items(names),
            ..
        } = item
        else {
            return Err("time host library requires named imports in direct native".into());
        };
        for name in names {
            if !is_public(name) {
                return Err(format!(
                    "time host library: direct native does not support '{name}'"
                ));
            }
            add_deps(name, &mut selected);
            if let Some((_, dependencies)) = TYPES.iter().find(|(ty, _)| *ty == name) {
                explicit_types.insert(name.clone());
                for dependency in *dependencies {
                    add_deps(dependency, &mut selected);
                }
            }
        }
    }
    if selected.is_empty() {
        return Err("time host library requires named imports in direct native".into());
    }
    for item in &program.items {
        let name = match item {
            Item::Function { name, .. }
            | Item::Struct { name, .. }
            | Item::Class { name, .. }
            | Item::Enum { name, .. }
            | Item::GenericFunction { name, .. } => name,
            _ => continue,
        };
        if selected.contains(name) || name.starts_with("__astra_time_") {
            return Err(format!("time host library: cannot shadow import '{name}'"));
        }
    }
    program.items.retain(|item| !is_time(item));
    for (index, op) in TimeOp::ALL.into_iter().enumerate() {
        if !selected.contains(op.export()) {
            continue;
        }
        let (parameters, result) = op.signature();
        let parameter_text = if parameters.is_empty() {
            ""
        } else {
            "value: int"
        };
        let result = if result == Scalar::Unit {
            "void"
        } else {
            "int"
        };
        if host {
            let arg = if parameters.is_empty() { "0" } else { "value" };
            let prefix = if result == "void" {
                "_used = "
            } else {
                "return "
            };
            let mut wrapper = parse_program(&format!(
                "func {result} {}({parameter_text}) {{ {prefix}native_service({},{arg},0,0,0) }}",
                op.export(),
                1640 + index
            ));
            if !wrapper.errors.is_empty() {
                return Err(format!("invalid hosted time operation {}", op.export()));
            }
            program.items.append(&mut wrapper.items);
            continue;
        }
        let mut wrapper = parse_program(&format!(
            "func {result} {}({parameter_text}) {{}}",
            op.export()
        ));
        if !wrapper.errors.is_empty() || wrapper.items.len() != 1 {
            return Err(format!("invalid trusted time binding for {}", op.export()));
        }
        let Item::Function { params, body, .. } = &mut wrapper.items[0] else {
            return Err("invalid trusted time binding".into());
        };
        let at = body.span;
        let ident = |name: &str| Expr::new(ExprKind::Ident(name.to_owned()), at);
        body.stmts.push(Stmt::Return {
            value: Some(Expr::new(
                ExprKind::Call {
                    callee: Box::new(ident(op.private())),
                    args: params.iter().map(|p| ident(&p.name)).collect(),
                    turbofish: None,
                },
                at,
            )),
            span: at,
        });
        program.items.append(&mut wrapper.items);
    }
    let mut source = parse_program(SOURCE);
    if !source.errors.is_empty() {
        return Err(format!(
            "invalid bundled time native source: {:?}",
            source.errors
        ));
    }
    source.items.retain(|item| match item {
        Item::Function { name, .. } | Item::Struct { name, .. } => selected.contains(name),
        Item::Impl { target, .. } => explicit_types.contains(target),
        _ => false,
    });
    program.items.extend(source.items);
    Ok(true)
}
