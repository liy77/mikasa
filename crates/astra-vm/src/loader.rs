//! Import resolution for Astra.
//!
//! - `import { f } from @std|http|fs|...` → native stdlib (resolved at runtime).
//! - `import { f } from mod` with a sibling `mod.mika` / `mod.crs` → parsed and
//!   **merged** into the program (recursive, with cycle guard).
//! - `import { f } from mod` with a sibling `mod.rs` → collected as
//!   [`RsImport`] for the wasm bridge (plain `pub fn` or `extern "C"`). The
//!   legacy [`LoadOutcome::NeedsCforge`] path remains for callers that don't
//!   collect Rust imports.
//! - `import { f } from "./crate"` selects a local Cargo library with explicit
//!   Wasm exports, without generating Rust wrappers.

use crate::owned_artifact::{self, Bundle, Capture};
use crate::{bytecode, native_lock::SourceTrace, watch::WatchFiles};
use mikasa_syntax::capabilities::{
    check_program_with_builtins, parse_for_check, strip_declarations, CapabilityDecl,
};
use mikasa_syntax::config::{filter_source, ConfigTarget};
use mikasa_syntax::visibility::{self, ModuleVisibility};
use mikasa_syntax::{
    portable_data, portable_std,
    program::{parse_native_program, parse_program, ImportKind, Item, Program},
};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Display;
use std::path::{Path, PathBuf};

/// The scope of the program's first file, next to the numbered scopes of its modules.
const ENTRY_SCOPE: usize = usize::MAX;

struct Visited<'target> {
    root: Option<&'target Path>,
    package_root: Option<PathBuf>,
    files: HashSet<PathBuf>,
    generic_exports: HashMap<PathBuf, Vec<String>>,
    local_exports: HashMap<PathBuf, ModuleVisibility>,
    entry_path: PathBuf,
    next_private_module: usize,
    module_modes: HashMap<PathBuf, bool>,
    textual_owners: HashMap<PathBuf, Option<usize>>,
    active_private_scope: Option<usize>,
    scope_names: HashMap<usize, BTreeMap<String, String>>,
    scope_items: HashMap<usize, Vec<usize>>,
    crate_private_names: HashMap<(PathBuf, String), String>,
    /// The file that has each exported name in the program's single table.
    export_owners: HashMap<String, PathBuf>,
    /// What each scope's imported names stand for.
    import_bindings: HashMap<(usize, String), String>,
    alias_targets: HashSet<String>,
    builtin_alias_targets: HashSet<String>,
    user_declarations: HashMap<String, u32>,
    /// Members the program declares, and whether it uses an old name of the library.
    own_members: std::collections::BTreeSet<String>,
    old_names: bool,
    root_generics: Vec<String>,
    bundled: HashMap<&'static str, BundledModule>,
    bundled_sources: Vec<&'static str>,
    bundled_walk: bool,
    /// Leave the libraries `native_cli::library` implements for that linker.
    direct_library: bool,
    /// Also replace the codecs of `@crypto`, which otherwise need a host.
    direct_codecs: bool,
    /// Lowering tried only for a program the established paths refused.
    extended: Option<crate::native_cli::extended::Seen>,
    /// Names a glob import of a bundled utility brought in.
    utility_globs: Vec<(&'static str, Vec<String>)>,
    cstd: Option<Vec<Option<Item>>>,
    target: ConfigTarget<'target>,
    declarations: Vec<CapabilityDecl>,
    declaration_paths: Vec<PathBuf>,
    imported_sources: Vec<(PathBuf, String)>,
    watched: Option<WatchFiles>,
    source_trace: Option<SourceTrace>,
    owned_files: Option<OwnedFiles<'target>>,
    deprecation_import_reads: bool,
    /// `watched` serves one run, not a watch: warnings may read what the program imports.
    single_run: bool,
}

enum OwnedFiles<'a> {
    Capture(Capture),
    Replay(&'a Bundle),
}

impl<'target> Visited<'target> {
    fn new(root: &'target Path, target: ConfigTarget<'target>) -> Self {
        Self {
            root: Some(root),
            package_root: None,
            files: HashSet::new(),
            generic_exports: HashMap::new(),
            local_exports: HashMap::new(),
            entry_path: root.to_path_buf(),
            next_private_module: 0,
            module_modes: HashMap::new(),
            textual_owners: HashMap::new(),
            active_private_scope: None,
            scope_names: HashMap::new(),
            scope_items: HashMap::new(),
            crate_private_names: HashMap::new(),
            export_owners: HashMap::new(),
            import_bindings: HashMap::new(),
            alias_targets: HashSet::new(),
            builtin_alias_targets: HashSet::new(),
            user_declarations: HashMap::new(),
            own_members: Default::default(),
            old_names: false,
            root_generics: Vec::new(),
            bundled: HashMap::new(),
            bundled_sources: Vec::new(),
            bundled_walk: false,
            direct_library: false,
            direct_codecs: false,
            extended: None,
            utility_globs: Vec::new(),
            cstd: None,
            target,
            declarations: Vec::new(),
            declaration_paths: Vec::new(),
            imported_sources: Vec::new(),
            watched: None,
            source_trace: None,
            owned_files: None,
            deprecation_import_reads: true,
            single_run: false,
        }
    }

    fn is_file(&mut self, path: &Path) -> bool {
        match &self.owned_files {
            Some(OwnedFiles::Capture(capture)) => return capture.canonical(path).is_some(),
            Some(OwnedFiles::Replay(bundle)) => return bundle.source(path).is_some(),
            None => {}
        }
        match &mut self.watched {
            Some(watch) => watch.probe(path),
            None => path.is_file(),
        }
    }

    /// Whether two files share a crate. The answer matters only for
    /// `pub(crate)` declarations, and then a cache must watch the manifests.
    fn same_crate(
        &mut self,
        importer: &Path,
        imported: &Path,
        info: Option<&ModuleVisibility>,
    ) -> bool {
        let matters = info.is_some_and(|info| {
            info.declarations
                .values()
                .any(|d| d.visibility == visibility::Visibility::Crate)
        });
        match &mut self.watched {
            Some(watch) if matters => {
                visibility::same_crate_probed(importer, imported, &mut |p| watch.probe(p))
            }
            _ => visibility::same_crate(importer, imported),
        }
    }

    fn canonical(&mut self, path: &Path) -> Option<PathBuf> {
        match &self.owned_files {
            Some(OwnedFiles::Capture(capture)) => return capture.canonical(path),
            Some(OwnedFiles::Replay(bundle)) => {
                bundle.source(path)?;
                return owned_artifact::relative_key(path).map(PathBuf::from);
            }
            None => {}
        }
        match &mut self.watched {
            Some(watch) => watch.canonical(path),
            None => path.canonicalize().ok(),
        }
    }

    fn read_file(&mut self, path: &Path) -> Result<Vec<u8>, String> {
        crate::build_cache::note(path);
        if let Some(owned) = &mut self.owned_files {
            let bytes = match owned {
                OwnedFiles::Capture(capture) => capture.read(path)?,
                OwnedFiles::Replay(bundle) => bundle
                    .source(path)
                    .ok_or_else(|| format!("owned artifact is missing source {}", path.display()))?
                    .as_bytes()
                    .to_vec(),
            };
            let source = std::str::from_utf8(&bytes)
                .map_err(|_| format!("{}: owned source is not UTF-8", path.display()))?;
            owned_artifact::validate_source_shape(source)?;
            return Ok(bytes);
        }
        if let Some(trace) = &mut self.source_trace {
            return trace.read_file(path);
        }
        let bytes = read(path)?;
        if let Some(watch) = &mut self.watched {
            watch.observe_read(path, &bytes);
        }
        Ok(bytes)
    }

    fn visit_file(&mut self, path: &Path) -> (PathBuf, bool) {
        // Don't canonicalize the root unless an actual source import reaches
        // the file resolver. If an import leads back to the root, skip it.
        if let Some(root) = self.root.take() {
            let canonical = self.canonical(root).unwrap_or_else(|| root.to_path_buf());
            if !self.root_generics.is_empty() {
                self.generic_exports
                    .insert(canonical.clone(), std::mem::take(&mut self.root_generics));
            }
            self.files.insert(canonical);
        }
        let canonical = self.canonical(path).unwrap_or_else(|| path.to_path_buf());
        let is_new = self.files.insert(canonical.clone());
        (canonical, is_new)
    }

    fn parse_user_source(
        &mut self,
        source: &str,
        path: &Path,
        record_user: bool,
    ) -> Result<Program, String> {
        if record_user
            && mikasa_syntax::tokenizer::tokenizer::Tokenizer::source_tokens(source)
                .any(|(token, _)| token.value.starts_with("__mika_private_"))
        {
            return Err(format!(
                "{}: reserved compiler private declaration prefix",
                path.display()
            ));
        }
        mikasa_syntax::property_wrappers::validate_original(source)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let expansion = mikasa_syntax::macros::expand_source(source)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        if record_user
            && mikasa_syntax::tokenizer::tokenizer::Tokenizer::source_tokens(&expansion.source)
                .any(|(token, _)| token.value.starts_with("__mika_private_"))
        {
            return Err(format!(
                "{}: reserved compiler private declaration prefix",
                path.display()
            ));
        }
        mikasa_syntax::property_wrappers::validate_original(&expansion.source)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let selected = filter_source(&expansion.source, self.target)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let lowered = mikasa_syntax::comptime::lower_source(&selected)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        // Deprecation is source metadata only; a frozen replay must never
        // inspect ambient files to reconstruct warnings.
        if record_user {
            let warned = mikasa_syntax::deprecated::emit(
                &lowered,
                path,
                self.target,
                self.deprecation_import_reads
                    && self.owned_files.is_none()
                    && self.source_trace.is_none()
                    && (self.watched.is_none() || self.single_run),
            );
            if let (true, Some(watch)) = (warned, &mut self.watched) {
                // A kept image would run without the warning.
                watch.observe_outside();
            }
        }
        let (source, declarations) =
            strip_declarations(&lowered).map_err(|e| format!("{}: {e}", path.display()))?;
        if !declarations.is_empty() {
            self.declaration_paths
                .extend(std::iter::repeat_n(path.to_path_buf(), declarations.len()));
            self.declarations.extend(declarations);
        }
        // Alias targets are retained separately from the execution AST, which
        // has already resolved them into the existing flat namespace.
        if record_user
            && source.contains("import")
            && source.contains("as")
            && mikasa_syntax::tokenizer::tokenizer::Tokenizer::source_tokens(&source).any(
                |(token, _)| {
                    token.kind == mikasa_syntax::tokenizer::kind::TokenKind::ModuleVar
                        && token.value == "as"
                },
            )
        {
            for item in mikasa_syntax::program::parse_diagnostics(&source).items {
                if let Item::Import {
                    kind: ImportKind::AliasedItems(bindings),
                    path,
                    ..
                } = item
                {
                    for binding in bindings.into_iter().filter(|b| b.alias.is_some()) {
                        if mikasa_syntax::builtin_catalog::get(&path).is_some() {
                            self.builtin_alias_targets.insert(binding.name.clone());
                        }
                        self.alias_targets.insert(binding.name);
                    }
                }
            }
        }
        let mapping = (lowered.len() == selected.len()).then_some(&expansion);
        let prepared = match &mut self.extended {
            Some(seen) if record_user && self.declarations.is_empty() => {
                crate::native_cli::extended::prepare(&source, seen)
                    .map_err(|e| format!("{}: {e}", path.display()))?
            }
            _ => None,
        };
        let mut program = if let (Some(text), Some(seen)) = (prepared, &mut self.extended) {
            let mut program = parse_checked_for(&text, path.display(), true, None, true)?;
            crate::native_cli::extended::imports(&mut program, seen)?;
            program
        } else {
            parse_checked_mapped(
                &source,
                path.display(),
                self.target.backend == "native",
                mapping,
            )?
        };
        if record_user {
            let mut own = Default::default();
            mikasa_syntax::old_names::declared(&program.items, &mut own);
            self.old_names |= mikasa_syntax::old_names::warn(&source, path, &own);
            mikasa_syntax::old_names::modernize_imports(&mut program);
            self.own_members.extend(own);
            for (name, _) in program
                .items
                .iter()
                .filter_map(mikasa_syntax::import_aliases::declaration_name)
            {
                *self.user_declarations.entry(name.to_owned()).or_default() += 1;
            }
        }
        Ok(program)
    }

