fn main() {
    println!("cargo:rerun-if-env-changed=MIKASA_CORE_NAME");
    let windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let suffix = if windows { ".exe" } else { "" };
    let name = std::env::var("MIKASA_CORE_NAME").unwrap_or_else(|_| format!("mikasa-core{suffix}"));
    let stem = name.strip_suffix(suffix).expect("core executable suffix");
    assert!(
        stem == "mikasa-core"
            || stem.strip_prefix("mikasa-core-").is_some_and(|hash| {
                hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
            }),
        "MIKASA_CORE_NAME must be a sibling core executable name"
    );
    println!("cargo:rustc-env=MIKASA_CORE_NAME={name}");
}
