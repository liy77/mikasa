//! Exact host grants for native hosted listing and staged replacement.
use super::{regular, ReadError, MAX_BYTES};
use std::{
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

type Result<T> = std::result::Result<T, u8>;
const BAD_PATH: u8 = ReadError::NotRegular as u8;
const LIMIT: u8 = ReadError::Limit as u8;
const UTF8: u8 = ReadError::Utf8 as u8;
const IO: u8 = ReadError::Io as u8;

fn error(e: io::Error) -> u8 {
    ReadError::from(e) as u8
}

pub(super) fn valid_component(name: &OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    let valid = name != "." && name != ".." && !name.is_empty() && !name.contains('\0');
    #[cfg(windows)]
    let valid = valid && valid_windows_component(name);
    valid
}

#[cfg(windows)]
fn valid_windows_component(name: &str) -> bool {
    if name.ends_with(['.', ' '])
        || name
            .chars()
            .any(|c| c.is_control() || "<>:\"|?*".contains(c))
    {
        return false;
    }
    let base = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || base
        .strip_prefix("COM")
        .or_else(|| base.strip_prefix("LPT"))
        .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
    {
        return false;
    }
    true
}

pub(super) fn valid_absolute(path: &Path, writing: bool) -> bool {
    let Some(spelling) = path.to_str() else {
        return false;
    };
    let separator = |c| c == '/' || (cfg!(windows) && c == '\\');
    let valid = path.is_absolute()
        && spelling.len() <= 4096
        && path.components().count() <= 128
        && !spelling.split(separator).any(|c| matches!(c, "." | ".."))
        && (!writing || !spelling.ends_with(separator));
    #[cfg(windows)]
    let valid = valid
        && matches!(path.components().next(), Some(Component::Prefix(p))
        if matches!(p.kind(), std::path::Prefix::Disk(_)));
    valid
}

struct Anchor {
    path: PathBuf,
    // On Windows each directory denies delete sharing, so no ancestor
    // can be renamed while we resolve and operate on the exact host slot.
    // On Linux the final /proc/self/fd pathname needs its FD to remain live.
    _handles: Vec<File>,
}

#[cfg(any(windows, target_os = "linux"))]
fn open_directory(path: &Path) -> Result<File> {
    let meta = fs::symlink_metadata(path).map_err(error)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(BAD_PATH);
    }
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Linux x86-64 O_NOFOLLOW | O_DIRECTORY.
        opts.custom_flags(0x2_0000 | 0x1_0000);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        if meta.file_attributes() & 0x400 != 0 {
            return Err(BAD_PATH);
        }
        // BACKUP_SEMANTICS | OPEN_REPARSE_POINT. Deny DELETE so the
        // directory cannot move, while allowing the rename's WRITE access.
        opts.share_mode(3).custom_flags(0x0220_0000);
        let file = opts.open(path).map_err(error)?;
        let opened = file.metadata().map_err(error)?;
        if opened.file_attributes() & 0x400 != 0 || !opened.is_dir() {
            return Err(BAD_PATH);
        }
        Ok(file)
    }
    #[cfg(target_os = "linux")]
    opts.open(path).map_err(error)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn open_directory(_path: &Path) -> Result<File> {
    Err(BAD_PATH)
}