    /// Names imported one by one, or all of them, into the scope being read.
    fn bind_names<'n>(
        &mut self,
        file: &Path,
        names: impl Iterator<Item = &'n String>,
    ) -> Result<(), String> {
        let scope = self.active_private_scope.unwrap_or(ENTRY_SCOPE);
        for name in names {
            let internal = self
                .crate_private_names
                .get(&(file.to_path_buf(), name.clone()))
                .cloned();
            let actual = internal.clone().unwrap_or_else(|| name.clone());
            let prior = self
                .import_bindings
                .insert((scope, name.clone()), actual.clone());
            if prior.is_some_and(|prior| prior != actual) {
                return Err(format!("conflicting private module binding {name:?}"));
            }
            if let Some(internal) = internal {
                let own = self.scope_names.entry(scope).or_default();
                own.insert(name.clone(), internal);
            }
        }
        Ok(())
    }

    /// `import { self } from crate::llm`: every export under `llm::`.
    fn bind_module(
        &mut self,
        module: &str,
        file: &Path,
        exports: &ModuleVisibility,
        same_crate: bool,
    ) {
        let last = module.rsplit([':', '/', '\\']).next().unwrap_or(module);
        let last = last.split('.').next().unwrap_or(last);
        let scope = self.active_private_scope.unwrap_or(ENTRY_SCOPE);
        for name in exports.declarations.keys() {
            if exports.is_exported(name, same_crate) {
                let actual = self
                    .crate_private_names
                    .get(&(file.to_path_buf(), name.clone()))
                    .unwrap_or(name)
                    .clone();
                let own = self.scope_names.entry(scope).or_default();
                own.insert(format!("{last}::{name}"), actual);
            }
        }
    }

    fn check_capabilities(&self, program: &Program, root: &Path) -> Result<(), String> {
        for name in &self.alias_targets {
            let count = self.user_declarations.get(name).copied().unwrap_or(0);
            if count > 1 || (count > 0 && self.builtin_alias_targets.contains(name)) {
                return Err(format!("aliased export {name:?} collides with another declaration in Astra's flat namespace"));
            }
        }
        if self.bundled_sources.contains(&portable_data::NAME) {
            // Astra merges source modules into a flat function namespace.
            // Reject a colliding declaration rather than let declaration order
            // silently replace the implementation behind a bundled import.
            let mut seen = HashSet::new();
            for item in &program.items {
                let Item::Function { name, .. } = item else {
                    continue;
                };
                if (portable_data::EXPORTS.contains(&name.as_str())
                    || portable_data::PRIVATE_HELPERS.contains(&name.as_str()))
                    && !seen.insert(name.as_str())
                {
                    return Err(format!(
                        "portable_data function {name:?} collides with a project declaration"
                    ));
                }
            }
        }
        if self.bundled_sources.contains(&URL_CHECKED_MODULE.name) {
            let mut seen = HashSet::new();
            for item in &program.items {
                let Item::Function { name, .. } = item else {
                    continue;
                };
                if (URL_CHECKED_MODULE.exports.contains(&name.as_str())
                    || name.starts_with("__url_checked_"))
                    && !seen.insert(name.as_str())
                {
                    return Err(format!(
                        "checked URL function {name:?} collides with a project declaration"
                    ));
                }
            }
        }
        for library in portable_std::LIBRARIES {
            if !self.bundled_sources.contains(&library.name) {
                continue;
            }
            let mut seen = HashSet::new();
            for item in &program.items {
                let name = match item {
                    Item::Function { name, .. }
                    | Item::Class { name, .. }
                    | Item::Struct { name, .. }
                    | Item::Enum { name, .. }
                    | Item::Const { name, .. }
                    | Item::TypeAlias { name, .. } => name,
                    _ => continue,
                };
                if (library.exports.contains(&name.as_str())
                    || library.private_helpers.contains(&name.as_str()))
                    && !seen.insert(name.as_str())
                {
                    return Err(format!(
                        "{} export {name:?} collides with a project declaration",
                        library.name
                    ));
                }
            }
        }
        for library in SERVICE_MODULES
            .iter()
            .chain(EASY_SERVICES.iter().map(|(_, module)| module))
        {
            if !self.bundled_sources.contains(&library.name) {
                continue;
            }
            let mut seen = HashSet::new();
            for item in &program.items {
                let name = match item {
                    Item::Function { name, .. }
                    | Item::Class { name, .. }
                    | Item::Struct { name, .. }
                    | Item::Enum { name, .. }
                    | Item::Trait { name, .. } => name,
                    _ => continue,
                };
                if library.exports.contains(&name.as_str()) && !seen.insert(name.as_str()) {
                    return Err(format!(
                        "{} export {name:?} collides with a project declaration",
                        library.name
                    ));
                }
            }
        }
        if self.bundled_sources.contains(&"native_c") {
            // The VM merges file imports into a flat namespace. Do not allow
            // a local declaration to replace a linked function or private C
            // dispatch helper after the source-level declaration checks.
            let mut counts = HashMap::<&str, usize>::new();
            let mut protected = HashSet::<&str>::from([
                "__mika_c_open",
                "__mika_c_bind",
                "__mika_c_text",
                "__mika_c_general",
                "__mika_c_read_text",
            ]);
            for item in &program.items {
                if let Item::Function { name, body, .. } = item {
                    *counts.entry(name.as_str()).or_default() += 1;
                    if matches!(body.stmts.first(), Some(mikasa_syntax::expr::Stmt::Let { name, .. }) if name == "__mika_link_lib")
                    {
                        protected.insert(name.as_str());
                    }
                }
            }
            for name in protected {
                if counts.get(name).copied() != Some(1) {
                    return Err(format!(
                        "C linked function or helper {name:?} collides with a project declaration"
                    ));
                }
            }
        }
        if self.bundled_sources.contains(&BUFFER_OBJECT.name) {
            let count = program.items.iter().filter(|item| matches!(item, Item::Class { name, .. } | Item::Struct { name, .. } if name == "Buffer")).count();
            let decoders = program.items.iter().filter(|item| matches!(item, Item::Function { name, .. } if name == "__mika_buffer_decode")).count();
            if count != 1 || decoders != 1 {
                return Err("Buffer object collides with a project declaration".into());
            }
        }
        if self.declarations.is_empty() {
            return Ok(());
        }
        // Reuse the same parser in verification mode, after cfg selection and
        // import resolution. The execution AST keeps its legacy semantics.
        // Ordinary programs pay no second parse or graph verification.
        let mut strict = parse_for_check(&program.source);
        for (path, source) in &self.imported_sources {
            let imported = parse_for_check(source);
            if let Some(error) = imported.errors.first() {
                return Err(format!(
                    "{}: capability verification @ {}..{}: {}",
                    path.display(),
                    error.span.start,
                    error.span.end,
                    error.message
                ));
            }
            strict.items.extend(imported.items);
        }
        // A named embedded module disappears from the execution imports
        // when its functions are merged. Keep an import in the strict graph
        // if the same name survives anywhere (e.g. a local shadow from a
        // different directory). This never grants trust to opaque aliases.
        if !self.bundled_sources.is_empty() {
            let inlined: Vec<_> = self
                .bundled_sources
                .iter()
                .copied()
                .filter(|module| {
                    !program.items.iter().any(|item| match item {
                        Item::Import { path, .. } => path.trim_matches(['\'', '"']) == *module,
                        _ => false,
                    })
                })
                .collect();
            strict.items.retain(|item| {
                !matches!(item, Item::Import { kind: ImportKind::Items(_), path, .. }
                    if inlined.contains(&path.trim_matches(['\'', '"'])))
            });
        }
        // A glob import names nothing in the source. Name what it brought,
        // so a private function of another module cannot answer for it.
        let mut named = HashSet::new();
        for (module, names) in &self.utility_globs {
            let names: Vec<String> = names
                .iter()
                .filter(|name| named.insert(name.as_str()))
                .cloned()
                .collect();
            strict.items.push(Item::Import {
                kind: ImportKind::Items(names),
                path: (*module).into(),
                span: Default::default(),
            });
        }
        let result = match (self.target.os, self.target.arch, self.target.backend) {
            ("linux", "x86_64", "native") => {
                use crate::native::StreamOp;
                check_program_with_builtins(&strict, &self.declarations, |name| {
                    StreamOp::named(name)
                        .map(StreamOp::capabilities)
                        .or_else(|| {
                            crate::native_ir::service::Op::named(name)
                                .map(|op| op.capabilities())
                                .or_else(|| private_op(name).then_some(&[][..]))
                        })
                })
            }
            ("windows", "x86_64", "native") => {
                use crate::native::StreamOp;
                check_program_with_builtins(&strict, &self.declarations, |name| {
                    StreamOp::named(name)
                        .filter(|op| op.standalone_windows())
                        .map(StreamOp::capabilities)
                        .or_else(|| {
                            crate::native_ir::service::Op::named(name)
                                .map(|op| op.capabilities())
                                .or_else(|| private_op(name).then_some(&[][..]))
                        })
                })
            }
            _ => check_program_with_builtins(&strict, &self.declarations, |name| {
                crate::native_ir::service::Op::named(name)
                    .map(|op| op.capabilities())
                    .or_else(|| private_op(name).then_some(&[][..]))
            }),
        };
        result.map_err(|error| {
            let source = error
                .function
                .as_ref()
                .and_then(|name| {
                    self.declarations
                        .iter()
                        .position(|decl| decl.function == *name)
                })
                .and_then(|index| self.declaration_paths.get(index))
                .map(PathBuf::as_path)
                .unwrap_or(root);
            format!("{}: {error}", source.display())
        })
    }
}

fn configured<'src>(
    source: &'src str,
    name: impl Display,
    target: ConfigTarget<'_>,
) -> Result<Cow<'src, str>, String> {
    filter_source(source, target).map_err(|e| format!("{name}: {e}"))
}

fn parse_checked(
    source: &str,
    name: impl Display,
    allow_native_default: bool,
) -> Result<Program, String> {
    parse_checked_mapped(source, name, allow_native_default, None)
}

fn parse_checked_mapped(
    source: &str,
    name: impl Display,
    allow_native_default: bool,
    mapping: Option<&mikasa_syntax::macros::Expansion<'_>>,
) -> Result<Program, String> {
    parse_checked_for(source, name, allow_native_default, mapping, false)
}

fn parse_checked_for(
    source: &str,
    name: impl Display,
    allow_native_default: bool,
    mapping: Option<&mikasa_syntax::macros::Expansion<'_>>,
    extended: bool,
) -> Result<Program, String> {
    if !allow_native_default {
        if let Some(span) = mikasa_syntax::derives::first_explicit(source) {
            let span = mapping.map_or(span, |m| m.original_span(span));
            return Err(format!(
                "{name}: {}..{}: {}",
                span.start,
                span.end,
                mikasa_syntax::derives::ASTRA_UNSUPPORTED
            ));
        }
    }
    let mut prog = parse_native_program(source);
    // Await syntax routes only to the checked source-library task API.
    // Import the language's internal wait helper along with Task; users do
    // not have to name it. The module loader rejects collisions after merge.
    use mikasa_syntax::tokenizer::{kind::TokenKind, tokenizer::Tokenizer};
    let await_token = Tokenizer::source_tokens(source).find(|(t, _)| {
        t.value == "await"
            && !matches!(
                t.kind,
                TokenKind::Comment | TokenKind::String | TokenKind::InterpolatedString
            )
    });
    if let (Some((_, range)), false) = (await_token, extended) {
        let imported = prog.items.iter_mut().find_map(|item| match item {
            Item::Import {
                path,
                kind: ImportKind::Items(names),
                ..
            } if matches!(
                path.trim_matches(['\'', '"']).trim_start_matches('@'),
                "async" | "task" | "tasks" | "native_tasks"
            ) && names.iter().any(|n| n == "Task") =>
            {
                Some(names)
            }
            _ => None,
        });
        let Some(names) = imported else {
            return Err(format!(
                "{name}: {}..{}: await requires import {{ Task }} from @async; implicit Tokio-style async needs --backend rust",
                range.start, range.end
            ));
        };
        for implicit in ["TaskResult", "await_task"] {
            if !names.iter().any(|n| n == implicit) {
                names.push(implicit.into());
            }
        }
    }
    if prog.errors.is_empty() {
        mikasa_syntax::repr::expand_astra(&mut prog).map_err(|error| {
            let span = mapping.map_or(error.span, |m| m.original_span(error.span));
            format!("{name}: {}..{}: {}", span.start, span.end, error.message)
        })?;
        if allow_native_default {
            crate::native_derives::expand(&mut prog).map_err(|error| format!("{name}: {error}"))?;
        }
        Ok(prog)
    } else {
        Err(prog
            .errors
            .iter()
            .map(|e| {
                let span = mapping.map_or(e.span, |m| m.original_span(e.span));
                format!(
                    "{name}: sintaxe @ {}..{}: {}",
                    span.start, span.end, e.message
                )
            })
            .collect::<Vec<_>>()
            .join("\n"))
    }
}

/// Resolution is per program and per selected target. An import graph may
/// mention the same bundled module many times, but its source has one parse.
/// Each selected item is moved into the merged AST at most once.
struct BundledModule {
    remaining: Vec<Option<Item>>,
    exports: HashSet<String>,
}

struct SourceModule {
    name: &'static str,
    label: &'static str,
    source: &'static str,
    exports: &'static [&'static str],
}

// Library code is compiled from Mikasa alongside the program. The entries
// are deliberately separate from VM utilities and checked for the AOT target.
const NATIVE_MODULES: &[SourceModule] = &[
    SourceModule {
        name: "csv",
        label: "bundled std/native/csv.mika",
        source: include_str!("../../../std/native/csv.mika"),
        exports: &["csv_rewrite"],
    },
    SourceModule {
        name: "native_base64",
        label: "bundled std/native/base64.mika",
        source: include_str!("../../../std/native/base64.mika"),
        exports: &["base64_encode_stream", "base64_decode_stream"],
    },
    SourceModule {
        name: "zlib",
        label: "bundled std/native/zlib.mika",
        source: include_str!("../../../std/native/zlib.mika"),
        exports: &["zlib_buffer_limit", "zlib_compress", "zlib_decompress"],
    },
];

fn merge_native_utility(
    module: &str,
    kind: &ImportKind,
    out: &mut Vec<Item>,
    visited: &mut Visited<'_>,
) -> Result<bool, String> {
    let Some(library) = NATIVE_MODULES.iter().find(|entry| entry.name == module) else {
        return Ok(false);
    };
    if visited.owned_files.is_some() {
        return Err(format!("{module} requires ordinary source execution"));
    }
    merge_source_library(library, kind, out, visited)?;
    Ok(true)
}

// The buffer facade addresses the checked byte bank for this execution.
const BUFFER_OBJECT: SourceModule = SourceModule {
    name: "buffer_object",
    label: "bundled std/buffer.mika",
    source: include_str!("../../../std/buffer.mika"),
    exports: &["Buffer"],
};

fn merge_buffer_object(out: &mut Vec<Item>, visited: &mut Visited<'_>) -> Result<(), String> {
    if visited.bundled_sources.contains(&BUFFER_OBJECT.name) {
        return Ok(());
    }
    merge_source_library(
        &BUFFER_OBJECT,
        &ImportKind::Items(vec!["Buffer".into()]),
        out,
        visited,
    )?;
    // Native/Cranelift use the existing validated text conversion machinery.
    // The VM, including checked ownership, reads a bounded UTF-8 bank range.
    let source = if visited.target.backend == "native" {
        r#"import { __mika_buffer_utf8 } from @text_data
func str __mika_buffer_decode(start: int, size: int) {
    mut bytes: Vec<int> = []
    for i in 0..size { bytes.push(native_byte_get(start+i)) }
    return __mika_buffer_utf8(bytes).unwrap()
}
"#
    } else {
        r#"func str __mika_buffer_decode(start: int, size: int) {
    return native_buffer_utf8(start,size)
}
"#
    };
    let label = Path::new("bundled std/Buffer UTF-8 adapter");
    let program = visited.parse_user_source(source, label, false)?;
    visited
        .imported_sources
        .push((label.to_path_buf(), program.source));
    out.extend(program.items);
    Ok(())
}

