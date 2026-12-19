//! Per-interpreter in-memory filesystem and deterministic clock for tests.
//! This is a service substitution, not a sandbox for arbitrary programs.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;

const NS_PER_MS: i128 = 1_000_000;

#[derive(Clone, Debug)]
enum Entry {
    Dir,
    File(Vec<u8>),
}

/// A complete test service state. Cloning it makes a separate copy of all
/// fixtures and the current clock. No operation reads or writes host files.
#[derive(Clone, Debug)]
pub struct TestServices {
    files: BTreeMap<String, Entry>,
    epoch_ms: i64,
    elapsed_ns: i128,
    randomness: u64,
}

impl TestServices {
    /// Start with an empty filesystem rooted at `/`, zero monotonic time,
    /// and the supplied (possibly pre-epoch) wall-clock time in milliseconds.
    pub fn new(epoch_ms: i64) -> Self {
        Self {
            files: BTreeMap::from([("/".into(), Entry::Dir)]),
            epoch_ms,
            elapsed_ns: 0,
            randomness: (epoch_ms as u64 ^ 0x4d49_4b41_5341_875f).max(1),
        }
    }

    /// Install a virtual fixture. Missing parent directories are created in
    /// the virtual tree. The supplied bytes are never interpreted as a path.
    pub fn seed_file(&mut self, path: &str, bytes: impl AsRef<[u8]>) -> Result<(), String> {
        let path = normalize(path)?;
        if path == "/" {
            return Err("cannot write the virtual root".into());
        }
        self.mkdir(parent(&path))?;
        self.write(&path, bytes.as_ref(), false)
    }

    /// Borrow the file's exact bytes for Rust-side assertions.
    pub fn file_bytes(&self, path: &str) -> Result<&[u8], String> {
        match self.files.get(&normalize(path)?) {
            Some(Entry::File(bytes)) => Ok(bytes),
            Some(Entry::Dir) => Err(format!("virtual path is a directory: {path}")),
            None => Err(format!("virtual file not found: {path}")),
        }
    }

    pub(crate) fn text(&self, path: &str) -> Result<String, String> {
        std::str::from_utf8(self.file_bytes(path)?)
            .map(str::to_owned)
            .map_err(|_| format!("virtual file is not valid UTF-8: {path}"))
    }

    pub(crate) fn exists(&self, path: &str) -> bool {
        normalize(path).is_ok_and(|p| self.files.contains_key(&p))
    }

    pub(crate) fn is_file(&self, path: &str) -> bool {
        normalize(path).is_ok_and(|p| matches!(self.files.get(&p), Some(Entry::File(_))))
    }

    pub(crate) fn is_dir(&self, path: &str) -> bool {
        normalize(path).is_ok_and(|p| matches!(self.files.get(&p), Some(Entry::Dir)))
    }

    pub(crate) fn write(&mut self, raw: &str, bytes: &[u8], append: bool) -> Result<(), String> {
        let path = normalize(raw)?;
        if path == "/" || !self.is_dir(parent(&path)) {
            return Err(format!("virtual file has no writable parent: {raw}"));
        }
        let entry = self
            .files
            .entry(path)
            .or_insert_with(|| Entry::File(Vec::new()));
        let Entry::File(contents) = entry else {
            return Err(format!("cannot write virtual directory: {raw}"));
        };
        if !append {
            contents.clear();
        }
        contents.extend_from_slice(bytes);
        Ok(())
    }

    pub(crate) fn mkdir(&mut self, raw: &str) -> Result<(), String> {
        let path = normalize(raw)?;
        let mut current = String::new();
        for component in path.split('/').filter(|component| !component.is_empty()) {
            current.push('/');
            current.push_str(component);
            if !matches!(
                self.files.entry(current.clone()).or_insert(Entry::Dir),
                Entry::Dir
            ) {
                return Err(format!("virtual path is not a directory: {current}"));
            }
        }
        Ok(())
    }

    pub(crate) fn remove(&mut self, raw: &str, directory: bool) -> Result<(), String> {
        let path = normalize(raw)?;
        match (self.files.get(&path), directory) {
            (Some(Entry::Dir), true) if path != "/" => {
                let prefix = format!("{path}/");
                self.files
                    .retain(|key, _| key != &path && !key.starts_with(&prefix));
                Ok(())
            }
            (Some(Entry::File(_)), false) => {
                self.files.remove(&path);
                Ok(())
            }
            _ => Err(format!("cannot remove virtual path: {raw}")),
        }
    }

    pub(crate) fn copy(&mut self, from: &str, to: &str) -> Result<(), String> {
        let data = self.file_bytes(from)?.to_vec();
        self.write(to, &data, false)
    }

    pub(crate) fn rename(&mut self, from: &str, to: &str) -> Result<(), String> {
        let source = normalize(from)?;
        let target = normalize(to)?;
        let fail = || format!("cannot rename virtual path {from} to {to}");
        if source == "/" || target == "/" || !self.is_dir(parent(&target)) {
            return Err(fail());
        }
        let entry = self.files.get(&source).ok_or_else(fail)?;
        if source == target {
            return Ok(());
        }
        let source_prefix = format!("{source}/");
        let target_prefix = format!("{target}/");
        if target.starts_with(&source_prefix) || source.starts_with(&target_prefix) {
            return Err(fail());
        }
        if let Some(target_entry) = self.files.get(&target) {
            let compatible = match (entry, target_entry) {
                (Entry::File(_), Entry::File(_)) => true,
                (Entry::Dir, Entry::Dir) => {
                    !self.files.keys().any(|key| key.starts_with(&target_prefix))
                }
                _ => false,
            };
            if !compatible {
                return Err(fail());
            }
        }
        let moving: Vec<_> = self
            .files
            .keys()
            .filter(|key| *key == &source || key.starts_with(&source_prefix))
            .cloned()
            .collect();
        for old in moving {
            if let Some(entry) = self.files.remove(&old) {
                self.files
                    .insert(format!("{target}{}", &old[source.len()..]), entry);
            }
        }
        Ok(())
    }

