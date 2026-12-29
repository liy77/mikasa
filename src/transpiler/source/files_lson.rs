//! Include the pinned LSON library with @formats so generated projects
//! are relocatable, including when the compiler was installed as a binary.
use crate::transpiler::cache;
use std::fs;
pub(super) fn emit(root: &str) {
    macro_rules! sources {
        ($($file:literal),+ $(,)?) => {
            [$(($file,include_str!(concat!("../../../lson-src/", $file)))),+]
        }
    }
    let dir = std::path::Path::new(root).join("__mikasa__/std/lson");
    for (file, contents) in sources!(
        "LICENSE",
        "src/convert.rs",
        "src/diff.rs",
        "src/envresolve.rs",
        "src/error.rs",
        "src/lib.rs",
        "src/migrate.rs",
        "src/patch.rs",
        "src/schema.rs",
        "src/secret.rs",
        "src/stream.rs",
        "src/value.rs",
        "src/kson/lex.rs",
        "src/kson/mod.rs",
        "src/kson/parse.rs",
        "src/utils/debug.rs",
        "src/utils/mod.rs",
        "src/utils/json/mod.rs",
        "src/utils/kson/kmodel.rs",
        "src/utils/kson/mod.rs",
        "src/utils/lson/mod.rs",
    ) {
        let path = dir.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        cache::write_if_changed(path, contents).unwrap();
    }
    let (_, deps) = include_str!("../../../lson-src/Cargo.toml")
        .split_once("[dependencies]")
        .unwrap();
    let manifest=format!("[package]\nname = \"lson\"\nversion = \"0.1.0\"\nedition = \"2021\"\nlicense = \"MIT\"\n[dependencies]{deps}");
    cache::write_if_changed(dir.join("Cargo.toml"), &manifest).unwrap();
}
