//! Native/JIT import boundary for host standard libraries without checked lowering.
//!
//! The loader resolves pure source modules to local functions. A matching local
//! name alone must not be treated as proof that a reserved host module loaded.
use mikasa_syntax::program::{ImportKind, Item};

pub(super) fn reject_unsupported_imports(items: &[Item]) -> Result<(), String> {
    if let Some((module, _)) = crate::rust_only_concurrency::find_import(items) {
        return Err(crate::rust_only_concurrency::diagnostic(module));
    }
    for item in items {
        match item {
            Item::Import { path, kind, .. } if !matches!(kind, ImportKind::File) => {
                let module = path.trim_matches(['\'', '"']);
                if matches!(
                    module,
                    "json" | "csv_text" | "text_data" | "fs" | "http_guarded" | "time"
                ) {
                    return Err(format!(
                        "Astra direct native, JIT and checked ownership do not support the `{module}` host library"
                    ));
                }
            }
            Item::Impl { items, .. } | Item::Trait { items, .. } => {
                reject_unsupported_imports(items)?;
            }
            _ => {}
        }
    }
    Ok(())
}
