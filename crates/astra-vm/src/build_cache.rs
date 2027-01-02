//! Skips a native build when nothing it read has changed: the sources, the
//! project files, the options and the toolchain are fingerprinted.
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static READ: Mutex<Option<Vec<PathBuf>>> = Mutex::new(None);

fn read_list() -> std::sync::MutexGuard<'static, Option<Vec<PathBuf>>> {
    READ.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Called by the loader for every source it opens.
pub(crate) fn note(path: &Path) {
    if let Some(list) = read_list().as_mut() {
        list.push(path.to_path_buf());
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn digest(path: &Path) -> String {
    std::fs::read(path).map_or_else(|_| "-".into(), |b| hex(&Sha256::digest(b)))
}

fn stamp(path: &Path) -> String {
    let Ok(meta) = std::fs::metadata(path) else {
        return "-".into();
    };
    format!("{}:{:?}", meta.len(), meta.modified().ok())
}

/// Anything besides the sources that changes what a build produces.
fn toolchain(options: &str) -> String {
    let mut all = format!("{options}\n");
    if let Ok(exe) = std::env::current_exe() {
        for name in ["", "mikasa-rt", "mikasa-stub"] {
            let file = match name {
                "" => exe.clone(),
                name => exe.with_file_name(format!("{name}{}", std::env::consts::EXE_SUFFIX)),
            };
            all.push_str(&format!("{}\n", stamp(&file)));
        }
    }
    let mut vars: Vec<_> = std::env::vars()
        .filter(|(k, _)| k.starts_with("MIKASA_"))
        .collect();
    vars.sort();
    for (key, value) in vars {
        all.push_str(&format!("{key}={value}\n"));
    }
    if let Some(runtime) = std::env::var_os("MIKASA_RT") {
        all.push_str(&stamp(Path::new(&runtime)));
    }
    hex(&Sha256::digest(all))
}

/// Builds into `output` with `build`, or restores the last result for the same
/// inputs from `cache`. Returns whether it was restored.
///
/// `extra` are files that matter without being loaded as sources (project
/// configuration). A program that loads anything but `.mika`/`.crs` sources is
/// always rebuilt, since those are read outside the loader.
pub fn build(
    cache: &Path,
    options: &str,
    extra: &[PathBuf],
    output: &Path,
    build: impl FnOnce() -> Result<PathBuf, String>,
) -> Result<(PathBuf, bool), String> {
    let name = hex(&Sha256::digest(options))[..16].to_owned();
    let (record, artifact) = (
        cache.join(format!("{name}.stamp")),
        cache.join(format!("{name}.bin")),
    );
    let tools = toolchain(options);
    if let Ok(text) = std::fs::read_to_string(&record) {
        let mut lines = text.lines();
        let fresh = lines.next() == Some(tools.as_str())
            && lines.next() == Some(digest(&artifact).as_str())
            && lines.all(|line| {
                line.split_once(' ')
                    .is_some_and(|(hash, path)| digest(Path::new(path)) == hash)
            });
        // An earlier executable is replaced; other files are left for the build to refuse.
        // Only a restore removes it: a build that fails keeps the previous one.
        let free = || {
            !output.exists()
                || (crate::native_cli::replaceable(output) && std::fs::remove_file(output).is_ok())
        };
        if fresh && free() && std::fs::copy(&artifact, output).is_ok() {
            return Ok((output.to_path_buf(), true));
        }
    }
    *read_list() = Some(Vec::new());
    let built = build();
    let mut read = read_list().take().unwrap_or_default();
    let built = built?;
    let plain = !read.is_empty()
        && read
            .iter()
            .all(|p| p.extension().is_some_and(|e| e == "mika" || e == "crs"));
    let _ = std::fs::remove_file(&record);
    if plain && std::fs::create_dir_all(cache).is_ok() && std::fs::copy(&built, &artifact).is_ok() {
        read.extend_from_slice(extra);
        read.sort();
        read.dedup();
        let mut text = format!("{tools}\n{}\n", digest(&artifact));
        for path in read {
            text.push_str(&format!("{} {}\n", digest(&path), path.display()));
        }
        let _ = std::fs::write(&record, text);
    }
    Ok((built, false))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_failed_rebuild_keeps_the_previous_executable() {
        let dir = std::env::temp_dir().join(format!("mikasa-cache-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (source, output) = (dir.join("a.mika"), dir.join("a.exe"));
        std::fs::write(&source, "1").unwrap();
        let build = || {
            super::note(&source);
            std::fs::write(&output, "MZold").unwrap();
            Ok(output.clone())
        };
        super::build(&dir.join("cache"), "x", &[], &output, build).unwrap();
        std::fs::write(&source, "2").unwrap();
        let failed = super::build(&dir.join("cache"), "x", &[], &output, || Err("no".into()));
        assert!(failed.is_err());
        assert_eq!(std::fs::read(&output).unwrap(), b"MZold");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