const EASY_SERVICES: &[(&str, SourceModule)] = &[
    (
        "native_path",
        SourceModule {
            name: "easy_path",
            label: "bundled std/native_easy_path.mika",
            source: include_str!("../../../std/native_easy_path.mika"),
            exports: &[
                "Path",
                "PathBuf",
                "path_join",
                "path_normalize",
                "path_parent",
                "path_basename",
                "path_stem",
                "path_extension",
                "path_is_absolute",
                "path_is_relative",
                "path_separator",
            ],
        },
    ),
    (
        "native_process",
        SourceModule {
            name: "easy_process",
            label: "bundled std/native_easy_process.mika",
            source: include_str!("../../../std/native_easy_process.mika"),
            exports: &["Command", "Child", "ProcessCapture"],
        },
    ),
    (
        "native_terminal",
        SourceModule {
            name: "easy_terminal",
            label: "bundled std/native_easy_terminal.mika",
            source: include_str!("../../../std/native_easy_terminal.mika"),
            exports: &["Terminal", "Color", "Style", "Key"],
        },
    ),
    (
        "native_uikit",
        SourceModule {
            name: "easy_uikit",
            label: "bundled std/native_easy_uikit.mika",
            source: include_str!("../../../std/native_easy_uikit.mika"),
            exports: &[
                "Window",
                "Scene3D",
                "Camera3D",
                "Material3D",
                "Shadow3D",
                "DesktopGlass",
                "desktop_glass",
                "SignalBridge",
                "SignalRead",
                "SignalText",
                "NamedSignalBridge",
                "Widget",
                "Text",
                "Button",
                "Input",
                "Rectangle",
                "TextArea",
                "Image",
                "Counter",
                "Toggle",
                "Slider",
                "Spacer",
                "Divider",
                "Checkbox",
                "ProgressBar",
                "Spinner",
                "ButtonEvent",
                "SliderEvent",
                "FlexSpacer",
                "StretchDivider",
                "Layout",
                "HStack",
                "VStack",
                "ZStack",
                "Align",
                "Color",
                "Anchor",
                "RadioButton",
                "Grid",
                "Scroll",
                "ListView",
                "TabBar",
                "TabItem",
                "Menu",
                "MenuItem",
                "SegmentedControl",
                "Segment",
                "NavBar",
                "NavItem",
                "GridView",
            ],
        },
    ),
    (
        "native_cpu",
        SourceModule {
            name: "easy_cpu",
            label: "bundled std/native_easy_cpu.mika",
            source: include_str!("../../../std/native_easy_cpu.mika"),
            exports: &["Cpu"],
        },
    ),
    (
        "native_pdf",
        SourceModule {
            name: "easy_pdf",
            label: "bundled std/native_easy_pdf.mika",
            source: include_str!("../../../std/native_easy_pdf.mika"),
            exports: &["PdfDocument"],
        },
    ),
    (
        "native_image",
        SourceModule {
            name: "easy_image",
            label: "bundled std/native_easy_image.mika",
            source: include_str!("../../../std/native_easy_image.mika"),
            exports: &[
                "Image",
                "Bitmap",
                "BitmapFormat",
                "ImageOptions",
                "ImageInfo",
                "ImageFormatId",
                "PngFilter",
                "JpegSampling",
            ],
        },
    ),
    (
        "native_gpu",
        SourceModule {
            name: "easy_gpu",
            label: "bundled std/native_easy_gpu.mika",
            source: include_str!("../../../std/native_easy_gpu.mika"),
            exports: &[
                "gpu_name_into",
                "gpu_driver_into",
                "gpu_upload_from",
                "gpu_download_into",
                "gpu_matmul_buffers",
                "GpuAdapter",
                "GpuDevice",
                "GpuBuffer",
            ],
        },
    ),
    (
        "native_tasks",
        SourceModule {
            name: "easy_tasks",
            label: "bundled std/native_easy_tasks.mika",
            source: include_str!("../../../std/native_easy_tasks.mika"),
            exports: &["Task", "TaskResult", "Promise", "await_task"],
        },
    ),
    (
        "native_events",
        SourceModule {
            name: "easy_events",
            label: "bundled std/native_easy_events.mika",
            source: include_str!("../../../std/native_easy_events.mika"),
            exports: &[
                "EventEmitter",
                "EventSubscription",
                "Event",
                "EventText",
                "EventBinary",
            ],
        },
    ),
    (
        "native_formats",
        SourceModule {
            name: "easy_formats",
            label: "bundled std/native_easy_formats.mika",
            source: include_str!("../../../std/native_easy_formats.mika"),
            exports: &["Document"],
        },
    ),
    (
        "native_ws",
        SourceModule {
            name: "easy_ws",
            label: "bundled std/native_easy_ws.mika",
            source: include_str!("../../../std/native_easy_ws.mika"),
            exports: &[
                "WebSocketServer",
                "WebSocket",
                "EventEmitter",
                "EventSubscription",
                "Event",
                "EventText",
                "EventBinary",
                "ws_open",
                "ws_listen_on",
                "ws_open_ca",
                "ws_open_headers",
                "ws_listen_secure",
                "ws_send_text_value",
                "ws_send_buffer",
                "ws_ping_buffer",
                "ws_pong_buffer",
                "ws_local_into",
                "ws_peer_into",
                "ws_path_into",
                "ws_close_with_reason",
                "request",
                "send",
                "ws_receive_into",
                "WsMessage",
            ],
        },
    ),
    (
        "native_pubsub",
        SourceModule {
            name: "easy_pubsub",
            label: "bundled std/native_easy_pubsub.mika",
            source: include_str!("../../../std/native_easy_pubsub.mika"),
            exports: &[
                "Publisher",
                "Subscriber",
                "pubsub_bind_on",
                "pubsub_connect_to",
                "pubsub_subscribe_to",
                "pubsub_unsubscribe_from",
                "pubsub_subscribe_buffer",
                "pubsub_publish_buffer",
                "pubsub_publish_bytes",
                "pubsub_local_into",
                "pubsub_peer_into",
                "pubsub_receive_into",
                "PubSubReceived",
                "PubSubMessage",
                "PubSubBinary",
            ],
        },
    ),
    (
        "native_math",
        SourceModule {
            name: "easy_math",
            label: "bundled std/native_easy_math.mika",
            source: include_str!("../../../std/native_easy_math.mika"),
            exports: &[
                "VectorF64",
                "VectorF32",
                "MatrixF64",
                "MatrixF32",
                "alloc_f64",
                "length_f64",
                "get_f64",
                "set_f64",
                "sum_f64",
                "mean_f64",
                "variance_f64",
                "sample_variance_f64",
                "stddev_f64",
                "min_f64",
                "max_f64",
                "norm_f64",
                "dot_f64",
                "distance_f64",
                "cosine_similarity_f64",
                "covariance_f64",
                "vector_add_f64",
                "vector_sub_f64",
                "vector_mul_f64",
                "vector_div_f64",
                "vector_scale_f64",
                "vector_normalize_f64",
                "matmul_f64",
                "transpose_f64",
                "fft_f64",
                "alloc_f32",
                "length_f32",
                "get_f32",
                "set_f32",
                "sum_f32",
                "mean_f32",
                "variance_f32",
                "sample_variance_f32",
                "stddev_f32",
                "min_f32",
                "max_f32",
                "norm_f32",
                "dot_f32",
                "distance_f32",
                "cosine_similarity_f32",
                "covariance_f32",
                "vector_add_f32",
                "vector_sub_f32",
                "vector_mul_f32",
                "vector_div_f32",
                "vector_scale_f32",
                "vector_normalize_f32",
                "matmul_f32",
                "transpose_f32",
                "fft_f32",
            ],
        },
    ),
    (
        "native_zip",
        SourceModule {
            name: "easy_zip",
            label: "bundled std/native_easy_zip.mika",
            source: include_str!("../../../std/native_easy_zip.mika"),
            exports: &[
                "ZipArchive",
                "ZipBuilder",
                "zip_create_single",
                "zip_create_text",
                "zip_count_buffer",
                "zip_verify_buffer",
                "zip_entry_info_into",
                "zip_entry_name_length",
                "zip_entry_size",
                "zip_entry_name_into",
                "zip_extract_into",
            ],
        },
    ),
    (
        "native_zlib_fast",
        SourceModule {
            name: "easy_zlib_fast",
            label: "bundled std/native_easy_zlib_fast.mika",
            source: include_str!("../../../std/native_easy_zlib_fast.mika"),
            exports: &[
                "Zlib",
                "Deflate",
                "zlib_fast_compress_into",
                "zlib_fast_decompress_into",
                "zlib_fast_compress_level_into",
                "deflate_compress_into",
                "deflate_decompress_into",
                "deflate_compress_level_into",
            ],
        },
    ),
    (
        "native_net",
        SourceModule {
            name: "easy_net",
            label: "bundled std/native_easy_net.mika",
            source: include_str!("../../../std/native_easy_net.mika"),
            exports: &[
                "TcpServer",
                "TcpSocket",
                "UdpSocket",
                "tcp_connect_to",
                "tcp_listen_on",
                "tcp_read_into",
                "tcp_write_from",
                "tcp_write_all_from",
                "tcp_read_exact_into",
                "udp_bind_on",
                "udp_connect_to",
                "udp_send_from",
                "udp_receive_into",
                "socket_local_into",
                "socket_peer_into",
            ],
        },
    ),
    (
        "native_io",
        SourceModule {
            name: "easy_io",
            label: "bundled std/native_easy_io.mika",
            source: include_str!("../../../std/native_easy_io.mika"),
            exports: &[
                "File",
                "Fs",
                "FileInfo",
                "Process",
                "file_open_path",
                "file_read_into",
                "file_write_from",
                "file_unlink_path",
                "dir_create_path",
                "stdout_write_from",
                "stdin_read_into",
                "stdin_pending",
                "env_get_into",
                "env_set_text",
                "write_file_buffer",
            ],
        },
    ),
    (
        "native_data",
        SourceModule {
            name: "easy_data",
            label: "bundled std/native_easy_data.mika",
            source: include_str!("../../../std/native_easy_data.mika"),
            exports: &[
                "Crypto",
                "Binary",
                "hmac_sha256_into",
                "sha256_buffer",
                "sha512_buffer",
                "hex_buffer",
                "base64_buffer",
                "random_buffer",
                "hex_decode_into",
                "base64_decode_into",
                "zlib_compress_into",
                "zlib_decompress_into",
                "x25519_public_buffer",
                "x25519_shared_buffer",
                "aes_gcm_seal_buffer",
                "aes_gcm_open_buffer",
                "aes_gcm_open_in_place",
                "aes_cbc_encrypt_buffer",
                "aes_cbc_decrypt_in_place",
                "hkdf_sha256_each_buffer",
                "aes_cbc_decrypt_each_buffer",
                "x3dh_seal_each_buffer",
                "seal_file_buffer",
                "open_file_buffer",
                "zlib_decompress_range_into",
                "hkdf_sha256_buffer",
                "xeddsa_sign_buffer",
                "xeddsa_verify_buffer",
                "sha1_buffer",
                "aes_ige_encrypt_buffer",
                "aes_ige_decrypt_buffer",
                "mod_pow_buffer",
                "gunzip_into",
                "pbkdf2_sha256_buffer",
                "aes_ctr_buffer",
            ],
        },
    ),
    (
        "native_http",
        SourceModule {
            name: "easy_http",
            label: "bundled std/native_easy_http.mika",
            source: include_str!("../../../std/native_easy_http.mika"),
            exports: &[
                "HttpRequest",
                "HttpServer",
                "ServerRequest",
                "HttpResponse",
                "http_request_url",
                "http_header_text",
                "http_set_body_buffer",
                "http_set_body_file",
                "http_send_to_file",
                "http_read_body_into",
                "http_add_root_buffer",
            ],
        },
    ),
    (
        "native_mqtt",
        SourceModule {
            name: "easy_mqtt",
            label: "bundled std/native_easy_mqtt.mika",
            source: include_str!("../../../std/native_easy_mqtt.mika"),
            exports: &[
                "MqttClient",
                "MqttReceived",
                "mqtt_connect_to",
                "mqtt_subscribe_topic",
                "mqtt_unsubscribe_topic",
                "mqtt_publish_buffer",
                "mqtt_poll_into",
            ],
        },
    ),
    (
        "native_quic",
        SourceModule {
            name: "easy_quic",
            label: "bundled std/native_easy_quic.mika",
            source: include_str!("../../../std/native_easy_quic.mika"),
            exports: &[
                "QuicEndpoint",
                "QuicConnection",
                "QuicStream",
                "quic_client_on",
                "quic_connect_to",
                "quic_local_into",
                "quic_read_into",
                "quic_write_from",
            ],
        },
    ),
    (
        "native_tls",
        SourceModule {
            name: "easy_tls",
            label: "bundled std/native_easy_tls.mika",
            source: include_str!("../../../std/native_easy_tls.mika"),
            exports: &[
                "TlsConfig",
                "TlsListener",
                "TlsStream",
                "tls_connect_to",
                "tls_read_into",
                "tls_write_from",
                "tls_add_root_buffer",
                "tls_local_into",
            ],
        },
    ),
    (
        "native_system",
        SourceModule {
            name: "easy_system",
            label: "bundled std/native_easy_system.mika",
            source: include_str!("../../../std/native_easy_system.mika"),
            exports: &[
                "System",
                "ProcessUsage",
                "FilesystemUsage",
                "Win32",
                "MacOS",
                "IOS",
                "Android",
                "Linux",
                "system_os_name",
                "system_os_version",
                "system_kernel_version",
                "system_hostname",
                "system_cpu_brand",
                "system_snapshot_json",
                "system_disks_json",
                "system_networks_json",
                "system_cpus_json",
                "system_current_directory",
                "system_temp_directory",
                "system_executable_path",
                "system_platform",
                "system_architecture",
            ],
        },
    ),
];

// Fixed-size geometry is standalone even when imported through @math.
// Keep it separate from hosted bank kernels so pure imports need no broker.
const GEOMETRY_MATH: SourceModule = SourceModule {
    name: "math_geometry",
    label: "bundled std/math_geometry.mika",
    source: include_str!("../../../std/math_geometry.mika"),
    exports: &[
        "Vec3F64",
        "QuaternionF64",
        "transform_point_f64",
        "geometry_f64_from_bits",
        "geometry_f64_bits",
    ],
};

