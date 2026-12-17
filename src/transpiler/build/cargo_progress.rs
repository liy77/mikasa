//! Cargo build diagnostics and terminal progress.

use serde::Deserialize;
use std::borrow::Cow;
use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::path;
use std::process::{Command, Stdio};
use std::sync::Mutex;

use crate::transpiler::diagnostics::pretty::{self, BuildProgress, BuildProgressState};

/// Run Cargo with structured compiler diagnostics. In a terminal, also track
/// active crates and estimate the package count with offline Cargo metadata.
pub(crate) fn cargo_with_spinner(mut cmd: Command, building_label: &str, done_label: &str) -> bool {
    let animated = pretty::is_tty();
    // Redirected failures keep their legacy stdout log, without ANSI.
    let interactive_diagnostics = animated && pretty::stderr_color();
    if !cmd.get_args().any(|arg| {
        arg == "--message-format" || arg.as_encoded_bytes().starts_with(b"--message-format=")
    }) {
        cmd.arg(if interactive_diagnostics {
            "--message-format=json-diagnostic-rendered-ansi"
        } else {
            "--message-format=json"
        });
    }

    if !interactive_diagnostics {
        cmd.env("CARGO_TERM_COLOR", "never");
    }

    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) => {
            pretty::fail(&format!("failed to run cargo: {e}"));
            return false;
        }
    };

    let progress = BuildProgress::start(building_label, animated);
    let state = progress.state_handle();

    // Resolve total non-dev package count without blocking the build.
    let metadata = state.clone().map(|state| {
        let work_dir = cmd
            .get_current_dir()
            .unwrap_or(path::Path::new("."))
            .to_owned();
        let target = extract_target_arg(&cmd)
            .unwrap_or(env!("CFORGE_HOST_TARGET"))
            .to_owned();
        std::thread::spawn(move || {
            if let Some(total) = query_package_count(&work_dir, &target) {
                if let Ok(mut progress) = state.lock() {
                    progress.total = Some(total);
                }
            }
        })
    });

    // Each pipe is drained concurrently to avoid blocking Cargo. Its reader
    // owns the capture buffer; there's no lock or cloning of diagnostics.
    let stdout = child.stdout.take().map(|pipe| {
        let state = state.clone();
        std::thread::spawn(move || {
            let mut output = CargoOutput::new(state.as_deref());
            for_each_line(BufReader::new(pipe), |line| output.read_line(line));
            output.diagnostics
        })
    });
    let stderr = child.stderr.take().map(|pipe| {
        std::thread::spawn(move || {
            let mut output = String::new();
            for_each_line(BufReader::new(pipe), |line| {
                if handle_cargo_stderr_line(line, state.as_deref()) {
                    append_line(&mut output, line);
                }
            });
            output
        })
    });

    let ok = child.wait().is_ok_and(|status| status.success());
    let diagnostics = stdout
        .and_then(|reader| reader.join().ok())
        .unwrap_or_default();
    let errors = stderr
        .and_then(|reader| reader.join().ok())
        .unwrap_or_default();
    if let Some(metadata) = metadata {
        let _ = metadata.join();
    }

    if ok {
        progress.done(done_label);
        if interactive_diagnostics {
            eprint!("{diagnostics}{errors}");
        }
    } else {
        progress.fail("Build failed");
        if interactive_diagnostics {
            eprint!("{diagnostics}{errors}");
        } else {
            print!("{diagnostics}{errors}");
        }
        if [diagnostics.as_str(), errors.as_str()]
            .iter()
            .any(|s| s.contains("E0392") || s.contains("never used"))
        {
            pretty::warn(
                "unused type parameter — mark it with `phantom T` inside the struct/class body",
            );
        }
    }
    ok
}

/// Like `BufRead::lines`, but reuses the buffer instead of allocating per event.
fn for_each_line(mut reader: impl BufRead, mut handle: impl FnMut(&str)) {
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let text = line
                    .strip_suffix('\n')
                    .map(|s| s.strip_suffix('\r').unwrap_or(s))
                    .unwrap_or(&line);
                handle(text);
            }
        }
    }
}

