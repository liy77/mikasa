//! Rust imports: the imported code is built as a C library and bound through
//! `@c`. Only scalar functions cross: `i32`, `i64`, `f32` or `f64`, one lane per
//! function, three arguments at most.
//!
//! Building Rust runs its build scripts, so it needs `MIKASA_TRUST_RUST=1`.
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

/// The libraries built for the program being compiled.
static BUILT: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Puts the libraries of the last compilation beside `out`, where the program looks first.
pub fn ship(out: &Path) -> Result<(), String> {
    let mut built = BUILT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for library in built.drain(..) {
        if let Some(name) = library.file_name() {
            let to = out.with_file_name(name);
            std::fs::copy(&library, &to).map_err(|e| format!("{}: {e}", to.display()))?;
        }
    }
    Ok(())
}

enum Source {
    /// One `.rs` file.
    File(PathBuf),
    /// A Cargo package.
    Package(PathBuf),
    /// A Cargo package that already exports C symbols, named by `exports.json`.
    Adapter(PathBuf, PathBuf),
}

struct Export {
    name: String,
    symbol: String,
    lane: String,
    arity: usize,
}

/// The Rust code an import names, if it names any.
fn find(dir: &Path, raw: &str) -> Option<Source> {
    if raw.starts_with("cargo:") {
        let (adapter, exports) = (dir.join("adapter"), dir.join("exports.json"));
        return (adapter.is_dir() && exports.is_file())
            .then_some(Source::Adapter(adapter, exports));
    }
    if raw.starts_with('@') {
        return None;
    }
    let plain = raw.strip_prefix("crate::").unwrap_or(raw);
    let path = dir.join(plain);
    if path.extension().is_some_and(|e| e == "rs") && path.is_file() {
        Some(Source::File(path))
    } else if path.join("Cargo.toml").is_file() {
        Some(Source::Package(path))
    } else {
        let sibling = dir.join(format!("{plain}.rs"));
        let mikasa = ["mika", "crs"]
            .iter()
            .any(|e| dir.join(format!("{plain}.{e}")).is_file());
        (!mikasa && sibling.is_file()).then_some(Source::File(sibling))
    }
}

/// The `pub fn`s of `source` that the ABI can carry.
fn signatures(source: &str) -> Vec<Export> {
    let mut out = Vec::new();
    for after in source.split("\npub ") {
        let after = after.strip_prefix("pub ").unwrap_or(after);
        let after = after.strip_prefix("extern \"C\" ").unwrap_or(after);
        let Some(after) = after.strip_prefix("fn ") else {
            continue;
        };
        let (Some(open), Some(close)) = (after.find('('), after.find(')')) else {
            continue;
        };
        let name = after[..open].trim();
        let lanes: Vec<&str> = after[open + 1..close]
            .split(',')
            .filter_map(|p| p.split_once(':').map(|(_, t)| t.trim()))
            .collect();
        let result = after[close + 1..]
            .split('{')
            .next()
            .and_then(|r| r.trim().strip_prefix("->"))
            .map_or("", str::trim);
        let scalar = matches!(result, "i32" | "i64" | "f32" | "f64");
        if scalar && lanes.len() <= 3 && lanes.iter().all(|l| *l == result) && !name.contains('<') {
            out.push(Export {
                name: name.to_owned(),
                symbol: format!("mika_{name}"),
                lane: result.to_owned(),
                arity: lanes.len(),
            });
        }
    }
    out
}

fn listed(exports: &Path) -> Result<Vec<Export>, String> {
    let text = std::fs::read_to_string(exports).map_err(|e| e.to_string())?;
    let all: Vec<serde_json::Value> = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    all.iter()
        .map(|x| {
            let word = |k: &str| {
                x[k].as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("{}: `{k}` is missing", exports.display()))
            };
            Ok(Export {
                name: word("name")?,
                symbol: word("symbol")?,
                lane: word("lane")?,
                arity: x["arity"].as_u64().unwrap_or(0) as usize,
            })
        })
        .collect()
}

fn slash(p: &Path) -> String {
    let p = p.display().to_string().replace('\\', "/");
    p.strip_prefix("//?/").unwrap_or(&p).to_owned()
}

fn value_of(manifest: &str, section: &str, key: &str) -> Option<String> {
    let body = manifest.split(&format!("[{section}]")).nth(1)?;
    body.split("\n[").next()?.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == key).then(|| v.trim().trim_matches('"').to_owned())
    })
}

