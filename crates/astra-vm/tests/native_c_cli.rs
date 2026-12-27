#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{env, fs, path::PathBuf, process::Command};

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn trusted_c_libraries_use_all_scalar_signatures_and_checked_lifetimes() {
    let f = Fixture(env::temp_dir().join(format!("mikasa-c-cli-{}", std::process::id())));
    fs::create_dir(&f.0).unwrap();
    let source = f.0.join("fixture.rs");
    fs::write(&source, include_str!("fixtures/c_ffi_fixture.rs")).unwrap();
    let library = f.0.join(format!(
        "{}fixture{}",
        env::consts::DLL_PREFIX,
        env::consts::DLL_SUFFIX
    ));
    let compiled = Command::new("rustc")
        .args(["--edition=2021", "--crate-type=cdylib", "-O"])
        .arg(&source)
        .arg("-o")
        .arg(&library)
        .output()
        .unwrap();
    assert!(compiled.status.success(), "{compiled:?}");
    let path = library.to_str().unwrap().replace('\\', "/");
    let good = include_str!("../../../examples/native/c_ffi.mika")
        .replace("/absolute/path/to/libmikasa_c_fixture.so", &path);
    let extended = include_str!("../../../examples/native/c_ffi_extended.mika")
        .replace("/absolute/path/to/libmikasa_c_fixture.so", &path);
    let linked = include_str!("../../../examples/native/c_link.mika")
        .replace("/absolute/path/to/libmikasa_c_fixture.so", &path)
        .replace("\r\n", "\n")
        .replace('\n', "\r\n");
    let linked_aliases = linked
        .replace("func i32", "func c_int")
        .replace(": i32", ": c_int")
        .replace("func i64", "func c_longlong")
        .replace(": i64", ": c_longlong")
        .replace("func f32 add_f32", "func c_float add_f32")
        .replace("a: f32, b: f32", "a: c_float, b: c_float")
        .replace(
            "a: f64, b: f64) -> f64",
            "a: c_double, b: c_double) -> c_double",
        );
    let combined = include_str!("../../../examples/native/c_link_repr.mika")
        .replace("/absolute/path/to/libmikasa_c_fixture.so", &path);
    let abi = include_str!("../../../examples/native/c_abi.mika")
        .replace("/absolute/path/to/libmikasa_c_fixture.so", &path);
    let system = if cfg!(windows) {
        "#[link(name=\"kernel32\")] extern \"system\" { func u32 GetCurrentProcessId(); }\nfunc main() { println(GetCurrentProcessId() > 0) }\n"
    } else {
        "#[link(name=\"m\")] extern \"C\" { func f64 hypot(a: f64, b: f64); fn ldexp(x: f64, n: i32) -> f64; }\nfunc main() { println(hypot(3.0,4.0)+ldexp(1.0,3) == 13.0) }\n"
    };
    #[allow(unused_mut)]
    let mut modes = vec![
        vec!["run"],
        vec!["run", "--owned"],
        vec!["native-services", "--timeout-seconds", "15"],
    ];
    #[cfg(feature = "jit")]
    modes.push(vec!["jit"]);
    let main = f.0.join("main.mika");
    for mode in modes {
        fs::write(&main, &good).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&f.0)
            .args(&mode)
            .arg(&main)
            .output()
            .unwrap();
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(16)
        );
        for (source, lines) in [(abi.as_str(), 15), (system, 1)] {
            fs::write(&main, source).unwrap();
            let out = Command::new(env!("CARGO_BIN_EXE_astra"))
                .current_dir(&f.0)
                .args(&mode)
                .arg(&main)
                .output()
                .unwrap();
            assert!(out.status.success(), "{mode:?}: {out:?}");
            assert_eq!(
                String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
                "true\n".repeat(lines),
                "{mode:?}"
            );
        }
        fs::write(&main, &extended).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&f.0)
            .args(&mode)
            .arg(&main)
            .output()
            .unwrap();
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(4)
        );
        fs::write(&main, &linked).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&f.0)
            .args(&mode)
            .arg(&main)
            .output()
            .unwrap();
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(7)
        );
        fs::write(&main, &linked_aliases).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&f.0)
            .args(&mode)
            .arg(&main)
            .output()
            .unwrap();
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(7)
        );
        fs::write(&main, &combined).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&f.0)
            .args(&mode)
            .arg(&main)
            .output()
            .unwrap();
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(2)
        );
        // These declarations are rejected before calling foreign code.
        for block in [
            format!("#[link(path={path:?})] extern \"C\" {{func i32 broken(x:Rect);}}"),
            format!("#[link(path={path:?},kind=\"static\")] extern \"C\" {{func i32 broken();}}"),
            format!("#[link(path={path:?})] extern \"C\" {{#[unknown] func i32 broken();}}"),
        ] {
            fs::write(&main, format!("{block}\nfunc main(){{println(1)}}\n")).unwrap();
            let out = Command::new(env!("CARGO_BIN_EXE_astra"))
                .current_dir(&f.0)
                .args(&mode)
                .arg(&main)
                .output()
                .unwrap();
            assert!(
                !out.status.success(),
                "{mode:?}: invalid link declaration succeeded: {block}"
            );
        }
        // All these failures use a correct declared ABI or an invalid binding;
        // intentionally calling a symbol with a falsely declared C signature
        // would itself violate the trusted C API contract and is never tested.
        for body in [
            "f=lib.bind_void(\"mika_void_reset\",0)\n f.call1(1)",
            "f=lib.bind_void(\"mika_void_set\",1)\n f.call1(2147483648)",
            "f=lib.bind_f64_i32(\"mika_f64_i32\")\n println(f.call2(0.0,2147483648))",
            "f=lib.bind_i32(\"nonexistent_export\",1)\n println(1)",
            "f=lib.bind_i32(\"mika_i32_1\",4)\n println(1)",
            "f=lib.bind_i32(\"mika_i32_1\",1)\n println(f.call2(1,2))",
            "f=lib.bind_i32(\"mika_i32_1\",1)\n println(f.call1(2147483648))",
            "f=lib.bind_i64(\"mika_i64_1\",1)\n f.close()\n println(f.call1(1))",
            "f=lib.bind(\"mika_i32_1\",\"i32(i32)\")\n println(f.call2(1,2))",
            "f=lib.bind(\"mika_i32_2\",\"i32(i32,i32)\")\n println(f.call1(1))",
            "f=lib.bind(\"mika_i32_1\",\"i32(i32)\")\n println(f.call1(2147483648))",
            "f=lib.bind(\"mika_i32_1\",\"i32(what)\")\n println(1)",
            "f=CLibrary::open_system(\"../evil\")\n println(1)",
            "f=lib.bind_i64(\"mika_i64_1\",1)\n lib.close()\n println(f.call1(1))",
        ] {
            fs::write(&main, format!("import {{ CLibrary, CI32, CI64, CVoid, CF64I32 }} from @c\nfunc main() {{\n lib=CLibrary::open_trusted({path:?})\n {body}\n}}\n")).unwrap();
            let out = Command::new(env!("CARGO_BIN_EXE_astra"))
                .current_dir(&f.0)
                .args(&mode)
                .arg(&main)
                .output()
                .unwrap();
            assert!(
                !out.status.success(),
                "{mode:?}: invalid operation succeeded: {body}"
            );
        }
    }
}
