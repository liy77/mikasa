//! Declarative project preparation and runtime defaults. Discovery is read-only;
//! only the explicit prepare command downloads or compiles adapters.
#![forbid(unsafe_code)]

use astra_vm::project_config::ProjectConfig;
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};
const PROPERTIES: &str = "properties.kson";
const MAX_CONFIG: u64 = 8 * 1024 * 1024;
const MAX_ADAPTERS: usize = 128;

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Runtime {
    pub entry: Option<String>,
    pub output_dir: Option<String>,
    pub release: Option<bool>,
    pub rust_target: Option<String>,
    pub native_target: Option<String>,
    pub watch_interval_ms: Option<u64>,
    pub backend: Option<String>,
    pub services: Option<bool>,
    pub wsl: Option<bool>,
    pub timeout_seconds: Option<u64>,
}
#[derive(Debug, Clone)]
pub(crate) struct DeclarativeProject {
    pub root: PathBuf,
    pub runtime: Runtime,
    pub cargo: BTreeMap<String, String>,
    pub rust_adapters: BTreeMap<String, PathBuf>,
}
fn nonblank(value: &str, field: &str) -> Result<(), String> {
    if value.trim().is_empty() || value.contains('\0') {
        return Err(format!("{field} must be nonempty and contain no NUL"));
    }
    Ok(())
}
impl Runtime {
    fn validate(&self) -> Result<(), String> {
        for (name, value) in [
            ("entry", self.entry.as_deref()),
            ("output_dir", self.output_dir.as_deref()),
            ("rust_target", self.rust_target.as_deref()),
        ] {
            if let Some(value) = value {
                nonblank(value, &format!("runtime.{name}"))?;
            }
        }
        if let Some(backend) = self.backend.as_deref() {
            if !matches!(
                backend,
                "native" | "llvm" | "managed" | "vm" | "rust" | "jit"
            ) {
                return Err(
                    "runtime.backend must be native, llvm, managed, vm, rust, or jit".into(),
                );
            }
            if backend != "native" && self.services == Some(true) {
                return Err("runtime.services requires runtime.backend = \"native\"".into());
            }
        }
        if let Some(target) = self.native_target.as_deref() {
            if !astra_vm::native_cli::BUILD_TARGETS.contains(&target) {
                return Err(format!(
                    "runtime.native_target must be one of {}",
                    astra_vm::native_cli::BUILD_TARGETS.join(", ")
                ));
            }
        }
        if self
            .watch_interval_ms
            .is_some_and(|i| !(25..=60_000).contains(&i))
        {
            return Err("runtime.watch_interval_ms must be between 25 and 60000".into());
        }
        if self
            .timeout_seconds
            .is_some_and(|i| !(1..=3600).contains(&i))
        {
            return Err("runtime.timeout_seconds must be between 1 and 3600".into());
        }
        if self.wsl == Some(true) && self.services != Some(true) {
            return Err("runtime.wsl requires runtime.services = true".into());
        }
        Ok(())
    }
    /// Existing TOML defaults are used only for the same project directory.
    pub(crate) fn project_config(
        &self,
        root: &Path,
        fallback: Option<ProjectConfig>,
    ) -> ProjectConfig {
        let mut config = fallback.unwrap_or_else(|| ProjectConfig {
            root: root.to_path_buf(),
            entry: None,
            output_dir: None,
            release: None,
            rust_target: None,
            native_target: None,
            watch_interval_ms: None,
        });
        if let Some(entry) = &self.entry {
            config.entry = Some(root.join(entry));
        }
        if let Some(output) = &self.output_dir {
            config.output_dir = Some(root.join(output));
        }
        if self.release.is_some() {
            config.release = self.release;
        }
        if self.rust_target.is_some() {
            config.rust_target = self.rust_target.clone();
        }
        if self.native_target.is_some() {
            config.native_target = self.native_target.clone();
        }
        if self.watch_interval_ms.is_some() {
            config.watch_interval_ms = self.watch_interval_ms;
        }
        config
    }
}
fn parse_section<T: serde::de::DeserializeOwned + Default>(
    value: Option<Value>,
    key: &str,
) -> Result<T, String> {
    value
        .map(|value| serde_json::from_value(value).map_err(|e| format!("{key}: {e}")))
        .transpose()
        .map(|v| v.unwrap_or_default())
}
fn parse(root: &Path, source: &str) -> Result<Option<DeclarativeProject>, String> {
    // Preserve existing legacy fallback when no declarative sections are requested.
    let has_sections = source.lines().any(|line| {
        matches!(
            line.split_whitespace().next(),
            Some("$runtime" | "$cargo" | "$rust_adapters")
        )
    });
    let doc = match lson::parse_str(source) {
        Ok(doc) => doc,
        Err(e) if has_sections => return Err(format!("invalid properties.kson: {e}")),
        Err(_) => return Ok(None),
    };
    let resolved = match lson::resolve(&doc, |name| std::env::var(name).ok()) {
        Ok(value) => value,
        Err(e) if has_sections => return Err(format!("cannot resolve properties.kson: {e}")),
        Err(_) => return Ok(None),
    };
    let mut value: Value =
        serde_json::from_str(&lson::to_json(&resolved).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let Some(object) = value.as_object_mut() else {
        return if has_sections {
            Err("properties.kson must be an object".into())
        } else {
            Ok(None)
        };
    };
    if !["runtime", "cargo", "rust_adapters"]
        .iter()
        .any(|key| object.contains_key(*key))
    {
        return Ok(None);
    }
    let runtime: Runtime = parse_section(object.remove("runtime"), "$runtime")?;
    runtime.validate()?;
    let cargo: BTreeMap<String, String> = parse_section(object.remove("cargo"), "$cargo")?;
    if cargo.len() > 256 {
        return Err("$cargo supports at most 256 direct dependencies".into());
    }
    crate::transpiler::packages::cargo_fetch::validate_declared(&cargo)?;
    let adapters: BTreeMap<String, String> =
        parse_section(object.remove("rust_adapters"), "$rust_adapters")?;
    if adapters.len() > MAX_ADAPTERS {
        return Err(format!(
            "$rust_adapters supports at most {MAX_ADAPTERS} entries"
        ));
    }
    let mut rust_adapters = BTreeMap::new();
    for (label, path) in adapters {
        nonblank(&label, "Rust adapter label")?;
        nonblank(&path, &format!("rust_adapters.{label}"))?;
        let path = Path::new(&path);
        if path.is_absolute()
            || path.components().any(|part| {
                matches!(
                    part,
                    std::path::Component::ParentDir
                        | std::path::Component::Prefix(_)
                        | std::path::Component::RootDir
                )
            })
        {
            return Err(format!("rust_adapters.{label} must name a project-relative Rust source or Cargo library directory"));
        }
        rust_adapters.insert(label, root.join(path));
    }
    Ok(Some(DeclarativeProject {
        root: root.to_owned(),
        runtime,
        cargo,
        rust_adapters,
    }))
}
/// Find only the nearest properties.kson, including a manifest without new keys.
pub(crate) fn discover(start: &Path) -> Result<Option<DeclarativeProject>, String> {
    let meta = fs::metadata(start).map_err(|e| format!("{}: {e}", start.display()))?;
    let dir = if meta.is_dir() {
        start
    } else {
        start
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
    };
    let dir = dir.canonicalize().map_err(|e| e.to_string())?;
    for root in dir.ancestors() {
        let path = root.join(PROPERTIES);
        let file = match fs::File::open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        if !file.metadata().map_err(|e| e.to_string())?.is_file() {
            return Err(format!(
                "{} is not a regular properties file",
                path.display()
            ));
        }
        let mut bytes = Vec::new();
        file.take(MAX_CONFIG + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_CONFIG {
            return Err(format!(
                "{} exceeds the 8 MiB properties limit",
                path.display()
            ));
        }
        let source = String::from_utf8(bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        return parse(root, &source).map_err(|e| format!("{}: {e}", path.display()));
    }
    Ok(None)
}

pub(crate) fn prepare(
    project: &DeclarativeProject,
    offline: bool,
    trust: bool,
) -> Result<(), String> {
    if !project.rust_adapters.is_empty() && !trust {
        return Err("This project declares Rust adapters. Review the source and use mikasa prepare --trust to authorize compilation and Cargo build scripts; nothing was downloaded or built.".into());
    }
    let mut inputs = Vec::new();
    let mut seen = BTreeSet::new();
    for (label, input) in &project.rust_adapters {
        let input = input
            .canonicalize()
            .map_err(|e| format!("rust_adapters.{label}: {e}"))?;
        if !input.starts_with(&project.root) || input == project.root {
            return Err(format!("rust_adapters.{label} must resolve to dedicated project-local source, not the project root"));
        }
        let input = if input.is_dir() {
            input
                .join("Cargo.toml")
                .canonicalize()
                .map_err(|e| format!("rust_adapters.{label}: {e}"))?
        } else {
            input
        };
        if !input.starts_with(&project.root)
            || !input.is_file()
            || !(input.file_name().is_some_and(|name| name == "Cargo.toml")
                || input.extension().is_some_and(|ext| ext == "rs"))
        {
            return Err(format!("rust_adapters.{label} must be a project-local .rs file or Cargo library/Cargo.toml"));
        }
        if !seen.insert(input.clone()) {
            return Err(format!("rust_adapters.{label} duplicates another input"));
        }
        inputs.push((label, input));
    }
    let previous = std::env::current_dir().map_err(|e| e.to_string())?;
    std::env::set_current_dir(&project.root).map_err(|e| e.to_string())?;
    let result = (|| {
        if !project.cargo.is_empty() {
            crate::transpiler::packages::cargo_fetch::fetch_declared(&project.cargo, offline)?;
        }
        for (label, input) in inputs {
            let wrapper = crate::cargo_native_adapter::bind_rust(&project.root, &input, trust)
                .map_err(|e| format!("rust_adapters.{label}: {e}"))?;
            println!("Prepared Rust adapter {label}: {}", wrapper.display());
        }
        if project.cargo.is_empty() && project.rust_adapters.is_empty() {
            println!(
                "No package downloads or Rust adapters declared; runtime configuration is ready."
            );
        }
        Ok(())
    })();
    std::env::set_current_dir(previous).map_err(|e| format!("restore working directory: {e}"))?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_selected_properties_sections_and_validates_values() {
        let root = std::env::current_dir().unwrap();
        let source = r#"name = "demo"
version = "1.0.0"
$cargo
    libm = "0.2.16"
$rust_adapters
    helper = "./helper.rs"
    math = "./math-crate"
$runtime
    backend = "native"
    services = true
    entry = "main.mika"
    timeout_seconds = 10
"#;
        let config = parse(&root, source).unwrap().unwrap();
        assert_eq!(config.cargo["libm"], "0.2.16");
        assert_eq!(config.rust_adapters.len(), 2);
        assert_eq!(config.runtime.backend.as_deref(), Some("native"));
        assert_eq!(config.runtime.services, Some(true));
        assert_eq!(config.runtime.timeout_seconds, Some(10));
        for invalid in [
            "$runtime\n    services = \"true\"",
            "$runtime\n    backend = \"vm\"\n    services = true",
            "$runtime\n    timeout_seconds = 0",
            "$runtime\n    unknown = true",
            "$rust_adapters\n    helper = \"../outside.rs\"",
            "$cargo\n    libm = \"https://example.com\"",
        ] {
            assert!(parse(&root, invalid).is_err(), "{invalid}");
        }
    }
}
