//! Multi-file loading + the component registry.
//!
//! `import { Card } from "./card.mui"` lets one MUI file use views defined in
//! another as elements. The [`load`] function parses an entry file, follows its
//! imports (relative to each importing file), and returns a [`Loaded`] bundle:
//! the entry document plus a [`Registry`] mapping every importable view name to
//! its [`View`]. Both the runtime and the codegen consume the registry to
//! instantiate `Card(...)` by inlining `Card`'s body with the call's args bound
//! to its params.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::ast::{Document, Import, ImportKind, View};

/// A view available for instantiation as an element, keyed by name.
pub type Registry = HashMap<String, View>;

/// The result of loading an entry file and its import graph.
pub struct Loaded {
    /// The parsed entry document (its own views, app block, imports).
    pub entry: Document,
    /// Every imported component view, by name. The entry's own views are not
    /// included here (they're in `entry.views`); only names brought in via
    /// `import` from other files. Use [`Loaded::component`] to look one up.
    pub components: Registry,
    /// Non-fatal load problems (missing file, unknown name) — surfaced so the
    /// caller can report them without aborting the render.
    pub warnings: Vec<String>,
    /// Every file that contributed to this load: the entry plus every import
    /// that was successfully read, transitively (normalized, de-duplicated).
    /// Hot-reload watches all of these so editing an imported component (e.g.
    /// `card.mui`) reloads the window, not just edits to the entry file.
    pub sources: Vec<PathBuf>,
}

impl Loaded {
    /// Look up a component (imported view) by element name.
    pub fn component(&self, name: &str) -> Option<&View> {
        self.components.get(name)
    }

    /// The full set of views instantiable from the entry document: the imported
    /// components PLUS the entry file's *own* views — so sibling `view`s in one
    /// file can use each other as elements (e.g. an `Installer` view rendering a
    /// `Pill` view defined just below it). Imported names win on a clash. Both
    /// the runtime and the codegen build from this (not the bare `components`
    /// map, which is imports-only).
    pub fn registry(&self) -> Registry {
        let mut reg = self.components.clone();
        for v in &self.entry.views {
            reg.entry(v.name.clone()).or_insert_with(|| v.clone());
        }
        reg
    }
}

/// Parse `entry_path` and resolve its import graph. Reads files from disk; for
/// a string-only flow (tests / in-memory), use [`load_from`].
pub fn load(entry_path: &Path) -> std::io::Result<Loaded> {
    let src = std::fs::read_to_string(entry_path)?;
    Ok(load_with(&src, entry_path, &mut |p| {
        std::fs::read_to_string(p)
    }))
}

/// Like [`load`] but takes the already-read entry source (so callers that
/// already hold it — e.g. the hot-reload loop — don't read twice).
pub fn load_from(entry_src: &str, entry_path: &Path) -> Loaded {
    load_with(entry_src, entry_path, &mut |p| std::fs::read_to_string(p))
}

/// Core loader, parameterised over a file reader so it's testable without
/// touching disk. Resolves imports breadth-first, relative to each importing
/// file's directory, de-duplicating already-visited paths.
pub fn load_with(
    entry_src: &str,
    entry_path: &Path,
    read: &mut dyn FnMut(&Path) -> std::io::Result<String>,
) -> Loaded {
    let mut entry = crate::parse(entry_src);
    let mut components: Registry = HashMap::new();
    let mut warnings = Vec::new();
    let mut visited: Vec<PathBuf> = vec![normalize(entry_path)];

    // Keep the entry index for imports that turn out to request MUI
    // components rather than foreign language symbols.
    let mut queue: Vec<(PathBuf, Import, Option<usize>)> = entry
        .imports
        .iter()
        .enumerate()
        .map(|(index, imp)| (dir_of(entry_path), imp.clone(), Some(index)))
        .collect();

    while let Some((base_dir, imp, entry_index)) = queue.pop() {
        let resolved = resolve_path(&base_dir, &imp.path);
        let norm = normalize(&resolved);
        let already = visited.contains(&norm);
        let src = match read(&resolved) {
            Ok(s) => s,
            Err(e) => {
                warnings.push(format!("import {:?}: {}", imp.path, e));
                continue;
            }
        };
        if !already {
            visited.push(norm);
        }
        // Rust and ordinary Mikasa logic still go through foreign codegen.
        // A Mikasa import that requests only declared views is a component
        // import, even if the file does not use the .mui extension.
        if imp.kind == ImportKind::Rust {
            continue;
        }
        let doc = crate::parse(&src);
        if imp.kind == ImportKind::Mikasa {
            let component_only = !imp.names.is_empty()
                && imp
                    .names
                    .iter()
                    .all(|name| doc.views.iter().any(|view| &view.name == name));
            if !component_only {
                continue;
            }
            if let Some(index) = entry_index {
                entry.imports[index].kind = ImportKind::Mui;
            }
        }
        for e in &doc.errors {
            warnings.push(format!("{}: {}", imp.path, e.message));
        }
        // Move the requested view trees into the registry. Reverse order
        // preserves the first declaration when a file repeats a view name.
        for name in &imp.names {
            if !doc.views.iter().any(|v| &v.name == name) {
                warnings.push(format!("`{}` not found in {:?}", name, imp.path));
            }
        }
        for view in doc.views.into_iter().rev() {
            if imp.names.contains(&view.name) {
                components.insert(view.name.clone(), view);
            }
        }
        // Follow this file's own imports (transitive), relative to its dir.
        if !already {
            let this_dir = dir_of(&resolved);
            for nested in doc.imports {
                queue.push((this_dir.clone(), nested, None));
            }
        }
    }

    Loaded {
        entry,
        components,
        warnings,
        // `visited` is the entry + every successfully-read import (normalized,
        // de-duplicated) — exactly the set hot-reload should watch.
        sources: visited,
    }
}

