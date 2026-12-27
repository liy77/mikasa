//! Real optional renderer parity test plus ordinary VM builder checks.
#[path = "common/hosted_native.rs"]
mod hosted_native;
use std::{fs, path::PathBuf, process::Command};
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn scratch(name: &str) -> Scratch {
    let p = std::env::temp_dir().join(format!("mikasa-{name}-{}", std::process::id()));
    fs::create_dir(&p).unwrap();
    Scratch(p)
}
fn command(dir: &std::path::Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mikasa"));
    cmd.current_dir(dir)
        .env_remove("CFORGE_TARGET")
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_NET_OFFLINE", "true");
    cmd
}
#[test]
fn uikit_builder_checks_new_controls_and_rejects_invalid_properties() {
    let root = scratch("uikit-builder");
    let src = r##"import { Window } from @uikit
func main() {
    app=Window::new("Builder",480,320)
    println(app.checkbox("check",true)==0)
    println(app.begin_list(300,100,24)==0)
    println(app.text("row",16,16777215)==0)
    println(app.end_container()==0)
    println(app.progress(5,10,300,8)==0)
    println(app.progress(11,10,300,8)==-3)
    println(app.spinner(10,16777215)==0)
    println(app.button_event("click",120,30,99)==0)
    println(app.slider_event(0,10,5,99)==-3)
    println(app.slider_event(0,10,5,100)==0)
    println(app.begin_grid(2,8,32)==0)
    println(app.widget_json("Text","item","{\"id\":\"item\"}")==0)
    println(app.widget_json("Text","duplicate","{\"id\":\"item\"}")==-3)
    println(app.widget_json("Button","x","{\"onClick\":\"arbitrary\"}")==-3)
    println(app.end_container()==0)
    println(app.begin_tabs(300,45,0,101)==0)
    println(app.tab("one")==0)
    println(app.tab("two")==0)
    println(app.end_container()==0)
    println(app.widget_json("TabItem","outside","{}")==-7)
    println(app.poll_event(0)==-7)
    println(app.close()==0)
    return
}
"##;
    fs::write(root.0.join("main.mika"), src).unwrap();
    fs::write(
        root.0.join("properties.kson"),
        "name='mikasa_uikit_builder_fixture'\nversion='0.1.0'\nedition=2021\n",
    )
    .unwrap();
    for mode in [
        vec!["run", "--backend", "vm"],
        vec!["run", "--backend", "vm", "--owned"],
        vec!["run", "--services"],
        vec!["build", "--backend", "rust"],
    ] {
        let mut out = command(&root.0)
            .args(&mode)
            .arg("main.mika")
            .output()
            .unwrap();
        if mode.as_slice() == ["run", "--services"] && !hosted_native::supported() {
            hosted_native::assert_unavailable(&out);
            continue;
        }
        if mode[0] == "build" && out.status.success() {
            out = Command::new("cargo")
                .current_dir(root.0.join("dist/rust"))
                .args(["run", "--offline", "--quiet"])
                .env_remove("CARGO_BUILD_TARGET")
                .env("CARGO_TARGET_DIR", root.0.join("cargo-target"))
                .output()
                .unwrap();
        }
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "true\n".repeat(22),
            "{mode:?}"
        );
    }
}
#[test]
fn real_native_mocida_dashboard_parity_when_renderer_configured() {
    if std::env::var_os("MIKASA_TEST_MOCIDA").is_none() || std::env::var_os("MUI_DEV_BIN").is_none()
    {
        eprintln!("Set MIKASA_TEST_MOCIDA=1 and MUI_DEV_BIN to run actual native renderer parity");
        return;
    }
    let root = scratch("uikit-dashboard");
    let mut rendered = None;
    for (name, mode) in [
        ("vm", vec!["run", "--backend", "vm"]),
        ("owned", vec!["run", "--backend", "vm", "--owned"]),
        ("native", vec!["run", "--services"]),
        ("rust", vec!["build", "--backend", "rust"]),
    ] {
        let dir = root.0.join(name);
        fs::create_dir(&dir).unwrap();
        fs::write(
            dir.join("main.mika"),
            include_str!("fixtures/uikit_dashboard_benchmark.mika"),
        )
        .unwrap();
        fs::write(
            dir.join("properties.kson"),
            "name = 'mikasa_uikit_fixture'\nversion = '0.1.0'\nedition = 2021\n",
        )
        .unwrap();
        let mut out = command(&dir).args(&mode).arg("main.mika").output().unwrap();
        if name == "native" && !hosted_native::supported() {
            hosted_native::assert_unavailable(&out);
            assert!(!dir.join("uikit-dashboard.png").exists());
            continue;
        }
        let mut screenshot = dir.join("uikit-dashboard.png");
        if name == "rust" && out.status.success() {
            out = Command::new("cargo")
                .current_dir(dir.join("dist/rust"))
                .args(["run", "--offline", "--quiet"])
                .env_remove("CARGO_BUILD_TARGET")
                .env("CARGO_TARGET_DIR", root.0.join("cargo-target"))
                .output()
                .unwrap();
            screenshot = dir.join("dist/rust/uikit-dashboard.png");
        }
        assert!(out.status.success(), "{name}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "true\n".repeat(24),
            "{name}"
        );
        let bytes = fs::read(&screenshot).unwrap();
        assert!(
            bytes.starts_with(b"\x89PNG\r\n\x1a\n")
                && bytes.ends_with(b"\x00\x00\x00\x00IEND\xaeB\x60\x82")
        );
        if let Some(previous) = &rendered {
            assert_eq!(&bytes, previous, "{name} screenshot differs");
        } else {
            rendered = Some(bytes);
        }
    }
}

