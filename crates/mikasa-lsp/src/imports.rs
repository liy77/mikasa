//! Import resolution for diagnostics + hover.
//!
//! Mikasa's `import { Name } from module` can point at the standard library
//! (`std`/`cstd`/…), a sibling source file (a local `.crs`/`.rs`/`.mui` module),
//! or an external crate declared in `properties.kson`. This module parses the
//! import lines (with byte spans, so the LSP can place diagnostics), and
//! resolves each target so the server can warn about unresolved imports and
//! describe resolved ones on hover.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use mikasa_syntax::ast::Span;

/// One parsed `import` line: the module and the names it brings in, each with a
/// byte span into the source.
pub struct ImportRef {
    pub module: String,
    pub module_span: Span,
    pub names: Vec<(String, Span)>,
    pub aliases: Vec<(Span, String, Span)>,
    pub named: bool,
    pub glob: bool,
    pub list_span: Option<Span>,
}

impl ImportRef {
    pub fn local_bindings(&self) -> impl Iterator<Item = (&str, &str, Span)> + '_ {
        self.names.iter().map(|(name, span)| {
            if let Some((_, alias, local_span)) = self
                .aliases
                .iter()
                .find(|(export_span, _, _)| export_span == span)
            {
                (name.as_str(), alias.as_str(), *local_span)
            } else {
                (name.as_str(), name.as_str(), *span)
            }
        })
    }
    pub fn export_for_local(&self, local: &str) -> Option<&str> {
        self.local_bindings()
            .find_map(|(export, binding, _)| (binding == local).then_some(export))
    }
}

/// What an import's module resolves to.
#[derive(Clone)]
pub enum Resolution {
    /// Rust/Mikasa standard library (`std`, `core`, `alloc`, `crate`, …).
    Stdlib,
    /// Mikasa's bundled standard library.
    Cstd,
    /// A sibling source file (the given file name).
    Local(String),
    /// An external crate declared in properties.kson, with its version.
    Crate(String),
    /// Not found anywhere.
    Unknown,
}

impl Resolution {
    pub fn is_found(&self) -> bool {
        !matches!(self, Resolution::Unknown)
    }

    /// A markdown description for hover.
    pub fn describe(&self, module: &str) -> String {
        match self {
            Resolution::Stdlib => format!("**`{module}`** — standard library module."),
            Resolution::Cstd => {
                format!("**`{module}`** — Mikasa's bundled standard library (`@std`; legacy `mika` and `cstd`).")
            }
            Resolution::Local(file) => {
                format!("**`{module}`** — local module (`{file}`).")
            }
            Resolution::Crate(ver) => {
                format!("**`{module}`** — external crate, version `{ver}` (from properties.kson).")
            }
            Resolution::Unknown if module.starts_with("crate::") => {
                format!("**`{module}`** — no unique module inside this project's crate namespace.")
            }
            Resolution::Unknown if module.starts_with('@') => {
                format!("**`{module}`** - unknown Mikasa built-in library.")
            }
            Resolution::Unknown => format!(
                "**`{module}`** — ⚠️ not found. Not std/cstd, no sibling file, and not in \
                 properties.kson. Run `cforge install {module}` to add it."
            ),
        }
    }
}

