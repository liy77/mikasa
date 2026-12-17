//! Reproducible inputs for the direct native compiler, not a package resolver.
#![forbid(unsafe_code)]

use crate::native::Target;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const VERSION: u32 = 1;
const MAX_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    path: String,
    sha256: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Manifest {
    version: u32,
    target: String,
    // Root entry first, followed by sources in actual loader order. This
    // preserves import precedence even if duplicate aliases resolve differently.
    inputs: Vec<Input>,
}

fn target_name(target: Target) -> &'static str {
    match target {
        Target::LinuxX64 => "linux-x86_64",
        Target::WindowsX64 => "windows-x86_64",
    }
}

pub(crate) fn default_path(root: &Path, target: Target) -> PathBuf {
    root.join(format!("astra.{}.lock", target_name(target)))
}

fn path_error(path: &Path, error: impl std::fmt::Display) -> String {
    format!("native source lock {}: {error}", path.display())
}

fn valid_relative_path(path: &str) -> bool {
    !path.contains(['\\', '\0']) && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

impl Manifest {
    pub(crate) fn read(path: &Path, target: Target) -> Result<Self, String> {
        let info = fs::symlink_metadata(path).map_err(|e| path_error(path, e))?;
        if !info.is_file() {
            return Err(path_error(
                path,
                "expected a regular lockfile, not a link or directory",
            ));
        }
        let mut data = Vec::new();
        fs::File::open(path)
            .and_then(|file| file.take((MAX_BYTES + 1) as u64).read_to_end(&mut data))
            .map_err(|e| path_error(path, e))?;
        if data.len() > MAX_BYTES {
            return Err(path_error(path, "lockfile exceeds 2 MiB"));
        }
        let manifest: Self = serde_json::from_slice(&data).map_err(|e| path_error(path, e))?;
        if manifest.version != VERSION {
            return Err(path_error(
                path,
                format!("unsupported format version {}", manifest.version),
            ));
        }
        if manifest.target != target_name(target) {
            return Err(path_error(
                path,
                format!(
                    "target mismatch: lock is for {}, requested {}",
                    manifest.target,
                    target_name(target)
                ),
            ));
        }
        if manifest.inputs.is_empty()
            || manifest.inputs.iter().any(|input| {
                !valid_relative_path(&input.path)
                    || input.sha256.len() != 64
                    || !input
                        .sha256
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            })
        {
            return Err(path_error(
                path,
                "expected project-relative inputs and lowercase SHA-256 hashes",
            ));
        }
        Ok(manifest)
    }

    pub(crate) fn write(&self, path: &Path, target: Target, update: bool) -> Result<(), String> {
        let mut data = serde_json::to_vec_pretty(self).map_err(|e| path_error(path, e))?;
        data.push(b'\n');
        if data.len() > MAX_BYTES {
            return Err(path_error(path, "lockfile exceeds 2 MiB"));
        }
        if !update {
            let file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
                .map_err(|e| {
                    if e.kind() == std::io::ErrorKind::AlreadyExists {
                        path_error(
                            path,
                            "already exists; use 'astra lock --update' to refresh it",
                        )
                    } else {
                        path_error(path, e)
                    }
                })?;
            return write_new(file, path, &data);
        }

        let old = Self::read(path, target)?;
        if old.inputs == self.inputs {
            return Ok(());
        }

        // Write the entire replacement beside its destination before publishing
        // it. A failed update does not truncate the old manifest.
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let (temp, file) = loop {
            let temp = path.with_file_name(format!(
                ".astra-lock-{}-{}.tmp",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match OpenOptions::new().write(true).create_new(true).open(&temp) {
                Ok(file) => break (temp, file),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(path_error(path, e)),
            }
        };
        write_new(file, &temp, &data)?;
        let replace = (|| {
            if Self::read(path, target)?.inputs != old.inputs {
                return Err(path_error(
                    path,
                    "lockfile changed while it was being updated",
                ));
            }
            fs::rename(&temp, path).map_err(|e| path_error(path, e))
        })();
        if replace.is_err() {
            let _ = fs::remove_file(temp);
        }
        replace
    }
}

fn write_new(mut file: fs::File, path: &Path, data: &[u8]) -> Result<(), String> {
    if let Err(e) = file.write_all(data).and_then(|_| file.flush()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(path_error(path, e));
    }
    Ok(())
}

pub(crate) struct SourceTrace {
    root: PathBuf,
    inputs: Vec<Input>,
    expected: Option<Manifest>,
}

impl SourceTrace {
    pub(crate) fn new(root: &Path, expected: Option<Manifest>) -> Result<Self, String> {
        let root = root.canonicalize().map_err(|e| path_error(root, e))?;
        if !root.is_dir() {
            return Err(path_error(&root, "expected a project directory"));
        }
        Ok(Self {
            root,
            inputs: Vec::new(),
            expected,
        })
    }

    pub(crate) fn read_file(&mut self, path: &Path) -> Result<Vec<u8>, String> {
        let canonical = path.canonicalize().map_err(|e| path_error(path, e))?;
        let relative = canonical.strip_prefix(&self.root).map_err(|_| {
            path_error(
                path,
                format!("source is outside project root {}", self.root.display()),
            )
        })?;
        let relative = relative
            .components()
            .map(|component| match component {
                Component::Normal(part) => part.to_str(),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
            .map(|parts| parts.join("/"))
            .filter(|relative| valid_relative_path(relative))
            .ok_or_else(|| path_error(path, "source path is not portable UTF-8"))?;

        let expected = if let Some(manifest) = &self.expected {
            let index = self.inputs.len();
            let Some(expected) = manifest.inputs.get(index) else {
                return Err(format!(
                    "source lock mismatch: unexpected input {relative:?}"
                ));
            };
            if expected.path != relative {
                return Err(format!(
                    "source lock mismatch: expected {:?}, resolved {relative:?}",
                    expected.path
                ));
            }
            Some(&expected.sha256)
        } else {
            None
        };

        if !canonical.is_file() {
            return Err(path_error(path, "expected a regular source file"));
        }
        let bytes = fs::read(&canonical).map_err(|e| path_error(path, e))?;
        let sha256 = format!("{:x}", Sha256::digest(&bytes));
        if expected.is_some_and(|hash| *hash != sha256) {
            return Err(format!(
                "source lock mismatch: contents changed in {relative:?}"
            ));
        }
        self.inputs.push(Input {
            path: relative,
            sha256,
        });
        Ok(bytes)
    }

    pub(crate) fn finish(self, target: Target) -> Result<Manifest, String> {
        if let Some(expected) = self.expected {
            if let Some(missing) = expected.inputs.get(self.inputs.len()) {
                return Err(format!(
                    "source lock mismatch: no longer resolves {:?}",
                    missing.path
                ));
            }
        }
        Ok(Manifest {
            version: VERSION,
            target: target_name(target).into(),
            inputs: self.inputs,
        })
    }
}
