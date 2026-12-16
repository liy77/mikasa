//! Local, shared configuration for the Astra and Mikasa command lines.
#![forbid(unsafe_code)]

use serde::Deserialize;
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

const FILE_NAME: &str = "mikasa.toml";

/// Defaults from one project config. Absent values remain absent so callers
/// can apply command-line overrides and then their normal defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectConfig {
    pub root: PathBuf,
    pub entry: Option<PathBuf>,
    pub output_dir: Option<PathBuf>,
    pub release: Option<bool>,
    pub rust_target: Option<String>,
    pub native_target: Option<String>,
    pub watch_interval_ms: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawConfig {
    project: RawProject,
    build: RawBuild,
    astra: RawAstra,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawProject {
    entry: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawBuild {
    output_dir: Option<String>,
    release: Option<bool>,
    target: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawAstra {
    native_target: Option<String>,
    watch_interval_ms: Option<i64>,
}

/// Find the nearest `mikasa.toml` above an existing directory or an existing
/// file's containing directory. No global configuration is consulted and no
/// ancestor files are merged. An invalid local file does not fall back to an
/// ancestor. Relative configured paths are anchored at the config directory.
pub fn discover(start: &Path) -> Result<Option<ProjectConfig>, String> {
    let info = fs::metadata(start).map_err(|e| path_error(start, e))?;
    let dir = if info.is_dir() {
        start
    } else if info.is_file() {
        // The parent of a bare relative filename is the current directory.
        start
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
    } else {
        return Err(path_error(start, "expected a directory or regular file"));
    };
    // Resolve the directory once before walking; an input like sub/../main.mika
    // must not consult sub/mikasa.toml. A symlinked source file still starts
    // from the directory containing that link.
    let dir = dir.canonicalize().map_err(|e| path_error(dir, e))?;
    for root in dir.ancestors() {
        let path = root.join(FILE_NAME);
        let info = match fs::symlink_metadata(&path) {
            Ok(info) => info,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(path_error(&path, e)),
        };
        let info = if info.file_type().is_symlink() {
            // A dangling nearest config is a configuration error, not permission
            // to silently use a different project.
            fs::metadata(&path).map_err(|e| path_error(&path, e))?
        } else {
            info
        };
        if !info.is_file() {
            return Err(path_error(&path, "expected a regular config file"));
        }
        let source = fs::read_to_string(&path).map_err(|e| path_error(&path, e))?;
        return parse(root, &source)
            .map(Some)
            .map_err(|e| path_error(&path, e));
    }
    Ok(None)
}

fn path_error(path: &Path, e: impl std::fmt::Display) -> String {
    format!("{}: {e}", path.display())
}

fn nonblank(value: &str, field: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        Err(format!("{field} must not be empty"))
    } else if value.contains('\0') {
        Err(format!("{field} must not contain a NUL character"))
    } else {
        Ok(())
    }
}

fn joined(root: &Path, value: Option<String>, field: &str) -> Result<Option<PathBuf>, String> {
    value
        .map(|value| {
            nonblank(&value, field)?;
            let path = root.join(value);
            if !path.is_absolute() {
                return Err(format!("{field} must resolve to an absolute path"));
            }
            Ok(path)
        })
        .transpose()
}

fn parse(root: &Path, source: &str) -> Result<ProjectConfig, String> {
    let raw: RawConfig = toml::from_str(source).map_err(|e| e.to_string())?;
    let entry = joined(root, raw.project.entry, "project.entry")?;
    let output_dir = joined(root, raw.build.output_dir, "build.output_dir")?;
    if let Some(target) = &raw.build.target {
        // The Rust backend also accepts custom Cargo target names and paths.
        nonblank(target, "build.target")?;
    }
    if let Some(target) = &raw.astra.native_target {
        if !crate::native_cli::TARGETS.contains(&target.as_str()) {
            return Err(format!(
                "astra.native_target must be one of {} (got {target:?})",
                crate::native_cli::TARGETS.join(", ")
            ));
        }
    }
    let watch_interval_ms = raw
        .astra
        .watch_interval_ms
        .map(|value| {
            u64::try_from(value)
                .ok()
                .filter(|value| (25..=60_000).contains(value))
                .ok_or_else(|| {
                    format!("astra.watch_interval_ms must be between 25 and 60000 (got {value})")
                })
        })
        .transpose()?;
    Ok(ProjectConfig {
        root: root.to_owned(),
        entry,
        output_dir,
        release: raw.build.release,
        rust_target: raw.build.target,
        native_target: raw.astra.native_target,
        watch_interval_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Temp(PathBuf);

    impl Temp {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            loop {
                let path = std::env::temp_dir().join(format!(
                    "astra-project-config-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                match fs::create_dir(&path) {
                    Ok(()) => return Self(path.canonicalize().unwrap()),
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                    Err(e) => panic!("{}: {e}", path.display()),
                }
            }
        }

        fn write(&self, path: &str, source: &str) -> PathBuf {
            let path = self.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, source).unwrap();
            path
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn finds_nearest_config_for_file_and_directory_without_merging() {
        let temp = Temp::new();
        temp.write("mikasa.toml", "[build]\nrelease = true\n");
        temp.write(
            "nested/mikasa.toml",
            "[project]\nentry = 'src/main.mika'\n[build]\nrelease = false\n",
        );
        let file = temp.write("nested/deep/current.mika", "");
        let local = discover(&file).unwrap().unwrap();
        assert_eq!(local.root, temp.0.join("nested"));
        assert_eq!(local.entry, Some(local.root.join("src/main.mika")));
        assert_eq!(local.release, Some(false));
        assert_eq!(discover(file.parent().unwrap()).unwrap(), Some(local));

        // A nearest config with no fields masks rather than inherits the
        // ancestor's release, and a sibling is outside the search path.
        temp.write("nested/deep/mikasa.toml", "");
        temp.write("foreign/mikasa.toml", "unknown = true");
        let empty = discover(&file).unwrap().unwrap();
        assert_eq!(empty.root, temp.0.join("nested/deep"));
        assert_eq!(empty.entry, None);
        assert_eq!(empty.release, None);
        assert_eq!(discover(&temp.0).unwrap().unwrap().release, Some(true));
    }

    #[test]
    fn resolves_paths_even_when_targets_do_not_exist() {
        let temp = Temp::new();
        let output = temp.0.join("absolute output");
        let output_toml = output.to_str().unwrap().replace('\\', "\\\\");
        temp.write(
            FILE_NAME,
            &format!(
                "[project]\nentry = 'not created/main.mika'\n\
                 [build]\noutput_dir = \"{output_toml}\"\nrelease = false\ntarget = 'custom/target.json'\n\
                 [astra]\nnative_target = 'windows-x86_64'\nwatch_interval_ms = 60000\n"
            ),
        );
        let config = discover(&temp.0).unwrap().unwrap();
        assert_eq!(config.root, temp.0);
        assert_eq!(
            config.entry,
            Some(config.root.join("not created/main.mika"))
        );
        assert_eq!(config.output_dir, Some(output));
        assert_eq!(config.release, Some(false));
        assert_eq!(config.rust_target.as_deref(), Some("custom/target.json"));
        assert_eq!(config.native_target.as_deref(), Some("windows-x86_64"));
        assert_eq!(config.watch_interval_ms, Some(60_000));
    }

    #[test]
    fn validates_sections_unknown_keys_types_and_value_bounds() {
        let temp = Temp::new();
        for (source, hint) in [
            ("unexpected = 'foo'", "unknown field"),
            ("[project]\nentyr = 'foo'", "unknown field"),
            ("[build]\noutput = 'dist'", "unknown field"),
            ("[astra]\ntarget = 'linux-x86_64'", "unknown field"),
            ("[project]\nentry = '  '", "project.entry"),
            ("[project]\nentry = \"nul\\u0000path\"", "project.entry"),
            ("[build]\noutput_dir = ''", "build.output_dir"),
            ("[build]\ntarget = ' '", "build.target"),
            ("[build]\nrelease = 'false'", "invalid type"),
            ("[astra]\nnative_target = 'windows'", "astra.native_target"),
            ("[astra]\nwatch_interval_ms = -1", "25 and 60000"),
            ("[astra]\nwatch_interval_ms = 24", "25 and 60000"),
            ("[astra]\nwatch_interval_ms = 60001", "25 and 60000"),
            ("[astra]\nwatch_interval_ms = 25.0", "invalid type"),
            ("[build\ntarget = 'linux'", "TOML parse error"),
        ] {
            let path = temp.write(FILE_NAME, source);
            let message = discover(&temp.0).unwrap_err();
            assert!(
                message.contains(&path.display().to_string()) && message.contains(hint),
                "{source:?}: expected {hint:?} with {path:?}, got {message:?}"
            );
        }
        temp.write(FILE_NAME, "[astra]\nwatch_interval_ms = 25");
        assert_eq!(
            discover(&temp.0).unwrap().unwrap().watch_interval_ms,
            Some(25)
        );
    }

    #[test]
    fn does_not_fall_back_when_nearest_config_is_broken() {
        let temp = Temp::new();
        temp.write(FILE_NAME, "[build]\nrelease = true\n");
        let child = temp.write("child/current.mika", "");
        let bad = temp.write("child/mikasa.toml", "[invalid]");
        let err = discover(&child).unwrap_err();
        assert!(err.contains(&bad.display().to_string()), "{err}");
        fs::remove_file(&bad).unwrap();
        fs::create_dir(&bad).unwrap();
        let err = discover(&child).unwrap_err();
        assert!(err.contains("regular config file"), "{err}");
    }

    #[test]
    fn parent_components_do_not_visit_an_unrelated_child_config() {
        let temp = Temp::new();
        temp.write(FILE_NAME, "[build]\nrelease = true\n");
        temp.write("project/mikasa.toml", "malformed");
        let source = temp.write("current.mika", "");
        let path = temp.0.join("project").join("..").join("current.mika");
        assert_eq!(discover(&path).unwrap(), discover(&source).unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn considers_a_symlinked_source_location_and_reports_dangling_local_config() {
        let temp = Temp::new();
        let source = temp.write("foreign/main.mika", "");
        temp.write("foreign/mikasa.toml", "wrong = 1");
        temp.write(FILE_NAME, "");
        let link = temp.0.join("alias.mika");
        std::os::unix::fs::symlink(source, &link).unwrap();
        assert_eq!(discover(&link).unwrap().unwrap().root, temp.0);

        let local = temp.write("child/main.mika", "");
        let broken = temp.0.join("child/mikasa.toml");
        std::os::unix::fs::symlink("missing.toml", &broken).unwrap();
        let err = discover(&local).unwrap_err();
        assert!(err.contains(&broken.display().to_string()), "{err}");
    }
}
