// Shared old-API-compatible filesystem helpers for the generated fs crate and Astra VM.
// These primitives operate with normal host authority. They are not a sandbox.

use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_TEXT_BYTES: usize = 16 * 1024 * 1024;
const MAX_LIST_ENTRIES: usize = 4096;
const MAX_NAME_BYTES: usize = 1024 * 1024;
const MAX_PATH_BYTES: usize = 32 * 1024;
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

pub fn join_path(base: &str, relative: &str, style: &str) -> Result<String, String> {
    let windows = match style {
        "windows" => true,
        "posix" => false,
        "host" => cfg!(windows),
        _ => return Err("invalid_path_style".into()),
    };
    if base.is_empty()
        || relative.is_empty()
        || base.len().saturating_add(relative.len()).saturating_add(1) > MAX_PATH_BYTES
        || base.contains('\0')
        || relative.contains('\0')
    {
        return Err("invalid_path".into());
    }

    let separator = |ch| ch == '/' || (windows && ch == '\\');
    if relative.starts_with(separator) || (windows && relative.contains(':')) {
        return Err("expected_relative_path".into());
    }
    if windows && base.ends_with(':') {
        return Err("invalid_base_path".into());
    }

    let mut result = if windows {
        base.replace('/', "\\")
    } else {
        base.to_owned()
    };
    let sep = if windows { '\\' } else { '/' };
    let mut segments = 0;
    for part in relative
        .split(separator)
        .filter(|&p| !p.is_empty() && p != ".")
    {
        if part == ".." {
            return Err("parent_component_not_allowed".into());
        }
        if !result.ends_with(sep) {
            result.push(sep);
        }
        result.push_str(part);
        segments += 1;
    }
    if segments == 0 {
        return Err("expected_relative_path".into());
    }
    Ok(result)
}

pub(crate) fn text_limit(max_bytes: i64) -> Result<usize, String> {
    usize::try_from(max_bytes)
        .ok()
        .filter(|&n| n <= MAX_TEXT_BYTES)
        .ok_or_else(|| "invalid_byte_limit".into())
}

pub(crate) fn list_limit(max_entries: i64) -> Result<usize, String> {
    usize::try_from(max_entries)
        .ok()
        .filter(|&n| n <= MAX_LIST_ENTRIES)
        .ok_or_else(|| "invalid_entry_limit".into())
}

pub(crate) fn atomic_payload(text: &str) -> Result<&[u8], String> {
    if text.len() > MAX_TEXT_BYTES {
        return Err("byte_limit_exceeded".into());
    }
    Ok(text.as_bytes())
}

pub(crate) fn bounded_utf8(bytes: &[u8], max_bytes: usize) -> Result<&str, String> {
    if bytes.len() > max_bytes {
        return Err("byte_limit_exceeded".into());
    }
    std::str::from_utf8(bytes).map_err(|_| "invalid_utf8".into())
}

pub(crate) fn add_name(
    names: &mut Vec<String>,
    total: &mut usize,
    max_entries: usize,
    name: &str,
) -> Result<(), String> {
    if names.len() >= max_entries {
        return Err("entry_limit_exceeded".into());
    }
    *total = total
        .checked_add(name.len())
        .filter(|&n| n <= MAX_NAME_BYTES)
        .ok_or("name_byte_limit_exceeded")?;
    names.push(name.to_owned());
    Ok(())
}

fn io_code(error: io::Error) -> String {
    match error.kind() {
        io::ErrorKind::NotFound => "not_found",
        io::ErrorKind::PermissionDenied => "permission_denied",
        _ => "io_error",
    }
    .into()
}