/// Parse import targets and item spans from the same tokenizer as the language
/// parser. Multi-line named lists, comments and UTF-8 byte ranges stay intact.
pub fn parse_imports(text: &str) -> Vec<ImportRef> {
    use mikasa_syntax::tokenizer::{kind::TokenKind as K, tokenizer::Tokenizer};
    let tokens: Vec<_> = Tokenizer::source_tokens(text)
        .filter(|(token, _)| !matches!(token.kind, K::Whitespace | K::Comment | K::DocComment))
        .collect();
    let mut imports = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        if !matches!(tokens[i].0.kind, K::Import | K::ImportAll) {
            i += 1;
            continue;
        }
        let start = i;
        i += 1;
        let mut names: Vec<(String, Span)> = Vec::new();
        let mut aliases = Vec::new();
        let mut pending_alias = false;
        let mut list_start = None;
        let mut list_span = None;
        let mut glob = tokens[start].0.kind == K::ImportAll;
        while let Some((token, span)) = tokens.get(i) {
            if token.value == "from" {
                break;
            }
            if matches!(token.kind, K::Import | K::Eof | K::Semicolon)
                || (token.kind == K::Newline && list_start.is_none())
            {
                break;
            }
            match token.kind {
                K::BraceStart => list_start = Some(span.end),
                K::BraceEnd => {
                    if let Some(begin) = list_start.take() {
                        list_span = Some(Span::new(begin as u32, span.start as u32));
                    }
                }
                K::ModuleVar | K::Identifier | K::ModulePath if token.value != "import" => {
                    let token_span = Span::new(span.start as u32, span.end as u32);
                    if list_start.is_some() && token.value == "as" {
                        pending_alias = true;
                    } else if pending_alias {
                        if let Some((_, export_span)) = names.last() {
                            aliases.push((*export_span, token.value.clone(), token_span));
                        }
                        pending_alias = false;
                    } else {
                        names.push((token.value.clone(), token_span));
                    }
                }
                _ if token.value == "*" => glob = true,
                _ => {}
            }
            i += 1;
        }
        // File import and incomplete forms: the editor handles partial
        // completions independently; do not consume the next declaration.
        if tokens.get(i).is_none_or(|(token, _)| token.value != "from") {
            i = i.max(start + 1);
            continue;
        }
        i += 1;
        if names.is_empty() && list_span.is_none() {
            glob = true;
        }
        let module_start = i;
        while let Some((token, _)) = tokens.get(i) {
            if matches!(token.kind, K::Newline | K::Semicolon | K::Eof | K::Import) {
                break;
            }
            i += 1;
        }
        if i == module_start {
            continue;
        }
        let first = tokens[module_start].1.start;
        let last = tokens[i - 1].1.end;
        let Some(module) = text.get(first..last) else {
            continue;
        };
        let module = module.trim_end();
        if module.is_empty() {
            continue;
        }
        imports.push(ImportRef {
            module: module.to_owned(),
            module_span: Span::new(first as u32, (first + module.len()) as u32),
            names,
            aliases,
            named: list_span.is_some(),
            glob,
            list_span,
        });
    }
    imports
}

/// Resolve an import module against the standard library, sibling files in
/// `doc_dir`, and the nearest `properties.kson` dependency list.
pub fn resolve(module: &str, doc_dir: Option<&Path>) -> Resolution {
    Resolver::new(doc_dir).lookup(module).clone()
}

/// Deduplicate probes in a single diagnostics pass. This deliberately does
/// not outlive the request: sibling files or manifests may change without an
/// edit notification for the document being analyzed.
pub struct Resolver<'a> {
    dir: Option<&'a Path>,
    manifests: Option<HashMap<String, String>>,
    imports: HashMap<String, Resolution>,
}

impl<'a> Resolver<'a> {
    pub fn new(dir: Option<&'a Path>) -> Self {
        Self {
            dir,
            manifests: None,
            imports: HashMap::new(),
        }
    }

    pub fn lookup(&mut self, module: &str) -> &Resolution {
        let module = module.trim().trim_matches('"');
        self.imports
            .entry(module.to_owned())
            .or_insert_with(|| resolve_inner(module, self.dir, &mut self.manifests))
    }
}

fn resolve_inner(
    m: &str,
    doc_dir: Option<&Path>,
    manifests: &mut Option<HashMap<String, String>>,
) -> Resolution {
    if m.starts_with('@') {
        return match mikasa_syntax::builtin_imports::resolve(m) {
            Some("mika") => Resolution::Cstd,
            Some(_) => Resolution::Stdlib,
            None => Resolution::Unknown,
        };
    }
    // Projects share the same exact root-anchored resolver as the compiler.
    if m.starts_with("crate::") && doc_dir.is_some_and(|dir| namespace_root(dir).is_some()) {
        return doc_dir
            .and_then(|dir| ordinary_namespace(m, dir))
            .map_or(Resolution::Unknown, |candidate| {
                Resolution::Local(candidate.path.display().to_string())
            });
    }
    let root = m.split("::").next().unwrap_or(m);
    match root {
        "std" | "core" | "alloc" | "crate" | "self" | "super" => {
            // `crate::math::vec2` is a local path, not the Rust stdlib keyword alone.
            if m.contains("::") && matches!(root, "crate" | "self" | "super") {
                if let Some(dir) = doc_dir {
                    if let Some(local) = resolve_path_local(m, dir) {
                        return Resolution::Local(local);
                    }
                }
                return Resolution::Local(m.replace("::", "/") + ".crs");
            }
            return Resolution::Stdlib;
        }
        "cstd" | "mika" => return Resolution::Cstd,
        name if mikasa_syntax::builtin_imports::bundled_module(name)
            .is_some_and(|module| !mikasa_syntax::builtin_imports::is_fallback_utility(module)) =>
        {
            return Resolution::Stdlib
        }
        _ => {}
    }
    if let Some(dir) = doc_dir {
        if m.contains("::") || m.contains('/') || m.contains('.') {
            if let Some(local) = resolve_path_local(m, dir) {
                return Resolution::Local(local);
            }
        }
        for ext in ["mika", "crs", "rs", "mui", "crm"] {
            if dir.join(format!("{root}.{ext}")).exists() {
                return Resolution::Local(format!("{root}.{ext}"));
            }
        }
        if let Some(ver) = manifests
            .get_or_insert_with(|| load_manifests(dir))
            .get(root)
        {
            return Resolution::Crate(ver.clone());
        }
    }
    if mikasa_syntax::builtin_imports::bundled_module(m).is_some() {
        return Resolution::Stdlib;
    }
    Resolution::Unknown
}

