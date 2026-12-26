fn main() {
    println!("cargo:rerun-if-changed=client.mika");
    let src = mikasa_precise::to_rust(include_str!("client.mika")).expect("Precise source");
    let dst = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(dst.join("client.rs"), src).unwrap();
}
