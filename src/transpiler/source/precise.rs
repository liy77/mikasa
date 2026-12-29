//! Projects with direct Rust imports (`syntax = "rust"` in `properties.kson`).
//!
//! Every `.mika` file under the configured source roots is translated by `mikasa-precise` into
//! `dist/rust/src/<same relative path>.rs`, so `mod` declarations and `#[path]` attributes keep
//! their meaning. `include_str!` / `include_bytes!` of project files are pinned to absolute
//! paths. The manifest gains the project's features, profiles and Windows resources, and
//! `cforge build` then compiles it with Cargo and copies the executable to `dist/`.
//!
//! ```kson
//! name = "moonfall"
//! version = "0.1.0"
//! syntax = "rust"
//! sources = ["app", "host"]
//! main = "app/main.mika"
//! bin_name = "MoonFall"
//! profile = "native"
//! development_profile = "quick" // optional, only for non-release builds
//! features = ["versailles-asr"]
//! windows_resource = "app/moonfall.res"
//! common_controls = true
//! lockfile = "../Cargo.lock"
//!
//! $profiles
//!     native = { inherits = "release", lto = "fat", strip = "symbols" }
//!     quick = { inherits = "release", lto = "off", incremental = true }
//!
//! $env
//!     MOCIDA_STATIC = "1"
//!     MOCIDA_INCLUDE_DIR = "../mocida/src/headers"
//!
//! $dependencies
//!     serde_json = "1"
//!
//! $windows_dependencies
//!     windows-core = "0.62"
//! ```
//!
//! `$env` values starting with `./` or `../` are relative to the project, and variables already
//! set in the environment are left alone. `CFORGE_ONLINE=1` overrides `offline = true`.

use crate::transpiler::cache::{hash_source, hash_str, write_if_changed};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The parsed `properties.kson` when the project opts into direct Rust imports.
pub fn precise_properties(project_dir: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(project_dir.join("properties.kson")).ok()?;
    let props =
        crate::transpiler::packages::kson::parse_native_kson(text.trim_start_matches('\u{feff}'))?;
    matches!(props["syntax"].as_str(), Some("rust" | "precise")).then_some(props)
}

pub fn is_precise(project_dir: &Path) -> bool {
    precise_properties(project_dir).is_some()
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn slash(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    s.strip_prefix("//?/").unwrap_or(&s).to_string()
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !matches!(name, "dist" | "target" | ".git") {
                collect(&path, out);
            }
        } else if path.extension().and_then(|e| e.to_str()) == Some("mika") {
            out.push(path);
        }
    }
}

/// Points `include_str!("rel")`, `include_bytes!("rel")` and `#[path = "rel"]` at the
/// project files they named relative to the Mikasa source.
fn pin_paths(rust: &str, source_dir: &Path, project_dir: &Path, rust_src: &Path) -> String {
    let mut out = String::with_capacity(rust.len());
    let mut rest = rust;
    loop {
        let next = ["include_str!(\"", "include_bytes!(\"", "#[path = \""]
            .iter()
            .filter_map(|pat| rest.find(pat).map(|at| (at, *pat)))
            .min_by_key(|(at, _)| *at);
        let Some((at, pat)) = next else { break };
        let lit_start = at + pat.len();
        let Some(len) = rest[lit_start..].find('"') else {
            break;
        };
        let rel = &rest[lit_start..lit_start + len];
        out.push_str(&rest[..lit_start]);
        let target = source_dir.join(rel);
        let pinned = if pat.starts_with("#[path") {
            // `#[path = "../host/x.mika"]` names the translated `../host/x.rs`.
            let mika = target.with_extension("mika");
            let inside = mika
                .canonicalize()
                .is_ok_and(|m| m.starts_with(project_dir));
            if inside {
                Path::new(rel)
                    .with_extension("rs")
                    .to_string_lossy()
                    .replace('\\', "/")
            } else {
                slash(&target.canonicalize().unwrap_or(target))
            }
        } else if Path::new(rel).is_relative() {
            match target.canonicalize() {
                Ok(abs) => slash(&abs),
                Err(_) => slash(&rust_src.join(rel)),
            }
        } else {
            rel.to_string()
        };
        out.push_str(&pinned);
        rest = &rest[lit_start + len..];
    }
    out.push_str(rest);
    out
}

