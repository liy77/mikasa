//! Astra backends do not yet implement threads, shared ownership,
//! locks or atomic memory ordering.
use mikasa_syntax::{
    ast::Span,
    program::{ImportKind, Item},
};

pub(crate) fn module_name(path: &str) -> Option<&str> {
    let path = path.trim_matches(['\'', '"']);
    let root = path.split("::").next().unwrap_or(path);
    matches!(root, "atomic" | "sync").then_some(root)
}

pub(crate) fn diagnostic(module: &str) -> String {
    format!("the `{module}` library requires the Mikasa Rust backend; Astra VM, direct native, JIT and checked ownership do not support its concurrency primitives")
}

/// Inspect already-parsed programs as well as source-loader imports so a
/// bytecode producer cannot silently skip a reserved Rust-only import.
pub(crate) fn find_import(items: &[Item]) -> Option<(&str, Span)> {
    items.iter().find_map(|item| match item {
        Item::Import {
            path, kind, span, ..
        } if !matches!(kind, ImportKind::File) => module_name(path).map(|module| (module, *span)),
        Item::Impl { items, .. } | Item::Trait { items, .. } => find_import(items),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikasa_syntax::program::parse_program;
    use std::path::Path;

    #[test]
    fn rust_concurrency_imports_are_rejected_even_when_unused() {
        for module in ["atomic", "sync", "sync::mpsc"] {
            let source = format!("import {{ Unused }} from {module}\nfunc main() {{}}");
            let expected = diagnostic(module_name(module).unwrap());
            let program = parse_program(&source);
            assert!(program.errors.is_empty(), "{:?}", program.errors);
            assert_eq!(
                crate::loader::resolve_source(&source, Path::new("main.mika"))
                    .err()
                    .unwrap(),
                expected
            );
            assert_eq!(
                crate::interp::Interpreter::new()
                    .run_program(&program)
                    .unwrap_err()
                    .message,
                expected
            );
            assert_eq!(
                crate::native_contract::prepare(&program).err().unwrap(),
                expected
            );
            assert_eq!(
                crate::bytecode::check_portable_imports(&program.items).unwrap_err(),
                expected
            );
            let crafted = crate::bytecode::compile(&program.items, &[]);
            assert_eq!(crate::bytecode::load(&crafted).unwrap_err(), expected);
        }
    }

    #[test]
    fn project_paths_are_not_reserved_concurrency_modules() {
        for path in ["./atomic", "./sync.mika", "crate::sync", "atomicity"] {
            assert!(module_name(path).is_none());
        }
    }
}
