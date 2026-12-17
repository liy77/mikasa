// Shared by the Astra VM and the Rust emitted for the Mikasa mika module.
// This is a literal filesystem lookup. Never invoke a shell or inspect a
// shell's aliases/functions: the caller needs only env and fs capabilities.

#[forbid(unsafe_code)]
pub(crate) fn lookup_path_program(name: &str) -> String {
    use std::{env, path::Path};

    fn is_file_candidate(path: &Path) -> bool {
        let Ok(metadata) = path.metadata() else {
            return false;
        };
        if !metadata.is_file() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            metadata.permissions().mode() & 0o111 != 0
        }
        #[cfg(not(unix))]
        {
            true
        }
    }

    if name.is_empty() {
        return String::new();
    }

    #[cfg(windows)]
    let path_ext = env::var_os("PATHEXT")
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| ".COM;.EXE;.BAT;.CMD".to_owned());
    let find = |candidate: &Path| {
        #[cfg(windows)]
        {
            windows_candidate(candidate, &path_ext, is_file_candidate)
        }
        #[cfg(not(windows))]
        {
            is_file_candidate(candidate).then(|| candidate.to_path_buf())
        }
    };

    let path = Path::new(name);
    let found = if path.file_name() == Some(path.as_os_str()) {
        env::var_os("PATH")
            .and_then(|search| env::split_paths(&search).find_map(|dir| find(&dir.join(path))))
    } else {
        // A path with a directory component is consulted as given, never
        // joined with PATH entries or subject to wildcard/word expansion.
        find(path)
    };
    found
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(any(windows, test))]
#[forbid(unsafe_code)]
fn windows_candidate(
    path: &std::path::Path,
    path_ext: &str,
    mut is_file: impl FnMut(&std::path::Path) -> bool,
) -> Option<std::path::PathBuf> {
    if path.file_name().is_none()
        || path
            .as_os_str()
            .as_encoded_bytes()
            .last()
            .is_some_and(|byte| matches!(*byte, b'/' | b'\\'))
    {
        return None;
    }
    // An explicit extension is literal, even if it's not registered in
    // PATHEXT. No fallback to lookalike files with another extension.
    if path.extension().is_some() {
        return is_file(path).then(|| path.to_path_buf());
    }
    path_ext
        .split(';')
        .filter_map(|ext| ext.trim().strip_prefix('.'))
        .filter(|ext| !ext.is_empty() && ext.bytes().all(|b| b.is_ascii_alphanumeric()))
        .map(|ext| path.with_extension(ext))
        .find(|candidate| is_file(candidate))
}

#[cfg(test)]
mod tests {
    use super::windows_candidate;
    use std::path::Path;

    #[test]
    fn windows_extensions_are_ordered_and_invalid_entries_are_ignored() {
        let mut tried = Vec::new();
        let found = windows_candidate(
            Path::new("tool with spaces"),
            ";bad;.X/Y;.; .ALT ;.EXE;.CMD",
            |path| {
                tried.push(path.to_owned());
                path.extension().is_some_and(|ext| ext == "EXE")
            },
        );
        assert_eq!(
            tried,
            [
                Path::new("tool with spaces.ALT"),
                Path::new("tool with spaces.EXE")
            ]
        );
        assert_eq!(found.as_deref(), Some(Path::new("tool with spaces.EXE")));
    }

    #[test]
    fn explicit_windows_extension_is_not_rewritten_or_skipped() {
        let path = Path::new("tool with spaces.EXE");
        let mut tried = Vec::new();
        let found = windows_candidate(path, ".ALT;.CMD", |candidate| {
            tried.push(candidate.to_owned());
            true
        });
        assert_eq!(tried, [path]);
        assert_eq!(found.as_deref(), Some(path));
        assert!(windows_candidate(path, ".EXE;.CMD", |candidate| candidate != path).is_none());
    }

    #[test]
    fn a_windows_directory_spelling_is_never_rewritten_to_an_executable() {
        for path in ["", "dir/", "dir\\", ".", ".."] {
            assert!(
                windows_candidate(Path::new(path), ".EXE", |_| panic!("probed {path}")).is_none()
            );
        }
    }
}
