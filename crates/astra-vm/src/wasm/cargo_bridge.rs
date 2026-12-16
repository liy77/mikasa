//! Build the explicitly imported Cargo library, never a generated Cargo
//! project or a best-effort native fallback. Its lockfile and default features
//! belong to the package. Cargo fingerprints the dependencies itself.
#![forbid(unsafe_code)]

use serde_json::Value as Json;
use sha2::{Digest, Sha256};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use wasmi::{Engine, ExternType, Module, ValType};

const WASM_TARGET: &str = "wasm32-unknown-unknown";

fn cargo(manifest: &Path, command: &str) -> Command {
    let program = std::env::var_os("ASTRA_CARGO")
        .or_else(|| std::env::var_os("CARGO"))
        .unwrap_or_else(|| "cargo".into());
    let mut cmd = Command::new(program);
    cmd.current_dir(manifest.parent().unwrap_or_else(|| Path::new(".")))
        .args([command, "--offline", "--locked", "--manifest-path"])
        .arg(manifest);
    cmd
}

fn output(cmd: &mut Command, manifest: &Path, step: &str) -> Result<Output, String> {
    let output = cmd.output().map_err(|e| {
        format!(
            "could not start Cargo {step} for {}: {e}",
            manifest.display()
        )
    })?;
    if !output.status.success() {
        return Err(format!(
            "Cargo {step} --offline --locked failed for {} ({}): {}",
            manifest.display(),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim(),
        ));
    }
    Ok(output)
}

/// Compile a trusted Cargo package to the existing Astra Wasm ABI. The
/// package must expose an rlib for cforge and a cdylib for Astra. Astra does not
/// auto-generate Rust FFI for Cargo packages or supply any Wasm host imports.
pub fn compile_cargo_to_wasm(manifest: &Path, names: &[String]) -> Result<Vec<u8>, String> {
    compile(manifest, names).map(|(bytes, _)| bytes)
}

pub(crate) fn load_cargo_wasm(
    manifest: &Path,
    names: &[String],
) -> Result<super::WasmRuntime, String> {
    let (_, module) = compile(manifest, names)?;
    super::WasmRuntime::from_module(&module)
}