fn append_line(out: &mut String, line: &str) {
    out.push_str(line);
    if !line.ends_with('\n') {
        out.push('\n');
    }
}

fn extract_target_arg(cmd: &Command) -> Option<&str> {
    let mut args = cmd.get_args().peekable();
    while let Some(arg) = args.next() {
        let Some(arg) = arg.to_str() else {
            continue;
        };
        let target = if arg == "--target" {
            args.peek().and_then(|target| target.to_str())
        } else {
            arg.strip_prefix("--target=")
        };
        if let Some(target) = target.filter(|target| !target.is_empty()) {
            return Some(target);
        }
    }
    None
}

fn query_package_count(work_dir: &path::Path, target_triple: &str) -> Option<usize> {
    let out = Command::new("cargo")
        .arg("metadata")
        .arg("--format-version")
        .arg("1")
        .arg("--filter-platform")
        .arg(target_triple)
        .arg("--offline")
        .current_dir(work_dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let val: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    count_non_dev_packages(&val)
}

fn count_non_dev_packages(metadata: &serde_json::Value) -> Option<usize> {
    use std::collections::{HashMap, HashSet};
    let resolve = metadata.get("resolve")?;
    let root = resolve.get("root")?.as_str()?;
    let nodes_arr = resolve.get("nodes")?.as_array()?;
    let mut nodes: HashMap<&str, &serde_json::Value> = HashMap::with_capacity(nodes_arr.len());
    for n in nodes_arr {
        if let Some(id) = n.get("id").and_then(|v| v.as_str()) {
            nodes.insert(id, n);
        }
    }
    let mut seen: HashSet<&str> = HashSet::new();
    let mut stack: Vec<&str> = vec![root];
    while let Some(cur) = stack.pop() {
        if !seen.insert(cur) {
            continue;
        }
        let Some(node) = nodes.get(cur) else {
            continue;
        };
        let Some(deps) = node.get("deps").and_then(|v| v.as_array()) else {
            continue;
        };
        for dep in deps {
            let Some(pkg) = dep.get("pkg").and_then(|v| v.as_str()) else {
                continue;
            };
            let kinds = dep.get("dep_kinds").and_then(|v| v.as_array());
            let needed = match kinds {
                None => true,
                Some(arr) if arr.is_empty() => true,
                Some(arr) => arr.iter().any(|k| {
                    matches!(k.get("kind").and_then(|v| v.as_str()), None | Some("build"))
                }),
            };
            if needed {
                stack.push(pkg);
            }
        }
    }
    Some(seen.len())
}

fn pkg_name_from_id(id: &str) -> &str {
    if let Some((before_hash, after_hash)) = id.split_once('#') {
        if let Some((name, _ver)) = after_hash.split_once('@') {
            return name;
        }
        if let Some(seg) = before_hash.rsplit(['/', '\\']).next() {
            if !seg.is_empty() {
                return seg;
            }
        }
    }
    id.split_whitespace().next().unwrap_or(id)
}

fn crate_name_eq(a: &str, b: &str) -> bool {
    let a = a.strip_suffix(" (build.rs)").unwrap_or(a);
    let b = b.strip_suffix(" (build.rs)").unwrap_or(b);
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .all(|(x, y)| x == y || (matches!(x, b'-' | b'_') && matches!(y, b'-' | b'_')))
}

// Cargo may include large diagnostic spans, filenames, and executable lists.
// Deserialize only the fields used by the CLI, borrowing unescaped strings.
#[derive(Default, Deserialize)]
#[serde(default)]
struct CargoEvent<'a> {
    #[serde(borrow)]
    reason: Cow<'a, str>,
    #[serde(borrow)]
    package_id: Cow<'a, str>,
    fresh: bool,
    #[serde(borrow)]
    target: Option<ArtifactTarget<'a>>,
    #[serde(borrow)]
    message: Option<CompilerMessage<'a>>,
}

