use std::{env, fs, path::PathBuf, process::Command};

struct Project(PathBuf);

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn owned_vector_example_builds_and_executes_as_real_rust() {
    let path = env::temp_dir().join(format!("mikasa-vec-rust-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let project = Project(path);
    fs::write(
        project.0.join("properties.kson"),
        "name = 'mikasa_owned_vec'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    fs::write(
        project.0.join("main.mika"),
        include_str!("../examples/mikasa/owned-vec.mika"),
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .args(["build", "--backend", "rust", "main.mika"])
        .current_dir(&project.0)
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("CFORGE_TARGET")
        .env("CARGO_NET_OFFLINE", "true")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = Command::new("cargo")
        .args(["run", "--offline", "--quiet"])
        .current_dir(project.0.join("dist/rust"))
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", project.0.join("cargo"))
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "{stderr}\n{}",
        fs::read_to_string(project.0.join("dist/rust/src/main.rs")).unwrap_or_default()
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n"),
        "10\n20\n10 30\n2\ntrue\n"
    );
    let checked = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .args(["vm", "run", "--owned", "main.mika"])
        .current_dir(&project.0)
        .env("PATH", "")
        .output()
        .unwrap();
    assert!(
        checked.status.success(),
        "{}",
        String::from_utf8_lossy(&checked.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&checked.stdout).replace("\r\n", "\n"),
        String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n")
    );

    fs::write(
        project.0.join("main.mika"),
        "func main() { v: Vec<int> = [1]; a = v; println(a[0], v[0]) }",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .args(["build", "--backend", "rust", "main.mika"])
        .current_dir(&project.0)
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("CFORGE_TARGET")
        .env("CARGO_NET_OFFLINE", "true")
        .output()
        .unwrap();
    assert!(output.status.success());
    let result = Command::new("cargo")
        .args(["check", "--offline", "--quiet"])
        .current_dir(project.0.join("dist/rust"))
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", project.0.join("cargo"))
        .output()
        .unwrap();
    assert!(!result.status.success());
    let diagnostic = String::from_utf8_lossy(&result.stderr);
    assert!(diagnostic.contains("E0382"), "{diagnostic}");
}

#[test]
fn owned_vector_calls_generate_moves_not_clones() {
    let path = env::temp_dir().join(format!("mikasa-vec-call-rust-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let project = Project(path);
    fs::write(
        project.0.join("properties.kson"),
        "name = 'mikasa_owned_vec_call'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    let transpile = |source: &str| -> String {
        fs::write(project.0.join("main.mika"), source).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .args(["build", "--backend", "rust", "main.mika"])
            .current_dir(&project.0)
            .env_remove("CARGO_BUILD_TARGET")
            .env_remove("CFORGE_TARGET")
            .env("CARGO_NET_OFFLINE", "true")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        fs::read_to_string(project.0.join("dist/rust/src/main.rs")).unwrap()
    };
    let cargo = |operation: &str| {
        Command::new("cargo")
            .args([operation, "--offline", "--quiet"])
            .current_dir(project.0.join("dist/rust"))
            .env_remove("CARGO_BUILD_TARGET")
            .env("CARGO_TARGET_DIR", project.0.join("cargo"))
            .output()
            .unwrap()
    };
    let rust = transpile(include_str!("../examples/mikasa/owned-vec-functions.mika"));
    assert!(rust.contains("incoming: Vec<i64>"), "{rust}");
    assert!(!rust.contains(".clone()"), "{rust}");
    let out = cargo("run");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        "33\ntrue\n"
    );
    let out = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .args(["vm", "run", "--owned", "main.mika"])
        .current_dir(&project.0)
        .env("PATH", "")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        "33\ntrue\n"
    );

    let rust = transpile(
        "func Vec<int> take(v: Vec<int>) { return v }\nfunc main() { v: Vec<int> = [1]; owned = take(v); println(owned[0], v[0]) }",
    );
    assert!(!rust.contains(".clone()"), "{rust}");
    let out = cargo("check");
    assert!(!out.status.success());
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(error.contains("E0382"), "{error}");

    let rust = transpile(include_str!(
        "../examples/mikasa/borrowed-vec-functions.mika"
    ));
    assert!(rust.contains("view: &Vec<i64>"), "{rust}");
    assert!(!rust.contains(".clone()"), "{rust}");
    let out = cargo("run");
    assert!(
        out.status.success(),
        "{rust}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        "5\n5 2\ntrue\n"
    );
    transpile(
        "func int read(v: &Vec<int>, n: int) { return v[0] + n }\nfunc main() { mut v: Vec<int> = [1]; println(read(&v, { v.push(2); 0 })) }",
    );
    let out = cargo("check");
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(error.contains("E0502"), "{error}");

    let rust = transpile(include_str!(
        "../examples/mikasa/exclusive-vec-functions.mika"
    ));
    assert!(rust.contains("values: &mut Vec<i64>"), "{rust}");
    assert!(!rust.contains(".clone()"), "{rust}");
    let out = cargo("run");
    assert!(
        out.status.success(),
        "{rust}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        "3004 2999 12 20\n42 43 5\ntrue\n"
    );
    for (statement, diagnostic) in [
        ("edit(&mut v, v[0])", "E0502"),
        ("edit(&mut v, { edit(&mut v, 2); 0 })", "E0499"),
    ] {
        transpile(&format!(
            "func edit(v: &mut Vec<int>, n: int) {{ v.push(n) }}\nfunc main() {{ mut v: Vec<int> = [1]; {statement} }}"
        ));
        let out = cargo("check");
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success());
        assert!(error.contains(diagnostic), "{error}");
    }

    let nested_helpers = "
func Vec<Vec<int>> attach(rows: Vec<Vec<int>>, row: Vec<int>) {
    mut result = rows
    result.push(row)
    return result
}
func Vec<Vec<bool>> keep(rows: Vec<Vec<bool>>) { return rows }
";
    let rust = transpile(&format!(
        "{nested_helpers}\nfunc main() {{\n    mut grid: Vec<Vec<int>> = [[10]]\n    grid = attach(grid, [20])\n    mut flags: Vec<Vec<bool>> = [[true]]\n    flags = keep(flags)\n    println(grid[0][0], grid[1][0], flags[0][0])\n}}"
    ));
    assert!(!rust.contains(".clone()"), "{rust}");
    let out = cargo("run");
    assert!(
        out.status.success(),
        "{rust}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        "10 20 true\n"
    );
    let rust = transpile(&format!(
        "{nested_helpers}\nfunc main() {{ grid: Vec<Vec<int>> = [[10]]; moved = attach(grid, [20]); println(moved[0][0], grid[0][0]) }}"
    ));
    assert!(!rust.contains(".clone()"), "{rust}");
    let out = cargo("check");
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(error.contains("E0382"), "{error}");
}
