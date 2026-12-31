//! Project-local Rust sources may be prepared explicitly as verified C-ABI
//! adapters. Resolution is read-only: it never executes Cargo or rustc.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub input: PathBuf,
    pub paths: Vec<PathBuf>,
    pub sha256: String,
}

pub fn alias(input: &Path) -> Result<String, String> {
    let p = input
        .canonicalize()
        .map_err(|e| format!("Rust input: {e}"))?;
    let name = p.to_str().ok_or("Rust input path must be UTF-8")?;
    let digest = format!("{:x}", Sha256::digest(name.as_bytes()));
    Ok(format!("rs-{}", &digest[..61]))
}

/// Bounded fingerprint of the exact prepared source tree(s), not the generated
/// target cache. Refuse symlinked inputs rather than traversing foreign trees.
pub fn fingerprint(paths: &[PathBuf]) -> Result<String, String> {
    fn visit(
        p: &Path,
        hash: &mut Sha256,
        count: &mut usize,
        size: &mut u64,
        depth: usize,
    ) -> Result<(), String> {
        *count += 1;
        if *count > 4096 || depth > 64 {
            return Err(
                "Rust input fingerprint exceeds 4096 entries or 64 directory levels".into(),
            );
        }
        if p.canonicalize().map_err(|e| format!("Rust input: {e}"))? != p {
            return Err(format!(
                "Rust input alias/reparse path unsupported: {}",
                p.display()
            ));
        }
        let m = fs::symlink_metadata(p).map_err(|e| format!("Rust input {}: {e}", p.display()))?;
        if m.file_type().is_symlink() {
            return Err(format!(
                "Rust input symlink is unsupported: {}",
                p.display()
            ));
        }
        if m.is_dir() {
            let mut children = fs::read_dir(p)
                .map_err(|e| e.to_string())?
                .take(4097)
                .map(|x| x.map(|x| x.path()))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            if children.len() > 4096 {
                return Err("Rust input directory exceeds 4096 entries".into());
            }
            children.sort();
            for child in children {
                if matches!(
                    child.file_name().and_then(|n| n.to_str()),
                    Some(".git" | "target" | ".mikasa")
                ) && child.is_dir()
                {
                    continue;
                }
                visit(&child, hash, count, size, depth + 1)?;
            }
            return Ok(());
        }
        if !m.is_file() {
            return Err("Rust input is not a regular file".into());
        }
        let remaining = 64 * 1024 * 1024 - *size;
        if m.len() > remaining {
            return Err("Rust input fingerprint exceeds 64 MiB".into());
        }
        let name = p.to_str().ok_or("Rust input path must be UTF-8")?;
        let mut data = Vec::new();
        fs::File::open(p)
            .map_err(|e| e.to_string())?
            .take(remaining + 1)
            .read_to_end(&mut data)
            .map_err(|e| e.to_string())?;
        if data.len() as u64 > remaining {
            return Err("Rust input fingerprint exceeds 64 MiB".into());
        }
        *size += data.len() as u64;
        hash.update((name.len() as u64).to_le_bytes());
        hash.update(name.as_bytes());
        hash.update((data.len() as u64).to_le_bytes());
        hash.update(data);
        Ok(())
    }
    let mut sorted = paths.to_vec();
    sorted.sort();
    sorted.dedup();
    let mut hash = Sha256::new();
    let (mut count, mut size) = (0, 0);
    for p in sorted {
        visit(&p, &mut hash, &mut count, &mut size, 0)?;
    }
    Ok(format!("{:x}", hash.finalize()))
}

/// Render a canonical path for people. `canonicalize` returns verbatim
/// `\\?\` paths on Windows; ordinary drive and UNC paths read better without
/// that prefix. Paths that need the verbatim form keep it.
fn display_path(path: &str) -> String {
    let Some(rest) = path.strip_prefix(r"\\?\") else {
        return path.to_owned();
    };
    let plain = if let Some(unc) = rest.strip_prefix(r"UNC\") {
        format!(r"\\{unc}")
    } else if matches!(rest.as_bytes(), [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic()) {
        rest.to_owned()
    } else {
        return path.to_owned();
    };
    let needs_verbatim = plain.len() >= 260
        || rest
            .split('\\')
            .any(|part| part.ends_with('.') || part.ends_with(' '));
    if needs_verbatim {
        path.to_owned()
    } else {
        plain
    }
}

/// Quote a path as one shell argument without Debug-escaping backslashes.
fn shell_path(path: &str, windows: bool) -> String {
    if windows {
        // Windows file names cannot contain double quotes.
        format!("\"{path}\"")
    } else if path.contains(['"', '\\', '$', '`']) {
        format!("'{}'", path.replace('\'', r"'\''"))
    } else {
        format!("\"{path}\"")
    }
}

fn bind_diagnostic(reason: &str, input: &Path, windows: bool) -> String {
    let shown = input.display().to_string();
    let shown = if windows { display_path(&shown) } else { shown };
    format!(
        "Rust native adapter {reason}: {shown}; run `mikasa rust bind {} --trust` from the project root",
        shell_path(&shown, windows)
    )
}

/// An adapter the loader looked for and could not use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Missing {
    /// A `.rs` file or `Cargo.toml` inside `project`.
    Rust { project: PathBuf, input: PathBuf },
    /// The `@cargo/ALIAS` adapter of `project`.
    Cargo { project: PathBuf, alias: String },
}

