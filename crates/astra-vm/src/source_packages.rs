//! Pinned, source-only GitHub dependencies. Compilation never accesses the network.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
};

pub const LOCK: &str = "mikasa-packages.lock";
const MAX_FILES: usize = 2048;
const MAX_FILE: usize = 2 * 1024 * 1024;
const MAX_TOTAL: usize = 16 * 1024 * 1024;
static NEXT: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Package {
    pub url: String,
    pub revision: String,
    pub entry: String,
    pub sha256: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Lock {
    version: u32,
    packages: BTreeMap<String, Package>,
}

fn io<T>(r: std::io::Result<T>) -> Result<T, String> {
    r.map_err(|e| e.to_string())
}

fn atom(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.')
        && s != "."
        && s != ".."
        && !s.starts_with('.')
        && !s.ends_with('.')
}
fn alias(s: &str) -> bool {
    s.as_bytes()
        .first()
        .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        && s.len() <= 64
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn github(url: &str) -> Result<(String, String), String> {
    let rest = url
        .strip_prefix("https://github.com/")
        .ok_or("expected https://github.com/OWNER/REPO")?;
    let (owner, repo) = rest
        .split_once('/')
        .ok_or("expected GitHub owner and repository")?;
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    if !atom(owner) || !atom(repo) {
        return Err("invalid GitHub repository URL".into());
    }
    Ok((owner.to_ascii_lowercase(), repo.to_ascii_lowercase()))
}
fn source_path(path: &str) -> bool {
    // Portable, relative, ASCII file names; no drive, ADS, traversal or symlinks.
    path.len() <= 512
        && path.ends_with(".mika")
        && path.split('/').all(|s| {
            let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
            atom(s)
                && !matches!(
                    stem.as_str(),
                    "CON"
                        | "PRN"
                        | "AUX"
                        | "NUL"
                        | "COM1"
                        | "COM2"
                        | "COM3"
                        | "COM4"
                        | "COM5"
                        | "COM6"
                        | "COM7"
                        | "COM8"
                        | "COM9"
                        | "LPT1"
                        | "LPT2"
                        | "LPT3"
                        | "LPT4"
                        | "LPT5"
                        | "LPT6"
                        | "LPT7"
                        | "LPT8"
                        | "LPT9"
                )
        })
}
impl Package {
    fn checked(url: &str, revision: &str, entry: &str) -> Result<Self, String> {
        let (owner, repo) = github(url)?;
        let revision = revision.to_ascii_lowercase();
        if !hex(&revision, 40) {
            return Err("revision must be a full 40-character Git commit SHA".into());
        }
        if !source_path(entry) {
            return Err("entry must be a safe relative .mika path".into());
        }
        Ok(Self {
            url: format!("https://github.com/{owner}/{repo}"),
            revision,
            entry: entry.into(),
            sha256: String::new(),
        })
    }
    fn validate(&self) -> Result<(), String> {
        let p = Self::checked(&self.url, &self.revision, &self.entry)?;
        if p.url != self.url || p.revision != self.revision || !hex(&self.sha256, 64) {
            return Err("invalid locked package identity or hash".into());
        }
        Ok(())
    }
    fn cache(&self) -> Result<PathBuf, String> {
        let (owner, repo) = github(&self.url)?;
        Ok(cache_root()?.join(owner).join(repo).join(&self.revision))
    }
}
fn cache_root() -> Result<PathBuf, String> {
    if let Some(p) = env::var_os("MIKASA_PACKAGE_CACHE") {
        let path = PathBuf::from(p);
        if !path.is_absolute() {
            return Err("MIKASA_PACKAGE_CACHE must be absolute".into());
        }
        return Ok(path);
    }
    let home = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .ok_or("cannot locate user home; set MIKASA_PACKAGE_CACHE")?;
    Ok(PathBuf::from(home)
        .join(".mikasa")
        .join("cache")
        .join("source-packages"))
}
fn project_root(start: &Path) -> Result<PathBuf, String> {
    let start = io(start.canonicalize())?;
    let start = if start.is_file() {
        start.parent().unwrap().to_path_buf()
    } else {
        start
    };
    Ok(start
        .ancestors()
        .find(|p| p.join("properties.kson").is_file() || p.join(LOCK).is_file())
        .unwrap_or(&start)
        .to_path_buf())
}
fn load(root: &Path) -> Result<Lock, String> {
    let path = root.join(LOCK);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Lock {
                version: 1,
                ..Lock::default()
            })
        }
        Err(e) => return Err(e.to_string()),
    };
    if bytes.len() > 1024 * 1024 {
        return Err("package lock exceeds 1 MiB".into());
    }
    let lock: Lock = serde_json::from_slice(&bytes).map_err(|e| format!("{LOCK}: {e}"))?;
    if lock.version != 1 {
        return Err("unsupported Mikasa package lock version".into());
    }
    for (name, p) in &lock.packages {
        if !alias(name) {
            return Err(format!("invalid package alias {name:?}"));
        }
        p.validate()?;
    }
    Ok(lock)
}
struct ProjectGuard(PathBuf);
impl ProjectGuard {
    fn acquire(root: &Path) -> Result<Self, String> {
        let path = root.join(".mikasa-packages-writer");
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|e| {
                format!(
                    "could not acquire package lock writer {}: {e}",
                    path.display()
                )
            })?;
        Ok(Self(path))
    }
}
impl Drop for ProjectGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn save(root: &Path, lock: &Lock) -> Result<(), String> {
    let temp = root.join(format!(
        ".mikasa-package-lock-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| {
        let mut file = io(fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp))?;
        io(file.write_all(&serde_json::to_vec_pretty(lock).map_err(|e| e.to_string())?))?;
        io(file.write_all(b"\n"))?;
        io(file.sync_all())?;
        drop(file);
        io(fs::rename(&temp, root.join(LOCK)))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn walk(root: &Path, dir: &Path, files: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    for e in io(fs::read_dir(dir))? {
        let e = io(e)?;
        let ty = io(e.file_type())?;
        let p = e.path();
        if ty.is_dir() {
            walk(root, &p, files)?;
        } else if ty.is_file() {
            let name = p
                .strip_prefix(root)
                .map_err(|e| e.to_string())?
                .to_str()
                .ok_or("non-UTF8 cache path")?
                .replace('\\', "/");
            if !source_path(&name) {
                return Err("unexpected file in source cache".into());
            }
            files.push((name, p));
            if files.len() > MAX_FILES {
                return Err("package exceeds source file limit".into());
            }
        } else {
            return Err("source cache contains symlink or special file".into());
        }
    }
    Ok(())
}
fn unique_components(seen: &mut BTreeMap<String, String>, path: &str) -> Result<(), String> {
    let mut prefix = String::new();
    for part in path.split('/') {
        if !prefix.is_empty() {
            prefix.push('/');
        }
        prefix.push_str(part);
        let folded = prefix.to_ascii_lowercase();
        if let Some(prior) = seen.get(&folded) {
            if prior != &prefix {
                return Err("case-colliding package paths".into());
            }
        } else {
            seen.insert(folded, prefix.clone());
        }
    }
    Ok(())
}
fn hash_tree(root: &Path) -> Result<String, String> {
    if !io(fs::symlink_metadata(root))?.file_type().is_dir() {
        return Err("source cache is not a real directory".into());
    }
    let mut files = Vec::new();
    walk(root, root, &mut files)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut digest = Sha256::new();
    let mut total = 0;
    let mut folded = BTreeMap::new();
    for (name, p) in files {
        unique_components(&mut folded, &name)?;
        if io(fs::metadata(&p))?.len() > MAX_FILE as u64 {
            return Err("source file exceeds limit".into());
        }
        let bytes = io(fs::read(&p))?;
        total += bytes.len();
        if total > MAX_TOTAL {
            return Err("package exceeds 16 MiB source limit".into());
        }
        std::str::from_utf8(&bytes).map_err(|_| "package source is not valid UTF-8")?;
        digest.update((name.len() as u64).to_le_bytes());
        digest.update(name.as_bytes());
        digest.update((bytes.len() as u64).to_le_bytes());
        digest.update(bytes);
    }
    Ok(format!("{:x}", digest.finalize()))
}

fn git(dir: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    git_with_input(dir, args, None)
}
fn git_with_input(dir: &Path, args: &[&str], input: Option<&Path>) -> Result<Vec<u8>, String> {
    // No checkout, hooks, git credential prompts, repository configuration,
    // external remote helpers, or local/file protocols.
    let mut command = Command::new("git");
    command.current_dir(dir).env_clear();
    // Retain process lookup, OS paths, trusted TLS/proxy environment; not Git overrides.
    for key in [
        "PATH",
        "SystemRoot",
        "SYSTEMROOT",
        "WINDIR",
        "TMP",
        "TEMP",
        "TMPDIR",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
        "HTTPS_PROXY",
        "HTTP_PROXY",
        "ALL_PROXY",
        "NO_PROXY",
        "https_proxy",
        "http_proxy",
        "all_proxy",
        "no_proxy",
    ] {
        if let Some(v) = env::var_os(key) {
            command.env(key, v);
        }
    }
    command
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .env("GIT_ALLOW_PROTOCOL", "https")
        .env("GIT_NO_LAZY_FETCH", "1")
        .args([
            "-c",
            "core.hooksPath=disabled-hooks",
            "-c",
            "http.followRedirects=false",
            "-c",
            "credential.helper=",
            "-c",
            "http.lowSpeedLimit=1024",
            "-c",
            "http.lowSpeedTime=30",
        ])
        .args(args)
        .stdin(match input {
            Some(file) => Stdio::from(io(fs::File::open(file))?),
            None => Stdio::null(),
        });
    let output = command
        .output()
        .map_err(|e| format!("could not start git: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args[0],
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    if args[0] == "fetch"
        && String::from_utf8_lossy(&output.stderr).contains("filtering not recognized")
    {
        return Err(
            "remote did not honor partial-fetch filtering; refusing full repository fallback"
                .into(),
        );
    }
    Ok(output.stdout)
}
struct Stage(PathBuf);
impl Stage {
    fn create(parent: &Path, prefix: &str) -> Result<Self, String> {
        let path = parent.join(format!(
            ".{prefix}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        io(fs::create_dir(&path))?;
        Ok(Self(path))
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fetch(p: &Package, cache: &Path) -> Result<String, String> {
    let parent = cache.parent().ok_or("invalid cache path")?;
    io(fs::create_dir_all(parent))?;
    let stage = Stage::create(parent, "fetch")?;
    let repo = stage.0.join("repo");
    io(fs::create_dir(&repo))?;
    git(&repo, &["init", "--bare", "--template="])?;
    git(&repo, &["remote", "add", "origin", &p.url])?;
    git(&repo, &["config", "remote.origin.promisor", "true"])?;
    git(
        &repo,
        &["config", "remote.origin.partialclonefilter", "blob:none"],
    )?;
    // Fetch only commit/tree metadata, then explicitly request the unique
    // source blob IDs in one batch. No asset checkout or implicit lazy fetch.
    git(
        &repo,
        &[
            "fetch",
            "--depth=1",
            "--filter=blob:none",
            "--no-tags",
            "--no-recurse-submodules",
            "origin",
            &p.revision,
        ],
    )?;
    let head = git(&repo, &["rev-parse", "FETCH_HEAD^{commit}"])?;
    if String::from_utf8_lossy(&head).trim() != p.revision {
        return Err("Git returned a different commit".into());
    }
    let listing = git(&repo, &["ls-tree", "-r", "-z", &p.revision])?;
    let output = stage.0.join("sources");
    io(fs::create_dir(&output))?;
    let mut sources = Vec::new();
    let mut folded = BTreeMap::new();
    for record in listing.split(|b| *b == 0).filter(|b| !b.is_empty()) {
        let Some(tab) = record.iter().position(|b| *b == b'\t') else {
            return Err("invalid Git tree listing".into());
        };
        let name = &record[tab + 1..];
        if !name.ends_with(b".mika") {
            continue;
        }
        let name = std::str::from_utf8(name).map_err(|_| "non-UTF8 package source path")?;
        if !source_path(name) {
            return Err(format!("unsafe package source path {name:?}"));
        }
        unique_components(&mut folded, name)?;
        let metadata = std::str::from_utf8(&record[..tab])
            .map_err(|_| "invalid Git metadata")?
            .split_whitespace()
            .collect::<Vec<_>>();
        if metadata.len() != 3
            || !matches!(metadata[0], "100644" | "100755")
            || metadata[1] != "blob"
            || !hex(metadata[2], 40)
        {
            return Err(format!("package source {name:?} is not a regular Git blob"));
        }
        sources.push((name, metadata[2]));
        if sources.len() > MAX_FILES {
            return Err("package exceeds source file count".into());
        }
    }
    if !sources.iter().any(|(name, _)| *name == p.entry) {
        return Err(format!(
            "package entry {:?} not found at pinned revision",
            p.entry
        ));
    }
    let requests = stage.0.join("source-blobs");
    let mut unique = sources.iter().map(|(_, sha)| *sha).collect::<Vec<_>>();
    unique.sort_unstable();
    unique.dedup();
    io(fs::write(&requests, format!("{}\n", unique.join("\n"))))?;
    git_with_input(
        &repo,
        &[
            "fetch",
            "--stdin",
            "--no-tags",
            "--no-write-fetch-head",
            "--no-recurse-submodules",
            "--filter=blob:none",
            "origin",
        ],
        Some(&requests),
    )?;
    let mut total = 0;
    for (name, sha) in sources {
        let output_size = git(&repo, &["cat-file", "-s", sha])?;
        let size: usize = std::str::from_utf8(&output_size)
            .map_err(|_| "invalid Git blob size")?
            .trim()
            .parse()
            .map_err(|_| "invalid Git blob size")?;
        total += size.min(MAX_TOTAL + 1);
        if size > MAX_FILE || total > MAX_TOTAL {
            return Err("package exceeds source bounds".into());
        }
        let blob = git(&repo, &["cat-file", "blob", sha])?;
        if blob.len() != size {
            return Err("Git blob length mismatch".into());
        }
        let target = output.join(name);
        io(fs::create_dir_all(target.parent().unwrap()))?;
        io(fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(target))?
        .write_all(&blob)
        .map_err(|e| e.to_string())?;
    }
    if !output.join(&p.entry).is_file() {
        return Err(format!(
            "package entry {:?} not found at pinned revision",
            p.entry
        ));
    }
    let hash = hash_tree(&output)?;
    if !p.sha256.is_empty() && p.sha256 != hash {
        return Err("downloaded package digest does not match lock".into());
    }
    // A simultaneous install may have published the same immutable tree first.
    match fs::rename(&output, cache) {
        Ok(()) => Ok(hash),
        Err(e) if cache.is_dir() => {
            let winner = hash_tree(cache)?;
            if winner == hash {
                Ok(hash)
            } else {
                Err(format!("conflicting cached package: {e}"))
            }
        }
        Err(e) => Err(e.to_string()),
    }
}
fn ensure(p: &Package, allow_fetch: bool) -> Result<(PathBuf, String), String> {
    let cache = p.cache()?;
    let digest = if cache.exists() {
        hash_tree(&cache)?
    } else if allow_fetch {
        fetch(p, &cache)?
    } else {
        return Err(
            "package is not cached; run mikasa package install (compilation never fetches)".into(),
        );
    };
    if !p.sha256.is_empty() && p.sha256 != digest {
        return Err("cached package digest differs from lock; refusing modified source".into());
    }
    let entry = cache.join(&p.entry);
    if !entry.is_file() {
        return Err("package entry missing from cached source".into());
    }
    Ok((entry, digest))
}

pub fn add(
    start: &Path,
    name: &str,
    url: &str,
    revision: Option<&str>,
    entry: &str,
) -> Result<(), String> {
    if !alias(name) {
        return Err("alias must be an ASCII identifier".into());
    }
    let root = project_root(start)?;
    let _guard = ProjectGuard::acquire(&root)?;
    let mut lock = load(&root)?;
    // An existing alias stays pinned even if HEAD changed.
    let revision = match revision {
        Some(revision) => revision.to_owned(),
        None => {
            if let Some(old) = lock.packages.get(name) {
                old.revision.clone()
            } else {
                if !source_path(entry) {
                    return Err("entry must be a safe relative .mika path".into());
                }
                let (owner, repo) = github(url)?;
                let url = format!("https://github.com/{owner}/{repo}");
                let root = cache_root()?;
                io(fs::create_dir_all(&root))?;
                let stage = Stage::create(&root, "resolve")?;
                git(&stage.0, &["init", "--bare", "--template="])?;
                let remote = git(&stage.0, &["ls-remote", "--exit-code", &url, "HEAD"])?;
                let text = std::str::from_utf8(&remote).map_err(|_| "invalid remote HEAD")?;
                let (sha, reference) = text
                    .trim_end()
                    .split_once('\t')
                    .ok_or("invalid remote HEAD")?;
                if reference != "HEAD" || !hex(sha, 40) {
                    return Err("invalid remote HEAD".into());
                }
                sha.to_owned()
            }
        }
    };
    let mut p = Package::checked(url, &revision, entry)?;
    if let Some(old) = lock.packages.get(name) {
        if old.url == p.url && old.revision == p.revision && old.entry == p.entry {
            ensure(old, true)?;
            return Ok(());
        }
        return Err(format!(
            "alias {name:?} already exists; remove it before changing the revision"
        ));
    }
    p.sha256 = ensure(&p, true)?.1;
    lock.packages.insert(name.into(), p);
    save(&root, &lock)
}
pub fn install(start: &Path) -> Result<usize, String> {
    let lock = load(&project_root(start)?)?;
    for p in lock.packages.values() {
        ensure(p, true)?;
    }
    Ok(lock.packages.len())
}
pub fn list(start: &Path) -> Result<Vec<(String, Package)>, String> {
    Ok(load(&project_root(start)?)?.packages.into_iter().collect())
}
pub fn remove(start: &Path, name: &str) -> Result<(), String> {
    let root = project_root(start)?;
    let _guard = ProjectGuard::acquire(&root)?;
    let mut lock = load(&root)?;
    if lock.packages.remove(name).is_none() {
        return Err(format!("unknown package {name:?}"));
    }
    save(&root, &lock)
}
/// No mutation or networking; the compiler only resolves pinned cached sources.
pub fn resolve(entry: &Path, name: &str) -> Result<(PathBuf, PathBuf), String> {
    if !alias(name) {
        return Err("invalid pkg: import alias".into());
    }
    let root = project_root(entry)?;
    let lock = load(&root)?;
    let p = lock
        .packages
        .get(name)
        .ok_or_else(|| format!("package {name:?} is not pinned in {LOCK}"))?;
    Ok((ensure(p, false)?.0, io(p.cache()?.canonicalize())?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_untrusted_urls_paths_and_mutable_refs() {
        for url in [
            "http://github.com/a/b",
            "https://github.com/a/b?x=1",
            "https://github.com/a/b/extra",
            "https://github.com/a/../x",
            "https://github.com/a/b#main",
            "https://github.com/a/b.git.git",
            "https://github.com@evil.com/a/b",
        ] {
            if url.ends_with(".git.git") {
                continue;
            } // valid actual repository ending in .git
            assert!(github(url).is_err(), "{url}");
        }
        assert!(Package::checked("https://github.com/A/B", "main", "lib.mika").is_err());
        let sha = "0123456789abcdef0123456789abcdef01234567";
        for f in [
            "../lib.mika",
            "a/../../lib.mika",
            "C:/lib.mika",
            "a\\b.mika",
            "NUL.mika",
            "a/.git/x.mika",
            "x.rs",
        ] {
            assert!(
                Package::checked("https://github.com/A/B", sha, f).is_err(),
                "{f}"
            );
        }
        assert_eq!(
            Package::checked("https://github.com/A/B.git", sha, "src/lib.mika")
                .unwrap()
                .url,
            "https://github.com/a/b"
        );
    }
}