fn namespace_root(dir: &Path) -> Option<PathBuf> {
    dir.canonicalize()
        .ok()?
        .ancestors()
        .find(|p| p.join("properties.kson").is_file())
        .map(Path::to_path_buf)
}
fn ordinary_namespace(
    module: &str,
    dir: &Path,
) -> Option<mikasa_syntax::crate_namespace::Candidate> {
    let root = namespace_root(dir)?;
    let mut candidate =
        mikasa_syntax::crate_namespace::select(&root, module, Path::is_file).ok()??;
    let canonical = candidate.path.canonicalize().ok()?;
    if !canonical.starts_with(&root)
        || canonical
            .parent()?
            .ancestors()
            .take_while(|p| *p != root.as_path())
            .any(|p| p.join("properties.kson").is_file())
    {
        return None;
    }
    candidate.path = canonical;
    Some(candidate)
}

/// Find an actual local Mikasa source using the Astra loader's sibling
/// precedence. Unlike the hover resolver this never invents a missing path
/// or guesses a Rust module. Bound the subsequent editor read.
pub fn local_mikasa_source(module: &str, dir: Option<&Path>) -> Option<(PathBuf, String)> {
    let dir = dir?;
    let spelling = module.trim().trim_matches('"');
    if spelling.starts_with("crate::") {
        let candidate = ordinary_namespace(spelling, dir)?;
        if candidate.kind != mikasa_syntax::crate_namespace::Kind::Mikasa {
            return None;
        }
        return read_local_mikasa(candidate.path);
    }
    let module = spelling.trim_start_matches("./");
    if module.is_empty() || module.starts_with('@') || module.contains("::") {
        return None;
    }
    let base = dir.join(module);
    // The Astra loader prefers an explicit Cargo directory, then a Rust
    // sibling, then a Mikasa sibling; do not advise on the wrong module.
    if ((spelling.starts_with("./") || spelling.starts_with("../"))
        && !matches!(
            base.extension().and_then(|s| s.to_str()),
            Some("rs" | "mika" | "crs")
        )
        && base.join("Cargo.toml").is_file())
        || base.with_extension("rs").is_file()
        || matches!(
            base.extension().and_then(|s| s.to_str()),
            Some("rs" | "mui" | "crm")
        )
    {
        return None;
    }
    let path = mikasa_syntax::ext::SOURCE_EXTS.iter().find_map(|ext| {
        let p = if base.extension().and_then(|e| e.to_str()) == Some(*ext) {
            base.clone()
        } else {
            base.with_extension(ext)
        };
        p.is_file().then_some(p)
    })?;
    read_local_mikasa(path)
}

/// Unsaved text of the documents open in the editor.
static OPEN: once_cell::sync::Lazy<dashmap::DashMap<String, ropey::Rope>> =
    once_cell::sync::Lazy::new(dashmap::DashMap::new);

/// A comparable spelling of a file path.
pub fn path_key(path: &Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    for c in path.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                parts.pop();
            }
            std::path::Component::RootDir => {}
            other => {
                let s = other.as_os_str().to_string_lossy();
                parts.push(s.strip_prefix(r"\\?\").unwrap_or(&s).to_owned());
            }
        }
    }
    let key = parts.join("/");
    if cfg!(windows) {
        key.to_lowercase()
    } else {
        key
    }
}