    pub(crate) fn info(&self, raw: &str) -> Result<(&'static str, String, i64), String> {
        let path = normalize(raw)?;
        let name = path.rsplit('/').next().unwrap_or("").to_owned();
        match self.files.get(&path) {
            Some(Entry::File(bytes)) => {
                let len =
                    i64::try_from(bytes.len()).map_err(|_| "virtual file length exceeds int")?;
                Ok(("file", name, len))
            }
            Some(Entry::Dir) => Ok(("directory", name, 0)),
            None => Err(format!("virtual path not found: {raw}")),
        }
    }

    /// Sorted relative leaf names, or child paths displayed relative to the
    /// requested spelling (the latter mirrors the walking primitives).
    pub(crate) fn children(&self, raw: &str, full: bool) -> Result<Vec<String>, String> {
        let path = normalize(raw)?;
        if !matches!(self.files.get(&path), Some(Entry::Dir)) {
            return Err(format!("virtual path is not a directory: {raw}"));
        }
        let shown = raw.trim_end_matches(['/', '\\']).replace('\\', "/");
        let mut output = Vec::new();
        for key in self
            .files
            .keys()
            .filter(|key| *key != &path && parent(key) == path)
        {
            let name = key.rsplit('/').next().unwrap_or("");
            output.push(if full {
                format!("{shown}/{name}")
            } else {
                name.to_owned()
            });
        }
        Ok(output)
    }

    pub(crate) fn read_text_bounded(&self, raw: &str, max_bytes: i64) -> Result<String, String> {
        use crate::stdlib::fs_portable::{bounded_utf8, safe_shape, text_limit};
        let max = text_limit(max_bytes)?;
        safe_shape(raw)?;
        let key = normalize(raw).map_err(|_| "invalid_path")?;
        match self.files.get(&key) {
            Some(Entry::File(bytes)) => bounded_utf8(bytes, max).map(str::to_owned),
            Some(Entry::Dir) => Err("not_regular_file".into()),
            None => Err("not_found".into()),
        }
    }

    pub(crate) fn list_sorted(&self, raw: &str, max_entries: i64) -> Result<Vec<String>, String> {
        use crate::stdlib::fs_portable::{add_name, list_limit, safe_shape};
        let max = list_limit(max_entries)?;
        safe_shape(raw)?;
        let path = normalize(raw).map_err(|_| "invalid_path")?;
        match self.files.get(&path) {
            Some(Entry::Dir) => {}
            Some(Entry::File(_)) => return Err("not_directory".into()),
            None => return Err("not_found".into()),
        }
        let mut names = Vec::new();
        let mut bytes = 0;
        for key in self
            .files
            .keys()
            .filter(|key| *key != &path && parent(key) == path)
        {
            let name = key.rsplit('/').next().expect("normalized path");
            add_name(&mut names, &mut bytes, max, name)?;
        }
        // All candidates have the same prefix; BTreeMap iteration is already lexical.
        Ok(names)
    }

    pub(crate) fn write_text_atomic(&mut self, raw: &str, text: &str) -> Result<(), String> {
        use crate::stdlib::fs_portable::{atomic_payload, safe_shape};
        let bytes = atomic_payload(text)?;
        if raw.is_empty() || raw.ends_with(['/', '\\']) {
            return Err("invalid_path".into());
        }
        safe_shape(raw)?;
        let key = normalize(raw).map_err(|_| "invalid_path")?;
        if matches!(self.files.get(&key), Some(Entry::Dir)) {
            return Err("not_regular_file".into());
        }
        if !matches!(self.files.get(parent(&key)), Some(Entry::Dir)) {
            return Err("not_found".into());
        }
        self.files.insert(key, Entry::File(bytes.to_vec()));
        Ok(())
    }

    pub(crate) fn wall(&self, ns_per_unit: i128) -> Result<i64, String> {
        let epoch = i128::from(self.epoch_ms) * NS_PER_MS;
        let now = epoch
            .checked_add(self.elapsed_ns)
            .ok_or("virtual wall time overflow")?;
        i64::try_from(now.div_euclid(ns_per_unit))
            .map_err(|_| "virtual wall time exceeds int".into())
    }

    pub(crate) fn mono_ms(&self) -> Result<i64, String> {
        i64::try_from(self.elapsed_ns / NS_PER_MS)
            .map_err(|_| "virtual monotonic time exceeds int".into())
    }

    pub(crate) fn advance(&mut self, nanos: i128) -> Result<(), String> {
        self.elapsed_ns = self
            .elapsed_ns
            .checked_add(nanos.max(0))
            .ok_or("virtual clock overflow")?;
        Ok(())
    }

    pub(crate) fn rand_int(&mut self, min: i64, max: i64) -> i64 {
        let mut x = self.randomness;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.randomness = x;
        let width = (i128::from(max) - i128::from(min)).max(1);
        (i128::from(min) + i128::from(x) % width) as i64
    }
}

fn normalize(raw: &str) -> Result<String, String> {
    if raw.is_empty() || raw.contains('\0') {
        return Err("invalid virtual path".into());
    }
    let mut components = Vec::new();
    for part in raw.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                if components.pop().is_none() {
                    return Err(format!("virtual path escapes root: {raw}"));
                }
            }
            _ => components.push(part),
        }
    }
    Ok(format!("/{}", components.join("/")))
}

fn parent(path: &str) -> &str {
    match path.rsplit_once('/') {
        Some(("", _)) | None => "/",
        Some((parent, _)) => parent,
    }
}