const SERVICE_MODULES: &[SourceModule] = &[
    SourceModule {
        name: "native_kv",
        label: "bundled std/native_kv.mika",
        source: include_str!("../../../std/native_kv.mika"),
        exports: &["KvStore"],
    },
    SourceModule {
        name: "native_db",
        label: "bundled std/native_db.mika",
        source: include_str!("../../../std/native_db.mika"),
        exports: &["Db"],
    },
    SourceModule {
        name: "native_shared_int",
        label: "bundled std/native_shared_int.mika",
        source: include_str!("../../../std/native_shared_int.mika"),
        exports: &[
            "RcInt",
            "WeakInt",
            "CellInt",
            "RefCellInt",
            "IntBorrow",
            "IntAccess",
        ],
    },
    SourceModule {
        name: "native_path",
        label: "bundled std/native_path.mika",
        source: include_str!("../../../std/native_path.mika"),
        exports: &[
            "path_normalize_into",
            "path_parent_into",
            "path_basename_into",
            "path_stem_into",
            "path_extension_into",
            "path_join_into",
            "path_is_absolute_raw",
            "path_is_relative_raw",
            "path_separator_into",
        ],
    },
    SourceModule {
        name: "native_process",
        label: "bundled std/native_process.mika",
        source: include_str!("../../../std/native_process.mika"),
        exports: &[],
    },
    SourceModule {
        name: "native_terminal",
        label: "bundled std/native_terminal.mika",
        source: include_str!("../../../std/native_terminal.mika"),
        exports: &[],
    },
    SourceModule {
        name: "native_schema",
        label: "bundled std/native_schema.mika",
        source: include_str!("../../../std/native_schema.mika"),
        exports: &["Schema", "SchemaResult"],
    },
    SourceModule {
        name: "native_effect",
        label: "bundled std/native_effect.mika",
        source: include_str!("../../../std/native_effect.mika"),
        exports: &[
            "Effect",
            "EffectResult",
            "RetryPolicy",
            "Deadline",
            "EffectPlan",
            "EffectPair",
            "EffectList",
            "EffectBatch",
            "EffectRuntime",
            "Fx",
            "FxPlan",
            "FxFn",
            "FxBox",
            "FxHeap",
            "FxObject",
        ],
    },
    SourceModule {
        name: "native_ai",
        label: "bundled std/native_ai.mika",
        source: include_str!("../../../std/native_ai.mika"),
        exports: &["AiClient", "AiRequest", "AiResult", "AiStream"],
    },
    SourceModule {
        name: "native_uikit",
        label: "bundled std/native_uikit.mika",
        source: include_str!("../../../std/native_uikit.mika"),
        exports: &[],
    },
    SourceModule {
        name: "native_container",
        label: "bundled std/native_easy_container.mika",
        source: include_str!("../../../std/native_easy_container.mika"),
        exports: &[
            "ContainerEngine",
            "ContainerCommand",
            "ContainerResult",
            "ContainerPlan",
            "ContainerStats",
            "ContainerInspect",
        ],
    },
    SourceModule {
        name: "native_c",
        label: "bundled std/native_c.mika",
        source: include_str!("../../../std/native_c.mika"),
        exports: &[
            "CLibrary",
            "CI32",
            "CI64",
            "CF32",
            "CF64",
            "CVoid",
            "CF64I32",
            "CI32F64",
            "CFunction",
            "CMemory",
            "CCallback",
            "CBits",
        ],
    },
    SourceModule {
        name: "native_browser",
        label: "bundled std/native_browser.mika",
        source: include_str!("../../../std/native_browser.mika"),
        exports: &["Browser", "Page", "Locator", "BrowserValue"],
    },
    SourceModule {
        name: "native_js",
        label: "bundled std/native_js.mika",
        source: include_str!("../../../std/native_js.mika"),
        exports: &[
            "JavaScript",
            "JsResult",
            "JsModule",
            "JsValue",
            "require",
            "require_with_timeout",
        ],
    },
    SourceModule {
        name: "native_cpu",
        label: "bundled std/native_cpu.mika",
        source: include_str!("../../../std/native_cpu.mika"),
        exports: &[
            "cpu_refresh",
            "cpu_logical_count",
            "cpu_physical_count",
            "cpu_available_parallelism",
            "cpu_global_usage_bps",
            "cpu_core_usage_bps",
            "cpu_core_frequency_mhz",
            "cpu_core_name",
            "cpu_core_brand",
            "cpu_core_vendor",
            "cpu_architecture",
            "cpu_features_json",
            "cpu_snapshot_json",
            "cpu_core_json",
            "cpu_thread_affinity",
            "cpu_process_affinity",
            "cpu_pin",
            "cpu_set_affinity",
            "cpu_restore_affinity",
            "cpu_affinity_supported",
            "cpu_has_feature",
        ],
    },
    SourceModule {
        name: "native_pdf",
        label: "bundled std/native_pdf.mika",
        source: include_str!("../../../std/native_pdf.mika"),
        exports: &["pdf_create", "pdf_status", "pdf_close"],
    },
    SourceModule {
        name: "native_image",
        label: "bundled std/native_image.mika",
        source: include_str!("../../../std/native_image.mika"),
        exports: &[
            "image_create",
            "image_width",
            "image_height",
            "image_get_pixel",
            "image_set_pixel",
            "image_fill",
            "image_copy",
            "image_resize",
            "image_crop",
            "image_transform",
            "image_open",
            "image_save",
            "image_length",
            "image_close",
            "image_status",
            "image_from_rgba",
            "image_read_rgba",
            "image_write_rgba",
            "image_decode",
            "image_encode",
            "image_blur",
            "image_gaussian",
            "image_rotate",
            "image_composite",
            "image_mask",
            "image_mask_alpha",
            "image_brightness",
            "image_contrast",
            "image_opacity",
            "image_sepia",
            "image_threshold",
            "image_pixelate",
            "image_sharpen",
            "image_tint",
            "image_contain",
            "image_cover",
        ],
    },
    SourceModule {
        name: "native_gpu",
        label: "bundled std/native_gpu.mika",
        source: include_str!("../../../std/native_gpu.mika"),
        exports: &[
            "gpu_refresh",
            "gpu_count",
            "gpu_name",
            "gpu_vendor",
            "gpu_device_id",
            "gpu_backend",
            "gpu_type",
            "gpu_max_buffer",
            "gpu_max_binding",
            "gpu_max_workgroups",
            "gpu_max_invocations",
            "gpu_open",
            "gpu_close",
            "gpu_alloc",
            "gpu_upload",
            "gpu_download",
            "gpu_free",
            "gpu_add_f32",
            "gpu_mul_f32",
            "gpu_sub_f32",
            "gpu_div_f32",
            "gpu_copy",
            "gpu_wait",
            "gpu_size",
            "gpu_adapter_index",
            "gpu_matmul_f32",
            "gpu_driver",
        ],
    },
    SourceModule {
        name: "native_tasks",
        label: "bundled std/native_tasks.mika",
        source: include_str!("../../../std/native_tasks.mika"),
        exports: &[
            "task_sleep",
            "task_sum",
            "task_hash",
            "task_status",
            "task_wait",
            "task_cancel",
            "task_close",
            "task_select",
            "task_all",
            "task_promise",
            "task_resolve",
            "task_set_worker_limit",
            "task_active_workers",
            "task_worker_limit",
            "task_live_count",
            "task_reject",
        ],
    },
    SourceModule {
        name: "native_events",
        label: "bundled std/native_events.mika",
        source: include_str!("../../../std/native_events.mika"),
        exports: &[
            "event_create",
            "event_subscribe",
            "event_emit",
            "event_receive",
            "event_pending",
            "event_off",
            "event_unsubscribe",
            "event_close",
            "event_status",
            "event_pending_length",
            "event_dropped",
        ],
    },
    SourceModule {
        name: "native_ws",
        label: "bundled std/native_ws.mika",
        source: include_str!("../../../std/native_ws.mika"),
        exports: &[
            "ws_connect",
            "ws_connect_ca",
            "ws_listen",
            "ws_listen_tls",
            "ws_accept",
            "ws_send_text",
            "ws_send_binary",
            "ws_ping",
            "ws_pong",
            "ws_recv",
            "ws_pending_len",
            "ws_close",
            "ws_drop",
            "ws_local_addr",
            "ws_peer_addr",
            "ws_read_timeout",
            "ws_write_timeout",
            "ws_flush",
            "ws_status",
            "ws_path",
            "ws_connect_url",
            "ws_send_string",
            "ws_message_kind",
            "ws_message_close_code",
        ],
    },
    SourceModule {
        name: "native_math",
        label: "bundled std/native_math.mika",
        source: include_str!("../../../std/native_math.mika"),
        exports: &[
            "math_vector_descriptor",
            "math_matrix_descriptor",
            "math_bits",
            "math_from_bits",
            "math_write",
            "math_read",
            "math_scale_descriptor",
            "math_abs",
            "math_sqrt",
            "math_cbrt",
            "math_sin",
            "math_cos",
            "math_tan",
            "math_asin",
            "math_acos",
            "math_atan",
            "math_exp",
            "math_exp2",
            "math_ln",
            "math_log2",
            "math_log10",
            "math_floor",
            "math_ceil",
            "math_round",
            "math_trunc",
            "math_sinh",
            "math_cosh",
            "math_tanh",
            "math_expm1",
            "math_log1p",
            "math_pow",
            "math_atan2",
            "math_hypot",
            "math_log",
            "math_sum",
            "math_mean",
            "math_variance",
            "math_sample_variance",
            "math_stddev",
            "math_min",
            "math_max",
            "math_norm",
            "math_dot",
            "math_distance",
            "math_cosine_similarity",
            "math_covariance",
            "math_vector_add",
            "math_vector_sub",
            "math_vector_mul",
            "math_vector_div",
            "math_vector_scale",
            "math_vector_normalize",
            "math_matmul",
            "math_transpose",
            "math_fft",
            "math_bits_f32",
            "math_from_bits_f32",
            "math_write_f32",
            "math_read_f32",
            "math_scale_descriptor_f32",
            "math_abs_f32",
            "math_sqrt_f32",
            "math_cbrt_f32",
            "math_sin_f32",
            "math_cos_f32",
            "math_tan_f32",
            "math_asin_f32",
            "math_acos_f32",
            "math_atan_f32",
            "math_exp_f32",
            "math_exp2_f32",
            "math_ln_f32",
            "math_log2_f32",
            "math_log10_f32",
            "math_floor_f32",
            "math_ceil_f32",
            "math_round_f32",
            "math_trunc_f32",
            "math_sinh_f32",
            "math_cosh_f32",
            "math_tanh_f32",
            "math_expm1_f32",
            "math_log1p_f32",
            "math_pow_f32",
            "math_atan2_f32",
            "math_hypot_f32",
            "math_log_f32",
            "math_sum_f32",
            "math_mean_f32",
            "math_variance_f32",
            "math_sample_variance_f32",
            "math_stddev_f32",
            "math_min_f32",
            "math_max_f32",
            "math_norm_f32",
            "math_dot_f32",
            "math_distance_f32",
            "math_cosine_similarity_f32",
            "math_covariance_f32",
            "math_vector_add_f32",
            "math_vector_sub_f32",
            "math_vector_mul_f32",
            "math_vector_div_f32",
            "math_vector_scale_f32",
            "math_vector_normalize_f32",
            "math_matmul_f32",
            "math_transpose_f32",
            "math_fft_f32",
            "math_pi",
            "math_tau",
            "math_e",
            "math_lerp",
            "math_pi_f32",
            "math_tau_f32",
            "math_e_f32",
            "math_lerp_f32",
        ],
    },
    SourceModule {
        name: "native_formats",
        label: "bundled std/native_formats.mika",
        source: include_str!("../../../std/native_formats.mika"),
        exports: &[
            "json_doc_parse",
            "toml_doc_parse",
            "kson_doc_parse",
            "xml_doc_parse",
            "doc_input",
            "json_doc_parse_text",
            "toml_doc_parse_text",
            "kson_doc_parse_text",
            "xml_doc_parse_text",
            "doc_serialize",
            "doc_close",
            "doc_query",
            "doc_query_text",
            "doc_kind",
            "doc_len",
            "doc_child",
            "doc_key",
            "doc_scalar",
            "doc_set",
            "doc_set_text",
            "doc_remove",
            "doc_remove_text",
            "doc_append",
            "doc_append_text",
            "doc_format",
            "doc_has",
            "doc_has_text",
            "doc_int",
        ],
    },
    SourceModule {
        name: "native_buffer",
        label: "bundled std/native_buffer.mika",
        source: include_str!("../../../std/native_buffer.mika"),
        exports: &[
            "buffer_get",
            "buffer_set",
            "buffer_fill",
            "buffer_copy",
            "buffer_write_text",
            "buffer_write_i64",
            "buffer_read_i64",
        ],
    },
    SourceModule {
        name: "native_net",
        label: "bundled std/native_net.mika",
        source: include_str!("../../../std/native_net.mika"),
        exports: &[
            "tcp_connect",
            "tcp_listen",
            "tcp_accept",
            "tcp_read",
            "tcp_write",
            "tcp_shutdown",
            "socket_close",
            "local_addr",
            "peer_addr",
            "read_timeout",
            "write_timeout",
            "tcp_set_nodelay",
            "udp_bind",
            "udp_connect",
            "udp_send",
            "udp_recv",
            "udp_send_to",
            "udp_recv_from",
            "udp_set_broadcast",
            "socket_set_ttl",
            "tcp_peek",
            "udp_peek",
            "socket_nonblocking",
            "resolve",
            "socket_ttl",
            "tcp_nodelay",
            "udp_broadcast",
            "socket_clone",
            "tcp_write_all",
            "tcp_read_exact",
            "socket_take_error",
            "udp_join_multicast_v4",
            "udp_leave_multicast_v4",
            "udp_join_multicast_v6",
            "udp_leave_multicast_v6",
            "udp_set_multicast_loop_v4",
            "udp_multicast_loop_v4",
            "udp_set_multicast_loop_v6",
            "udp_multicast_loop_v6",
            "udp_set_multicast_ttl_v4",
            "udp_multicast_ttl_v4",
            "socket_read_timeout",
            "socket_write_timeout",
        ],
    },
    SourceModule {
        name: "native_io",
        label: "bundled std/native_io.mika",
        source: include_str!("../../../std/native_io.mika"),
        exports: &[
            "file_open",
            "file_read",
            "file_write_all",
            "file_seek",
            "file_flush",
            "io_close",
            "path_metadata",
            "file_metadata",
            "dir_create",
            "dir_list",
            "file_unlink",
            "dir_remove",
            "env_get",
            "env_set",
            "env_unset",
            "process_run",
            "process_status",
            "process_stdout",
            "process_stderr",
            "file_sync",
            "file_set_len",
            "file_rename",
            "file_copy",
            "process_output_len",
            "process_run_with_input",
            "stdin_read",
            "stdout_write",
            "stderr_write",
            "stdout_flush",
            "stderr_flush",
        ],
    },
    SourceModule {
        name: "crypto",
        label: "bundled std/crypto.mika",
        source: include_str!("../../../std/crypto.mika"),
        exports: &[
            "base64_encode",
            "base64_decode",
            "hex_encode",
            "hex_decode",
            "sha256",
            "sha512",
            "hmac_sha256",
            "crc32",
        ],
    },
    SourceModule {
        name: "native_data",
        label: "bundled std/native_data.mika",
        source: include_str!("../../../std/native_data.mika"),
        exports: &[
            "sha256",
            "sha512",
            "secure_random",
            "hmac_sha256",
            "hex_encode",
            "hex_decode",
            "base64_encode",
            "base64_decode",
            "zlib_compress",
            "zlib_decompress",
            "x25519",
            "aes_gcm_seal",
            "aes_gcm_open",
            "hkdf_sha256",
            "xeddsa_sign",
            "xeddsa_verify",
        ],
    },
    SourceModule {
        name: "native_zip",
        label: "bundled std/native_zip.mika",
        source: include_str!("../../../std/native_zip.mika"),
        exports: &[
            "zip_create",
            "zip_count",
            "zip_entry_info",
            "zip_entry_name",
            "zip_extract",
            "zip_verify",
        ],
    },
    SourceModule {
        name: "native_zlib_fast",
        label: "bundled std/native_zlib_fast.mika",
        source: include_str!("../../../std/native_zlib_fast.mika"),
        exports: &[
            "zlib_buffer_limit",
            "zlib_compress",
            "zlib_decompress",
            "zlib_compress_level",
            "deflate_compress",
            "deflate_decompress",
            "deflate_compress_level",
        ],
    },
    SourceModule {
        name: "native_mqtt",
        label: "bundled std/native_mqtt.mika",
        source: include_str!("../../../std/native_mqtt.mika"),
        exports: &[
            "mqtt_connect",
            "mqtt_disconnect",
            "mqtt_subscribe",
            "mqtt_unsubscribe",
            "mqtt_publish",
            "mqtt_poll",
            "mqtt_ping",
            "mqtt_reconnect",
            "mqtt_status",
            "mqtt_close",
        ],
    },
    SourceModule {
        name: "native_pubsub",
        label: "bundled std/native_pubsub.mika",
        source: include_str!("../../../std/native_pubsub.mika"),
        exports: &[
            "pubsub_bind",
            "pubsub_connect",
            "pubsub_subscribe",
            "pubsub_unsubscribe",
            "pubsub_publish",
            "pubsub_recv",
            "pubsub_local_addr",
            "pubsub_subscribers",
            "pubsub_close",
            "pubsub_peer_addr",
        ],
    },
    SourceModule {
        name: "native_quic",
        label: "bundled std/native_quic.mika",
        source: include_str!("../../../std/native_quic.mika"),
        exports: &[
            "quic_server",
            "quic_client",
            "quic_local_addr",
            "quic_connect",
            "quic_accept",
            "quic_remote_addr",
            "quic_endpoint_close",
            "quic_connection_close",
            "quic_open_bidi",
            "quic_accept_bidi",
            "quic_open_uni",
            "quic_accept_uni",
            "quic_write",
            "quic_read",
            "quic_finish",
            "quic_reset",
            "quic_stop",
            "quic_stream_close",
            "quic_datagram_send",
            "quic_datagram_read",
            "quic_datagram_max",
        ],
    },
    SourceModule {
        name: "native_tls",
        label: "bundled std/native_tls.mika",
        source: include_str!("../../../std/native_tls.mika"),
        exports: &[
            "tls_client_config",
            "tls_add_root",
            "tls_server_config",
            "tls_set_alpn",
            "tls_connect",
            "tls_listen",
            "tls_accept",
            "tls_read",
            "tls_write",
            "tls_shutdown",
            "tls_close",
            "tls_local_addr",
            "tls_peer_addr",
            "tls_read_timeout",
            "tls_write_timeout",
            "tls_alpn",
            "tls_version",
            "tls_cipher",
            "tls_flush",
            "tls_server_chain_config",
        ],
    },
    SourceModule {
        name: "native_system",
        label: "bundled std/native_system.mika",
        source: include_str!("../../../std/native_system.mika"),
        exports: &[
            "system_os_name_into",
            "system_os_version_into",
            "system_kernel_version_into",
            "system_hostname_into",
            "system_cpu_brand_into",
            "system_snapshot_json_into",
            "system_disks_json_into",
            "system_networks_json_into",
            "system_cpus_json_into",
            "system_memory_total",
            "system_memory_available",
            "system_memory_used",
            "system_memory_free",
            "system_swap_total",
            "system_swap_used",
            "system_uptime_seconds",
            "system_boot_time",
            "system_physical_cores",
            "system_logical_cores",
            "system_cpu_usage_basis_points",
            "system_refresh",
            "system_process_resident_memory",
            "system_process_virtual_memory",
            "system_permission_status",
            "system_request_permission",
            "system_process_usage_into",
            "system_filesystem_usage_into",
            "system_abi_id",
            "system_pointer_bits",
            "system_page_size",
            "system_thread_id",
            "win32_allocation_granularity",
            "win32_processor_architecture",
            "win32_tick_count_ms",
            "macos_machine_into",
            "ios_machine_into",
            "android_sdk_int",
            "linux_uid",
            "linux_gid",
            "win32_qpc_ticks",
            "win32_qpc_frequency",
            "win32_total_physical_memory",
            "win32_available_physical_memory",
            "linux_effective_uid",
            "linux_effective_gid",
            "linux_boottime_ns",
            "linux_load_1m_milli",
            "linux_load_5m_milli",
            "linux_load_15m_milli",
            "apple_physical_memory",
            "apple_logical_cpu_count",
            "apple_physical_cpu_count",
            "apple_uptime_raw_ns",
            "android_boottime_ns",
            "android_uid",
            "android_release_into",
            "android_abi_into",
            "wall_ns",
            "wall_ms",
            "monotonic_ns",
            "monotonic_ms",
            "system_sleep_ns",
            "system_sleep_ms",
            "process_id",
            "available_parallelism",
            "current_dir",
            "temp_dir",
            "current_exe",
            "platform",
            "architecture",
        ],
    },
    SourceModule {
        name: "native_http",
        label: "bundled std/native_http.mika",
        source: include_str!("../../../std/native_http.mika"),
        exports: &[
            "http_request",
            "http_append_header",
            "http_set_body",
            "http_set_timeout",
            "http_set_redirect_limit",
            "http_send",
            "http_status",
            "http_headers",
            "http_body_read",
            "http_close",
            "http_add_root",
            "http_final_url",
            "http_body_len",
            "http_start",
            "http_wait",
            "http_set_option",
            "http_append_body",
            "http_set_body_path",
            "http_download",
            "http_header_get",
            "http_set_proxy",
            "http_connect_ahead",
            "http_add_query",
            "http_add_form_field",
            "http_add_part",
            "http_read_line",
        ],
    },
];

const PORTABLE_DATA_MODULE: SourceModule = SourceModule {
    name: portable_data::NAME,
    label: "bundled std/portable_data.mika",
    source: portable_data::SOURCE,
    exports: portable_data::EXPORTS,
};

const URL_CHECKED_MODULE: SourceModule = SourceModule {
    name: "url_checked",
    label: "bundled std/url_checked.mika",
    source: include_str!("../../../std/url_checked.mika"),
    exports: &[
        "url_percent_encode",
        "url_percent_decode",
        "url_percent_encode_bytes",
        "url_percent_decode_bytes",
    ],
};

fn merge_source_library(
    library: &SourceModule,
    kind: &ImportKind,
    out: &mut Vec<Item>,
    visited: &mut Visited<'_>,
) -> Result<(), String> {
    let module = library.name;
    let ImportKind::Items(names) = kind else {
        return Err(format!(
            "import named functions from {module}, not a glob or alias"
        ));
    };
    if names.is_empty() {
        return Err(format!("import named functions from {module}"));
    }
    for name in names {
        if !library.exports.contains(&name.as_str()) {
            return Err(format!("{module} does not export `{name}`"));
        }
    }
    if !visited.bundled_sources.contains(&library.name) {
        let path = Path::new(library.label);
        let source = configured(library.source, library.label, visited.target)?;
        let program = visited.parse_user_source(&source, path, false)?;
        visited
            .imported_sources
            .push((path.to_path_buf(), program.source));
        // Fx is a compiler namespace, not a runtime record.
        out.extend(program.items.into_iter().filter(|item| {
            library.name != "native_effect"
                || !matches!(item, Item::Class { name, .. } if matches!(name.as_str(),"Fx"|"FxPlan"|"FxFn"|"FxBox"))
        }));
        visited.bundled_sources.push(library.name);
    }
    Ok(())
}

