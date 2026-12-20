//! Resolve the exact standalone native text_data source surface.
//! Never replace a reserved import with a same-named project definition.
use mikasa_syntax::program::{parse_program, ImportKind, Item, Program};
use std::collections::HashSet;

const SOURCE: &str = include_str!("../../../../std/text_data_native.mika");
const EXPORTS: [&str; 3] = ["scalar_count", "utf8_to_bytes", "stable_unique_ints"];

fn is_text_data(item: &Item) -> bool {
    matches!(item, Item::Import { path, kind, .. }
        if !matches!(kind, ImportKind::File) && path.trim_matches(['\'', '"']) == "text_data")
}

pub(super) fn link(program: &mut Program, locked: bool) -> Result<(), String> {
    let imports: Vec<_> = program
        .items
        .iter()
        .filter(|item| is_text_data(item))
        .collect();
    if imports.is_empty() {
        return Ok(());
    }
    if locked {
        return Err("text_data bundled source is not supported by native source locks".into());
    }
    let mut selected = HashSet::new();
    for item in imports {
        let Item::Import {
            kind: ImportKind::Items(names),
            ..
        } = item
        else {
            return Err("text_data host library requires named imports in direct native".into());
        };
        for name in names {
            if !EXPORTS.contains(&name.as_str()) {
                return Err(format!(
                    "text_data host library: direct native does not support `{name}`"
                ));
            }
            selected.insert(name.clone());
        }
    }
    if selected.is_empty() {
        return Err("text_data host library requires named imports in direct native".into());
    }
    for item in &program.items {
        if let Item::Function { name, .. } = item {
            if selected.contains(name) {
                return Err(format!(
                    "text_data host library: cannot shadow import `{name}`"
                ));
            }
        }
    }
    let source = parse_program(SOURCE);
    if !source.errors.is_empty() {
        return Err(format!(
            "invalid bundled text_data native source: {:?}",
            source.errors
        ));
    }
    program.items.retain(|item| !is_text_data(item));
    program.items.extend(
        source
            .items
            .into_iter()
            .filter(|item| matches!(item, Item::Function { name, .. } if selected.contains(name))),
    );
    Ok(())
}
