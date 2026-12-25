#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{env, fs, path::PathBuf, process::Command};

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// The local fixture reports argv and returns a nonzero code as a real process.
// No Docker daemon, external image, network, shell, or destructive operation.
#[test]
fn container_facade_executes_explicit_argv_on_astra_and_rust() {
    let dir = Scratch(env::temp_dir().join(format!("mikasa-container-cli-{}", std::process::id())));
    fs::create_dir(&dir.0).unwrap();
    let probe = dir.0.join("container-probe.exe");
    fs::write(dir.0.join("probe.rs"), r#"
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--version") => println!("fixture 1"),
        Some("ps") if args == ["ps", "--all"] => println!("list"),
        Some("inspect") if args == ["inspect", "--", "space ; & | $(not a shell)"] => println!("exact argv"),
        Some("fail") => { eprintln!("error text"); std::process::exit(7); },
        Some("wait") => std::thread::sleep(std::time::Duration::from_secs(1)),
        Some("binary") => std::io::Write::write_all(&mut std::io::stdout(), &[0xff, 0]).unwrap(),
        _ => std::process::exit(99),
    }
}
"#).unwrap();
    let compiled = Command::new("rustc")
        .arg(dir.0.join("probe.rs"))
        .arg("-o")
        .arg(&probe)
        .output()
        .unwrap();
    assert!(compiled.status.success(), "{compiled:?}");
    let path = probe.to_string_lossy().replace('\\', "/");
    let source = r#"
import { ContainerEngine, ContainerCommand, ContainerResult } from @container

func main() {
    engine = ContainerEngine::open("__PROBE__")
    println(engine.valid())
    ver = engine.version(5000)
    println(ver.valid() && ver.status() == 0 && ver.stdoutLen() >= 9)
    bytes = ver.stdoutChunk(0,7)
    println(bytes.len() == 7 && bytes[0] == 102 && ver.stdoutText() != "")
    println(ver.close() == 0 && !ver.valid())
    listed = engine.allContainers(5000)
    println(listed.valid() && listed.status() == 0 && listed.stdoutLen() >= 5)
    listed.close()
    inspected = engine.inspect("space ; & | $(not a shell)",5000)
    println(inspected.valid() && inspected.status() == 0 && inspected.stdoutLen() >= 11)
    inspected.close()
    command = engine.command("fail")
    println(command.status() == 0)
    failed = command.run(5000)
    println(failed.valid() && failed.status() == 7 && failed.stderrLen() >= 11)
    err = failed.stderrChunk(0,5)
    println(err.len() == 5 && err[0] == 101 && failed.stderrText() != "")
    failed.close()
    println(command.close() == 0 && command.status() == -7)
    slow = engine.command("wait")
    timed = slow.run(5)
    println(!timed.valid() && timed.status() == -8)
    slow.close()
    invalid = engine.inspect("",5000)
    println(!invalid.valid() && invalid.status() == -1)
    binary = engine.command("binary")
    output = binary.run(5000)
    data = output.stdoutChunk(0,2)
    println(output.valid() && output.stdoutLen() == 2 && output.stdoutText() == "" && data[0] == 255 && data[1] == 0)
    output.close()
    binary.close()
    println(engine.close() == 0 && !engine.valid())
    return
}
"#
    .replace("__PROBE__", &path);
    fs::write(dir.0.join("main.mika"), source).unwrap();
    fs::write(
        dir.0.join("properties.kson"),
        "name = 'container_cli_fixture'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    let exe = env!("CARGO_BIN_EXE_mikasa");
    let expected = "true\n".repeat(14);
    #[allow(unused_mut)]
    let mut routes: Vec<&[&str]> = vec![
        &["vm", "run"],
        &["vm", "run", "--owned"],
        &["vm", "native-services"],
    ];
    #[cfg(feature = "jit")]
    routes.push(&["jit"]);
    for route in routes {
        let out = Command::new(exe)
            .current_dir(&dir.0)
            .args(route)
            .arg("main.mika")
            .output()
            .unwrap();
        assert!(out.status.success(), "{route:?}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            expected,
            "{route:?}"
        );
    }
    // The Rust emitter's explicit legacy build invocation is updated when the
    // CLI's native-default work lands; this fixture is identical on each route.
    let emitted = Command::new(exe)
        .current_dir(&dir.0)
        .env("CARGO_NET_OFFLINE", "true")
        .env_remove("CFORGE_TARGET")
        .env_remove("CARGO_BUILD_TARGET")
        .args(["build", "--backend", "rust", "main.mika"])
        .output()
        .unwrap();
    assert!(emitted.status.success(), "{emitted:?}");
    let out = Command::new("cargo")
        .current_dir(dir.0.join("dist/rust"))
        .args(["run", "--offline", "--quiet"])
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", dir.0.join("rust-target"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        expected
    );
}
