#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{fs, process::Command};

#[test]
fn strict_url_byte_codec_vm_and_standalone_native() {
    let root = std::env::temp_dir().join(format!("astra-url-check-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let path = root.join("main.mika");
    fs::write(
        &path,
        include_str!("../../../examples/native/url_checked.mika"),
    )
    .unwrap();
    let vm = Command::new(env!("CARGO_BIN_EXE_astra"))
        .current_dir(&root)
        .args(["run", "main.mika"])
        .output()
        .unwrap();
    assert!(vm.status.success(), "{vm:?}");
    assert_eq!(
        String::from_utf8(vm.stdout.clone())
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        vec!["true"; 10]
    );
    let image = if cfg!(windows) { "url.exe" } else { "url" };
    let emit = Command::new(env!("CARGO_BIN_EXE_astra"))
        .current_dir(&root)
        .args(["native", "main.mika", "-o", image])
        .output()
        .unwrap();
    assert!(emit.status.success(), "{emit:?}");
    let native = Command::new(root.join(image))
        .env("PATH", "")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(native.status.success(), "{native:?}");
    assert_eq!(native.stdout, vm.stdout);
    fs::write(
        &path,
        r#"
import { encode, decode, url_percent_decode } from @url
func main() {
    println(encode("a b") == "a%20b")
    println(decode("%aé") == "%aé")
    match url_percent_decode("%",false) {
        Ok(_) => println(false),
        Err(e) => println(e == 3)
    }
}
"#,
    )
    .unwrap();
    let mixed = Command::new(env!("CARGO_BIN_EXE_astra"))
        .current_dir(&root)
        .args(["run", "main.mika"])
        .output()
        .unwrap();
    assert!(mixed.status.success(), "{mixed:?}");
    assert_eq!(
        String::from_utf8(mixed.stdout)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        vec!["true"; 3]
    );
    fs::remove_dir_all(root).unwrap();
}