#[cfg(target_os = "linux")]
fn handle_path(file: &File) -> PathBuf {
    use std::os::fd::AsRawFd;
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

impl Anchor {
    fn open(path: &Path) -> Result<Self> {
        if !valid_absolute(path, false) {
            return Err(BAD_PATH);
        }
        let mut anchor = Self {
            path: PathBuf::new(),
            _handles: Vec::new(),
        };
        for component in path.components() {
            match component {
                Component::Prefix(p) => anchor.path.push(p.as_os_str()),
                Component::RootDir => anchor.child(component.as_os_str())?,
                Component::Normal(name) if valid_component(name) => anchor.child(name)?,
                _ => return Err(BAD_PATH),
            }
        }
        Ok(anchor)
    }

    fn child(&mut self, name: &OsStr) -> Result<()> {
        let path = self.path.join(name);
        let file = open_directory(&path)?;
        #[cfg(target_os = "linux")]
        let path = handle_path(&file);
        self.path = path;
        self._handles.push(file);
        Ok(())
    }
}

struct JsonBytes(Vec<u8>);

impl Write for JsonBytes {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.0.len().saturating_add(bytes.len()) > MAX_BYTES as usize {
            return Err(io::Error::other("directory JSON exceeds 64 KiB"));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn names(dir: &Path, limit: usize) -> Result<Vec<String>> {
    let anchor = Anchor::open(dir)?;
    let mut names = Vec::new();
    let mut total = 0;
    for entry in fs::read_dir(&anchor.path).map_err(error)? {
        if names.len() == limit {
            return Err(LIMIT);
        }
        let name = entry
            .map_err(error)?
            .file_name()
            .into_string()
            .map_err(|_| UTF8)?;
        total += name.len();
        if total > MAX_BYTES as usize {
            return Err(6);
        }
        names.push(name);
    }
    names.sort_unstable();
    Ok(names)
}

pub(super) fn list(dir: &Path, limit: usize) -> Result<Vec<u8>> {
    let names = names(dir, limit).map_err(|error| if error == 6 { LIMIT } else { error })?;
    let mut json = JsonBytes(Vec::new());
    serde_json::to_writer(&mut json, &names).map_err(|_| LIMIT)?;
    Ok(json.0)
}

pub(super) fn list_table(dir: &Path, limit: usize) -> Result<Vec<u8>> {
    let names = names(dir, limit)?;
    let mut packet = (names.len() as u32).to_le_bytes().to_vec();
    for name in names {
        if packet.len() + 4 + name.len() > MAX_BYTES as usize {
            return Err(6);
        }
        packet.extend_from_slice(&(name.len() as u32).to_le_bytes());
        packet.extend_from_slice(name.as_bytes());
    }
    Ok(packet)
}

pub(super) fn read(path: &Path, limit: i64) -> Result<Vec<u8>> {
    if !valid_absolute(path, true) {
        return Err(BAD_PATH);
    }
    let name = path
        .file_name()
        .filter(|name| valid_component(name))
        .ok_or(BAD_PATH)?;
    let parent = Anchor::open(path.parent().ok_or(BAD_PATH)?)?;
    super::bounded_payload(&parent.path.join(name), limit).map_err(|error| error as u8)
}

fn check_destination(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if regular(&meta) => Ok(()),
        Ok(_) => Err(BAD_PATH),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(error(e)),
    }
}

pub(super) struct Stage {
    _parent: Anchor,
    stage_dir: PathBuf,
    stage_handle: Option<File>,
    staged: PathBuf,
    owns_staged: bool,
    destination: PathBuf,
}

impl Stage {
    pub(super) fn new(path: &Path, bytes: &[u8]) -> Result<Self> {
        if !valid_absolute(path, true) {
            return Err(BAD_PATH);
        }
        let name = path
            .file_name()
            .filter(|n| valid_component(n))
            .ok_or(BAD_PATH)?;
        let parent = Anchor::open(path.parent().ok_or(BAD_PATH)?)?;
        let destination = parent.path.join(name);
        check_destination(&destination)?;
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        for _ in 0..64 {
            let dir = parent.path.join(format!(
                ".astra-write-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let builder = fs::DirBuilder::new();
            #[cfg(unix)]
            let builder = {
                use std::os::unix::fs::DirBuilderExt;
                let mut builder = builder;
                builder.mode(0o700);
                builder
            };
            match builder.create(&dir) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(error(e)),
            }
            // Do not delete a pathname if its identity was never verified.
            let handle = open_directory(&dir)?;
            #[cfg(target_os = "linux")]
            let staged = handle_path(&handle).join("staged");
            #[cfg(not(target_os = "linux"))]
            let staged = dir.join("staged");
            let mut stage = Self {
                _parent: parent,
                stage_dir: dir,
                stage_handle: Some(handle),
                staged,
                owns_staged: false,
                destination,
            };
            let mut options = OpenOptions::new();
            options.create_new(true).write(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&stage.staged).map_err(error)?;
            stage.owns_staged = true;
            file.write_all(bytes).map_err(error)?;
            file.sync_all().map_err(error)?;
            return Ok(stage);
        }
        Err(IO)
    }

    pub(super) fn publish(mut self) -> Result<()> {
        check_destination(&self.destination)?;
        if !regular(&fs::symlink_metadata(&self.staged).map_err(error)?) {
            return Err(BAD_PATH);
        }
        // Replace by rename, never follow or mutate the old file contents.
        // No fallback that deletes, truncates, or copies into the target.
        fs::rename(&self.staged, &self.destination).map_err(error)?;
        self.owns_staged = false;
        Ok(())
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if self.owns_staged {
            let _ = fs::remove_file(&self.staged);
        }
        self.stage_handle.take();
        let _ = fs::remove_dir(&self.stage_dir);
    }
}
