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

/// Parse every `import … from <module>` line in `text`. Single-line imports
/// (Mikasa's only form) with byte spans for the module and each imported name.
pub fn parse_imports(text: &str) -> Vec<ImportRef> {
    let mut out = Vec::new();
    let mut offset = 0usize; // byte offset of the current line's start
    for line in text.split_inclusive('\n') {
        let ltrim = line.trim_start();
        if ltrim.starts_with("import") && line.contains("from") {
            if let Some(imp) = parse_line(line, offset) {
                out.push(imp);
            }
        }
        offset += line.len();
    }
    out
}

fn parse_line(line: &str, line_off: usize) -> Option<ImportRef> {
    let fpos = line.rfind("from")?;
    let after = fpos + "from".len();
    let rest = &line[after..];
    let lead = rest.len() - rest.trim_start().len();
    let mod_start = after + lead;
    let raw = &line[mod_start..];
    // `from "…"` string path, or `from crate::math::vec2` / bare name.
    let module: String = if let Some(stripped) = raw.strip_prefix('"') {
        let end = stripped.find('"').map(|i| i + 1)?;
        raw[..=end].to_string()
    } else {
        raw.chars()
            .take_while(|c| {
                c.is_alphanumeric()
                    || *c == '_'
                    || *c == '@'
                    || *c == ':'
                    || *c == '/'
                    || *c == '.'
                    || *c == '\\'
            })
            .collect()
    };
    if module.is_empty() {
        return None;
    }
    let mstart = line_off + mod_start;
    let module_span = Span::new(mstart as u32, (mstart + module.len()) as u32);

    let mut names = Vec::new();
    if let (Some(ob), Some(cb)) = (line.find('{'), line.find('}')) {
        if ob < cb {
            let mut cursor = ob + 1;
            for raw in line[ob + 1..cb].split(',') {
                let name = raw.trim();
                if name.is_empty() {
                    cursor += raw.len() + 1;
                    continue;
                }
                if let Some(rel) = line[cursor..cb].find(name) {
                    let ns = line_off + cursor + rel;
                    names.push((
                        name.to_string(),
                        Span::new(ns as u32, (ns + name.len()) as u32),
                    ));
                    cursor = cursor + rel + name.len();
                }
            }
        }
    } else {
        // `import name from module` (single binding, no braces).
        let after_kw = ltrim_after_keyword(line, "import");
        let nm: String = after_kw
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if !nm.is_empty() && nm != "from" {
            if let Some(rel) = line.find(&nm) {
                let ns = line_off + rel;
                names.push((nm.clone(), Span::new(ns as u32, (ns + nm.len()) as u32)));
            }
        }
    }

    Some(ImportRef {
        module,
        module_span,
        names,
    })
}

fn ltrim_after_keyword<'a>(line: &'a str, kw: &str) -> &'a str {
    let i = line.find(kw).map(|p| p + kw.len()).unwrap_or(0);
    line[i..].trim_start()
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
        mikasa_syntax::portable_data::NAME => return Resolution::Stdlib,
        name if mikasa_syntax::portable_std::module(name).is_some() => return Resolution::Stdlib,
        "fs" | "net" | "ws" | "http" | "time" | "url" | "json" | "crypto" | "reflect" | "fd"
        | "du" | "grep" | "awk" | "jq" | "csv_text" | "text_data" | "zlib_bytes" | "pqc"
        | "atomic" | "sync" => return Resolution::Stdlib,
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
    Resolution::Unknown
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