fn check_typed_source(name: &str, source: &str, expected: usize) {
    let root = scratch(name);
    fs::write(root.0.join("main.mika"), source).unwrap();
    fs::write(
        root.0.join("properties.kson"),
        "name='mikasa_typed_uikit_fixture'\nversion='0.1.0'\nedition=2021\n",
    )
    .unwrap();
    for mode in [
        vec!["run", "--backend", "vm"],
        vec!["run", "--backend", "vm", "--owned"],
        vec!["run", "--services"],
        vec!["build", "--backend", "rust"],
    ] {
        let mut out = command(&root.0)
            .args(&mode)
            .arg("main.mika")
            .output()
            .unwrap();
        if mode.as_slice() == ["run", "--services"] && !hosted_native::supported() {
            hosted_native::assert_unavailable(&out);
            continue;
        }
        if mode[0] == "build" && out.status.success() {
            out = Command::new("cargo")
                .current_dir(root.0.join("dist/rust"))
                .args(["run", "--offline", "--quiet"])
                .env_remove("CARGO_BUILD_TARGET")
                .env("CARGO_TARGET_DIR", root.0.join("cargo-target"))
                .output()
                .unwrap();
        }
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "true\n".repeat(expected),
            "{mode:?}"
        );
    }
}

#[test]
fn typed_components_build_on_each_backend() {
    check_typed_source(
        "uikit-typed",
        include_str!("../examples/native/uikit_typed.mika"),
        22,
    );
}
#[test]
fn typed_layout_builds_on_each_backend() {
    check_typed_source(
        "uikit-typed-layout",
        include_str!("../examples/native/uikit_typed_layout.mika"),
        17,
    );
}

#[test]
fn typed_anchor_layout_builds_on_each_backend() {
    check_typed_source(
        "uikit-typed-anchor",
        include_str!("../examples/native/uikit_layout_state.mika"),
        22,
    );
}

#[test]
fn advanced_json_layout_validation_is_preserved() {
    check_typed_source(
        "uikit-json-validation",
        include_str!("fixtures/uikit_layout_json_validation.mika"),
        28,
    );
}

#[test]
fn typed_container_factories_build_on_each_backend() {
    check_typed_source(
        "uikit-typed-containers",
        include_str!("../examples/native/uikit_typed_containers.mika"),
        19,
    );
}