// These libraries are real Mikasa, not host commands. Resolve only bare names
// after sibling files, so an existing project with its own fd.mika still wins.
// Merge the selected functions plus their implementation blocks into the
// program before serialization; .ast artifacts do not need the source tree.
fn merge_utility(
    module: &str,
    kind: &ImportKind,
    out: &mut Vec<Item>,
    visited: &mut Visited<'_>,
) -> Result<bool, String> {
    // A scalar projection does not require materializing the vector of rows.
    if module == "awk"
        && matches!(kind, ImportKind::Items(names) if names.as_slice() == ["awk_field"])
    {
        const FIELD: SourceModule = SourceModule {
            name: "awk_field",
            label: "bundled std/awk_field.mika",
            source: include_str!("../../../std/awk_field.mika"),
            exports: &["awk_field"],
        };
        merge_buffer_object(out, visited)?;
        merge_source_library(&FIELD, kind, out, visited)?;
        return Ok(true);
    }
    let (module, src) = match module {
        "grep" => ("grep", include_str!("../../../std/grep.mika")),
        "awk" => ("awk", include_str!("../../../std/awk.mika")),
        "fd" => ("fd", include_str!("../../../std/fd.mika")),
        "du" => ("du", include_str!("../../../std/du.mika")),
        "jq" => ("jq", include_str!("../../../std/jq.mika")),
        _ => return Ok(false),
    };
    if matches!(kind, ImportKind::Alias(_)) {
        return Err(format!(
            "import named functions or * from {module}, not an alias"
        ));
    }
    if visited.direct_library {
        use crate::native_cli::library;
        let names = match kind {
            ImportKind::Items(names) => names.clone(),
            _ => library::exports(module),
        };
        if let Some(n) = names.iter().find(|n| !library::provides(module, n)) {
            return Err(format!("{module} does not export `{n}`"));
        }
        if matches!(kind, ImportKind::Glob) {
            visited.utility_globs.push((module, names.clone()));
        }
        out.push(library::marker(module, &names, Default::default()));
        return Ok(true);
    }
    if matches!(module, "fd" | "du") && !visited.bundled_walk {
        let label = "bundled std/walk.mika";
        let src = configured(
            include_str!("../../../std/walk.mika"),
            label,
            visited.target,
        )?;
        let walk = parse_checked(&src, label, visited.target.backend == "native")?;
        out.extend(walk.items);
        visited.bundled_walk = true;
    }
    let parsed = match visited.bundled.entry(module) {
        std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
        std::collections::hash_map::Entry::Vacant(entry) => {
            let label = format!("bundled std/{module}.mika");
            let src = configured(src, &label, visited.target)?;
            let program = parse_checked(&src, &label, visited.target.backend == "native")?;
            let mut exports = HashSet::new();
            let remaining = program
                .items
                .into_iter()
                .filter_map(|item| match &item {
                    Item::Function { name, .. } if exports.insert(name.clone()) => Some(Some(item)),
                    Item::Import { .. } | Item::Impl { .. } => Some(Some(item)),
                    _ => None,
                })
                .collect();
            entry.insert(BundledModule { remaining, exports })
        }
    };
    let wanted = match kind {
        ImportKind::Items(names) => {
            for n in names {
                if !parsed.exports.contains(n) {
                    return Err(format!("{module} does not export `{n}`"));
                }
            }
            Some(names)
        }
        _ => {
            let mut names: Vec<String> = parsed.exports.iter().cloned().collect();
            names.sort();
            visited.utility_globs.push((module, names));
            None
        }
    };
    parsed.remaining.retain_mut(|slot| {
        if matches!(slot, Some(Item::Function { name, .. }) if wanted.is_some_and(|names| !names.contains(name))) {
            return true;
        }
        out.extend(slot.take());
        false
    });
    Ok(true)
}

/// The `cstd` module source — the single source of truth, shared with cforge.
/// Bundled so Astra interprets the *same* code instead of duplicating it.
const CSTD_SRC: &str = include_str!("../../../std/cstd.mika");

/// `cstd` functions whose bodies use Rust-std builder/iterator chains (or `<<`
/// shifts) the interpreter can't walk — these stay implemented natively in
/// [`crate::stdlib`] and are NOT merged from the source.
pub(crate) const CSTD_NATIVE: &[&str] = &[
    "run",
    "list_dir",
    "append_file",
    "rand_int",
    // Long-lived process pipes (stdout/stderr line queues + stdin write).
    "proc_spawn",
    "proc_write_line",
    "proc_try_stdout",
    "proc_try_stderr",
    "proc_alive",
    "proc_kill",
    "which",
    // `astra run file -- …` trailing argv (native so we don't walk `.skip().collect()`).
    "args",
    // `std::env::var(...).unwrap_or_default()` — Result methods aren't walked yet.
    "env",
    // Rust lifetime/iterator adapters; the VM implements the same string
    // semantics directly without trying to interpret those adapter chains.
    "split_once",
    "split_words",
    "strip_prefix",
    "strip_suffix",
];

pub enum LoadOutcome {
    /// Program ready to interpret (local imports merged; native stdlib).
    Program(Program),
    /// There is a Rust import (a `.rs` file or Cargo manifest): use cforge.
    NeedsCforge { module: String, rs_path: PathBuf },
}

/// A Rust library imported as Wasm instead of delegating to cforge.
pub struct RsImport {
    pub names: Vec<String>,
    source: RsSource,
}

enum RsSource {
    Standalone(PathBuf),
    Cargo(PathBuf),
}

impl RsImport {
    pub fn path(&self) -> &Path {
        match &self.source {
            RsSource::Standalone(path) | RsSource::Cargo(path) => path,
        }
    }

    pub fn is_cargo(&self) -> bool {
        matches!(self.source, RsSource::Cargo(_))
    }

    pub fn compile_wasm(&self) -> Result<Vec<u8>, String> {
        match &self.source {
            RsSource::Standalone(path) => crate::wasm::compile_rs_to_wasm_named(path, &self.names),
            RsSource::Cargo(path) => crate::wasm::compile_cargo_to_wasm(path, &self.names),
        }
    }

    pub fn load_wasm(&self) -> Result<crate::wasm::WasmRuntime, String> {
        match &self.source {
            RsSource::Standalone(path) => {
                crate::wasm::WasmRuntime::from_rs_named(path, &self.names)
            }
            RsSource::Cargo(path) => crate::wasm::load_cargo_wasm(path, &self.names),
        }
    }
}

/// The fully-resolved input to run: the (Mikasa) program, plus the Rust to run
/// via wasm — either as Rust libraries still to compile ([`RsImport`]) or as
/// already-compiled modules embedded in a `.loy` ([`bytecode::WasmModule`]).
pub struct Resolved {
    pub program: Program,
    pub rs_imports: Vec<RsImport>,
    pub wasm_modules: Vec<bytecode::WasmModule>,
}

/// A single-read interpreter input classification. Config filtering precedes
/// MUI detection, so a dormant view cannot cause an external GUI hand-off.
pub enum RunInput {
    Program(Resolved),
    MocidaUi,
}

pub fn resolve_run_input(path: &Path) -> Result<RunInput, String> {
    resolve_input(path, ConfigTarget::host("vm"), true)
}

/// Reject artifact input even if it was renamed with a .mika extension.
pub fn resolve_guarded_source(path: &Path) -> Result<RunInput, String> {
    let bytes = owned_artifact::read_for_run(path)?;
    if bytecode::is_bytecode(&bytes) {
        return Err("guarded run requires source, not an Astra artifact".into());
    }
    let source = source_utf8(path, bytes)?;
    let target = ConfigTarget::host("vm");
    let source = configured(&source, path.display(), target)?;
    if mikasa_syntax::ext::source_is_mui(&source) {
        return Ok(RunInput::MocidaUi);
    }
    let mut visited = Visited::new(path, target);
    visited.deprecation_import_reads = false;
    let mut program = visited.parse_user_source(&source, path, true)?;
    // Check imports before consulting the filesystem or invoking any bridge.
    for item in &program.items {
        if let Item::Import {
            path: module, kind, ..
        } = item
        {
            let module = module.trim_matches(['\'', '"']);
            if crate::stdlib_pqc::is_module(module) {
                return Err("pqc is not supported in guarded run".into());
            }
            match kind {
                ImportKind::Items(names)
                    if !names.is_empty()
                        && names.iter().all(|name| {
                            (module == "http_guarded" && name == "get_text")
                                || crate::guarded_http::builtin_allowed(module, name)
                        }) => {}
                _ => {
                    return Err(
                        "host builtin denied or external import unavailable in guarded run".into(),
                    )
                }
            }
        }
    }
    rust_forms(&mut program, visited.target.backend == "native")?;
    visited.check_capabilities(&program, path)?;
    crate::generics::expand(&mut program)?;
    Ok(RunInput::Program(Resolved {
        program,
        rs_imports: Vec::new(),
        wasm_modules: Vec::new(),
    }))
}

/// Resolve current source for the ownership checker, not ordinary bytecode.
pub fn resolve_owned_source(path: &Path) -> Result<Resolved, String> {
    owned_resolved(resolve_native_source(path, ConfigTarget::host("vm"))?)
}

fn owned_resolved(result: Resolved) -> Result<Resolved, String> {
    if crate::stdlib_pqc::imports(&result.program.items) {
        return Err("pqc is not supported in checked ownership mode".into());
    }
    if !result.rs_imports.is_empty() || !result.wasm_modules.is_empty() {
        return Err("checked ownership does not accept foreign Rust or Wasm imports".into());
    }
    Ok(result)
}

/// Load current source or a checked source package for explicit VM ownership
/// verification. Never deserialize or execute ordinary bytecode in this mode.
pub fn resolve_owned_input(path: &Path) -> Result<Resolved, String> {
    let bytes = owned_artifact::read_for_run(path)?;
    if !bytecode::is_bytecode(&bytes) {
        if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(mikasa_syntax::ext::is_artifact)
        {
            return Err("invalid checked ownership bytecode artifact (magic missing)".into());
        }
        let target = ConfigTarget::host("vm");
        let text = source_utf8(path, bytes)?;
        let src = configured(&text, path.display(), target)?;
        return owned_resolved(resolve_configured(path, &src, target)?);
    }
    let bundle = Bundle::decode(&bytes)?;
    let entry = Path::new(&bundle.entry);
    let target = bundle.target();
    let mut visited = Visited::new(entry, target);
    visited.owned_files = Some(OwnedFiles::Replay(&bundle));
    owned_resolved(resolve_native_source_with_trace(
        entry,
        target,
        &mut visited,
    )?)
}

/// Verify a VM source or checked source package without ever executing it.
pub fn check_owned_input(path: &Path) -> Result<(), String> {
    let resolved = resolve_owned_input(path)?;
    crate::native_contract::prepare_owned(resolved.program).map(|_| ())
}

/// Package original, project-local sources after verification. The VM does not
/// trust this check at replay; its current verifier must accept them again.
pub fn build_owned_artifact(file: &Path, output: Option<&Path>) -> Result<PathBuf, String> {
    let (capture, entry) = Capture::new(file)?;
    let target = ConfigTarget::host("vm");
    let mut visited = Visited::new(&entry, target);
    visited.owned_files = Some(OwnedFiles::Capture(capture));
    let result = owned_resolved(resolve_native_source_with_trace(
        &entry,
        target,
        &mut visited,
    )?)?;
    crate::native_contract::prepare_owned(result.program)?;
    let Some(OwnedFiles::Capture(capture)) = visited.owned_files else {
        return Err("owned source capture unavailable".into());
    };
    let out = output
        .map(Path::to_owned)
        .unwrap_or_else(|| file.with_extension(mikasa_syntax::ext::ARTIFACT));
    if capture.conflicts_with_output(&out) {
        return Err("refusing to overwrite an owned artifact input source".into());
    }
    let bytes = capture.finish(&entry, target)?.encode()?;
    owned_artifact::write(&out, &bytes)?;
    Ok(out)
}

/// Like [`resolve_source`], but instead of bailing to `NeedsCforge` at the first
/// `.rs` import, it **collects** the Rust imports so the caller can run them via
/// embedded wasm. For a `.loy`, surfaces the embedded wasm modules directly.
pub fn resolve_runnable_wasm(path: &Path) -> Result<Resolved, String> {
    match resolve_input(path, ConfigTarget::host("vm"), false)? {
        RunInput::Program(program) => Ok(program),
        RunInput::MocidaUi => unreachable!("MUI probe disabled"),
    }
}

/// Native compilation always checks current source, never a serialized AST
/// renamed to .mika. This shares import resolution with the existing VM.
pub(crate) fn resolve_native_source(
    path: &Path,
    target: ConfigTarget<'_>,
) -> Result<Resolved, String> {
    resolve_native_source_with_trace(path, target, &mut Visited::new(path, target))
}

/// Source for the direct native linkers, which replace some bundled libraries.
pub(crate) fn resolve_direct_source(
    path: &Path,
    target: ConfigTarget<'_>,
    hosted: bool,
) -> Result<Resolved, String> {
    let mut visited = Visited::new(path, target);
    visited.direct_library = true;
    visited.direct_codecs = !hosted;
    if crate::native_cli::extended::active() && target.arch == "x86_64" {
        visited.extended = Some(Default::default());
    }
    resolve_native_source_with_trace(path, target, &mut visited)
}

pub(crate) fn resolve_locked_native_source(
    path: &Path,
    target: ConfigTarget<'_>,
    trace: SourceTrace,
) -> Result<(Resolved, SourceTrace), String> {
    let mut visited = Visited::new(path, target);
    visited.source_trace = Some(trace);
    let resolved = resolve_native_source_with_trace(path, target, &mut visited)?;
    Ok((
        resolved,
        visited.source_trace.expect("native lock requested a trace"),
    ))
}

pub(crate) fn resolve_watched_native_source(
    path: &Path,
    target: ConfigTarget<'_>,
) -> Result<(Resolved, WatchFiles), String> {
    resolve_recorded(path, target, false, false)
}

/// For `mikasa run`: as without a record, and what was looked at besides.
pub(crate) fn resolve_kept_native_source(
    path: &Path,
    target: ConfigTarget<'_>,
    hosted: bool,
) -> Result<(Resolved, WatchFiles), String> {
    resolve_recorded(path, target, true, hosted)
}

fn resolve_recorded(
    path: &Path,
    target: ConfigTarget<'_>,
    single_run: bool,
    hosted: bool,
) -> Result<(Resolved, WatchFiles), String> {
    let mut visited = Visited::new(path, target);
    visited.single_run = single_run;
    visited.direct_library = single_run;
    visited.direct_codecs = single_run && !hosted;
    visited.watched = Some(WatchFiles::default());
    let resolved = resolve_native_source_with_trace(path, target, &mut visited)?;
    Ok((
        resolved,
        visited.watched.expect("native watch requested a trace"),
    ))
}

fn resolve_native_source_with_trace(
    path: &Path,
    target: ConfigTarget<'_>,
    visited: &mut Visited<'_>,
) -> Result<Resolved, String> {
    let bytes = visited.read_file(path)?;
    if bytecode::is_bytecode(&bytes) {
        return Err("native compilation needs source, not an Astra bytecode artifact".into());
    }
    let source = source_utf8(path, bytes)?;
    let src = configured(&source, path.display(), target)?;
    collect_configured(path, &src, visited)
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    crate::build_cache::note(path);
    std::fs::read(path).map_err(|e| format!("could not read {}: {e}", path.display()))
}

fn source_utf8(path: &Path, bytes: Vec<u8>) -> Result<String, String> {
    String::from_utf8(bytes).map_err(|_| format!("{}: source file is not UTF-8", path.display()))
}

fn resolve_input(
    path: &Path,
    target: ConfigTarget<'_>,
    probe_mui: bool,
) -> Result<RunInput, String> {
    let bytes = owned_artifact::read_ordinary(path)?;
    if bytecode::is_bytecode(&bytes) {
        let (program, wasm_modules) = bytecode::load(&bytes)?;
        return Ok(RunInput::Program(Resolved {
            program,
            rs_imports: Vec::new(),
            wasm_modules,
        }));
    }
    let source = source_utf8(path, bytes)?;
    let src = configured(&source, path.display(), target)?;
    if probe_mui && mikasa_syntax::ext::source_is_mui(&src) {
        let (_, declarations) =
            strip_declarations(&src).map_err(|e| format!("{}: {e}", path.display()))?;
        if !declarations.is_empty() {
            return Err(format!(
                "{}: #[needs] is not supported by the external MocidaUI host",
                path.display()
            ));
        }
        return Ok(RunInput::MocidaUi);
    }
    resolve_configured(path, &src, target).map(RunInput::Program)
}

