//! Reserved concurrency modules: generic Rust types versus sealed native
//! scalar APIs. Other Astra execution modes reject these imports.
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
        "this `atomic` import requires the Mikasa Rust backend; direct native only accepts named atomic bank functions, and VM, JIT and checked ownership do not support atomic imports".into()
    } else {
        format!("generic `{module}` imports require the Mikasa Rust backend; direct AOT supports named native scalar sync functions; VM, JIT and checked ownership reject concurrency imports")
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
/// native CLI: ordinary VM, bytecode, JIT and owned programs never link them.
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
}

impl NativeAtomicOp {
    pub(crate) const CELLS: i64 = 64;
    pub(crate) const BANK_SIZE: u32 = Self::CELLS as u32 * 8;
    pub(crate) const ALL: [Self; 11] = [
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
            Self::Fence => &[],
            Self::CompareExchange => &["index", "expected", "value"],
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
            Self::Fence => (&[], Unit),
            Self::CompareExchange => (&[Int, Int, Int], Bool),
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
