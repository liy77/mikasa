//! Transpile standalone files and wire their generated Rust modules.

#[path = "files_lson.rs"]
mod files_lson;
use colored::Colorize;
use std::{fs, path};

use super::interop;
use crate::transpiler::{
    build::configuration as config, cache, diagnostics::pretty, MIKASA_VERSION, VERSION,
};
use crate::{parser, tokenizer::tokenizer::Tokenizer, vprint};

pub fn compile(
    files: Vec<String>,
    input_dir: Option<String>,
    output_dir: Option<String>,
) -> Vec<String> {
    let build_dir = path::Path::new(output_dir.as_deref().unwrap_or("./dist")).join("rust");
    config::set_build_root(&build_dir);
    let mut all_dependencies = Vec::new();
    let mut cargo_imports = interop::CargoImports::default();

    // When the user passes a single `.crs` file (no input dir), treat it as
    // the program's entry point and emit it as `dist/rust/src/main.rs`. That
    // is the path Cargo treats as the default binary, so a subsequent
    // `cargo run` always picks up *this* compilation instead of falling back
    // to whatever `main.rs` was left over from an earlier build.
    let single_file_entry = input_dir.is_none() && files.len() == 1;

    // Output `src/` root, and the Rust modules copied in verbatim (so a Mikasa
    // project can mix hand-written `.rs` files next to its `.crs` sources).
    let src_root = format!(
        "{}/rust/src/",
        output_dir.clone().unwrap_or("./dist".to_string())
    );
    let mut rust_modules: Vec<String> = Vec::new();
    // Output files written, for the post-compile tree.
    let mut written: Vec<String> = Vec::new();
    // Stems of every local source file (`.rs`/`.crs`). An `import { … } from
    // <name>` that matches one of these is a sibling module, not a crate
    // dependency, so we drop it from the detected deps before generate_toml.
    let mut local_modules: Vec<String> = Vec::new();

    let mut files: Vec<String> = files
        .into_iter()
        .map(|f| f.replace(path::MAIN_SEPARATOR_STR, "/"))
        .collect();
    let mut next = 0;
    while next < files.len() {
        let file = files[next].clone();
        let is_entry = single_file_entry && next == 0;
        next += 1;
        if let Some(stem) = path::Path::new(&file).file_stem().and_then(|s| s.to_str()) {
            local_modules.push(stem.to_string());
        }
        let ext = path::Path::new(&file)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        // Rust files are linked in verbatim, not transpiled. A lone `.rs` file
        // is the program's entry (emitted as `main.rs`); otherwise it's a module
        // copied alongside the transpiled Mikasa, wired in below so a Mikasa
        // `import { x } from <module>` (→ `use <module>::{x}`) resolves.
        if ext == "rs" {
            let content = match fs::read_to_string(&file) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("Error reading {file}: {e}");
                    std::process::exit(1);
                }
            };
            fs::create_dir_all(&src_root).unwrap();
            let dest = if is_entry {
                format!("{src_root}main.rs")
            } else {
                let module = rust_module_name(&file);
                if !rust_modules.contains(&module) {
                    rust_modules.push(module.clone());
                }
                format!("{src_root}{module}.rs")
            };
            cache::write_if_changed(&dest, &content).unwrap();
            written.push(dest.clone());
            vprint!("  {} {} {}", file, "=>".yellow(), dest);
            continue;
        }

        // Skip anything that's neither Mikasa nor Rust — a project directory
        // may hold assets, kson, markdown, … which must not be tokenized.
        // `.mika` is the recommended source extension; `.crs` still compiles.
        if !mikasa_syntax::ext::is_source(&ext) {
            vprint!("  {} {}", "skipping non-source".dimmed(), file);
            continue;
        }
        if let Some(note) = mikasa_syntax::ext::legacy_note(&ext) {
            vprint!("  {} {}", "note".yellow(), note);
        }

        vprint!("🔨 Compiling {}", file);

        let source_path = path::PathBuf::from(&file);
        // Gate each source before finding any imports, then share the existing
        // expansion and streaming parser.
        let c = match config::with_target(&build_dir, |target| {
            config::source_file(target, &source_path, &mut cargo_imports)
        }) {
            Ok(expanded) => expanded,
            Err(e) => {
                eprintln!("Error: {e}");
                std::process::exit(1);
            }
        };
        if single_file_entry {
            for sibling in sibling_imports(&file, &c) {
                if !files.contains(&sibling) {
                    files.push(sibling);
                }
            }
        }

        if let Some(root) = input_dir.as_ref() {
            if let Err(e) =
                config::enforce_generated_crate_boundary(path::Path::new(root), &source_path, &c)
            {
                eprintln!("Error: {e}");
                std::process::exit(1);
            }
        }

        let repr_methods = match mikasa_syntax::repr::rust_methods(&c) {
            Ok(code) => code,
            Err(e) => {
                eprintln!(
                    "Error: {file}: {}..{}: {}",
                    e.span.start, e.span.end, e.message
                );
                std::process::exit(1);
            }
        };
        let (tokens, errors) =
            Tokenizer::new(mikasa_syntax::visibility::normalize_rust_source(&c)).into_parts();
        if !errors.is_empty() {
            // The tokenizer no longer aborts the process directly (so the
            // LSP can keep running across malformed edits). Mirror the
            // old CLI behavior here: print every collected error and exit.
            for e in errors {
                if std::io::IsTerminal::is_terminal(&std::io::stderr()) {
                    astra_vm::terminal::error(&file, e);
                } else {
                    eprintln!("Error: {e}");
                }
            }
            std::process::exit(1);
        }
        let project_root = input_dir
            .as_ref()
            .map(path::PathBuf::from)
            .or_else(|| source_path.parent().map(|p| p.to_path_buf()));
        let mut parser =
            parser::Parser::new(tokens).with_paths(Some(source_path.clone()), project_root);
        for hint in parser.phantom_hints() {
            pretty::warn(hint);
        }
        let mut result_code = parser.parse();
        result_code.push_str(&repr_methods);
        // A bit cast every backend accepts without an import.
        if result_code.contains("native_math_from_bits64(")
            && !result_code.contains("native_math_from_bits64,")
            && !result_code.contains("native_math_from_bits64}")
            && !result_code.contains("fn native_math_from_bits64")
        {
            result_code.push_str(
                "\nfn native_math_from_bits64(bits: i64) -> f64 { f64::from_bits(bits as u64) }\n",
            );
        }
        result_code = mikasa_syntax::visibility::enforce_rust_exports(&c, &result_code);

        // Collect detected dependencies
        let dependencies = parser.get_required_dependencies();
        for dep in dependencies {
            if !all_dependencies.contains(&dep) {
                all_dependencies.push(dep);
            }
        }

        // Each used std module is written as a SEPARATE local crate under
        // `__mikasa__/std/<name>/` (lib + its own Cargo.toml), and the main
        // project path-depends on `mikasa_<name>` instead of inlining the
        // module's code. The dep spec `mikasa_<name>=path:<rel>` is honoured by
        // generate_toml.
        let rust_root = format!(
            "{}/rust",
            output_dir.clone().unwrap_or("./dist".to_string())
        );
        for (name, lib_src) in parser.std_lib_crates() {
            let rel = format!("__mikasa__/std/{name}");
            let crate_dir = format!("{rust_root}/{rel}");
            fs::create_dir_all(format!("{crate_dir}/src")).unwrap();
            cache::write_if_changed(format!("{crate_dir}/src/lib.rs"), lib_src).unwrap();
            // Internal std dependency specs are `name@version`, optionally
            // with `+feature` segments and `!` before the version to select
            // only explicit features.
            let mut deps_section = String::new();
            for dep in parser::Parser::service_dependencies(name) {
                deps_section.push_str(&format!("mikasa_{dep} = {{ path = \"../{dep}\" }}\n"));
            }
            if name == "native_formats" {
                files_lson::emit(&rust_root);
                deps_section.push_str("lson = { path = \"../lson\" }\n");
            }
            if name == "native_effect" {
                deps_section.push_str("mikasa_native_tasks = { path = \"../native_tasks\" }\n");
            }
            for spec in parser::Parser::std_module_crate_dependencies(name) {
                let (dep_name, rest) = spec.split_once('@').unwrap_or((spec, "*"));
                let without_defaults = rest.starts_with('!');
                let mut parts = rest.trim_start_matches('!').split('+');
                let version = parts.next().unwrap_or("*");
                let features = parts
                    .map(|feature| format!("\"{feature}\""))
                    .collect::<Vec<_>>();
                if without_defaults || !features.is_empty() {
                    deps_section.push_str(&format!(
                        "{dep_name} = {{ version = \"{version}\", default-features = {}, features = [{}] }}\n",
                        !without_defaults,
                        features.join(", ")
                    ));
                } else {
                    deps_section.push_str(&format!("{dep_name} = \"{version}\"\n"));
                }
            }
            let manifest = format!(
                "# Generated by cforge — Mikasa std module `{name}`.\n\
                 [package]\n\
                 name = \"mikasa_{name}\"\n\
                 version = \"0.1.0\"\n\
                 edition = \"2021\"\n\n\
                 [lib]\n\
                 path = \"src/lib.rs\"\n\n\
                 [dependencies]\n{deps_section}"
            );
            cache::write_if_changed(format!("{crate_dir}/Cargo.toml"), &manifest).unwrap();
            let spec = format!("mikasa_{name}=path:{rel}");
            if !all_dependencies.contains(&spec) {
                all_dependencies.push(spec);
            }
            vprint!("📦 std crate mikasa_{name} => {rel}");
        }

        let basepath = &format!(
            "{}/rust/src/",
            output_dir.clone().unwrap_or("./dist".to_string())
        );
        fs::create_dir_all(basepath).unwrap();

        // Map source path → `src/<relative>.rs`. Prefer stripping the project
        // root so `engine/math/vec2.crs` becomes `src/math/vec2.rs` (and
        // `crate::math::vec2` resolves). Never concatenate absolute paths into
        // the output root.
        let path = if is_entry {
            format!("{basepath}main.rs")
        } else if let Some(ref input_dir) = input_dir {
            let file_n = file.replace('\\', "/");
            let dir_n = {
                let d = input_dir.replace('\\', "/");
                let d = d.trim_end_matches('/').to_string();
                // Resolve `.` / relative roots against cwd for strip_prefix.
                path::PathBuf::from(&d)
                    .canonicalize()
                    .unwrap_or_else(|_| path::PathBuf::from(&d))
                    .to_string_lossy()
                    .replace('\\', "/")
            };
            let file_c = path::PathBuf::from(&file_n)
                .canonicalize()
                .unwrap_or_else(|_| path::PathBuf::from(&file_n))
                .to_string_lossy()
                .replace('\\', "/");
            let rel = file_c
                .strip_prefix(&(dir_n.clone() + "/"))
                .or_else(|| file_c.strip_prefix(&dir_n))
                .unwrap_or_else(|| {
                    // Fallback: file may already be relative to input_dir.
                    file_n.strip_prefix("./").unwrap_or(file_n.as_str())
                });
            let rel = rel.trim_start_matches('/');
            format!(
                "{}{}",
                basepath,
                rel.replace(".mika", ".rs")
                    .replace(".crs", ".rs")
                    .replace(".crm", ".rs")
            )
            .replace('\\', "/")
        } else {
            let name = path::Path::new(&file)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("module.crs");
            format!(
                "{}{}",
                basepath,
                name.replace(".mika", ".rs")
                    .replace(".crs", ".rs")
                    .replace(".crm", ".rs")
            )
            .replace('\\', "/")
        };

        let result = format!(
            "// Generated by CForge v{} with Mikasa v{}\n{}",
            VERSION, MIKASA_VERSION, result_code
        );
        // Create directories recursively if they don't exist
        let path_obj = std::path::Path::new(&path);

        if let Some(parent) = path_obj.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        cache::write_if_changed(&path, &result).unwrap();
        written.push(path.clone());

        vprint!("  {} {} {}", file, "=>".yellow(), path);
    }

    // Wire any copied Rust modules into the crate root so cargo compiles them
    // and Mikasa `import { x } from <module>` resolves. Prepend `pub mod`
    // declarations to the generated `main.rs`.
    if !rust_modules.is_empty() {
        let main_path = format!("{src_root}main.rs");
        match fs::read_to_string(&main_path) {
            Ok(existing) => {
                let decls: String = rust_modules
                    .iter()
                    .map(|m| format!("pub mod {m};\n"))
                    .collect();
                if fs::write(&main_path, format!("{decls}{existing}")).is_ok() {
                    vprint!("🔗 linked Rust module(s): {}", rust_modules.join(", "));
                }
            }
            Err(_) => {
                eprintln!(
                    "⚠️  Linked Rust file(s) {} but found no main.rs entry to declare them in; \
                     add a `main.crs` or reference them by path.",
                    rust_modules.join(", ")
                );
            }
        }
    }

    // Nested Mikasa outputs (`math/vec2.rs`, `ecs/world.rs`) need `mod`
    // declarations so `use crate::math::vec2::{…}` resolves. Build the tree
    // under src/ and declare top-level modules from main.rs.
    wire_nested_mikasa_modules(&src_root, &written);

    // Drop deps that are really sibling modules (local `.rs`/`.crs` files
    // imported via `from <name>`), keeping only genuine external crates.
    all_dependencies.retain(|d| !local_modules.contains(d));
    all_dependencies.extend(
        cargo_imports
            .paths()
            .map(|(name, p)| format!("{name}=path:{p}")),
    );

    pretty::ok("Successfully compiled");
    if !written.is_empty() {
        // Show the generated files as a tree (paths relative to the output root).
        let base = format!(
            "{}/rust/",
            output_dir.clone().unwrap_or("./dist".to_string())
        )
        .replace('\\', "/");
        let rel: Vec<String> = written
            .iter()
            .map(|p| {
                let p = p.replace('\\', "/");
                p.strip_prefix(&base).map(str::to_string).unwrap_or(p)
            })
            .collect();
        pretty::tree(&build_dir.display().to_string(), &rel);
    }
    all_dependencies
}