fn redirected(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

pub(crate) fn safe_shape(static_path: &str) -> Result<&Path, String> {
    if static_path.is_empty() || static_path.len() > MAX_PATH_BYTES || static_path.contains('\0') {
        return Err("invalid_path".into());
    }
    Ok(Path::new(static_path))
}

pub fn read_text_bounded(path: &str, max_bytes: i64) -> Result<String, String> {
    let max = text_limit(max_bytes)?;
    let path = safe_shape(path)?;
    let entry = path.components().as_path();
    let metadata = fs::symlink_metadata(entry).map_err(io_code)?;
    if redirected(&metadata) || !metadata.is_file() {
        return Err("not_regular_file".into());
    }
    let file = File::open(path).map_err(io_code)?;
    let metadata = file.metadata().map_err(io_code)?;
    if redirected(&metadata) || !metadata.is_file() {
        return Err("not_regular_file".into());
    }
    if metadata.len() > max as u64 {
        return Err("byte_limit_exceeded".into());
    }
    let mut bytes = Vec::new();
    file.take((max as u64) + 1)
        .read_to_end(&mut bytes)
        .map_err(io_code)?;
    if bytes.len() > max {
        return Err("byte_limit_exceeded".into());
    }
    String::from_utf8(bytes).map_err(|_| "invalid_utf8".into())
}

pub fn list_sorted(path: &str, max_entries: i64) -> Result<Vec<String>, String> {
    let max = list_limit(max_entries)?;
    let path = safe_shape(path)?;
    let metadata = fs::symlink_metadata(path.components().as_path()).map_err(io_code)?;
    if redirected(&metadata) || !metadata.is_dir() {
        return Err("not_directory".into());
    }
    let mut names = Vec::new();
    let mut total = 0;
    for entry in fs::read_dir(path).map_err(io_code)? {
        let name = entry.map_err(io_code)?.file_name();
        add_name(
            &mut names,
            &mut total,
            max,
            name.to_str().ok_or("invalid_utf8_name")?,
        )?;
    }
    names.sort_unstable();
    Ok(names)
}

pub fn write_text_atomic(path: &str, text: &str) -> Result<(), String> {
    let bytes = atomic_payload(text)?;
    let path = safe_shape(path)?;
    if path.file_name().is_none() {
        return Err("invalid_path".into());
    }
    // Explicitly reject trailing separators instead of accidentally writing
    // to a path that the caller presented as a directory.
    let spelling = path.to_str().ok_or("invalid_path")?;
    if spelling.ends_with('/') || (cfg!(windows) && spelling.ends_with('\\')) {
        return Err("invalid_path".into());
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    match fs::symlink_metadata(path) {
        Ok(meta) if redirected(&meta) || !meta.is_file() => {
            return Err("not_regular_file".into());
        }
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(io_code(e)),
    }

    for _ in 0..64 {
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let scratch = parent.join(format!(".mikasa-replace-{}-{id}", std::process::id()));
        // Stage inside a new sibling directory. If the requested name
        // aliases this directory, a file-to-directory rename fails rather
        // than exposing partially written bytes under the output name.
        let builder = fs::DirBuilder::new();
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = builder;
            builder.mode(0o700);
            builder
        };
        match builder.create(&scratch) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(io_code(e)),
        }
        let staged = scratch.join("staged");
        let result = (|| {
            let mut open = OpenOptions::new();
            open.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                open.mode(0o600);
            }
            let mut file = open.open(&staged)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&staged, path)
        })();
        if result.is_err() {
            // Best effort only. Never delete, truncate or copy onto the target.
            let _ = fs::remove_file(&staged);
        }
        let _ = fs::remove_dir(&scratch);
        return result.map_err(io_code);
    }
    Err("temporary_name_exhausted".into())
}