pub fn set_open_source(path: &Path, text: Option<ropey::Rope>) {
    match text {
        Some(text) => {
            OPEN.insert(path_key(path), text);
        }
        None => {
            OPEN.remove(&path_key(path));
        }
    }
}

pub fn open_source(path: &Path) -> Option<String> {
    if OPEN.is_empty() {
        return None;
    }
    OPEN.get(&path_key(path)).map(|t| t.to_string())
}

fn read_local_mikasa(path: PathBuf) -> Option<(PathBuf, String)> {
    // No unbounded allocation from diagnostics/interactive completion.
    // Oversized or unreadable sources remain compiler responsibility.
    use std::io::Read;
    const MAX_SOURCE: u64 = 2 * 1024 * 1024;
    if let Some(text) = open_source(&path) {
        return (text.len() as u64 <= MAX_SOURCE).then_some((path, text));
    }
    let file = std::fs::File::open(&path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_SOURCE + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_SOURCE {
        return None;
    }
    Some((path, String::from_utf8(bytes).ok()?))
}

pub fn local_module_visibility(
    module: &str,
    importer: &Path,
    target: mikasa_syntax::config::ConfigTarget<'_>,
) -> Option<(mikasa_syntax::visibility::ModuleVisibility, bool)> {
    let (path, source) = local_mikasa_source(module, importer.parent())?;
    // Match module loader selection: inactive items aren't visible, macro
    // expansions can introduce declarations, and comptime may lower source.
    let selected = mikasa_syntax::config::filter_source(&source, target).ok()?;
    let expanded = mikasa_syntax::macros::expand_source(&selected).ok()?;
    let selected = mikasa_syntax::config::filter_source(&expanded.source, target).ok()?;
    let lowered = mikasa_syntax::comptime::lower_source(&selected).ok()?;
    let same = mikasa_syntax::visibility::same_crate(importer, &path);
    Some((mikasa_syntax::visibility::scan(&lowered), same))
}

/// Map `crate::math::vec2` / `./math/vec2.crs` / `math::vec2` to a file under `dir`.
fn resolve_path_local(module: &str, dir: &Path) -> Option<String> {
    let mut p = module.trim().trim_matches('"').to_string();
    for ext in [".mika", ".crs", ".crm", ".rs", ".mui"] {
        if let Some(s) = p.strip_suffix(ext) {
            p = s.to_string();
            break;
        }
    }
    if let Some(rest) = p.strip_prefix("crate::") {
        p = rest.to_string();
    } else if let Some(rest) = p.strip_prefix("self::") {
        p = rest.to_string();
    }
    // `super::` walks up from doc_dir — approximate one level per super.
    let mut base = dir.to_path_buf();
    while let Some(rest) = p.strip_prefix("super::") {
        base = base.parent().unwrap_or(&base).to_path_buf();
        p = rest.to_string();
    }
    p = p.replace("::", "/").replace('\\', "/");
    while p.starts_with("./") {
        p = p[2..].to_string();
    }
    for ext in ["mika", "crs", "rs", "crm", "mui"] {
        let cand = base.join(format!("{p}.{ext}"));
        if cand.exists() {
            return Some(cand.file_name()?.to_string_lossy().into_owned());
        }
    }
    // Prefer returning the expected relative crs path even if missing — hover
    // can still show it as local.
    if !p.is_empty() {
        return Some(format!("{p}.crs"));
    }
    None
}

/// Walk up from `dir` looking for a `properties.kson`; if found, return the
/// version pinned for `module` under `$dependencies` (string values only).
fn load_manifests(dir: &Path) -> HashMap<String, String> {
    let mut deps = HashMap::new();
    for d in dir.ancestors().take(9) {
        let manifest = d.join("properties.kson");
        if let Ok(text) = std::fs::read_to_string(&manifest) {
            manifest_deps(&text, &mut deps);
        }
    }
    deps
}

fn manifest_deps(text: &str, deps: &mut HashMap<String, String>) {
    let mut in_deps = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if !line.starts_with(char::is_whitespace) {
            in_deps = trimmed == "$dependencies";
            continue;
        }
        if !in_deps {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            deps.entry(k.trim().to_owned())
                .or_insert_with(|| v.trim().trim_matches('"').to_owned());
        }
    }
}