#[derive(Deserialize)]
struct ArtifactTarget<'a> {
    #[serde(default, borrow)]
    kind: Vec<&'a str>,
}

#[derive(Deserialize)]
struct CompilerMessage<'a> {
    #[serde(default, borrow)]
    level: Cow<'a, str>,
    rendered: Option<String>,
}

struct AnimatedOutput<'a> {
    state: &'a Mutex<BuildProgressState>,
    done: HashSet<String>,
}

struct CargoOutput<'a> {
    animation: Option<AnimatedOutput<'a>>,
    reported_error: bool,
    diagnostics: String,
}

impl<'a> CargoOutput<'a> {
    fn new(state: Option<&'a Mutex<BuildProgressState>>) -> Self {
        Self {
            animation: state.map(|state| AnimatedOutput {
                state,
                done: HashSet::new(),
            }),
            reported_error: false,
            diagnostics: String::new(),
        }
    }

    fn read_line(&mut self, line: &str) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return;
        }
        match serde_json::from_str::<CargoEvent<'_>>(trimmed) {
            Ok(event) => self.handle(event),
            // Cargo with an explicitly selected human format may emit text.
            // Keep non-JSON diagnostics; ignore other valid JSON payloads.
            Err(_) if serde_json::from_str::<serde::de::IgnoredAny>(trimmed).is_err() => {
                append_line(&mut self.diagnostics, line);
            }
            Err(_) => {}
        }
    }

    fn handle(&mut self, event: CargoEvent<'_>) {
        match event.reason.as_ref() {
            "compiler-artifact" => {
                let is_build_script = event
                    .target
                    .is_some_and(|target| target.kind.contains(&"custom-build"));
                if let Some(animation) = &mut self.animation {
                    let name = pkg_name_from_id(&event.package_id);
                    if let Ok(mut state) = animation.state.lock() {
                        if is_build_script && !event.fresh {
                            if let Some(slot) =
                                state.active.iter_mut().find(|a| crate_name_eq(a, name))
                            {
                                *slot = format!("{name} (build.rs)");
                            } else if !name.is_empty() {
                                state.active.push(format!("{name} (build.rs)"));
                            }
                        } else {
                            state.active.retain(|a| !crate_name_eq(a, name));
                        }
                        if !is_build_script
                            && !event.package_id.is_empty()
                            && animation.done.insert(event.package_id.into_owned())
                        {
                            state.done = animation.done.len();
                        }
                    }
                } else if is_build_script && !event.fresh {
                    // Preserve the plain log without counting packages or
                    // modifying an active crate list that no one will render.
                    let name = pkg_name_from_id(&event.package_id);
                    if !name.is_empty() {
                        pretty::step(&format!("running {name} build.rs"));
                    }
                }
            }
            "build-script-executed" => {
                if let Some(animation) = &self.animation {
                    let name = pkg_name_from_id(&event.package_id);
                    if let Ok(mut state) = animation.state.lock() {
                        if let Some(slot) = state
                            .active
                            .iter_mut()
                            .find(|a| a.ends_with(" (build.rs)") && crate_name_eq(a, name))
                        {
                            *slot = name.to_owned();
                        }
                    }
                }
            }
            "compiler-message" => {
                if let Some(msg) = event.message {
                    if msg.level == "error" {
                        if let Some(animation) = &self.animation {
                            if let Ok(mut state) = animation.state.lock() {
                                state.errors += 1;
                            }
                        } else if !self.reported_error {
                            self.reported_error = true;
                            pretty::warn("compiler error detected; waiting for active jobs...");
                        }
                    }
                    if let Some(rendered) = msg.rendered {
                        append_line(&mut self.diagnostics, &rendered);
                    }
                }
            }
            _ => {}
        }
    }
}

