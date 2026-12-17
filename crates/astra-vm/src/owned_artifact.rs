//! Version 3 checked VM envelope. Contains source snapshots, never lowered
//! operations or a verifier proof. A digest detects corruption, not forgery.
#![forbid(unsafe_code)]

use crate::bytecode;
use mikasa_syntax::{
    config::ConfigTarget,
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

const VERSION: u16 = 3;
const MARKER: &[u8] = b"OWNED\0";
const PREFIX: usize = 10 + 6;
const HEADER: usize = PREFIX + 32;
const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_FILE: usize = 256 * 1024;
const MAX_SOURCE: usize = 2 * 1024 * 1024;
const MAX_FILES: usize = 128;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    path: String,
    text: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Bundle {
    pub(crate) entry: String,
    os: String,
    arch: String,
    family: String,
    files: Vec<Source>,
}

impl Bundle {
    pub(crate) fn target(&self) -> ConfigTarget<'_> {
        ConfigTarget::new(&self.os, &self.arch, &self.family, "vm")
    }

    pub(crate) fn source(&self, path: &Path) -> Option<&str> {
        let key = relative_key(path)?;
        let index = self
            .files
            .binary_search_by(|file| file.path.cmp(&key))
            .ok()?;
        Some(&self.files[index].text)
    }

    fn validate(&self) -> Result<(), String> {
        let valid_target = |s: &str| {
            !s.is_empty()
                && s.len() <= 64
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        };
        if !valid_target(&self.os) || !valid_target(&self.arch) || !valid_target(&self.family) {
            return Err("owned artifact has invalid target metadata".into());
        }
        if Path::new(&self.entry).components().count() != 1
            || self.files.is_empty()
            || self.files.len() > MAX_FILES
        {
            return Err("owned artifact has invalid entry or too many sources".into());
        }
        let mut previous = None;
        let mut total = 0;
        for file in &self.files {
            let path = Path::new(&file.path);
            if !is_source(path)
                || relative_key(path).as_deref() != Some(file.path.as_str())
                || previous.is_some_and(|prior| prior >= file.path.as_str())
            {
                return Err(
                    "owned artifact source names must be unique sorted relative .mika/.crs paths"
                        .into(),
                );
            }
            previous = Some(file.path.as_str());
            total += file.text.len();
            if file.text.len() > MAX_FILE || total > MAX_SOURCE {
                return Err("owned artifact embedded source limit exceeded".into());
            }
        }
        if self.source(Path::new(&self.entry)).is_none() {
            return Err("owned artifact entry source is missing".into());
        }
        Ok(())
    }

    pub(crate) fn encode(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        let payload =
            serde_json::to_vec(self).map_err(|e| format!("cannot encode owned artifact: {e}"))?;
        if payload.len() > MAX_BYTES - HEADER {
            return Err("owned artifact exceeds 8 MiB".into());
        }
        let mut out = Vec::with_capacity(HEADER + payload.len());
        out.extend_from_slice(bytecode::MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(MARKER);
        out.extend_from_slice(&Sha256::digest(&payload));
        out.extend(payload);
        Ok(out)
    }

    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_BYTES {
            return Err("owned artifact exceeds 8 MiB".into());
        }
        if !bytes.starts_with(bytecode::MAGIC)
            || bytes.get(8..10) != Some(&VERSION.to_le_bytes())
            || bytes.get(10..PREFIX) != Some(MARKER)
            || bytes.len() <= HEADER
        {
            return Err("invalid or unsupported checked ownership bytecode artifact".into());
        }
        let payload = &bytes[HEADER..];
        if bytes[PREFIX..HEADER] != Sha256::digest(payload)[..] {
            return Err("owned artifact checksum mismatch".into());
        }
        let result: Self = serde_json::from_slice(payload)
            .map_err(|e| format!("invalid owned artifact snapshot: {e}"))?;
        result.validate()?;
        Ok(result)
    }
}

pub(crate) fn looks_owned(bytes: &[u8]) -> bool {
    bytecode::is_bytecode(bytes)
        && (bytes.get(8..10) == Some(&VERSION.to_le_bytes())
            || bytes.get(10..PREFIX) == Some(MARKER))
}

/// Checked input is size-limited before reading it into memory, including
/// files whose extension says source but whose bytes contain an artifact.
pub(crate) fn read_for_run(path: &Path) -> Result<Vec<u8>, String> {
    read_limit(path, MAX_BYTES)
}

pub(crate) fn read_ordinary(path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let read = || -> std::io::Result<Option<Vec<u8>>> {
        let mut file = fs::File::open(path)?;
        (&mut file).take(PREFIX as u64).read_to_end(&mut bytes)?;
        if looks_owned(&bytes) {
            return Ok(None);
        }
        file.read_to_end(&mut bytes)?;
        Ok(Some(bytes))
    };
    read()
        .map_err(|e| format!("could not read {}: {e}", path.display()))?
        .ok_or_else(|| "checked ownership bytecode artifact requires 'run --owned'".to_owned())
}

fn read_limit(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    if !path.is_file() {
        return Err(format!("{}: expected a regular file", path.display()));
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take((limit + 1) as u64).read_to_end(&mut bytes))
        .map_err(|e| format!("could not read {}: {e}", path.display()))?;
    if bytes.len() > limit {
        return Err(format!(
            "{}: owned artifact or source exceeds {limit} bytes",
            path.display()
        ));
    }
    Ok(bytes)
}