thread_local! {
    static WATCH: std::cell::RefCell<Option<(Option<Missing>, bool)>> =
        const { std::cell::RefCell::new(None) };
}

/// Records what the loader finds while `work` runs.
pub(crate) fn watch(work: impl FnOnce()) -> (Option<Missing>, bool) {
    WATCH.with(|w| *w.borrow_mut() = Some((None, false)));
    work();
    WATCH.with(|w| w.borrow_mut().take()).unwrap_or_default()
}

pub(crate) fn note(missing: impl FnOnce() -> Option<Missing>) {
    WATCH.with(|w| {
        if let Some((first, used)) = w.borrow_mut().as_mut() {
            *used = true;
            if first.is_none() {
                *first = missing();
            }
        }
    });
}

pub(crate) fn lookup(
    project: &Path,
    input: &Path,
    os: &str,
    arch: &str,
) -> Result<PathBuf, String> {
    let input = input
        .canonicalize()
        .map_err(|e| format!("Rust input: {e}"))?;
    let diag = |reason: &str| bind_diagnostic(reason, &input, cfg!(windows));
    if !input.starts_with(project) {
        return Err("native Rust imports require project-local source".into());
    }
    let alias = alias(&input)?;
    let dir = project.join(".mikasa").join("cargo").join(alias);
    let receipt = dir.join(format!("rust-input-{os}-{arch}.json"));
    let wrapper = dir.join(format!("adapter-{os}-{arch}.mika"));
    for p in [&receipt, &wrapper] {
        if !p
            .canonicalize()
            .is_ok_and(|p| p.starts_with(project) && p.is_file())
        {
            return Err(diag("not prepared for this target"));
        }
    }
    let mut bytes = Vec::new();
    fs::File::open(&receipt)
        .map_err(|_| diag("not prepared"))?
        .take(65537)
        .read_to_end(&mut bytes)
        .map_err(|_| diag("receipt unreadable"))?;
    if bytes.len() > 65536 {
        return Err(diag("receipt too large"));
    }
    let receipt: Receipt = serde_json::from_slice(&bytes).map_err(|_| diag("invalid receipt"))?;
    if receipt.input != input
        || receipt.paths.is_empty()
        || receipt.paths.len() > 128
        || !receipt
            .paths
            .iter()
            .all(|p| p.is_absolute() && p.starts_with(project))
    {
        return Err(diag("invalid receipt paths"));
    }
    if fingerprint(&receipt.paths).map_err(|_| diag("input changed or unavailable"))?
        != receipt.sha256
    {
        return Err(diag("stale (Rust source or lock changed)"));
    }
    Ok(wrapper)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_bind_hint_is_copyable() {
        let hint = bind_diagnostic(
            "not prepared",
            Path::new(r"\\?\C:\my project\helper.rs"),
            true,
        );
        assert_eq!(
            hint,
            r#"Rust native adapter not prepared: C:\my project\helper.rs; run `mikasa rust bind "C:\my project\helper.rs" --trust` from the project root"#
        );
    }

    #[test]
    fn verbatim_prefix_is_kept_only_when_needed() {
        assert_eq!(
            display_path(r"\\?\UNC\host\share\a.rs"),
            r"\\host\share\a.rs"
        );
        assert_eq!(display_path(r"C:\a.rs"), r"C:\a.rs");
        for kept in [
            r"\\?\Volume{0}\a.rs".to_owned(),
            r"\\?\C:\dir.\a.rs".to_owned(),
            format!(r"\\?\C:\{}\a.rs", "d".repeat(300)),
        ] {
            assert_eq!(display_path(&kept), kept);
        }
    }

    #[test]
    fn unix_bind_hint_quotes_shell_metacharacters() {
        assert_eq!(shell_path("/tmp/a b.rs", false), "\"/tmp/a b.rs\"");
        assert_eq!(shell_path("/tmp/$x'y.rs", false), r"'/tmp/$x'\''y.rs'");
    }
}
