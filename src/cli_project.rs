//! Path defaults and read-only diagnostics for the Mikasa command line.
#![forbid(unsafe_code)]

use crate::transpiler::diagnostics::pretty::field;
use astra_vm::project_config::{discover, ProjectConfig};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::{env, fs};

const FILE: &str = "mikasa.toml";
const TEMPLATE: &str = r#"# Optional legacy defaults for Mikasa and Astra.
# In Mikasa CLI, properties.kson $runtime overrides same-root TOML.
# CLI arguments always win.
# Uncomment and edit a setting to change it.
[project]
# entry = "main.mika"

[build]
# output_dir = "dist"
# release = false
# target = "x86_64-unknown-linux-gnu"

[astra]
# native_target = "linux-x86_64" # or "windows-x86_64"
# watch_interval_ms = 250
"#;

pub(crate) struct Project {
    pub(crate) cwd: PathBuf,
    pub(crate) config: Option<ProjectConfig>,
    pub(crate) declarative: Option<crate::cli_project_kson::DeclarativeProject>,
}

impl Project {
    pub(crate) fn locate(input: Option<&Path>) -> Result<Self, String> {
        let cwd = env::current_dir().map_err(|e| format!("cannot find working directory: {e}"))?;
        let start = input.unwrap_or(&cwd);
        let declarative = crate::cli_project_kson::discover(start)?;
        let config = if let Some(declarative) = &declarative {
            // Same-root TOML remains a fallback, never an ancestor config.
            let fallback = if std::fs::symlink_metadata(declarative.root.join(FILE)).is_ok() {
                discover(&declarative.root)?
            } else {
                None
            };
            Some(
                declarative
                    .runtime
                    .project_config(&declarative.root, fallback),
            )
        } else {
            discover(start)?
        };
        Ok(Self {
            cwd,
            config,
            declarative,
        })
    }

    /// Use explicit paths relative to the user's working directory even when a
    /// later Cargo command needs to enter the project's root.
    pub(crate) fn invocation_path(&self, path: &Path) -> PathBuf {
        if self.config.is_some() {
            self.cwd.join(path)
        } else {
            path.to_owned()
        }
    }

    pub(crate) fn root(&self) -> Option<&Path> {
        self.config.as_ref().map(|config| config.root.as_path())
    }

    pub(crate) fn input(&self, explicit: Option<&Path>, default: &str) -> PathBuf {
        explicit
            .map(|path| self.invocation_path(path))
            .or_else(|| self.config.as_ref().and_then(|config| config.entry.clone()))
            .unwrap_or_else(|| match self.root() {
                Some(root) if default == "." => root.to_owned(),
                Some(root) => root.join(default),
                None => PathBuf::from(default),
            })
    }

    pub(crate) fn output(&self, explicit: Option<&Path>) -> PathBuf {
        explicit
            .map(|path| self.invocation_path(path))
            .or_else(|| {
                self.config
                    .as_ref()
                    .and_then(|config| config.output_dir.clone())
            })
            .unwrap_or_else(|| match self.root() {
                Some(root) => root.join("dist"),
                None => PathBuf::from("./dist"),
            })
    }

    pub(crate) fn runtime(&self) -> Option<&crate::cli_project_kson::Runtime> {
        self.declarative.as_ref().map(|config| &config.runtime)
    }

    pub(crate) fn rust_target(&self) -> Option<&str> {
        self.config.as_ref()?.rust_target.as_deref()
    }

    /// The existing Cargo transpiler reads properties and resolves relative
    /// dependencies in the process's working directory.
    pub(crate) fn enter_root(&self) -> Result<(), String> {
        if let Some(root) = self.root() {
            env::set_current_dir(root)
                .map_err(|e| format!("cannot enter project {}: {e}", root.display()))?;
        }
        Ok(())
    }
}

pub(crate) fn show(project: &Project) {
    if let Some(config) = &project.config {
        let path = if project.declarative.is_some() {
            config.root.join("properties.kson")
        } else {
            config.root.join(FILE)
        };
        field("Config", path.display());
        field("Project root", config.root.display());
    } else {
        field(
            "Config",
            format_args!("not found (use `mikasa config init` to create {FILE})"),
        );
        field("Working directory", project.cwd.display());
    }
    let config = project.config.as_ref();
    field("Entry", project.input(None, "main.mika").display());
    field("Output directory", project.output(None).display());
    field(
        "Release",
        config.and_then(|config| config.release).unwrap_or(false),
    );
    field("Rust target", project.rust_target().unwrap_or("host"));
    field(
        "Astra native target",
        config
            .and_then(|config| config.native_target.as_deref())
            .unwrap_or("host"),
    );
    if let Some(declarative) = &project.declarative {
        field(
            "Backend",
            declarative.runtime.backend.as_deref().unwrap_or("auto"),
        );
        field(
            "Native services",
            declarative.runtime.services.unwrap_or(false),
        );
        field("WSL", declarative.runtime.wsl.unwrap_or(false));
        field(
            "Service timeout (s)",
            declarative.runtime.timeout_seconds.unwrap_or(120),
        );
        field("Cargo packages", declarative.cargo.len());
        field("Rust adapters", declarative.rust_adapters.len());
    }
    match config.and_then(|config| config.watch_interval_ms) {
        Some(interval) => field("Astra watch interval", format_args!("{interval} ms")),
        None => field("Astra watch interval", "default"),
    }
}

pub(crate) fn init(project: &Project) -> Result<(), String> {
    // An existing nearest config is never written, including configs found
    // from a subdirectory. For an initialized Mikasa project, use its root.
    let root = project.root().unwrap_or_else(|| {
        project
            .cwd
            .ancestors()
            .find(|dir| dir.join("properties.kson").is_file())
            .unwrap_or(&project.cwd)
    });
    let path = root.join(FILE);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| format!("cannot create {}: {e}", path.display()))?;
    if let Err(e) = file
        .write_all(TEMPLATE.as_bytes())
        .and_then(|_| file.flush())
    {
        drop(file);
        let _ = fs::remove_file(&path);
        return Err(format!("cannot write {}: {e}", path.display()));
    }
    astra_vm::terminal::success(format_args!("Created {}", path.display()));
    Ok(())
}
