//! Reserved concurrency modules: generic Rust types versus sealed native
//! scalar APIs. Named imports are linked before interpretation or JIT compilation.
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
    if module == "atomic" {
        "this `atomic` import requires the Mikasa Rust backend; Native, VM and JIT accept named atomic bank functions".into()
    } else {
        format!("generic `{module}` imports require the Mikasa Rust backend; Native, VM and JIT support named synchronization functions")
    }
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

/// Checked standalone x86-64 subset. These operations are sealed by the
/// native CLI: VM and JIT link the public names through portable_host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NativeAtomicOp {
    Load,
    Store,
    Swap,
    FetchAdd,
    FetchSub,
    CompareExchange,
    Fence,
    LoadRelaxed,
    LoadAcquire,
    StoreRelaxed,
    StoreRelease,
    FetchAnd,
    FetchOr,
    FetchXor,
    FetchNand,
    FetchMin,
    FetchMax,
    CompareExchangeValue,
    FenceAcquire,
    FenceRelease,
    FenceAcqRel,
}

impl NativeAtomicOp {
    pub(crate) const CELLS: i64 = 64;
    pub(crate) const BANK_SIZE: u32 = Self::CELLS as u32 * 8;
    pub(crate) const ALL: [Self; 21] = [
        Self::Load,
        Self::Store,
        Self::Swap,
        Self::FetchAdd,
        Self::FetchSub,
        Self::CompareExchange,
        Self::Fence,
        Self::LoadRelaxed,
        Self::LoadAcquire,
        Self::StoreRelaxed,
        Self::StoreRelease,
        Self::FetchAnd,
        Self::FetchOr,
        Self::FetchXor,
        Self::FetchNand,
        Self::FetchMin,
        Self::FetchMax,
        Self::CompareExchangeValue,
        Self::FenceAcquire,
        Self::FenceRelease,
        Self::FenceAcqRel,
    ];

    pub(crate) fn export(self) -> &'static str {
        match self {
            Self::Load => "atomic_load",
            Self::Store => "atomic_store",
            Self::Swap => "atomic_swap",
            Self::FetchAdd => "atomic_fetch_add",
            Self::FetchSub => "atomic_fetch_sub",
            Self::CompareExchange => "atomic_compare_exchange",
            Self::Fence => "atomic_fence",
            Self::LoadRelaxed => "atomic_load_relaxed",
            Self::LoadAcquire => "atomic_load_acquire",
            Self::StoreRelaxed => "atomic_store_relaxed",
            Self::StoreRelease => "atomic_store_release",
            Self::FetchAnd => "atomic_fetch_and",
            Self::FetchOr => "atomic_fetch_or",
            Self::FetchXor => "atomic_fetch_xor",
            Self::FetchNand => "atomic_fetch_nand",
            Self::FetchMin => "atomic_fetch_min",
            Self::FetchMax => "atomic_fetch_max",
            Self::CompareExchangeValue => "atomic_compare_exchange_value",
            Self::FenceAcquire => "atomic_fence_acquire",
            Self::FenceRelease => "atomic_fence_release",
            Self::FenceAcqRel => "atomic_fence_acq_rel",
        }
    }

    pub(crate) fn private(self) -> &'static str {
        match self {
            Self::Load => "<native atomic load>",
            Self::Store => "<native atomic store>",
            Self::Swap => "<native atomic swap>",
            Self::FetchAdd => "<native atomic fetch add>",
            Self::FetchSub => "<native atomic fetch sub>",
            Self::CompareExchange => "<native atomic compare exchange>",
            Self::Fence => "<native atomic fence>",
            Self::LoadRelaxed => "<native atomic load relaxed>",
            Self::LoadAcquire => "<native atomic load acquire>",
            Self::StoreRelaxed => "<native atomic store relaxed>",
            Self::StoreRelease => "<native atomic store release>",
            Self::FetchAnd => "<native atomic fetch and>",
            Self::FetchOr => "<native atomic fetch or>",
            Self::FetchXor => "<native atomic fetch xor>",
            Self::FetchNand => "<native atomic fetch nand>",
            Self::FetchMin => "<native atomic fetch min>",
            Self::FetchMax => "<native atomic fetch max>",
            Self::CompareExchangeValue => "<native atomic compare exchange value>",
            Self::FenceAcquire => "<native atomic fence acquire>",
            Self::FenceRelease => "<native atomic fence release>",
            Self::FenceAcqRel => "<native atomic fence acq rel>",
        }
    }

    pub(crate) fn from_private(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|op| op.private() == name)
    }

    pub(crate) fn supported_import(kind: &ImportKind) -> bool {
        matches!(kind, ImportKind::Items(names)
            if !names.is_empty() && names.iter().all(|name| Self::ALL.iter().any(|op| op.export() == name)))
    }

    pub(crate) fn params(self) -> &'static [&'static str] {
        match self {
            Self::Load | Self::LoadRelaxed | Self::LoadAcquire => &["index"],
            Self::Fence | Self::FenceAcquire | Self::FenceRelease | Self::FenceAcqRel => &[],
            Self::CompareExchange | Self::CompareExchangeValue => &["index", "expected", "value"],
            _ => &["index", "value"],
        }
    }

    pub(crate) fn signature(
        self,
    ) -> (
        &'static [crate::native_ir::Scalar],
        crate::native_ir::Scalar,
    ) {
        use crate::native_ir::Scalar::{Bool, Int, Unit};
        match self {
            Self::Load | Self::LoadRelaxed | Self::LoadAcquire => (&[Int], Int),
            Self::Store | Self::StoreRelaxed | Self::StoreRelease => (&[Int, Int], Unit),
            Self::Fence | Self::FenceAcquire | Self::FenceRelease | Self::FenceAcqRel => {
                (&[], Unit)
            }
            Self::CompareExchange => (&[Int, Int, Int], Bool),
            Self::CompareExchangeValue => (&[Int, Int, Int], Int),
            _ => (&[Int, Int], Int),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikasa_syntax::program::parse_program;
    use std::path::Path;

    #[test]
    fn rust_concurrency_imports_are_rejected_even_when_unused() {
        for module in ["atomic", "sync", "sync::mpsc"] {
            let expected = diagnostic(module_name(module).unwrap());
            let source = if module.contains("::") {
                format!("import {{ Unused }} from {module}\nfunc main() {{}}")
            } else {
                format!("import {{ Unused }} from @{module}\nfunc main() {{}}")
            };
            let program = parse_program(&source);
            if !module.contains("::") {
                assert!(program.errors.is_empty(), "{:?}", program.errors);
                assert_eq!(
                    crate::loader::resolve_source(&source, Path::new("main.mika"))
                        .err()
                        .unwrap(),
                    expected
                );
            }
            assert_eq!(
                crate::interp::Interpreter::new()
                    .run_program(&program)
                    .unwrap_err()
                    .message,
                expected
            );
            let rejected = crate::native_contract::prepare(&program).err().unwrap();
            if module.contains("::") {
                // A bare built-in path is already a syntax error, which the
                // native contract reports before looking at the imports.
                let bare = mikasa_syntax::builtin_imports::bare_message(module).unwrap();
                assert!(rejected.ends_with(&bare), "{rejected}");
            } else {
                assert_eq!(rejected, expected);
            }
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