// A rebuilt compiler must never reuse translations from an older binary. If
// executable metadata is unavailable, transpile normally without the cache.
fn compiler_tag() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let meta = std::fs::metadata(&exe).ok()?;
    let stamp = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    Some(format!(
        "{}:{}:{}",
        exe.display(),
        meta.len(),
        stamp.as_nanos()
    ))
}

// Resolve include and module paths afresh. Their canonical targets can change
// without an edit to the referring file (asset moves, symlinks, new modules).
fn misspelled(src: &str) -> Vec<mikasa_syntax::spelling::Misspelling> {
    let Ok(tokens) = mikasa_precise::lexer::lex(src) else {
        return Vec::new();
    };
    let words: Vec<_> = tokens
        .iter()
        .map(|token| (token.text.as_str(), token.start, token.end))
        .collect();
    mikasa_syntax::spelling::check_words(src, &words)
}

fn cacheable(src: &str) -> bool {
    !["include_str", "include_bytes", "path", "#[cfg_attr"]
        .iter()
        .any(|p| src.contains(p))
}

fn translation_matches(dest: &Path, entry: Option<&(String, String)>, hash: &str) -> bool {
    entry.is_some_and(|(input, output)| {
        input == hash && std::fs::read_to_string(dest).is_ok_and(|s| &hash_str(&s) == output)
    })
}