/// A valid Rust module name derived from a `.rs` file's stem (so a copied
/// `helpers.rs` is reachable as `mod helpers`). Non-identifier chars become `_`;
/// a leading digit is prefixed with `_`.
fn rust_module_name(file: &str) -> String {
    let stem = path::Path::new(file)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("module");
    let mut name: String = stem
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if name.is_empty() {
        name.push_str("module");
    }
    if name.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        name.insert(0, '_');
    }
    name
}

/// Ensure nested transpiled Mikasa files are reachable via `crate::a::b`.
///
/// For each written path under `src/` like `math/vec2.rs`:
/// - create/update `math/mod.rs` with `pub mod vec2;`
/// - declare `pub mod math;` in `main.rs` (and promote items in leaf files)
fn wire_nested_mikasa_modules(src_root: &str, written: &[String]) {
    use std::collections::{BTreeMap, BTreeSet};

    let root = path::PathBuf::from(src_root.replace('\\', "/"));
    let root_s = root.to_string_lossy().replace('\\', "/");
    let root_s = root_s.trim_end_matches('/').to_string();
    let mut children: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut top_level: BTreeSet<String> = BTreeSet::new();

    for w in written {
        let p_s = w.replace('\\', "/");
        let rel_s = p_s
            .strip_prefix(&format!("{root_s}/"))
            .or_else(|| p_s.strip_prefix(&root_s))
            .unwrap_or("");
        if rel_s.is_empty() {
            continue;
        }
        let rel = path::Path::new(rel_s);
        let parts: Vec<&str> = rel
            .iter()
            .map(|s| s.to_str().unwrap_or(""))
            .filter(|s| !s.is_empty())
            .collect();
        if parts.is_empty() || parts[0] == "main.rs" {
            continue;
        }
        // `math.rs` at src root — already a top-level module file.
        if parts.len() == 1 {
            if let Some(stem) = path::Path::new(parts[0])
                .file_stem()
                .and_then(|s| s.to_str())
            {
                if path::Path::new(parts[0])
                    .extension()
                    .and_then(|e| e.to_str())
                    == Some("rs")
                {
                    top_level.insert(stem.to_string());
                }
            }
            continue;
        }
        // `math/vec2.rs` → parent "math" declares child "vec2"
        if let Some(file) = parts.last() {
            if path::Path::new(file).extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let Some(child) = path::Path::new(file).file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            // Walk parents: math/ecs/world.rs → math declares ecs, ecs declares world
            for i in 0..parts.len() - 1 {
                let parent = parts[..i + 1].join("/");
                let child_name = if i + 1 == parts.len() - 1 {
                    child.to_string()
                } else {
                    parts[i + 1].to_string()
                };
                // Skip if child_name looks like a file with extension mid-path
                if child_name.contains('.') {
                    continue;
                }
                children.entry(parent).or_default().insert(child_name);
            }
            top_level.insert(parts[0].to_string());
        }
    }

    for (parent, mods) in &children {
        let mod_rs = root.join(parent).join("mod.rs");
        if let Some(dir) = mod_rs.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let mut existing = fs::read_to_string(&mod_rs).unwrap_or_default();
        let mut added = false;
        for m in mods {
            let decl = format!("pub mod {m};");
            if !existing.contains(&decl) && !existing.contains(&format!("mod {m};")) {
                if !existing.is_empty() && !existing.ends_with('\n') {
                    existing.push('\n');
                }
                existing.push_str(&decl);
                existing.push('\n');
                added = true;
            }
        }
        if added || !mod_rs.exists() {
            if let Err(e) = fs::write(&mod_rs, &existing) {
                eprintln!("⚠️  could not write {}: {e}", mod_rs.display());
            } else {
                vprint!(
                    "🔗 nested mod {} → {}",
                    parent,
                    mods.iter().cloned().collect::<Vec<_>>().join(", ")
                );
            }
        }
    }

    // Declare top-level modules from main.rs (or lib.rs if there's no binary entry).
    if top_level.is_empty() {
        return;
    }
    let main_path = root.join("main.rs");
    let lib_path = root.join("lib.rs");
    let entry_path = if main_path.exists() {
        main_path
    } else {
        lib_path
    };
    let mut existing = fs::read_to_string(&entry_path).unwrap_or_default();
    let mut prefix = String::new();
    for m in &top_level {
        let decl = format!("pub mod {m};");
        if !existing.contains(&decl) && !existing.contains(&format!("mod {m};")) {
            prefix.push_str(&decl);
            prefix.push('\n');
        }
    }
    // Also declare root-level `.rs` modules like `prelude` / `scene_file`.
    if !prefix.is_empty() || !entry_path.exists() {
        existing = format!("{prefix}{existing}");
        if existing.trim().is_empty() {
            existing.push_str("// Generated module root for Mikasa crate paths.\n");
        }
        if fs::write(&entry_path, existing).is_ok() {
            vprint!(
                "🔗 crate mods ({}): {}",
                entry_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("?"),
                top_level.iter().cloned().collect::<Vec<_>>().join(", ")
            );
        }
    }
}

/// Sibling files a lone entry file imports, so `run app.mika` compiles the same
/// program the other backends load.
fn sibling_imports(file: &str, source: &str) -> Vec<String> {
    use mikasa_syntax::program::{self, ImportKind, Item};
    let dir = path::Path::new(file)
        .parent()
        .unwrap_or_else(|| path::Path::new(""));
    let mut found = Vec::new();
    for item in program::parse_program(source).items {
        let Item::Import { path, kind, .. } = item else {
            continue;
        };
        let spelling = path.trim_matches(['"', '\'']);
        if matches!(kind, ImportKind::File)
            || spelling.contains("::")
            || source.contains(&format!("@{spelling}"))
        {
            continue;
        }
        let spelling = spelling.strip_prefix("./").unwrap_or(spelling);
        let candidate = ["", ".mika", ".rs", ".crs"]
            .iter()
            .map(|ext| dir.join(format!("{spelling}{ext}")))
            .find(|p| p.is_file());
        if let Some(found_file) = candidate.as_deref().and_then(path::Path::to_str) {
            found.push(found_file.replace(path::MAIN_SEPARATOR_STR, "/"));
        }
    }
    found
}