fn resolve_configured(
    path: &Path,
    src: &str,
    target: ConfigTarget<'_>,
) -> Result<Resolved, String> {
    let mut visited = Visited::new(path, target);
    collect_configured(path, src, &mut visited)
}

fn collect_configured(
    path: &Path,
    src: &str,
    visited: &mut Visited<'_>,
) -> Result<Resolved, String> {
    let entry = visited.parse_user_source(src, path, true)?;
    let own = visibility::scan_program(&entry);
    let Program { items, source, .. } = entry;
    visited.root_generics = generic_exports(&items);
    let imported: HashSet<String> = items
        .iter()
        .filter_map(|item| match item {
            Item::Import {
                kind: ImportKind::Items(names),
                ..
            } => Some(names.iter().cloned()),
            _ => None,
        })
        .flatten()
        .collect();
    let base = path.parent().unwrap_or_else(|| Path::new("."));
    let mut merged: Vec<Item> = Vec::new();
    let mut rs_imports: Vec<RsImport> = Vec::new();
    collect(items, base, &mut merged, visited, Some(&mut rs_imports))?;
    separate_entry_names(&mut merged, visited, &own, &imported, path)?;
    if let Some(seen) = visited.extended.take() {
        if !visited.declarations.is_empty() {
            return Err("extended native lowering does not cover #[needs]".into());
        }
        seen.finish(&mut merged);
    }
    let mut program = Program {
        items: merged,
        errors: Vec::new(),
        source,
    };
    rust_forms(&mut program, visited.target.backend == "native")?;
    if visited.old_names {
        mikasa_syntax::old_names::modernize(&mut program, &visited.own_members);
    }
    visited.check_capabilities(&program, path)?;
    if visited.target.backend != "native" {
        crate::generics::expand(&mut program)?;
    }
    Ok(Resolved {
        program,
        rs_imports,
        wasm_modules: Vec::new(),
    })
}

/// Modules share one table of exported names. A function private to the entry file may have the
/// name of one that a module exports and the entry never imported, so the entry's own is
/// renamed throughout the entry. A name that is both imported and declared stays an error.
fn separate_entry_names(
    merged: &mut [Item],
    visited: &mut Visited<'_>,
    own: &visibility::ModuleVisibility,
    imported: &HashSet<String>,
    path: &Path,
) -> Result<(), String> {
    let indices = visited.scope_items.remove(&ENTRY_SCOPE).unwrap_or_default();
    let mut names = visited.scope_names.remove(&ENTRY_SCOPE).unwrap_or_default();
    for &index in &indices {
        let (Item::Function { name, .. } | Item::GenericFunction { name, .. }) = &merged[index]
        else {
            continue;
        };
        if name != "main"
            && own.is_private(name)
            && !imported.contains(name)
            && visited
                .local_exports
                .values()
                .any(|module| module.is_exported(name, true))
        {
            names.insert(name.clone(), format!("__mika_entry_{name}"));
        }
    }
    if names.is_empty() {
        return Ok(());
    }
    let mut scoped = Program {
        items: indices.iter().map(|&index| merged[index].clone()).collect(),
        errors: Vec::new(),
        source: String::new(),
    };
    mikasa_syntax::import_aliases::lower_module_privates(&mut scoped, &names);
    if let Some(error) = scoped.errors.first() {
        return Err(format!("{}: {}", path.display(), error.message));
    }
    for (index, item) in indices.into_iter().zip(scoped.items) {
        merged[index] = item;
    }
    Ok(())
}

/// Is a module part of the native stdlib (resolved at runtime)?
fn is_stdlib(module: &str) -> bool {
    crate::stdlib::handles(module) || crate::stdlib_ext::handles(module)
}

/// Loads a file for execution: `.loy` bytecode (already self-contained) or
/// `.crs` source with local imports resolved.
pub fn load_runnable(path: &Path) -> Result<LoadOutcome, String> {
    let bytes = owned_artifact::read_ordinary(path)?;
    if bytecode::is_bytecode(&bytes) {
        let (prog, _wasm) = bytecode::load(&bytes)?;
        return Ok(LoadOutcome::Program(prog));
    }
    let src = source_utf8(path, bytes)?;
    resolve_source(&src, path)
}

/// Parses `src` (from `path`) and recursively merges local `.crs` imports.
/// Stops at the first `.rs` import found.
pub fn resolve_source(src: &str, path: &Path) -> Result<LoadOutcome, String> {
    let target = ConfigTarget::host("vm");
    let src = configured(src, path.display(), target)?;
    let mut visited = Visited::new(path, target);
    let Program { items, source, .. } = visited.parse_user_source(&src, path, true)?;
    visited.root_generics = generic_exports(&items);
    let base = path.parent().unwrap_or_else(|| Path::new("."));
    let mut merged: Vec<Item> = Vec::new();
    if let Some(rs) = collect(items, base, &mut merged, &mut visited, None)? {
        return Ok(rs);
    }
    let mut program = Program {
        items: merged,
        errors: Vec::new(),
        source,
    };
    rust_forms(&mut program, visited.target.backend == "native")?;
    visited.check_capabilities(&program, path)?;
    if visited.target.backend != "native" {
        crate::generics::expand(&mut program)?;
    }
    Ok(LoadOutcome::Program(program))
}

/// Conversions and static cells: no capability of their own.
fn private_op(name: &str) -> bool {
    crate::native_ir::math_bits::Op::named(name).is_some()
        || mikasa_syntax::rust_forms::statics::arity(name).is_some()
}

/// After the files are merged: an enum or a constant may come from another one.
fn rust_forms(program: &mut Program, native: bool) -> Result<(), String> {
    if !native {
        crate::portable_host::link(program, false)?;
    }
    mikasa_syntax::rust_forms::lower(program, native)
        .map_err(|e| format!("{}..{}: {}", e.span.start, e.span.end, e.message))
}

/// Appends `items` to `out`, resolving local imports. Returns
/// `Some(NeedsCforge)` if it encounters a `.rs`.
// Checked native Rust imports resolve an already prepared ordinary Mikasa
// wrapper. No automatic Rust compilation, Wasm bridge or backend fallback.
fn merge_prepared_rust(
    input: &Path,
    kind: &ImportKind,
    out: &mut Vec<Item>,
    visited: &mut Visited<'_>,
    rs_imports: &mut Option<&mut Vec<RsImport>>,
) -> Result<(), String> {
    if visited.source_trace.is_some() || visited.owned_files.is_some() {
        return Err("native Rust adapters cannot be captured by frozen source artifacts".into());
    }
    let ImportKind::Items(names) = kind else {
        return Err("native Rust imports require explicit named scalar functions".into());
    };
    if names.is_empty() {
        return Err("native Rust imports require named functions".into());
    }
    let entry = visited
        .entry_path
        .canonicalize()
        .map_err(|e| format!("Rust import entry: {e}"))?;
    let parent = entry.parent().ok_or("Rust import entry has no parent")?;
    let project = parent
        .ancestors()
        .find(|p| p.join("properties.kson").is_file())
        .unwrap_or(parent);
    let wrapper =
        crate::native_rust_import::lookup(project, input, visited.target.os, visited.target.arch);
    crate::native_rust_import::note(|| {
        let input = input.canonicalize().ok()?;
        (wrapper.is_err() && input.starts_with(project)).then(|| {
            crate::native_rust_import::Missing::Rust {
                project: project.to_path_buf(),
                input,
            }
        })
    });
    let wrapper = wrapper?;
    if let Some(watch) = &mut visited.watched {
        watch.observe_rust_adapter(project, input, visited.target, &wrapper);
    }
    let canonical = visited
        .canonical(&wrapper)
        .ok_or("Rust adapter wrapper unavailable")?;
    let (outcome, _) = collect_file(&wrapper, out, visited, rs_imports.as_deref_mut(), true)?;
    if outcome.is_some() {
        return Err("native Rust adapter must contain Mikasa wrappers".into());
    }
    let exports = visited
        .local_exports
        .get(&canonical)
        .ok_or("native Rust adapter has no verified exports")?;
    for name in names {
        if !exports.is_exported(name, false) {
            return Err(format!("native Rust adapter does not export {name:?}; only supported safe public scalar Rust functions are prepared"));
        }
    }
    Ok(())
}

/// Resolve an explicit `crate::...` import using the current crate root. The
/// loader probes all candidate files (including missing files for live watch),
/// so a second possible module cannot silently change backend or resolution.
fn project_namespace(
    base: &Path,
    module: &str,
    kind: &ImportKind,
    visited: &mut Visited<'_>,
) -> Result<Option<mikasa_syntax::crate_namespace::Candidate>, String> {
    use mikasa_syntax::crate_namespace::{self, Kind};
    if crate_namespace::parse(module)?.is_none() {
        return Ok(None);
    }
    let ImportKind::Items(names) = kind else {
        return Err(format!(
            "{module}: crate:: imports require explicit named exports"
        ));
    };
    if names.is_empty() {
        return Err(format!("{module}: crate:: imports require named exports"));
    }
    // A frozen source package does not encode the manifest root. Never infer
    // it from the replay machine's ambient filesystem.
    if visited.owned_files.is_some() {
        return Err("crate:: imports in frozen owned source artifacts require explicit file paths until crate-root metadata is encoded".into());
    }
    let dir = if base.as_os_str().is_empty() {
        Path::new(".")
    } else {
        base
    }
    .canonicalize()
    .map_err(|e| format!("crate:: importer directory: {e}"))?;
    let root = if let Some(root) = &visited.package_root {
        root.clone()
    } else if let Some(root) = dir
        .ancestors()
        .find(|p| visited.is_file(&p.join("properties.kson")))
    {
        root.to_path_buf()
    } else {
        let entry_parent = visited
            .entry_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let root = entry_parent
            .canonicalize()
            .map_err(|e| format!("crate:: entry directory: {e}"))?;
        if !dir.starts_with(&root) {
            return Err(
                "crate:: importer outside the entry project requires its own properties.kson"
                    .into(),
            );
        }
        root
    };
    let mut chosen = crate_namespace::select(&root, module, |p| visited.is_file(p))?
        .ok_or("crate:: target unavailable")?;
    let canonical = visited
        .canonical(&chosen.path)
        .ok_or("crate:: target unavailable")?;
    if !canonical.starts_with(&root) {
        return Err(format!("{module}: crate:: target escapes project root"));
    }
    if visited.package_root.is_some()
        && (chosen.kind != Kind::Mikasa
            || canonical.extension().and_then(|s| s.to_str()) != Some("mika"))
    {
        return Err(
            "pinned Mikasa package crate:: imports require .mika sources inside the package".into(),
        );
    }
    // Do not flatten a nested Mikasa crate into this namespace. Explicit
    // cross-project file imports retain their existing visibility boundary.
    if canonical.parent().is_some_and(|p| {
        p.ancestors()
            .take_while(|p| *p != root.as_path())
            .any(|p| visited.is_file(&p.join("properties.kson")))
    }) {
        return Err(format!("{module}: crate:: target crosses a nested Mikasa crate boundary; use an explicit import"));
    }
    chosen.path = canonical;
    Ok(Some(chosen))
}