// Open an exclusive destination to prevent same-file truncation and accidental
// replacement, including aliases through hard links or symlinks. io::copy uses
// efficient OS file transfer where available.
pub(crate) fn copy_exclusive(source: &str, target: &str) -> io::Result<u64> {
    let mut src = File::open(source)?;
    if !src.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    let mut dst = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)?;
    io::copy(&mut src, &mut dst)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_scratch(test: impl FnOnce(&Path)) {
        let root = std::env::temp_dir().join(format!(
            "mikasa-portable-fs-test-{}-{}",
            std::process::id(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&root).unwrap();
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                // All examples below have exactly one level of owned files.
                if let Ok(entries) = fs::read_dir(&self.0) {
                    for entry in entries.flatten() {
                        let p = entry.path();
                        let _ = fs::remove_file(&p);
                        let _ = fs::remove_dir(&p);
                    }
                }
                let _ = fs::remove_dir(&self.0);
            }
        }
        let scratch = Scratch(root);
        test(&scratch.0);
    }

    #[test]
    fn host_results_distinguish_missing_empty_and_invalid_bytes() {
        with_scratch(|root| {
            let empty = root.join("z.txt");
            let invalid = root.join("a.txt");
            assert_eq!(
                read_text_bounded(empty.to_str().unwrap(), 0).unwrap_err(),
                "not_found"
            );
            fs::write(&empty, b"").unwrap();
            fs::write(&invalid, [0xff]).unwrap();
            assert_eq!(read_text_bounded(empty.to_str().unwrap(), 0).unwrap(), "");
            assert_eq!(
                read_text_bounded(invalid.to_str().unwrap(), 0).unwrap_err(),
                "byte_limit_exceeded"
            );
            assert_eq!(
                read_text_bounded(invalid.to_str().unwrap(), 1).unwrap_err(),
                "invalid_utf8"
            );
            assert_eq!(
                list_sorted(root.to_str().unwrap(), 2).unwrap(),
                ["a.txt", "z.txt"]
            );
            assert_eq!(
                list_sorted(root.to_str().unwrap(), 1).unwrap_err(),
                "entry_limit_exceeded"
            );
        });
    }

    #[test]
    fn bounded_atomic_stage_preserves_previous_file_on_rejection() {
        with_scratch(|root| {
            let target = root.join("report");
            let path = target.to_str().unwrap();
            write_text_atomic(path, "original").unwrap();
            let over = "a".repeat(MAX_TEXT_BYTES + 1);
            assert_eq!(
                write_text_atomic(path, &over).unwrap_err(),
                "byte_limit_exceeded"
            );
            assert_eq!(fs::read_to_string(&target).unwrap(), "original");
            write_text_atomic(path, "updated").unwrap();
            assert_eq!(fs::read_to_string(&target).unwrap(), "updated");
            assert_eq!(list_sorted(root.to_str().unwrap(), 1).unwrap(), ["report"]);
        });
    }

    #[cfg(windows)]
    #[test]
    fn injected_windows_rename_failure_never_truncates_target() {
        use std::os::windows::fs::OpenOptionsExt;
        with_scratch(|root| {
            let target = root.join("report");
            fs::write(&target, b"original").unwrap();
            // Readers may observe metadata, but the live file handle
            // explicitly denies DELETE sharing so replace must fail.
            let held = OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(&target)
                .unwrap();
            assert!(write_text_atomic(target.to_str().unwrap(), "replacement").is_err());
            drop(held);
            assert_eq!(fs::read_to_string(&target).unwrap(), "original");
            assert_eq!(list_sorted(root.to_str().unwrap(), 1).unwrap(), ["report"]);
        });
    }

    #[test]
    fn path_dialects_are_explicit_and_lexical() {
        assert_eq!(join_path("/", "./a//b", "posix").unwrap(), "/a/b");
        assert_eq!(
            join_path("C:/", "cache/α", "windows").unwrap(),
            "C:\\cache\\α"
        );
        assert_eq!(
            join_path("\\\\server\\share", "x\\y", "windows").unwrap(),
            "\\\\server\\share\\x\\y"
        );
        assert_eq!(join_path("/a", "x\\y", "posix").unwrap(), "/a/x\\y");
        assert_eq!(
            join_path("C:\\a", "D:other", "windows").unwrap_err(),
            "expected_relative_path"
        );
        assert_eq!(
            join_path("/a", "./../b", "posix").unwrap_err(),
            "parent_component_not_allowed"
        );
        assert_eq!(
            join_path("/a", "/b", "posix").unwrap_err(),
            "expected_relative_path"
        );
    }

    #[test]
    fn bounds_and_utf8_errors_are_distinct() {
        assert_eq!(text_limit(-1).unwrap_err(), "invalid_byte_limit");
        assert_eq!(
            list_limit(MAX_LIST_ENTRIES as i64 + 1).unwrap_err(),
            "invalid_entry_limit"
        );
        assert_eq!(bounded_utf8(&[0xff], 0).unwrap_err(), "byte_limit_exceeded");
        assert_eq!(bounded_utf8(&[0xff], 1).unwrap_err(), "invalid_utf8");
        assert_eq!(bounded_utf8("α".as_bytes(), 2).unwrap(), "α");
    }
}