/// Directory of a `file://` document URI.
pub fn dir_of_uri(uri: &tower_lsp::lsp_types::Url) -> Option<PathBuf> {
    uri.to_file_path()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn crate_namespace_matches_project_root_and_visibility() {
        let root =
            std::env::temp_dir().join(format!("mikasa-lsp-crate-namespace-{}", std::process::id()));
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join("math")).unwrap();
        std::fs::write(root.join("properties.kson"), "name='test'\n").unwrap();
        std::fs::write(
            root.join("math/ops.mika"),
            "pub(crate) func int inside(){return 1}\nprivate func int secret(){return 2}\n",
        )
        .unwrap();
        let importer = root.join("src/main.mika");
        std::fs::write(&importer, "func main(){}\n").unwrap();
        let (vis, same) = local_module_visibility(
            "crate::math::ops",
            &importer,
            mikasa_syntax::config::ConfigTarget::host("native"),
        )
        .unwrap();
        assert!(same && vis.is_exported("inside", same) && !vis.is_exported("secret", same));
        let dir = root.join("src");
        assert!(
            matches!(Resolver::new(Some(&dir)).lookup("crate::math::ops"),Resolution::Local(p) if p.ends_with("ops.mika"))
        );
        std::fs::write(root.join("math/ops.rs"), "pub fn inside()->i64{1}").unwrap();
        assert!(!Resolver::new(Some(&dir))
            .lookup("crate::math::ops")
            .is_found());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn manifest_snapshot_is_reused_but_next_request_observes_disk_changes() {
        static N: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "mikasa-lsp-manifest-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&root).unwrap();
        let path = root.join("properties.kson");
        std::fs::write(&path, "$dependencies\n  alpha = \"1\"\n  beta = \"3\"\n").unwrap();
        let mut first = Resolver::new(Some(&root));
        assert!(matches!(first.lookup("alpha"),Resolution::Crate(v) if v=="1"));
        std::fs::write(&path, "$dependencies\n  alpha = \"2\"\n  gamma = \"5\"\n").unwrap();
        assert!(matches!(first.lookup("beta"),Resolution::Crate(v) if v=="3"));
        assert!(!first.lookup("gamma").is_found());
        let mut second = Resolver::new(Some(&root));
        assert!(matches!(second.lookup("alpha"),Resolution::Crate(v) if v=="2"));
        assert!(matches!(second.lookup("gamma"),Resolution::Crate(v) if v=="5"));
        std::fs::write(root.join("missing.mika"), "func main() {}").unwrap();
        assert!(matches!(second.lookup("missing"), Resolution::Local(_)));
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
#[test]
fn reserved_builtin_imports_are_recognized() {
    let src = "import { quic_client } from @quic\n";
    let imports = parse_imports(src);
    assert_eq!(imports[0].module, "@quic");
    assert!(matches!(resolve("@quic", None), Resolution::Stdlib));
    assert!(matches!(resolve("@std", None), Resolution::Cstd));
    assert!(matches!(
        resolve("@unregistered", None),
        Resolution::Unknown
    ));
}

#[cfg(test)]
#[test]
fn multiline_reserved_import_names_and_spans_use_source_tokens() {
    let text = "import {\n    read,\n    write\n} from @fs // from @other\n";
    let imports = parse_imports(text);
    assert_eq!(imports.len(), 1);
    let import = &imports[0];
    assert_eq!(import.module, "@fs");
    assert_eq!(
        import
            .names
            .iter()
            .map(|(n, _)| n.as_str())
            .collect::<Vec<_>>(),
        ["read", "write"]
    );
    assert_eq!(
        &text[import.module_span.start as usize..import.module_span.end as usize],
        "@fs"
    );
    for (name, span) in &import.names {
        assert_eq!(name, &text[span.start as usize..span.end as usize]);
    }
}
#[test]
fn named_import_alias_spans_and_catalog_lookup() {
    let text = "import {\n min as smaller, max, min as another\n} from @cmp\n";
    let imports = parse_imports(text);
    let imp = &imports[0];
    assert_eq!(
        imp.names
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        ["min", "max", "min"]
    );
    assert_eq!(imp.export_for_local("smaller"), Some("min"));
    assert_eq!(imp.export_for_local("another"), Some("min"));
    assert_eq!(imp.export_for_local("max"), Some("max"));
    assert_eq!(imp.export_for_local("min"), None);
    for (_, local, span) in imp.local_bindings() {
        assert_eq!(&text[span.start as usize..span.end as usize], local);
    }
}