fn build(manifest: &Path, target: &Path, library: &str) -> Result<PathBuf, String> {
    let out = Command::new("cargo")
        .args(["build", "--release", "--manifest-path"])
        .arg(manifest)
        .arg("--target-dir")
        .arg(target)
        .output()
        .map_err(|e| format!("cargo: {e}"))?;
    if !out.status.success() {
        let log = String::from_utf8_lossy(&out.stderr);
        return Err(format!("cargo could not build the Rust import:\n{log}"));
    }
    let file = format!(
        "{}{library}{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    Ok(target.join("release").join(file))
}

/// Builds the Rust code `raw` names and returns the Mikasa module that binds it.
pub fn module(dir: &Path, raw: &str) -> Result<Option<PathBuf>, String> {
    let Some(source) = find(dir, raw) else {
        return Ok(None);
    };
    if std::env::var("MIKASA_TRUST_RUST").ok().as_deref() != Some("1") {
        return Err(format!(
            "{raw}: building Rust runs its code; set MIKASA_TRUST_RUST=1 after reviewing it"
        ));
    }
    let read = |p: &Path| std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()));
    let root = match &source {
        Source::File(p) | Source::Package(p) | Source::Adapter(p, _) => p
            .canonicalize()
            .map_err(|e| format!("{}: {e}", p.display()))?,
    };
    let mut hash = DefaultHasher::new();
    root.hash(&mut hash);
    let library = format!("mika_bridge_{:016x}", hash.finish());
    let cache = std::env::temp_dir().join("mikasa-interop").join(&library);
    let write = |p: &Path, text: &str| {
        std::fs::create_dir_all(p.parent().unwrap_or(&cache))
            .and_then(|()| std::fs::write(p, text))
            .map_err(|e| format!("{}: {e}", p.display()))
    };
    let (exports, manifest, built) = match &source {
        Source::Adapter(_, list) => {
            let manifest = root.join("Cargo.toml");
            let text = read(&manifest)?;
            let name = value_of(&text, "lib", "name")
                .or_else(|| value_of(&text, "package", "name"))
                .ok_or("the adapter has no package name")?;
            (listed(list)?, manifest, name.replace('-', "_"))
        }
        Source::File(_) | Source::Package(_) => {
            let (exports, dependency, mut code) = if let Source::Package(_) = source {
                let text = read(&root.join("Cargo.toml"))?;
                let name = value_of(&text, "package", "name").ok_or("the package has no name")?;
                let exports = signatures(&read(&root.join("src").join("lib.rs"))?);
                let dependency = format!(
                    "[dependencies]\ninner = {{ path = \"{}\", package = \"{name}\" }}\n",
                    slash(&root)
                );
                (exports, dependency, String::new())
            } else {
                let exports = signatures(&read(&root)?);
                let code = format!("#[path = \"{}\"]\nmod inner;\n", slash(&root));
                (exports, String::new(), code)
            };
            for e in &exports {
                let params: Vec<String> = (0..e.arity).map(|i| format!("a{i}")).collect();
                let typed: Vec<String> =
                    params.iter().map(|p| format!("{p}: {}", e.lane)).collect();
                code.push_str(&format!(
                    "#[no_mangle]\npub extern \"C\" fn {}({}) -> {} {{\n    inner::{}({})\n}}\n",
                    e.symbol,
                    typed.join(", "),
                    e.lane,
                    e.name,
                    params.join(", ")
                ));
            }
            let manifest = cache.join("Cargo.toml");
            write(
                &manifest,
                &format!(
                    "[package]\nname = \"{library}\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\n[lib]\ncrate-type = [\"cdylib\"]\n\n{dependency}\n[workspace]\n"
                ),
            )?;
            write(&cache.join("src").join("lib.rs"), &code)?;
            (exports, manifest, library.clone())
        }
    };
    if exports.is_empty() {
        return Err(format!(
            "{raw}: no `pub fn` with i32, i64, f32 or f64 arguments and result"
        ));
    }
    let dll = build(&manifest, &cache.join("target"), &built)?;
    BUILT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(dll.clone());
    let mut text = format!(
        "import {{ CLibrary }} from @c\n\n__mika_lib = CLibrary::open_trusted(\"{}\")\n",
        slash(&dll)
    );
    for e in &exports {
        text.push_str(&format!(
            "__mika_{} = __mika_lib.bind_{}(\"{}\", {})\n",
            e.name, e.lane, e.symbol, e.arity
        ));
    }
    for e in &exports {
        let kind = match e.lane.as_str() {
            "i32" | "i64" => "int",
            other => other,
        };
        let params: Vec<String> = (0..e.arity).map(|i| format!("a{i}")).collect();
        let typed: Vec<String> = params.iter().map(|p| format!("{p}: {kind}")).collect();
        text.push_str(&format!(
            "\nfunc {kind} {}({}) {{ return __mika_{}.call{}({}) }}\n",
            e.name,
            typed.join(", "),
            e.name,
            e.arity,
            params.join(", ")
        ));
    }
    let out = cache.join("bridge.mika");
    write(&out, &text)?;
    Ok(Some(out))
}

/// Ends the string opened by rewriting `from @cargo/name` at the end of its line.
pub fn close_quotes(source: &str) -> String {
    source
        .split('\n')
        .map(|line| {
            let end = line.trim_end_matches('\r');
            if end.contains("from \"cargo:") && !end.ends_with('"') {
                format!("{end}\"")
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