/// Return whether this line should be included in the failure diagnostics.
fn handle_cargo_stderr_line(line: &str, progress: Option<&Mutex<BuildProgressState>>) -> bool {
    let t = line.trim_start();
    if let Some(rest) = t
        .strip_prefix("Compiling ")
        .or_else(|| t.strip_prefix("Checking "))
    {
        if let Some(name) = rest.split_whitespace().next() {
            if let Some(progress) = progress {
                if let Ok(mut state) = progress.lock() {
                    state.started += 1;
                    if !state.active.iter().any(|a| crate_name_eq(a, name)) {
                        state.active.push(name.to_owned());
                    }
                    state.status.clear();
                }
            } else {
                pretty::step(&format!("compiling {name}"));
            }
        }
        return false;
    }

    let status = if t.starts_with("Blocking waiting for file lock") {
        if progress.is_none() {
            pretty::warn("waiting for cargo build directory lock...");
        }
        Some(("waiting for cargo lock...", true))
    } else if t.starts_with("Updating ") {
        Some(("updating crates index", false))
    } else if t.starts_with("Downloading ") || t.starts_with("Downloaded ") {
        Some(("downloading crates", false))
    } else if t.starts_with("Locking ") {
        Some(("locking dependencies", false))
    } else {
        None
    };
    if let Some((status, preserve)) = status {
        if let Some(progress) = progress {
            if let Ok(mut state) = progress.lock() {
                state.status = status.to_owned();
            }
        }
        return preserve;
    }

    if t.starts_with("warning: build failed") {
        if let Some(progress) = progress {
            if let Ok(mut state) = progress.lock() {
                state.build_failed = true;
            }
        } else {
            pretty::warn("build failed, waiting for other jobs...");
        }
        true
    } else if t.starts_with("Finished ") {
        if let Some(progress) = progress {
            if let Ok(mut state) = progress.lock() {
                state.active.clear();
                state.status = "finishing".to_owned();
            }
        }
        false
    } else {
        !t.starts_with("Fresh ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_target_without_allocating_or_consuming_arguments() {
        let mut cmd = Command::new("cargo");
        cmd.args(["build", "--target=", "--target", "cross/platform.json"]);
        let target = extract_target_arg(&cmd).unwrap();
        assert_eq!(target, "cross/platform.json");
        assert_eq!(
            target.as_ptr(),
            cmd.get_args().last().unwrap().to_str().unwrap().as_ptr()
        );

        let mut cmd = Command::new("cargo");
        cmd.args(["build", "--target=x86_64-pc-windows-gnu"]);
        assert_eq!(extract_target_arg(&cmd), Some("x86_64-pc-windows-gnu"));

        let mut cmd = Command::new("cargo");
        cmd.args(["build", "--target"]);
        assert_eq!(extract_target_arg(&cmd), None);
    }

    #[test]
    fn parses_cargo_package_ids() {
        assert_eq!(
            pkg_name_from_id("registry+https://github.com/rust-lang/crates.io-index#serde@1.0.228"),
            "serde"
        );
        assert_eq!(
            pkg_name_from_id("path+file:///C:/Users/dev/mocida/mocida-rs/mocida-sys#0.1.0"),
            "mocida-sys"
        );
        assert_eq!(
            pkg_name_from_id("mocida 0.1.0 (path+file:///...)"),
            "mocida"
        );
    }

    #[test]
    fn tracks_parallel_crates_build_scripts_and_errors() {
        let state = Mutex::new(BuildProgressState::default());
        let mut output = CargoOutput::new(Some(&state));
        assert!(!handle_cargo_stderr_line(
            "   Compiling mocida-sys v0.1.0",
            Some(&state)
        ));
        assert!(!handle_cargo_stderr_line(
            "   Compiling launcher v0.1.0",
            Some(&state)
        ));
        assert_eq!(state.lock().unwrap().started, 2);
        assert_eq!(state.lock().unwrap().active, vec!["mocida-sys", "launcher"]);

        output.read_line(r#"{"reason":"compiler-artifact","package_id":"path+file:///repo/launcher#0.1.0","target":{"kind":["custom-build"]},"fresh":false}"#);
        assert_eq!(state.lock().unwrap().done, 0);
        assert_eq!(
            state.lock().unwrap().active,
            vec!["mocida-sys", "launcher (build.rs)"]
        );

        output.read_line(
            r#"{"reason":"build-script-executed","package_id":"path+file:///repo/launcher#0.1.0"}"#,
        );
        assert_eq!(state.lock().unwrap().active, vec!["mocida-sys", "launcher"]);

        let lib = r#"{"reason":"compiler-artifact","package_id":"path+file:///repo/mocida-sys#0.1.0","target":{"kind":["lib"]},"fresh":false}"#;
        output.read_line(lib);
        output.read_line(lib);
        assert_eq!(state.lock().unwrap().done, 1);
        assert_eq!(state.lock().unwrap().active, vec!["launcher"]);

        output.read_line(r#"{"reason":"compiler-message","message":{"level":"error","rendered":"error[E0308]: mismatched types\n"}}"#);
        assert_eq!(state.lock().unwrap().errors, 1);
        assert!(output.diagnostics.contains("E0308"));

        assert!(handle_cargo_stderr_line(
            "warning: build failed, waiting for other jobs to finish...",
            Some(&state),
        ));
        assert!(state.lock().unwrap().build_failed);
    }

    #[test]
    fn plain_logs_keep_diagnostics_but_do_not_track_package_activity() {
        let mut output = CargoOutput::new(None);
        output.read_line(r#"{"reason":"compiler-artifact","package_id":"cache#1","target":{"kind":["lib"]},"fresh":true}"#);
        output.read_line(r#"{"reason":"build-script-executed","linked_paths":["/some/path"]}"#);
        output.read_line(r#"{"reason":"compiler-message","message":{"level":"error","rendered":"error: decoded diagnostic\n  --> src/main.rs"}} "#);
        output.read_line(
            r#"{"reason":"compiler-message","message":{"level":"error","rendered":null}}"#,
        );
        output.read_line(r#"{"reason":"unknown-future-event","target":17,"message":[1,2,3]}"#);
        output.read_line("non-JSON output");
        assert!(output.animation.is_none());
        assert!(output.reported_error);
        assert_eq!(
            output.diagnostics,
            "error: decoded diagnostic\n  --> src/main.rs\nnon-JSON output\n"
        );

        assert!(!handle_cargo_stderr_line("    Fresh example", None));
        assert!(!handle_cargo_stderr_line(" Downloading example", None));
        assert!(handle_cargo_stderr_line(
            "  Blocking waiting for file lock",
            None
        ));
        assert!(handle_cargo_stderr_line("error: the compiler failed", None));
    }

    #[test]
    fn reading_lines_preserves_blank_lines_and_unterminated_carriage_return() {
        let mut lines = Vec::new();
        for_each_line("a\r\n\n  b\r".as_bytes(), |line| {
            lines.push(line.to_owned())
        });
        assert_eq!(lines, ["a", "", "  b\r"]);
    }

    #[test]
    fn counts_only_non_dev_packages_from_metadata() {
        let meta = serde_json::json!({
            "resolve": {
                "root": "root#0.1.0",
                "nodes": [
                    {
                        "id": "root#0.1.0",
                        "deps": [
                            { "pkg": "dep#1.0.0", "dep_kinds": [{ "kind": null }] },
                            { "pkg": "build_dep#1.0.0", "dep_kinds": [{ "kind": "build" }] },
                            { "pkg": "dev_only#1.0.0", "dep_kinds": [{ "kind": "dev" }] }
                        ]
                    },
                    { "id": "dep#1.0.0", "deps": [] },
                    { "id": "build_dep#1.0.0", "deps": [] },
                    { "id": "dev_only#1.0.0", "deps": [] }
                ]
            }
        });
        assert_eq!(count_non_dev_packages(&meta), Some(3));
    }
}