fn collect(
    items: Vec<Item>,
    base: &Path,
    out: &mut Vec<Item>,
    visited: &mut Visited<'_>,
    mut rs_imports: Option<&mut Vec<RsImport>>,
) -> Result<Option<LoadOutcome>, String> {
    for mut item in items {
        if let Item::Import {
            path: module,
            kind,
            span,
        } = &item
        {
            // item imports with a simple module (not path/url, not "./x.rs")
            let module = module.trim_matches('"').trim_matches('\'');
            if visited.source_trace.is_some()
                && Path::new(module)
                    .components()
                    .next()
                    .is_some_and(|component| {
                        matches!(
                            component,
                            std::path::Component::Prefix(_) | std::path::Component::RootDir
                        )
                    })
            {
                return Err(format!(
                    "native source lock requires a relative import path: {module:?}"
                ));
            }

            let namespace = project_namespace(base, module, kind, visited)?;

            // `import("file.mika")` — merge that source file (dynamic file import).
            if matches!(kind, ImportKind::File) {
                let path = mikasa_syntax::file_import::resolve_import_path_with_probe(
                    base,
                    module,
                    |path| visited.is_file(path),
                )?;
                if let Some(root) = &visited.package_root {
                    if path.extension().and_then(|x| x.to_str()) != Some("mika")
                        || !path.canonicalize().is_ok_and(|p| p.starts_with(root))
                    {
                        return Err(
                            "package file imports must stay within the pinned source tree".into(),
                        );
                    }
                }
                if let (Some(rs), _) =
                    collect_file(&path, out, visited, rs_imports.as_deref_mut(), false)?
                {
                    return Ok(Some(rs));
                }
                // Don't keep the `import("…")` item — contents are already merged.
                continue;
            }

            // Explicit pinned source package imports never invoke Git or Cargo.
            if let Some(name) = module.strip_prefix("pkg:") {
                if visited.owned_files.is_some() || visited.source_trace.is_some() {
                    return Err("external packages in an owned artifact or native source lock require a project-local copy".into());
                }
                let ImportKind::Items(names) = kind else {
                    return Err("package imports require explicit named public exports".into());
                };
                if names.is_empty() {
                    return Err("package imports require at least one name".into());
                }
                if visited.package_root.is_some() {
                    return Err("transitive pkg: imports are not yet supported".into());
                }
                if let Some(watch) = &mut visited.watched {
                    watch.observe_outside();
                }
                let (path, root) = crate::source_packages::resolve(&visited.entry_path, name)?;
                visited.package_root = Some(root);
                let result = collect_file(&path, out, visited, rs_imports.as_deref_mut(), true);
                visited.package_root = None;
                let (outcome, _) = result?;
                if let Some(outcome) = outcome {
                    return Ok(Some(outcome));
                }
                let canonical = visited.canonical(&path).unwrap_or_else(|| path.clone());
                let exports = visited
                    .local_exports
                    .get(&canonical)
                    .ok_or("missing verified package exports")?;
                for name in names {
                    if !exports.is_exported(name, false) {
                        return Err(format!(
                            "package {} does not publicly export {name:?}",
                            path.display()
                        ));
                    }
                }
                continue;
            }

            // The explicit namespace bypasses sibling-file shadowing for
            // built-in utilities; the old bare-name behavior is unchanged.
            if let Some(builtin) = mikasa_syntax::builtin_imports::resolve(module) {
                if mikasa_syntax::builtin_imports::is_fallback_utility(builtin) {
                    if visited.owned_files.is_some() {
                        return Err(format!("owned artifact import {module:?} requires a project-local copy and an explicit file import"));
                    }
                    if merge_native_utility(builtin, kind, out, visited)?
                        || merge_utility(builtin, kind, out, visited)?
                    {
                        continue;
                    }
                }
            }

            // Explicitly installed native Cargo adapters are ordinary checked
            // Mikasa wrapper modules. Resolution never runs Cargo or downloads
            // code; only the user-authorized install command builds a cdylib.
            if let Some(alias) = mikasa_syntax::builtin_imports::cargo_adapter_alias(module) {
                if visited.source_trace.is_some() || visited.owned_files.is_some() {
                    return Err("Cargo native adapters are external native dependencies; frozen source artifacts do not capture their binaries".into());
                }
                let ImportKind::Items(names) = kind else {
                    return Err(format!("{module} requires explicit named scalar imports"));
                };
                if names.is_empty() {
                    return Err(format!("{module} requires explicit named scalar imports"));
                }
                if let Some(watch) = &mut visited.watched {
                    watch.observe_outside();
                }
                let entry = visited
                    .entry_path
                    .canonicalize()
                    .map_err(|e| format!("Cargo adapter entry: {e}"))?;
                let entry_root = entry.parent().ok_or("Cargo adapter entry has no parent")?;
                // Project root follows the actual entry manifest; for a
                // standalone file, only its containing directory is searched.
                let root = entry_root
                    .ancestors()
                    .find(|p| p.join("properties.kson").is_file())
                    .unwrap_or(entry_root);
                let adapter = root.join(".mikasa").join("cargo").join(alias).join(format!(
                    "adapter-{}-{}.mika",
                    visited.target.os, visited.target.arch
                ));
                let installed = visited.is_file(&adapter);
                crate::native_rust_import::note(|| {
                    (!installed).then(|| crate::native_rust_import::Missing::Cargo {
                        project: root.to_path_buf(),
                        alias: alias.to_owned(),
                    })
                });
                if !installed {
                    return Err(format!(
                        "{module}: native adapter for {}-{} not installed; explicitly build a trusted Cargo C-ABI adapter first",
                        visited.target.os, visited.target.arch
                    ));
                }
                let canonical = visited
                    .canonical(&adapter)
                    .ok_or("Cargo adapter cannot be resolved")?;
                if !canonical.starts_with(root) {
                    return Err(format!(
                        "{module}: native adapter must stay inside the project"
                    ));
                }
                let (outcome, _) =
                    collect_file(&adapter, out, visited, rs_imports.as_deref_mut(), true)?;
                if outcome.is_some() {
                    return Err(format!(
                        "{module}: Cargo native adapters must contain only Mikasa wrappers"
                    ));
                }
                let exports = visited
                    .local_exports
                    .get(&canonical)
                    .ok_or("Cargo adapter has no verified exports")?;
                for name in names {
                    if !exports.is_exported(name, false) {
                        return Err(format!("{module}: adapter does not export {name:?}"));
                    }
                }
                continue;
            }

            // A reserved bare name has the same identity in VM, AOT, and JIT.
            // Explicit paths can still select a project-owned copy.
            if module == portable_data::NAME {
                if visited.owned_files.is_some() || visited.source_trace.is_some() {
                    return Err("portable_data in an owned artifact or native source lock requires a project-local copy and an explicit file import".into());
                }
                merge_source_library(&PORTABLE_DATA_MODULE, kind, out, visited)?;
                continue;
            }

            // Strict percent-byte functions opt into the portable source.
            // Mixed named imports retain their legacy URL dispatch.
            if module == "url" {
                if let ImportKind::Items(names) = kind {
                    let checked = &URL_CHECKED_MODULE;
                    let selected = names
                        .iter()
                        .filter(|n| checked.exports.contains(&n.as_str()))
                        .cloned()
                        .collect::<Vec<_>>();
                    if !selected.is_empty() {
                        if visited.owned_files.is_some() || visited.source_trace.is_some() {
                            return Err("checked URL helpers require an explicit local copy in owned artifacts or source locks".into());
                        }
                        merge_source_library(checked, &ImportKind::Items(selected), out, visited)?;
                        let legacy = names
                            .iter()
                            .filter(|n| !checked.exports.contains(&n.as_str()))
                            .cloned()
                            .collect::<Vec<_>>();
                        if !legacy.is_empty() {
                            if let Item::Import { kind, .. } = &mut item {
                                *kind = ImportKind::Items(legacy);
                            }
                            out.push(item);
                        }
                        continue;
                    }
                }
            }

            // Preserve legacy filesystem imports while exposing the managed File
            // object from @fs as well as @io.
            if module == "fs" {
                if let ImportKind::Items(names) = kind {
                    if names
                        .iter()
                        .any(|name| matches!(name.as_str(), "File" | "Fs" | "FileInfo"))
                    {
                        if visited.owned_files.is_some() || visited.source_trace.is_some() {
                            return Err("native File class in an owned artifact or source lock requires explicit local copy".into());
                        }
                        let easy = &EASY_SERVICES
                            .iter()
                            .find(|(name, _)| *name == "native_io")
                            .unwrap()
                            .1;
                        merge_buffer_object(out, visited)?;
                        merge_source_library(
                            easy,
                            &ImportKind::Items(
                                names
                                    .iter()
                                    .filter(|name| {
                                        matches!(name.as_str(), "File" | "Fs" | "FileInfo")
                                    })
                                    .cloned()
                                    .collect(),
                            ),
                            out,
                            visited,
                        )?;
                        let legacy = names
                            .iter()
                            .filter(|name| !matches!(name.as_str(), "File" | "Fs" | "FileInfo"))
                            .cloned()
                            .collect::<Vec<_>>();
                        if legacy.is_empty() {
                            continue;
                        }
                        if let Item::Import { kind, .. } = &mut item {
                            *kind = ImportKind::Items(legacy);
                        }
                        out.push(item);
                        continue;
                    }
                }
            }

            // The class is an explicit opt-in to bounded native services;
            // retain the existing Result/Option functions in the source VM.
            if module == "kv" && matches!(kind, ImportKind::Items(names) if names == &["KvStore"]) {
                if visited.owned_files.is_some() || visited.source_trace.is_some() {
                    return Err("native KV class requires ordinary source execution".into());
                }
                merge_buffer_object(out, visited)?;
                let library = SERVICE_MODULES
                    .iter()
                    .find(|library| library.name == "native_kv")
                    .unwrap();
                merge_source_library(library, kind, out, visited)?;
                continue;
            }
            if module == "db" && matches!(kind, ImportKind::Items(names) if names == &["Db"]) {
                if visited.owned_files.is_some() || visited.source_trace.is_some() {
                    return Err("native DB class requires ordinary source execution".into());
                }
                merge_buffer_object(out, visited)?;
                let library = SERVICE_MODULES
                    .iter()
                    .find(|library| library.name == "native_db")
                    .unwrap();
                merge_source_library(library, kind, out, visited)?;
                continue;
            }
            // Preserve typed json imports; new document symbols opt in to the
            // shared service. Split mixed named imports without changing the
            // older json identities or bare local file resolution.
            if module == "json" {
                if let ImportKind::Items(names) = kind {
                    let library = SERVICE_MODULES
                        .iter()
                        .find(|m| m.name == "native_formats")
                        .unwrap();
                    let easy = &EASY_SERVICES
                        .iter()
                        .find(|(name, _)| *name == "native_formats")
                        .unwrap()
                        .1;
                    let native: Vec<String> = names
                        .iter()
                        .filter(|n| library.exports.contains(&n.as_str()))
                        .cloned()
                        .collect();
                    let managed: Vec<String> = names
                        .iter()
                        .filter(|n| easy.exports.contains(&n.as_str()))
                        .cloned()
                        .collect();
                    if !native.is_empty() || !managed.is_empty() {
                        if visited.owned_files.is_some() || visited.source_trace.is_some() {
                            return Err("native document service in an owned artifact or source lock requires explicit local copy".into());
                        }
                        if !managed.is_empty() {
                            merge_buffer_object(out, visited)?;
                            merge_source_library(easy, &ImportKind::Items(managed), out, visited)?;
                        }
                        if !native.is_empty() {
                            merge_source_library(
                                library,
                                &ImportKind::Items(native),
                                out,
                                visited,
                            )?;
                        }
                        let legacy: Vec<String> = names
                            .iter()
                            .filter(|n| {
                                !library.exports.contains(&n.as_str())
                                    && !easy.exports.contains(&n.as_str())
                            })
                            .cloned()
                            .collect();
                        if legacy.is_empty() {
                            continue;
                        }
                        if let Item::Import { kind, .. } = &mut item {
                            *kind = ImportKind::Items(legacy);
                        }
                        out.push(item);
                        continue;
                    }
                }
            }

            if let Some(library) = SERVICE_MODULES.iter().find(|library| {
                (module != "crypto" || matches!(kind, ImportKind::Items(_)))
                    && library.name
                        == match module {
                            "tcp" | "udp" => "native_net",
                            "io" => "native_io",
                            "mqtt" => "native_mqtt",
                            "pubsub" => "native_pubsub",
                            "quic" => "native_quic",
                            "tls" => "native_tls",
                            _ => module,
                        }
            }) {
                if visited.owned_files.is_some() || visited.source_trace.is_some() {
                    return Err(format!("{module} in an owned artifact or native source lock requires a project-local copy and an explicit file import"));
                }
                let geometry_rest;
                let kind = if library.name == "native_math" {
                    if let ImportKind::Items(names) = kind {
                        let pure: Vec<String> = names
                            .iter()
                            .filter(|name| GEOMETRY_MATH.exports.contains(&name.as_str()))
                            .cloned()
                            .collect();
                        if !pure.is_empty() {
                            merge_source_library(
                                &GEOMETRY_MATH,
                                &ImportKind::Items(pure),
                                out,
                                visited,
                            )?;
                            let rest: Vec<String> = names
                                .iter()
                                .filter(|name| !GEOMETRY_MATH.exports.contains(&name.as_str()))
                                .cloned()
                                .collect();
                            if rest.is_empty() {
                                continue;
                            }
                            geometry_rest = ImportKind::Items(rest);
                            &geometry_rest
                        } else {
                            kind
                        }
                    } else {
                        kind
                    }
                } else {
                    kind
                };
                if library.name == "native_effect" {
                    // Pure Fx only needs a marker for specialization. Linking the
                    // task wrappers would require host services even for arithmetic.
                    if let ImportKind::Items(names) = kind {
                        if names
                            .iter()
                            .any(|name| matches!(name.as_str(), "Fx" | "FxPlan" | "FxFn" | "FxBox"))
                        {
                            let marker = crate::generics::FX_MARKER;
                            if !visited.bundled_sources.contains(&marker) {
                                out.push(Item::Class {
                                    name: marker.into(),
                                    members: vec![],
                                    span: *span,
                                });
                                visited.bundled_sources.push(marker);
                            }
                            if names.iter().all(|name| {
                                matches!(name.as_str(), "Fx" | "FxPlan" | "FxFn" | "FxBox")
                            }) {
                                continue;
                            }
                        }
                    }
                    merge_buffer_object(out, visited)?;
                    let tasks = &EASY_SERVICES
                        .iter()
                        .find(|(name, _)| *name == "native_tasks")
                        .unwrap()
                        .1;
                    merge_source_library(
                        tasks,
                        &ImportKind::Items(vec![
                            "Task".into(),
                            "TaskResult".into(),
                            "Promise".into(),
                        ]),
                        out,
                        visited,
                    )?;
                }
                if visited.direct_codecs && library.name == "crypto" {
                    use crate::native_cli::library as direct;
                    if let ImportKind::Items(names) = kind {
                        if !names.is_empty() && names.iter().all(|n| direct::provides("crypto", n))
                        {
                            out.push(direct::marker("crypto", names, Default::default()));
                            continue;
                        }
                    }
                }
                if library.name == "native_js" {
                    merge_buffer_object(out, visited)?;
                    merge_source_library(library, kind, out, visited)?;
                    continue;
                }
                if matches!(
                    library.name,
                    "native_schema"
                        | "crypto"
                        | "native_c"
                        | "native_ai"
                        | "native_browser"
                        | "native_shared_int"
                        | "native_kv"
                        | "native_db"
                ) {
                    merge_buffer_object(out, visited)?;
                }
                if library.name == "native_container" {
                    let io = &EASY_SERVICES
                        .iter()
                        .find(|(name, _)| *name == "native_io")
                        .unwrap()
                        .1;
                    merge_buffer_object(out, visited)?;
                    merge_source_library(
                        io,
                        &ImportKind::Items(vec!["Process".into()]),
                        out,
                        visited,
                    )?;
                }
                if let (Some((_, easy)), ImportKind::Items(names)) = (
                    EASY_SERVICES
                        .iter()
                        .find(|(original, _)| *original == library.name),
                    kind,
                ) {
                    let selected: Vec<_> = names
                        .iter()
                        .filter(|name| easy.exports.contains(&name.as_str()))
                        .cloned()
                        .collect();
                    if !selected.is_empty() {
                        merge_buffer_object(out, visited)?;
                        // The bundled HttpServer signatures refer to TlsConfig,
                        // including when the user imports just HttpRequest.
                        if library.name == "native_http" {
                            let tls = &EASY_SERVICES
                                .iter()
                                .find(|(name, _)| *name == "native_tls")
                                .unwrap()
                                .1;
                            merge_source_library(
                                tls,
                                &ImportKind::Items(vec!["TlsConfig".into()]),
                                out,
                                visited,
                            )?;
                        }
                        if library.name == "native_ws" {
                            let events = &EASY_SERVICES
                                .iter()
                                .find(|(name, _)| *name == "native_events")
                                .unwrap()
                                .1;
                            merge_source_library(
                                events,
                                &ImportKind::Items(vec!["EventEmitter".into()]),
                                out,
                                visited,
                            )?;
                        }
                        merge_source_library(easy, &ImportKind::Items(selected), out, visited)?;
                        let rest: Vec<_> = names
                            .iter()
                            .filter(|name| !easy.exports.contains(&name.as_str()))
                            .cloned()
                            .collect();
                        if !rest.is_empty() {
                            merge_source_library(library, &ImportKind::Items(rest), out, visited)?;
                        }
                        continue;
                    }
                }
                if library.name == "native_buffer" {
                    if let ImportKind::Items(names) = kind {
                        if names.iter().any(|name| name == "Buffer") {
                            merge_buffer_object(out, visited)?;
                            let rest: Vec<_> = names
                                .iter()
                                .filter(|name| *name != "Buffer")
                                .cloned()
                                .collect();
                            if !rest.is_empty() {
                                merge_source_library(
                                    library,
                                    &ImportKind::Items(rest),
                                    out,
                                    visited,
                                )?;
                            }
                            continue;
                        }
                    }
                }
                merge_source_library(library, kind, out, visited)?;
                continue;
            }

            if let Some(library) = portable_std::module(module) {
                if visited.owned_files.is_some() || visited.source_trace.is_some() {
                    return Err(format!("{module} in an owned artifact or native source lock requires a project-local copy and an explicit file import"));
                }
                // Only link native parsers for explicit imports. Keep compact
                // encoders usable in standalone AOT, even across multiple imports.
                let mut body = library.source;
                if library.name == "asm" {
                    const WAT: &str = include_str!("../../../std/asm_wat.mika");
                    body = portable_std::ASM_ENCODERS;
                    const HOSTED: &[&str] =
                        &["assemble_wat", "assemble_component", "assemble_target"];
                    if matches!(kind, ImportKind::Items(names) if names.iter().any(|n| HOSTED.contains(&n.as_str())))
                    {
                        let host = SourceModule {
                            name: "asm_wat",
                            label: "bundled std/asm_wat.mika",
                            source: WAT,
                            exports: HOSTED,
                        };
                        merge_source_library(
                            &host,
                            &ImportKind::Items(HOSTED.iter().map(|s| (*s).to_owned()).collect()),
                            out,
                            visited,
                        )?;
                    }
                }
                let source = SourceModule {
                    name: library.name,
                    label: library.label,
                    source: body,
                    exports: library.exports,
                };
                merge_source_library(&source, kind, out, visited)?;
                continue;
            }

            if let Some(root) = crate::rust_only_concurrency::module_name(module) {
                // AOT seals these calls. VM and JIT bind per-execution banks.
                if module == "sync" && crate::native_sync::supported_import(kind) {
                    out.push(item);
                    continue;
                }
                // The types of static items, which became cells of the program.
                if module == "atomic"
                    && matches!(kind, ImportKind::Items(names)
                        if mikasa_syntax::rust_forms::statics::import(names))
                {
                    continue;
                }
                if module == "atomic"
                    && crate::rust_only_concurrency::NativeAtomicOp::supported_import(kind)
                {
                    out.push(item);
                    continue;
                }
                return Err(crate::rust_only_concurrency::diagnostic(root));
            }

            if crate::stdlib_pqc::is_module(module) {
                if visited.owned_files.is_some() {
                    return Err("pqc is not supported in checked ownership mode".into());
                }
                if visited.target.backend == "native" {
                    return Err("pqc is not supported by the direct native or JIT backend".into());
                }
                if !crate::stdlib_pqc::supported_import(kind) {
                    return Err("pqc requires named imports of its supported functions".into());
                }
            }

            if is_stdlib(module) {
                if visited.owned_files.is_some() {
                    return Err(format!("owned artifacts cannot import host library {module:?}; only project-local Mikasa sources"));
                }
                // `cstd` is interpreted from its Mikasa source (single source of
                // truth) — merge the imported functions so the interpreter runs
                // them. The few native-only ones (CSTD_NATIVE) resolve through
                // the stdlib dispatch instead and are skipped here.
                if mikasa_syntax::ext::is_stdlib(module) {
                    if let Item::Import { kind, .. } = &item {
                        merge_cstd(kind, out, visited)?;
                        if let (true, ImportKind::Glob) = (visited.direct_library, kind) {
                            out.push(crate::native_cli::library::glob_marker(Default::default()));
                            continue;
                        }
                        if let (true, ImportKind::Items(names)) = (visited.direct_library, kind) {
                            let names: Vec<String> = names
                                .iter()
                                .filter(|n| {
                                    CSTD_NATIVE.contains(&n.as_str())
                                        && crate::native_cli::library::provides("std", n)
                                })
                                .cloned()
                                .collect();
                            if !names.is_empty() {
                                out.push(crate::native_cli::library::marker(
                                    "std",
                                    &names,
                                    Default::default(),
                                ));
                            }
                        }
                    }
                }
                out.push(item);
                continue;
            }
            // An explicit crate directory wins over a same-stem standalone
            // file. A bare module or `./foo.rs` never selects a Cargo package.
            if let Some(manifest) = if let Some(candidate) = &namespace {
                (candidate.kind == mikasa_syntax::crate_namespace::Kind::Cargo)
                    .then(|| candidate.path.clone())
            } else if visited.package_root.is_none() {
                cargo_manifest(base, module, visited)
            } else {
                None
            } {
                if visited.target.backend == "native" {
                    merge_prepared_rust(&manifest, kind, out, visited, &mut rs_imports)?;
                    continue;
                }
                if visited.source_trace.is_some() {
                    return Err(
                        "Rust and WebAssembly imports are not supported by the native backend"
                            .into(),
                    );
                }
                let Some(acc) = rs_imports.as_deref_mut() else {
                    return Ok(Some(LoadOutcome::NeedsCforge {
                        module: module.to_string(),
                        rs_path: manifest,
                    }));
                };
                let ImportKind::Items(names) = kind else {
                    return Err(format!(
                        "Cargo import {module:?} requires named functions: import {{ name }} from {module:?}"
                    ));
                };
                if names.is_empty() {
                    return Err(format!("Cargo import {module:?} requires named functions"));
                }
                let manifest = manifest
                    .canonicalize()
                    .map_err(|e| format!("could not access {}: {e}", manifest.display()))?;
                let i = acc
                    .iter()
                    .position(
                        |imp| matches!(&imp.source, RsSource::Cargo(path) if *path == manifest),
                    )
                    .unwrap_or_else(|| {
                        let i = acc.len();
                        acc.push(RsImport {
                            names: Vec::new(),
                            source: RsSource::Cargo(manifest),
                        });
                        i
                    });
                // A package imported from several files is built/loaded
                // once, with the union of names in source order.
                let requested = &mut acc[i].names;
                for name in names {
                    if !requested.contains(name) {
                        requested.push(name.clone());
                    }
                }
                out.push(item);
                continue;
            }
            // `import ... from "./foo.rs"` / `from foo` with sibling `foo.rs`.
            let rs_candidate = if let Some(candidate) = &namespace {
                (candidate.kind == mikasa_syntax::crate_namespace::Kind::Rust)
                    .then(|| candidate.path.clone())
            } else if visited.package_root.is_none() {
                sibling(base, module, "rs")
            } else {
                None
            };
            if let Some(rs) = &rs_candidate {
                if visited.is_file(rs) {
                    if visited.target.backend == "native" {
                        merge_prepared_rust(rs, kind, out, visited, &mut rs_imports)?;
                        continue;
                    }
                    if visited.source_trace.is_some() {
                        return Err(
                            "Rust and WebAssembly imports are not supported by the native backend"
                                .into(),
                        );
                    }
                    // In wasm mode, collect the Rust import (the caller compiles
                    // it to wasm — wrapping plain `pub fn` when needed).
                    match (rs_imports.as_deref_mut(), kind) {
                        (Some(acc), ImportKind::Items(names)) => {
                            acc.push(RsImport {
                                names: names.clone(),
                                source: RsSource::Standalone(rs.clone()),
                            });
                            out.push(item);
                            continue;
                        }
                        (Some(acc), ImportKind::Glob | ImportKind::Alias(_)) => {
                            let names = crate::wasm::list_wrappable_fns(rs)
                                .map_err(|e| format!("import * from {module}: {e}"))?;
                            if names.is_empty() {
                                return Err(format!(
                                    "import * from {module}: no wrappable pub fn \
                                     with a supported Astra wasm signature in {}",
                                    rs.display()
                                ));
                            }
                            acc.push(RsImport {
                                names,
                                source: RsSource::Standalone(rs.clone()),
                            });
                            out.push(item);
                            continue;
                        }
                        _ => {
                            return Ok(Some(LoadOutcome::NeedsCforge {
                                module: module.to_string(),
                                rs_path: rs.clone(),
                            }));
                        }
                    }
                }
            }
            // `.mika` first (recommended), then the legacy `.crs`.
            let crs_candidate = if let Some(candidate) = &namespace {
                (candidate.kind == mikasa_syntax::crate_namespace::Kind::Mikasa)
                    .then(|| candidate.path.clone())
            } else {
                mikasa_syntax::ext::SOURCE_EXTS
                    .iter()
                    .find_map(|ext| sibling(base, module, ext).filter(|path| visited.is_file(path)))
            };
            if let Some(crs) = crs_candidate {
                if let Some(root) = &visited.package_root {
                    if crs.extension().and_then(|x| x.to_str()) != Some("mika")
                        || !crs.canonicalize().is_ok_and(|p| p.starts_with(root))
                    {
                        return Err(
                            "package module imports must stay within the pinned source tree".into(),
                        );
                    }
                }
                let (outcome, generic_exports) =
                    collect_file(&crs, out, visited, rs_imports.as_deref_mut(), true)?;
                if let Some(rs) = outcome {
                    return Ok(Some(rs));
                }
                let canonical = visited.canonical(&crs).unwrap_or_else(|| crs.clone());
                let exports = visited.local_exports.get(&canonical).cloned();
                let same_crate =
                    visited.same_crate(&base.join("__mika_importer.mika"), &crs, exports.as_ref());
                if let Item::Import {
                    kind: ImportKind::Items(names),
                    ..
                } = &item
                {
                    if let Some(exports) = visited.local_exports.get(&canonical) {
                        for name in names.iter().filter(|name| *name != "self") {
                            if !exports.declarations.contains_key(name) {
                                return Err(format!(
                                    "{} does not export imported name {name:?}",
                                    crs.display()
                                ));
                            }
                            if !exports.is_exported(name, same_crate) {
                                return Err(format!(
                                    "{}: declaration {name:?} is private to its module or crate",
                                    crs.display()
                                ));
                            }
                        }
                        let exports = exports.clone();
                        visited.bind_names(&canonical, names.iter().filter(|n| *n != "self"))?;
                        if names.iter().any(|name| name == "self") {
                            visited.bind_module(module, &canonical, &exports, same_crate);
                        }
                        if !names.is_empty() {
                            continue;
                        }
                    }
                }
                if let (
                    Item::Import {
                        kind: ImportKind::Alias(alias),
                        ..
                    },
                    Some(exports),
                ) = (&item, visited.local_exports.get(&canonical).cloned())
                {
                    visited.bind_module(alias, &canonical, &exports, same_crate);
                    continue;
                }
                if let (
                    Item::Import {
                        kind: ImportKind::Glob,
                        ..
                    },
                    Some(exports),
                ) = (&item, visited.local_exports.get(&canonical).cloned())
                {
                    let names = exports
                        .declarations
                        .keys()
                        .filter(|name| exports.is_exported(name, same_crate));
                    visited.bind_names(&canonical, names)?;
                    continue;
                }
                if !generic_exports.is_empty() {
                    if let Item::Import {
                        kind: ImportKind::Items(names),
                        ..
                    } = &mut item
                    {
                        // Remove only template names exported by this confirmed
                        // source file. The concrete calls are specialized after
                        // the whole local graph is available.
                        let old_len = names.len();
                        names.retain(|name| !generic_exports.contains(name));
                        if names.is_empty() && old_len != 0 {
                            continue;
                        }
                    }
                }
                out.push(item);
                continue;
            }
            if namespace.is_some() {
                return Err(format!("{module}: resolved crate:: target disappeared"));
            }
            if visited.owned_files.is_some() {
                return Err(format!("owned artifact import {module:?} must resolve to an embedded project-local .mika/.crs source"));
            }
            if mikasa_syntax::builtin_imports::is_bare_utility(module) {
                if let Some(message) = mikasa_syntax::builtin_imports::bare_message(module) {
                    return Err(message);
                }
            }
            // A path can only mean a local file. Keeping it would turn every
            // `alias.name` of this import into a value that fails at run time.
            if names_local_file(module) {
                return Err(format!(
                    "import {module:?}: file not found next to {}",
                    if base.as_os_str().is_empty() {
                        Path::new(".").display()
                    } else {
                        base.display()
                    }
                ));
            }
            // unknown module (e.g. Rust path in a signature) — preserve it.
            out.push(item);
        } else {
            let scope = visited.active_private_scope.unwrap_or(ENTRY_SCOPE);
            visited
                .scope_items
                .entry(scope)
                .or_default()
                .push(out.len());
            out.push(item);
        }
    }
    Ok(None)
}

