use std::{env, fs, path::Path};

fn collect(root: &Path, current: &Path, out: &mut Vec<String>) {
    for entry in fs::read_dir(current).expect("bundled standard library directory") {
        let path = entry.expect("bundled source").path();
        if path.is_dir() {
            collect(root, &path, out);
        } else if path
            .extension()
            .is_some_and(|ext| ext == "mika" || ext == "rs")
        {
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            out.push(relative);
        }
    }
}

fn main() {
    let root = Path::new("../../std");
    println!("cargo:rerun-if-changed=../../std");
    println!("cargo:rerun-if-changed=../astra-vm/src/native_sync.rs");
    println!("cargo:rerun-if-changed=../astra-vm/src/native_sync.mika");
    let mut files = Vec::new();
    collect(root, root, &mut files);
    files.sort();
    let mut generated = String::from("const SOURCES: &[(&str, &str)] = &[\n");
    for file in &files {
        generated.push_str(&format!(
            "    ({file:?}, include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../../std/\", {file:?}))),\n"
        ));
    }
    generated.push_str(
        "    (\"astra_native_sync.mika\", include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../astra-vm/src/native_sync.mika\"))),\n\
         (\"astra_native_sync.rs\", include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../astra-vm/src/native_sync.rs\"))),\n\
         ];\n"
    );
    // Consume the actual loader's declarative source/exports tables, not a
    // duplicate editor allowlist. Recompile these Rust declarations with the
    // same embedded Mikasa sources. Missing/renamed tables fail the build.
    let loader_path = "../astra-vm/src/loader.rs";
    println!("cargo:rerun-if-changed={loader_path}");
    let loader = fs::read_to_string(loader_path).expect("Astra builtin loader registry");
    generated.push_str("struct SourceModule { name: &'static str, label: &'static str, source: &'static str, exports: &'static [&'static str] }\n");
    for (name, terminator) in [
        ("NATIVE_MODULES", "\n];"),
        ("SERVICE_MODULES", "\n];"),
        ("EASY_SERVICES", "\n];"),
        ("BUFFER_OBJECT", "\n};"),
        ("GEOMETRY_MATH", "\n};"),
    ] {
        let start = loader
            .find(&format!("const {name}:"))
            .unwrap_or_else(|| panic!("missing Astra registry {name}"));
        let tail = &loader[start..];
        let end = tail
            .find(terminator)
            .unwrap_or_else(|| panic!("unterminated Astra registry {name}"))
            + terminator.len();
        let declaration = tail[..end]
            .replace(
                "include_str!(\"../../../std/",
                "include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../../std/",
            )
            .replace(".mika\"),", ".mika\")),");
        generated.push_str(&declaration);
        generated.push('\n');
    }
    let mut libraries = String::from("const GENERATED_LIBRARIES: &[(&str, &str)] = &[\n");
    let mut generated_names = std::collections::BTreeSet::new();
    for file in &files {
        if file.contains('/') || !file.ends_with(".mika") {
            continue;
        }
        let stem = file.trim_end_matches(".mika");
        // Only hosted `native_*` modules become public `@` libraries. Helper
        // files such as `bounded_map.mika` stay internal to the standard library.
        if !stem.starts_with("native_")
            || stem.starts_with("native_easy_")
            || stem.ends_with("_native")
            || stem.ends_with("_checked")
            || stem.ends_with("_float")
            || stem.ends_with("_field")
        {
            continue;
        }
        if let Some(short) = stem.strip_prefix("native_") {
            generated_names.insert((short.to_owned(), short.to_owned()));
        }
        generated_names.insert((stem.to_owned(), stem.to_owned()));
    }
    if let Some(start) = loader.find("const SERVICE_MODULES:") {
        let table = &loader[start..];
        for line in table.lines() {
            let line = line.trim();
            if let Some(name) = line
                .strip_prefix("name: \"")
                .and_then(|rest| rest.strip_suffix("\","))
            {
                if let Some(short) = name.strip_prefix("native_") {
                    generated_names.insert((short.to_owned(), short.to_owned()));
                }
                generated_names.insert((name.to_owned(), name.to_owned()));
            }
            if line == "];" {
                break;
            }
        }
    }
    for (alias, identity) in generated_names {
        libraries.push_str(&format!("    ({alias:?}, {identity:?}),\n"));
    }
    libraries.push_str("];\n");
    let out_dir = env::var_os("OUT_DIR").unwrap();
    let out = Path::new(&out_dir);
    fs::write(out.join("builtin_sources.rs"), generated)
        .expect("write embedded library source index");
    fs::write(out.join("builtin_libraries.rs"), libraries).expect("write discovered library names");
}