/// Translates the project into `dist/rust` and writes its manifest and build script.
pub fn transpile(project_dir: &Path, dist_dir: &Path, props: &Value) -> Result<PathBuf, String> {
    let project_dir = project_dir
        .canonicalize()
        .map_err(|e| format!("{}: {e}", project_dir.display()))?;
    let dist_dir = std::path::absolute(dist_dir).map_err(|e| e.to_string())?;
    let rust_dir = dist_dir.join("rust");
    let rust_src = rust_dir.join("src");
    std::fs::create_dir_all(&rust_src).map_err(|e| e.to_string())?;

    let mut roots = strings(&props["sources"]);
    if roots.is_empty() {
        roots.push("src".into());
    }
    let main = props["main"]
        .as_str()
        .unwrap_or("src/main.mika")
        .replace('\\', "/");
    if !project_dir.join(&main).is_file() {
        return Err(format!("main source {main} does not exist"));
    }

    let mut files = Vec::new();
    for root in &roots {
        let dir = project_dir.join(root);
        if !dir.is_dir() {
            return Err(format!("source root {} does not exist", dir.display()));
        }
        collect(&dir, &mut files);
    }
    let mut errors = Vec::new();
    let stamp = compiler_tag();
    let cache_path = rust_dir.join(".precise-cache.json");
    let cached: BTreeMap<String, (String, String)> = std::fs::read(&cache_path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let mut updated = BTreeMap::new();
    let mut written = std::collections::HashSet::new();
    for file in &files {
        let rel = file.strip_prefix(&project_dir).unwrap_or(file);
        let src = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let dest = rust_src.join(rel).with_extension("rs");
        let key = slash(rel);
        let input = stamp
            .as_ref()
            .filter(|_| cacheable(&src))
            .map(|tag| hash_source(&src, tag));
        if let Some(ref hash) = input {
            if translation_matches(&dest, cached.get(&key), hash) {
                updated.insert(key.clone(), cached[&key].clone());
                written.insert(dest);
                continue;
            }
        }
        let misspelled = misspelled(&src);
        if !misspelled.is_empty() {
            errors.extend(
                misspelled
                    .iter()
                    .map(|one| format!("{}:{}", slash(rel), one.located(&src))),
            );
            continue;
        }
        match mikasa_precise::to_rust(src.trim_start_matches('\u{feff}')) {
            Ok(rust) => {
                let rust = pin_paths(
                    &rust,
                    file.parent().unwrap_or(&project_dir),
                    &project_dir,
                    &rust_src,
                );
                if let Some(hash) = input {
                    updated.insert(key, (hash, hash_str(&rust)));
                }
                write_if_changed(&dest, &rust).map_err(|e| format!("{}: {e}", dest.display()))?;
                written.insert(dest);
            }
            Err(e) => errors.push(format!("{}:{}: {}", slash(rel), e.line, e.message)),
        }
    }
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    remove_stale(&rust_src, &written);
    if updated != cached {
        if let Ok(json) = serde_json::to_string(&updated) {
            let _ = write_if_changed(cache_path, &json);
        }
    }

    manifest(&project_dir, &rust_dir, props, &main)?;
    build_script(&project_dir, &rust_dir, props);
    if let Some(lock) = props["lockfile"].as_str() {
        let lock = project_dir.join(lock);
        if lock.is_file() && !rust_dir.join("Cargo.lock").is_file() {
            std::fs::copy(&lock, rust_dir.join("Cargo.lock"))
                .map_err(|e| format!("{}: {e}", lock.display()))?;
        }
    }
    Ok(rust_dir)
}

fn remove_stale(dir: &Path, keep: &std::collections::HashSet<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for path in entries.flatten().map(|e| e.path()) {
        if path.is_dir() {
            remove_stale(&path, keep);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") && !keep.contains(&path) {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn toml_value(v: &Value) -> String {
    match v {
        Value::String(s) => toml::Value::String(s.clone()).to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::Array(a) => format!(
            "[{}]",
            a.iter().map(toml_value).collect::<Vec<_>>().join(", ")
        ),
        Value::Object(m) => format!(
            "{{ {} }}",
            m.iter()
                .map(|(k, v)| format!("{k} = {}", toml_value(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Value::Null => "\"\"".into(),
    }
}

fn manifest(project_dir: &Path, rust_dir: &Path, props: &Value, main: &str) -> Result<(), String> {
    let properties =
        crate::transpiler::packages::properties::Properties::from_kson_in_dir(props, project_dir);
    let manifest = match tokio::runtime::Handle::try_current() {
        Ok(handle) => tokio::task::block_in_place(|| handle.block_on(properties)),
        Err(_) => tokio::runtime::Runtime::new()
            .map_err(|e| e.to_string())?
            .block_on(properties),
    };
    let main_rs = Path::new(main).with_extension("rs");
    let mut toml = manifest.to_toml().replace(
        "path = \"src/main.rs\"",
        &format!("path = \"src/{}\"", slash(&main_rs)),
    );

    if let Some(deps) = props["windows_dependencies"].as_object() {
        toml.push_str("\n[target.'cfg(windows)'.dependencies]\n");
        for (name, spec) in deps {
            toml.push_str(&format!("{name} = {}\n", toml_value(spec)));
        }
    }

    let features = strings(&props["features"]);
    if !features.is_empty() {
        toml.push_str("\n[features]\n");
        toml.push_str(&format!("default = {}\n", toml_value(&props["features"])));
        for f in &features {
            toml.push_str(&format!("{} = []\n", toml::Value::String(f.clone())));
        }
    }
    if let Some(profiles) = props["profiles"].as_object() {
        for (name, settings) in profiles {
            toml.push_str(&format!("\n[profile.{name}]\n"));
            for (k, v) in settings.as_object().into_iter().flatten() {
                toml.push_str(&format!("{k} = {}\n", toml_value(v)));
            }
        }
    }
    write_if_changed(rust_dir.join("Cargo.toml"), &toml).map_err(|e| e.to_string())?;
    Ok(())
}

fn build_script(project_dir: &Path, rust_dir: &Path, props: &Value) {
    let mut body = String::new();
    if let Some(res) = props["windows_resource"].as_str() {
        let res = project_dir.join(res);
        let res = slash(&res.canonicalize().unwrap_or(res));
        body.push_str(&format!(
            "    println!(\"cargo:rerun-if-changed={res}\");\n    if std::env::var(\"CARGO_CFG_TARGET_OS\").as_deref() == Ok(\"windows\") {{\n        println!(\"cargo:rustc-link-arg-bins={res}\");\n    }}\n"
        ));
    }
    if props["common_controls"].as_bool() == Some(true) {
        body.push_str(
            "    if std::env::var(\"CARGO_CFG_TARGET_ENV\").as_deref() == Ok(\"msvc\") {\n        println!(\"cargo:rustc-link-arg=/MANIFEST:EMBED\");\n        println!(\"cargo:rustc-link-arg=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'\");\n    }\n",
        );
    }
    let path = rust_dir.join("build.rs");
    if body.is_empty() {
        let _ = std::fs::remove_file(path);
    } else {
        let _ = write_if_changed(path, &format!("fn main() {{\n{body}}}\n"));
    }
}

fn build_profile(props: &Value, release: bool) -> &str {
    if !release {
        if let Some(profile) = props["development_profile"].as_str() {
            return profile;
        }
    }
    props["profile"]
        .as_str()
        .unwrap_or(if release { "release" } else { "dev" })
}

// Compare bytes in bounded space. Unchanged binaries can remain open on Windows.
fn identical_artifact(built: &Path, dest: &Path) -> std::io::Result<bool> {
    use std::io::Read;
    let mut source = std::fs::File::open(built)?;
    let mut output = std::fs::File::open(dest)?;
    if source.metadata()?.len() != output.metadata()?.len() {
        return Ok(false);
    }
    let (mut a, mut b) = ([0u8; 32768], [0u8; 32768]);
    loop {
        let n = source.read(&mut a)?;
        if n == 0 {
            return Ok(output.read(&mut b)? == 0);
        }
        output.read_exact(&mut b[..n])?;
        if a[..n] != b[..n] {
            return Ok(false);
        }
    }
}

/// Compiles the translated project and copies the executable next to `dist/rust`.
pub fn build(rust_dir: &Path, props: &Value, release: bool) -> Result<PathBuf, String> {
    let profile = build_profile(props, release);
    // CFORGE_CHECK=1 type-checks every target (tests included) without linking.
    let check = std::env::var("CFORGE_CHECK").as_deref() == Ok("1");
    let mut cmd = std::process::Command::new("cargo");
    cmd.arg(if check { "check" } else { "build" })
        .arg("--profile")
        .arg(profile)
        .current_dir(rust_dir);
    if check {
        cmd.arg("--all-targets");
    }
    // Values set in the calling environment win, so CI can point at its own checkouts.
    let project_dir = rust_dir.parent().and_then(Path::parent).unwrap_or(rust_dir);
    for (key, value) in props["env"].as_object().into_iter().flatten() {
        if let (Some(value), None) = (value.as_str(), std::env::var_os(key)) {
            let value = if value.starts_with("./") || value.starts_with("../") {
                let p = project_dir.join(value);
                slash(&p.canonicalize().unwrap_or(p))
            } else {
                value.to_string()
            };
            cmd.env(key, value);
        }
    }
    let online = std::env::var("CFORGE_ONLINE").as_deref() == Ok("1");
    if std::env::var("CFORGE_OFFLINE").as_deref() == Ok("1")
        || (props["offline"].as_bool() == Some(true) && !online)
    {
        cmd.arg("--offline");
    }
    let status = cmd.status().map_err(|e| format!("cargo: {e}"))?;
    if !status.success() {
        return Err(format!(
            "cargo {} failed",
            if check { "check" } else { "build" }
        ));
    }
    if check {
        return Ok(rust_dir.to_path_buf());
    }
    let dir = if profile == "dev" { "debug" } else { profile };
    let name = props["bin_name"]
        .as_str()
        .or(props["name"].as_str())
        .unwrap_or("app");
    let exe = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let built = rust_dir.join("target").join(dir).join(&exe);
    let dest = rust_dir.parent().unwrap_or(rust_dir).join(&exe);
    if !identical_artifact(&built, &dest).unwrap_or(false) {
        std::fs::copy(&built, &dest)
            .map_err(|e| format!("{} -> {}: {e}", built.display(), dest.display()))?;
    }
    Ok(dest)
}

#[cfg(test)]
mod precise_build_tests {
    use super::*;

    #[test]
    fn quick_profile_is_opt_in_and_never_changes_release() {
        let config = serde_json::json!({"profile":"native", "development_profile":"quick"});
        assert_eq!(build_profile(&config, false), "quick");
        assert_eq!(build_profile(&config, true), "native");
        assert_eq!(
            build_profile(&serde_json::json!({"profile":"native"}), false),
            "native"
        );
        assert_eq!(build_profile(&Value::Null, true), "release");
        assert_eq!(build_profile(&Value::Null, false), "dev");
    }

    #[test]
    fn deleted_or_modified_outputs_are_regenerated() {
        let dir = std::env::temp_dir().join(format!("precise-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.rs");
        let binary = dir.join("a.exe");
        let entry = ("source".to_owned(), hash_str("abcd"));
        std::fs::write(&file, "abcd").unwrap();
        std::fs::write(&binary, "abcd").unwrap();
        assert!(translation_matches(&file, Some(&entry), "source"));
        assert!(!translation_matches(&file, Some(&entry), "edit"));
        assert!(identical_artifact(&file, &binary).unwrap());
        std::fs::write(&file, "abce").unwrap();
        assert!(!identical_artifact(&file, &binary).unwrap());
        assert!(!translation_matches(&file, Some(&entry), "source"));
        std::fs::remove_file(&file).unwrap();
        assert!(!translation_matches(&file, Some(&entry), "source"));
        assert!(!cacheable("include_bytes!(...)"));
        assert!(!cacheable("#[path = ...]"));
        std::fs::remove_file(&binary).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
