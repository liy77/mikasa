use std::{fs, path::PathBuf, process::Command};
#[test]
fn wrappers_transform_initializers_and_every_supported_assignment() {
    let dir = std::env::temp_dir().join(format!("mikasa-wrapper-native-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let source = dir.join("main.mika");
    fs::write(
        &source,
        include_str!("../../../examples/native/property_wrappers.mika"),
    )
    .unwrap();
    let cli = env!("CARGO_BIN_EXE_astra");
    #[allow(unused_mut)]
    let mut modes: Vec<&[&str]> = vec![&["run"], &["run", "--owned"]];
    #[cfg(all(
        feature = "jit",
        target_arch = "x86_64",
        any(target_os = "windows", target_os = "linux")
    ))]
    modes.push(&["jit"]);
    for mode in modes {
        let out = Command::new(cli)
            .current_dir(&dir)
            .args(mode)
            .arg("main.mika")
            .output()
            .unwrap();
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "true\n".repeat(15),
            "{mode:?}"
        );
    }
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "windows", target_os = "linux")
    ))]
    {
        let name = if cfg!(windows) {
            "wrapper.exe"
        } else {
            "wrapper.native"
        };
        let out = Command::new(cli)
            .current_dir(&dir)
            .args(["native", "main.mika", "-o", name])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let out = Command::new(dir.join(name)).output().unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "true\n".repeat(15)
        );
    }
    let bad = PathBuf::from(&dir).join("bad.mika");
    fs::write(&bad,"struct T { @Clamped(0,10) value: int }\nfunc main() { mut t = T { value: 2 } ref = &mut t.value }\n").unwrap();
    let out = Command::new(cli)
        .current_dir(&dir)
        .args(["run", "bad.mika"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("reference"));
    let _ = fs::remove_dir_all(&dir);
}
#[test]
fn dynamic_vm_cannot_add_a_fake_wrapped_field_from_another_source() {
    let dir = std::env::temp_dir().join(format!("mikasa-wrapper-cross-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("wrapped.mika"),"pub struct T { @Clamped(0,10) value: int }\npub func T make(v: int) { return T { value:v } }\npub func int show(t:T) { return t.value }\n").unwrap();
    let cli = env!("CARGO_BIN_EXE_astra");
    for src in ["import { T, make, show } from \"./wrapped.mika\"\nfunc main() {\n mut t = make(7)\n t.value = 999\n println(show(t))\n}","import { T, show } from \"./wrapped.mika\"\nfunc main() {\n t = T { value:999 }\n println(show(t))\n}","import { T, make, show } from \"./wrapped.mika\"\nfunc main() {\n mut t = make(7)\n t.__mika_wrapped_T_value = 999\n println(show(t))\n}", "import { T, show } from \"./wrapped.mika\"\nstruct Fake { value: int }\nfunc main() {\n t = Fake { value:999 }\n println(show(t))\n}"]{
        fs::write(dir.join("main.mika"),src).unwrap();let out=Command::new(cli).current_dir(&dir).args(["run","main.mika"]).output().unwrap();assert!(!out.status.success(),"bypass accepted: {src}\n{out:?}");assert!(!String::from_utf8_lossy(&out.stderr).contains("private to its module"),"privacy did not reach wrapper validation: {out:?}");assert!(String::from_utf8_lossy(&out.stderr).contains("wrapped")||String::from_utf8_lossy(&out.stderr).contains("wrapper"),"{out:?}");
    }
    let _ = fs::remove_dir_all(dir);
}