/// Whether an import spells a file of the project rather than a module name.
fn names_local_file(module: &str) -> bool {
    match Path::new(module).extension().and_then(|ext| ext.to_str()) {
        Some(ext) if ext == "rs" || mikasa_syntax::ext::SOURCE_EXTS.contains(&ext) => true,
        Some(_) => false,
        None => module.starts_with("./") || module.starts_with("../"),
    }
}

fn cargo_manifest(base: &Path, module: &str, visited: &mut Visited<'_>) -> Option<PathBuf> {
    if !(module.starts_with("./") || module.starts_with("../")) {
        return None;
    }
    let dir = Path::new(module);
    if matches!(
        dir.extension().and_then(|s| s.to_str()),
        Some("rs" | "mika" | "crs")
    ) {
        return None;
    }
    let manifest = base.join(dir).join("Cargo.toml");
    visited.is_file(&manifest).then_some(manifest)
}

fn collect_file(
    path: &Path,
    out: &mut Vec<Item>,
    visited: &mut Visited<'_>,
    rs_imports: Option<&mut Vec<RsImport>>,
    strict_module: bool,
) -> Result<(Option<LoadOutcome>, Vec<String>), String> {
    let (canonical, is_new) = visited.visit_file(path);
    if let Some(prior) = visited.module_modes.get(&canonical) {
        if *prior != strict_module {
            return Err(format!(
                "{} cannot be both a textual include and a named module",
                path.display()
            ));
        }
    } else {
        visited
            .module_modes
            .insert(canonical.clone(), strict_module);
    }
    if !strict_module {
        let owner = visited.active_private_scope;
        if let Some(prior) = visited.textual_owners.insert(canonical.clone(), owner) {
            if prior != owner {
                return Err(format!(
                    "{}: one textual include cannot belong to different module scopes",
                    path.display()
                ));
            }
        }
    }
    if !is_new {
        if strict_module && !visited.local_exports.contains_key(&canonical) {
            return Err(format!(
                "{}: cyclic module import has no verified export contract",
                path.display()
            ));
        }
        let exports = visited
            .generic_exports
            .get(&canonical)
            .cloned()
            .unwrap_or_default();
        return Ok((None, exports));
    }
    let source = source_utf8(path, visited.read_file(path)?)?;
    let src = configured(&source, path.display(), visited.target)?;
    let prog = visited.parse_user_source(&src, path, true)?;
    let info = visibility::scan_program(&prog);
    if strict_module
        && (visited.owned_files.is_some() || visited.source_trace.is_some())
        && info
            .declarations
            .values()
            .any(|declaration| declaration.visibility == visibility::Visibility::Crate)
    {
        return Err(format!("{}: pub(crate) module declarations require a live verified crate boundary; frozen source packages do not yet encode crate metadata",path.display()));
    }
    let entry = visited.entry_path.clone();
    let same_crate = visited.same_crate(&entry, path, Some(&info));
    let exports = generic_exports(&prog.items)
        .into_iter()
        .filter(|name| info.is_exported(name, same_crate))
        .collect::<Vec<_>>();
    visited
        .local_exports
        .insert(canonical.clone(), info.clone());
    let prior_scope = visited.active_private_scope;
    if strict_module {
        let id = visited.next_private_module;
        visited.next_private_module += 1;
        visited.active_private_scope = Some(id);
    }
    let scope = visited.active_private_scope;
    if let Some(id) = scope {
        let names = visited.scope_names.entry(id).or_default();
        for (name, declaration) in &info.declarations {
            // Textual includes within a named imported module share its
            // lexical scope, but do not silently add to its named export API.
            // Two modules may export the same name: the second keeps its own under
            // a name of its own, which the files that import it use.
            let exported = strict_module && info.is_exported(name, same_crate);
            let taken = exported
                && *visited
                    .export_owners
                    .entry(name.clone())
                    .or_insert_with(|| canonical.clone())
                    != canonical;
            if !exported || taken {
                let internal = format!("__mika_private_{id}_{name}");
                if names.insert(name.clone(), internal.clone()).is_some() {
                    return Err(format!(
                        "duplicate private module declaration {name:?} in {}",
                        path.display()
                    ));
                }
                if taken || strict_module && declaration.visibility == visibility::Visibility::Crate
                {
                    visited
                        .crate_private_names
                        .insert((canonical.clone(), name.clone()), internal);
                }
                if let Some(count) = visited.user_declarations.get_mut(name) {
                    *count = count.saturating_sub(1);
                }
            }
        }
    }
    visited
        .imported_sources
        .push((path.to_path_buf(), prog.source));
    let base = path.parent().unwrap_or_else(|| Path::new("."));
    if !exports.is_empty() {
        visited.generic_exports.insert(canonical, exports.clone());
    }
    let outcome = collect(prog.items, base, out, visited, rs_imports)?;
    if strict_module {
        let id = scope.expect("strict module assigned its own scope");
        let names = visited.scope_names.remove(&id).unwrap_or_default();
        let indices = visited.scope_items.remove(&id).unwrap_or_default();
        let mut scoped = Program {
            items: indices.iter().map(|&index| out[index].clone()).collect(),
            errors: vec![],
            source: String::new(),
        };
        mikasa_syntax::import_aliases::lower_module_privates(&mut scoped, &names);
        if let Some(error) = scoped.errors.first() {
            return Err(format!("{}: {}", path.display(), error.message));
        }
        for (index, item) in indices.into_iter().zip(scoped.items) {
            out[index] = item;
        }
        visited.active_private_scope = prior_scope;
    }
    Ok((outcome, exports))
}

fn generic_exports(items: &[Item]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| {
            if let Item::GenericFunction { name, .. } | Item::TypeAlias { name, .. } = item {
                Some(name.clone())
            } else {
                None
            }
        })
        .collect()
}

/// Merges the requested `cstd` functions (from the bundled [`CSTD_SRC`]) into
/// `out`. Honours the import list (`import { a, b } from @std` brings only `a`,
/// `b`; `import * from @std` brings all), skips the natively-handled functions
/// ([`CSTD_NATIVE`]), and never adds a name already present (so user definitions
/// and repeat imports don't duplicate). The source's own parse errors (the
/// native-only functions use constructs the AST parser can't lower) are ignored
/// — those items simply aren't merged.
fn merge_cstd(
    kind: &ImportKind,
    out: &mut Vec<Item>,
    visited: &mut Visited<'_>,
) -> Result<(), String> {
    let wanted: Option<&[String]> = match kind {
        ImportKind::Items(names) => Some(names),
        ImportKind::AliasedItems(_) => return Err("unresolved named import aliases".into()),
        ImportKind::Glob | ImportKind::Alias(_) | ImportKind::File => None, // None = take all eligible
    };
    if visited.cstd.is_none() {
        let src = configured(CSTD_SRC, "bundled std/cstd.mika", visited.target)?;
        visited.cstd = Some(parse_program(&src)
            .items
            .into_iter()
            .filter(|item| matches!(item, Item::Function {name,..} if !CSTD_NATIVE.contains(&name.as_str())))
            .map(Some)
            .collect());
    }
    if let Some(remaining) = &mut visited.cstd {
        remaining.retain_mut(|slot| {
            let Some(Item::Function { name, .. }) = slot else {
                return false;
            };
            if wanted.is_some_and(|names| !names.contains(name)) {
                return true;
            }
            if !out
                .iter()
                .any(|o| matches!(o, Item::Function { name: n, .. } if n == name))
            {
                if visited.direct_library
                    && matches!(kind, ImportKind::Glob)
                    && crate::native_cli::library::provides("std", name)
                {
                    // The glob marker binds it; a later named import may too.
                    return true;
                }
                if visited.direct_library
                    && wanted.is_some()
                    && crate::native_cli::library::provides("std", name)
                {
                    let names = [name.clone()];
                    out.push(crate::native_cli::library::marker(
                        "std",
                        &names,
                        Default::default(),
                    ));
                    *slot = None;
                    return false;
                }
                out.extend(slot.take());
            }
            false
        });
    }
    Ok(())
}

/// Resolves `<base>/<module>.<ext>`. Accepts `module` as a simple name or a
/// relative path (`./foo`, `foo/bar`), with or without the extension already in the name.
fn sibling(base: &Path, module: &str, ext: &str) -> Option<PathBuf> {
    let m = module.trim_start_matches("./");
    if m.is_empty() || m.contains("::") {
        return None; // Rust path (std::num::…), not a local file
    }
    let p = base.join(m);
    if p.extension().and_then(|e| e.to_str()) == Some(ext) {
        Some(p)
    } else {
        Some(p.with_extension(ext))
    }
}
