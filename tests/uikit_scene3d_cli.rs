use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
const SOURCE: &str = r#"
import { Window, Scene3D, Camera3D, Material3D, Shadow3D, Color } from @uikit
func main() {
    window = Window::new("Native light",640,480)
    scene = Scene3D::with_shadows(320,Color::rgb(20,27,42),Shadow3D::planar())
    println(scene.valid())
    println(window.add_scene(scene)==-7)
    println(scene.camera(Camera3D::new(0,-80,0,0,-18,100))==0)
    println(scene.plane(0,45,-295,295,Material3D::new(Color::rgb(156,169,190)))==0)
    println(scene.cube(-20,-5,-235,70,Material3D::caster(Color::rgb(241,94,69)))==0)
    println(scene.directional_light(550,1000,350,75,Color::rgb(255,248,232),true)==0)
    println(scene.status()==1)
    println(window.add_scene(scene)==0)
    println(window.show()==-1)
    println(window.capture("must-not-exist.png",100)==-13)
    println(window.close()==0)
}
"#;
struct P(PathBuf);
impl P {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "mikasa-uikit3d-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        fs::write(p.join("main.mika"), SOURCE).unwrap();
        fs::write(
            p.join("properties.kson"),
            "name = 'uikit_scene'\nversion = '0.1.0'\nedition = 2021\n",
        )
        .unwrap();
        Self(p)
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&self.0)
            .env_remove("CARGO_BUILD_TARGET")
            .env("MUI_DEV_BIN", self.0.join("missing-renderer"))
            .env_remove("CFORGE_TARGET")
            .args(args)
            .output()
            .unwrap()
    }
}
impl Drop for P {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn out(o: Output) -> String {
    assert!(
        o.status.success(),
        "{} stderr={} stdout={}",
        o.status,
        String::from_utf8_lossy(&o.stderr),
        String::from_utf8_lossy(&o.stdout)
    );
    String::from_utf8(o.stdout).unwrap().replace("\r\n", "\n")
}
#[test]
fn programmatic_scene_builder_matches_real_cli_routes_without_claiming_rendering() {
    let p = P::new();
    let expected = "true\n".repeat(11);
    assert_eq!(
        out(p.run(&["run", "--backend", "vm", "main.mika"])),
        expected
    );
    assert_eq!(out(p.run(&["vm", "run", "--owned", "main.mika"])), expected);
    #[cfg(feature = "jit")]
    assert_eq!(out(p.run(&["jit", "main.mika"])), expected);
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    assert_eq!(out(p.run(&["run", "--services", "main.mika"])), expected);
    out(p.run(&["build", "--backend", "rust", "main.mika"]));
    assert_eq!(
        out(Command::new("cargo")
            .current_dir(p.0.join("dist/rust"))
            .env("CARGO_TARGET_DIR", p.0.join("target"))
            .env("MUI_DEV_BIN", p.0.join("missing-renderer"))
            .env_remove("CARGO_BUILD_TARGET")
            .args(["run", "--offline", "--quiet"])
            .output()
            .unwrap()),
        expected
    );
    assert!(!p.0.join("must-not-exist.png").exists());
}