pub(crate) fn write(out: &Path, bytes: &[u8]) -> Result<(), String> {
    let encode = || -> io::Result<()> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let (temp, mut file) = loop {
            let temp = out.with_file_name(format!(
                ".astra-owned-{}-{}.tmp",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
            {
                Ok(file) => break (temp, file),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        };
        let result = file.write_all(bytes).and_then(|()| file.flush());
        drop(file);
        // Publish only a completely written package. In particular, never
        // truncate an existing hard link to one of the original source files.
        let result = result.and_then(|()| fs::rename(&temp, out));
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    };
    encode().map_err(|error| format!("could not write {}: {error}", out.display()))
}

fn is_source(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(mikasa_syntax::ext::is_source)
}

/// One portable spelling; never interpret these keys as real paths on replay.
pub(crate) fn relative_key(path: &Path) -> Option<String> {
    let mut components = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(name) => {
                let name = name.to_str()?;
                if name.contains(['\\', ':']) || name.chars().any(char::is_control) {
                    return None;
                }
                components.push(name);
            }
            Component::CurDir => {}
            Component::ParentDir => {
                components.pop()?;
            }
            Component::Prefix(_) | Component::RootDir => return None,
        }
    }
    let key = components.join("/");
    (!key.is_empty() && key.len() <= 1024).then_some(key)
}

pub(crate) struct Capture {
    root: PathBuf,
    files: BTreeMap<String, String>,
    total: usize,
}

impl Capture {
    pub(crate) fn new(path: &Path) -> Result<(Self, PathBuf), String> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let root = parent
            .canonicalize()
            .map_err(|e| format!("{}: {e}", parent.display()))?;
        let entry = root.join(
            path.file_name()
                .ok_or("owned build requires a source file")?,
        );
        Ok((
            Self {
                root,
                files: BTreeMap::new(),
                total: 0,
            },
            entry,
        ))
    }

    fn key(&self, path: &Path) -> Option<String> {
        relative_key(path.strip_prefix(&self.root).ok()?)
    }

    pub(crate) fn canonical(&self, path: &Path) -> Option<PathBuf> {
        let key = self.key(path)?;
        let expected = self.root.join(key);
        let canonical = expected.canonicalize().ok()?;
        (expected == canonical && canonical.is_file()).then_some(canonical)
    }

    pub(crate) fn read(&mut self, path: &Path) -> Result<Vec<u8>, String> {
        let key = self
            .key(path)
            .ok_or("owned artifact imports must stay under the entry directory")?;
        let canonical = self.canonical(path).ok_or_else(|| {
            format!(
                "{}: owned artifacts require regular in-project sources, not symlinks",
                path.display(),
            )
        })?;
        if !is_source(path) {
            return Err("owned artifact sources must use the .mika or .crs extension".into());
        }
        if let Some(text) = self.files.get(&key) {
            return Ok(text.as_bytes().to_vec());
        }
        if self.files.len() >= MAX_FILES {
            return Err("owned artifact has too many source files".into());
        }
        let bytes = read_limit(&canonical, MAX_FILE)?;
        self.total += bytes.len();
        if self.total > MAX_SOURCE {
            return Err("owned artifact has more than 2 MiB of source".into());
        }
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| format!("{}: owned artifact source is not UTF-8", path.display()))?;
        self.files.insert(key, text.to_owned());
        Ok(bytes)
    }

    pub(crate) fn conflicts_with_output(&self, out: &Path) -> bool {
        out.canonicalize()
            .ok()
            .and_then(|path| self.key(&path))
            .is_some_and(|key| self.files.contains_key(&key))
    }

    pub(crate) fn finish(self, entry: &Path, target: ConfigTarget<'_>) -> Result<Bundle, String> {
        let key = self
            .key(entry)
            .ok_or("owned entry source is not relative")?;
        Ok(Bundle {
            entry: key,
            os: target.os.to_owned(),
            arch: target.arch.to_owned(),
            family: target.family.to_owned(),
            files: self
                .files
                .into_iter()
                .map(|(path, text)| Source { path, text })
                .collect(),
        })
    }
}

/// Keep a hostile embedded source from handing very deep structures or huge
/// expression runs to the recursive parser/verifier. This is not a VM sandbox.
pub(crate) fn validate_source_shape(source: &str) -> Result<(), String> {
    if source.lines().any(|line| line.len() > 4096) {
        return Err("owned artifact source line exceeds 4096 bytes".into());
    }
    let mut depth = 0usize;
    let mut run = 0usize;
    for (token, _) in Tokenizer::source_tokens(source) {
        match token.kind {
            TokenKind::ParametersStart
            | TokenKind::ParenthesesStart
            | TokenKind::BracketStart
            | TokenKind::BraceStart
            | TokenKind::AngleStart => {
                depth += 1;
                if depth > 64 {
                    return Err("owned artifact source nesting exceeds 64".into());
                }
            }
            TokenKind::ParametersEnd
            | TokenKind::ParenthesesEnd
            | TokenKind::BracketEnd
            | TokenKind::BraceEnd
            | TokenKind::AngleEnd => depth = depth.saturating_sub(1),
            _ => {}
        }
        if matches!(
            token.kind,
            TokenKind::Whitespace | TokenKind::Comment | TokenKind::DocComment
        ) {
            continue;
        }
        if matches!(
            token.kind,
            TokenKind::BraceStart | TokenKind::BraceEnd | TokenKind::Semicolon
        ) || (token.kind == TokenKind::Newline && token.value.starts_with(';'))
        {
            run = 0;
        } else {
            run += 1;
            if run > 512 {
                return Err("owned artifact expression or declaration exceeds 512 tokens".into());
            }
        }
    }
    Ok(())
}