fn compile(manifest: &Path, names: &[String]) -> Result<(Vec<u8>, Module), String> {
    if names.is_empty() {
        return Err("Cargo bridge imports require named functions".into());
    }
    let manifest = manifest
        .canonicalize()
        .map_err(|e| format!("could not open {}: {e}", manifest.display()))?;
    if !manifest.is_file() {
        return Err(format!(
            "Cargo bridge manifest is not a file: {}",
            manifest.display()
        ));
    }
    let raw = output(
        cargo(&manifest, "metadata").args(["--no-deps", "--format-version", "1"]),
        &manifest,
        "metadata",
    )?;
    let metadata: Json = serde_json::from_slice(&raw.stdout)
        .map_err(|e| format!("invalid Cargo metadata for {}: {e}", manifest.display()))?;
    let pkg = metadata["packages"]
        .as_array()
        .and_then(|packages| {
            packages.iter().find(|p| {
                p["manifest_path"]
                    .as_str()
                    .and_then(|p| Path::new(p).canonicalize().ok())
                    .is_some_and(|path| path == manifest)
            })
        })
        .ok_or_else(|| {
            format!(
                "{} must declare the Cargo bridge package itself, not a virtual workspace",
                manifest.display()
            )
        })?;
    let package_id = pkg["id"]
        .as_str()
        .ok_or("Cargo metadata did not identify the bridge package")?;
    let supported_lib = pkg["targets"].as_array().is_some_and(|targets| {
        targets.iter().any(|t| {
            t["crate_types"].as_array().is_some_and(|types| {
                types.iter().any(|t| t == "cdylib")
                    && types.iter().any(|t| t == "rlib" || t == "lib")
            })
        })
    });
    if !supported_lib {
        return Err(format!(
            "{} needs [lib] crate-type = [\"rlib\", \"cdylib\"] for Cargo interop",
            manifest.display()
        ));
    }

    // Reuse Cargo's own fingerprinting/locking instead of hashing just the
    // top-level file (which could miss an edited path dependency). Keep build
    // intermediates outside the imported project and identify packages by the
    // canonical manifest path to avoid colliding crate names.
    let cache_name = format!(
        "{:x}",
        Sha256::digest(manifest.as_os_str().as_encoded_bytes())
    );
    let target_dir = super::cache_dir()?.join("cargo").join(cache_name);
    std::fs::create_dir_all(&target_dir)
        .map_err(|e| format!("could not create {}: {e}", target_dir.display()))?;
    let target_dir = target_dir
        .canonicalize()
        .map_err(|e| format!("could not access {}: {e}", target_dir.display()))?;
    let result = output(
        cargo(&manifest, "build")
            .args([
                "--release",
                "--lib",
                "--target",
                WASM_TARGET,
                "--package",
                package_id,
            ])
            .arg("--target-dir")
            .arg(&target_dir)
            .arg("--message-format=json-render-diagnostics"),
        &manifest,
        "build",
    )?;

    let mut artifact = None;
    for line in result.stdout.split(|b| *b == b'\n') {
        let Ok(item) = serde_json::from_slice::<Json>(line) else {
            continue;
        };
        if item["reason"] != "compiler-artifact" || item["package_id"] != package_id {
            continue;
        }
        let Some(files) = item["filenames"].as_array() else {
            continue;
        };
        for file in files.iter().filter_map(Json::as_str).map(PathBuf::from) {
            if file.extension() == Some(OsStr::new("wasm")) && artifact.replace(file).is_some() {
                return Err(format!(
                    "Cargo reported multiple Wasm artifacts for {}",
                    manifest.display()
                ));
            }
        }
    }
    let path = artifact.ok_or_else(|| {
        format!(
            "Cargo did not report a Wasm library for {}",
            manifest.display()
        )
    })?;
    let path = path
        .canonicalize()
        .map_err(|e| format!("could not access {}: {e}", path.display()))?;
    if !path.starts_with(&target_dir) {
        return Err("Cargo produced a Wasm artifact outside the bridge target directory".into());
    }
    let bytes =
        std::fs::read(&path).map_err(|e| format!("could not read {}: {e}", path.display()))?;
    let module = validate_exports(&bytes, names)?;
    Ok((bytes, module))
}

fn validate_exports(bytes: &[u8], names: &[String]) -> Result<Module, String> {
    // Validate without instantiating: `astra build` should never run the
    // resulting guest module just to verify its export table.
    let module =
        Module::new(&Engine::default(), bytes).map_err(|e| format!("invalid Cargo Wasm: {e}"))?;
    if let Some(import) = module.imports().next() {
        return Err(format!(
            "Cargo Wasm must not import host symbols: {}::{}",
            import.module(),
            import.name()
        ));
    }
    let is_scalar = |ty: &ValType| {
        matches!(
            ty,
            ValType::I32 | ValType::I64 | ValType::F32 | ValType::F64
        )
    };
    for name in names {
        let Some(ExternType::Func(ty)) = module.get_export(name) else {
            return Err(format!(
                "Cargo Wasm has no function export `{name}`; declare an extern \"C\" export"
            ));
        };
        if ty.results().len() > 1 || !ty.params().iter().chain(ty.results()).all(is_scalar) {
            return Err(format!(
                "Cargo Wasm export `{name}` has an unsupported ABI signature"
            ));
        }
    }
    Ok(module)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_wasm_rejects_host_imports_and_non_scalar_exports() {
        for (text, message) in [
            (
                r#"(module (import "host" "io" (func)) (func (export "f")))"#,
                "must not import host symbols",
            ),
            (
                r#"(module (func (export "f") (param externref)))"#,
                "unsupported ABI signature",
            ),
            (
                r#"(module (func (export "f") (result i32 i32) i32.const 0 i32.const 1))"#,
                "unsupported ABI signature",
            ),
        ] {
            let bytes = wat::parse_str(text).unwrap();
            let err = validate_exports(&bytes, &["f".into()]).expect_err("unsupported ABI");
            assert!(err.contains(message), "{err}");
        }
    }
}
