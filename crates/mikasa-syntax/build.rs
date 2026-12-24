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
    for file in files {
        generated.push_str(&format!(
            "    ({file:?}, include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../../std/\", {file:?}))),\n"
        ));
    }
    generated.push_str(
        "    (\"astra_native_sync.mika\", include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../astra-vm/src/native_sync.mika\"))),\n\
         (\"astra_native_sync.rs\", include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../astra-vm/src/native_sync.rs\"))),\n\
         ];\n"
    );
    fs::write(
        Path::new(&env::var_os("OUT_DIR").unwrap()).join("builtin_sources.rs"),
        generated,
    )
    .expect("write embedded library source index");
}