fn dir_of(p: &Path) -> PathBuf {
    p.parent().map(Path::to_path_buf).unwrap_or_default()
}

/// Resolve an import path string against the importing file's directory. A
/// relative path joins onto `base_dir`; an absolute path is used as-is.
/// Lexically collapses `.` / `..` so Emscripten MEMFS (and other VFS hosts)
/// can open `../card/card.mui` the same way a real filesystem would.
fn resolve_path(base_dir: &Path, raw: &str) -> PathBuf {
    let p = Path::new(raw);
    let joined = if p.is_absolute() {
        p.to_path_buf()
    } else {
        base_dir.join(p)
    };
    lexically_normalize(&joined)
}

/// Collapse `.` and `..` without touching the filesystem. Needed when the
/// host VFS cannot open raw `a/../b` paths (browser MEMFS).
fn lexically_normalize(p: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        out
    }
}

/// Best-effort path normalization for cycle detection (canonicalize when the
/// file exists, else the lexical path). Avoids re-reading a file twice.
fn normalize(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| lexically_normalize(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_imported_component() {
        // Two in-memory files: app.mui imports Card from card.mui.
        let app_src = "import { Card } from \"./card.mui\"\nview Main() { Card(title: \"hi\") }";
        let card_src = "view Card(title: string = \"\") { Text(\"${title}\") }";

        let mut read = |p: &Path| -> std::io::Result<String> {
            if p.to_string_lossy().replace('\\', "/").ends_with("card.mui") {
                Ok(card_src.to_string())
            } else {
                Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no"))
            }
        };
        let loaded = load_with(app_src, Path::new("/proj/app.mui"), &mut read);
        assert!(
            loaded.warnings.is_empty(),
            "warnings: {:?}",
            loaded.warnings
        );
        let card = loaded.component("Card").expect("Card registered");
        assert_eq!(card.name, "Card");
        assert_eq!(card.params.len(), 1);
        // `sources` is the hot-reload watch set: the entry + the imported file.
        assert_eq!(loaded.sources.len(), 2, "sources: {:?}", loaded.sources);
        assert!(loaded
            .sources
            .iter()
            .any(|p| p.to_string_lossy().replace('\\', "/").ends_with("card.mui")));
    }

    #[test]
    fn mikasa_view_imports_are_components_but_logic_imports_are_unchanged() {
        let entry = r#"
import { Card } from "./card.mika"
import { score } from "./logic.mika"
view Main() { Card() }
"#;
        let mut read = |path: &Path| -> std::io::Result<String> {
            match path.file_name().and_then(|name| name.to_str()) {
                Some("card.mika") => {
                    Ok("import { Badge } from \"./badge.mika\"\nview Card() { Badge() }".into())
                }
                Some("badge.mika") => Ok("view Badge() { Text(\"badge\") }".into()),
                Some("logic.mika") => Ok("func int score() { return 42 }".into()),
                _ => Err(std::io::ErrorKind::NotFound.into()),
            }
        };
        let loaded = load_with(entry, Path::new("/proj/app.mui"), &mut read);
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        assert_eq!(loaded.entry.imports[0].kind, ImportKind::Mui);
        assert_eq!(loaded.entry.imports[1].kind, ImportKind::Mikasa);
        assert!(loaded.component("Card").is_some());
        assert!(loaded.component("Badge").is_some());
        assert!(loaded.component("score").is_none());
        assert_eq!(loaded.sources.len(), 4);
    }

    #[test]
    fn imported_views_keep_first_declaration_and_requested_names_only() {
        let source = r#"import { Card, Badge } from "./widgets.mui"
view Main() { Card() }"#;
        let widgets = "view Card(first: int) {} view Other() {} view Card() {} view Badge() {}";
        let loaded = load_with(source, Path::new("main.mui"), &mut |_| Ok(widgets.into()));
        assert_eq!(loaded.components.len(), 2);
        assert_eq!(loaded.component("Card").unwrap().params[0].name, "first");
        assert!(loaded.component("Badge").is_some());
        assert!(loaded.component("Other").is_none());
    }

    #[test]
    fn missing_name_warns_not_panics() {
        let app_src = "import { Nope } from \"./card.mui\"\nview Main() { Text(\"x\") }";
        let card_src = "view Card() { Text(\"hi\") }";
        let mut read = |_: &Path| -> std::io::Result<String> { Ok(card_src.to_string()) };
        let loaded = load_with(app_src, Path::new("/proj/app.mui"), &mut read);
        assert!(loaded.component("Nope").is_none());
        assert_eq!(loaded.warnings.len(), 1);
    }

    #[test]
    fn registry_includes_same_file_views() {
        // A file whose entry view renders a sibling view defined in the same
        // file (the `Pill`/`LogLine` case): `components` is imports-only, but
        // `registry()` must expose the file's own views so they're instantiable.
        let src = "view Main() { Pill(text: \"x\") }\nview Pill(text: string = \"\") { Text(\"${text}\") }";
        let mut read = |_: &Path| -> std::io::Result<String> {
            Err(std::io::Error::from(std::io::ErrorKind::NotFound))
        };
        let loaded = load_with(src, Path::new("/proj/app.mui"), &mut read);
        assert!(
            loaded.component("Pill").is_none(),
            "components is imports-only"
        );
        let reg = loaded.registry();
        assert!(reg.contains_key("Pill"), "registry exposes same-file Pill");
        assert!(
            reg.contains_key("Main"),
            "registry exposes the entry view too"
        );
    }
}
