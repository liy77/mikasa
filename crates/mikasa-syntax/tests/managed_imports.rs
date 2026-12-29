use mikasa_syntax::builtin_imports::resolve;
use mikasa_syntax::program::{parse_managed_program, parse_native_program, Item};

#[test]
fn managed_libraries_keep_runtime_names() {
    for name in [
        "json", "fs", "os", "time", "process", "http", "crypto", "url", "uikit", "ai",
    ] {
        let source = format!("import lib from @{name}\n");
        let p = parse_managed_program(&source);
        assert!(p.errors.is_empty(), "{name}: {:?}", p.errors);
        let expected = format!("@{}", resolve(&format!("@{name}")).unwrap());
        assert!(matches!(&p.items[0], Item::Import { path, .. } if *path == expected));
    }
    let p = parse_managed_program("import { SignalBridge } from @uikit\n");
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    assert!(!parse_managed_program("import lib from @oops")
        .errors
        .is_empty());
}

#[test]
fn native_imports_still_use_native_aliases() {
    let p = parse_native_program("import sys from @os\n");
    assert!(matches!(&p.items[0], Item::Import { path, .. } if path == "native_system"));
    assert!(!parse_native_program("import lib from @ffi")
        .errors
        .is_empty());
}

#[test]
fn managed_alias_does_not_collide_with_local_function() {
    let p = parse_managed_program(
        "import js from @json\nfunc int parse() { return 1 }\nfunc void run() { x = js.parse(\"{}\") }\n",
    );
    assert!(p.errors.is_empty(), "{:?}", p.errors);
}
