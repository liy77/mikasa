// Scalar filesystem facade shared with Astra's Fs class. Binary managed
// Buffer methods use the service runtime and are not available in generated Rust.
pub struct Fs;
#[allow(non_snake_case)]
pub struct FileInfo {
    pub code: i64,
    pub kind: i64,
    pub size: i64,
    pub modified_ns: i64,
}
#[allow(non_snake_case)]
impl FileInfo {
    pub fn valid(&self) -> bool {
        self.code == 0
    }
    pub fn is_file(&self) -> bool {
        self.valid() && self.kind == 1
    }
    pub fn is_directory(&self) -> bool {
        self.valid() && self.kind == 2
    }
    pub fn is_symlink(&self) -> bool {
        self.valid() && self.kind == 3
    }
}
fn fs_status(e: io::Error) -> i64 {
    match e.kind() {
        io::ErrorKind::NotFound => -2,
        io::ErrorKind::PermissionDenied => -3,
        io::ErrorKind::AlreadyExists => -4,
        io::ErrorKind::InvalidInput | io::ErrorKind::InvalidData => -1,
        _ => -5,
    }
}
fn fs_path_valid(p: &str) -> bool {
    !p.is_empty() && p.len() <= 32768 && !p.contains('\0')
}
fn fs_unit(result: io::Result<()>) -> i64 {
    result.map(|_| 0).unwrap_or_else(fs_status)
}
#[allow(non_snake_case)]
impl Fs {
    pub fn stat(path: &str) -> FileInfo {
        let err = |code| FileInfo {
            code,
            kind: 0,
            size: 0,
            modified_ns: 0,
        };
        if !fs_path_valid(path) {
            return err(-1);
        }
        let m = match fs::symlink_metadata(path) {
            Ok(m) => m,
            Err(e) => return err(fs_status(e)),
        };
        #[cfg(windows)]
        let redirected = {
            use std::os::windows::fs::MetadataExt;
            m.file_attributes() & 0x400 != 0
        };
        #[cfg(not(windows))]
        let redirected = m.file_type().is_symlink();
        let kind = if redirected {
            3
        } else if m.is_file() {
            1
        } else if m.is_dir() {
            2
        } else {
            0
        };
        let size = match i64::try_from(m.len()) {
            Ok(x) => x,
            Err(_) => return err(-9),
        };
        let modified = match m.modified() {
            Ok(t) => match t.duration_since(std::time::UNIX_EPOCH) {
                Ok(d) => match i64::try_from(d.as_nanos()) {
                    Ok(x) => x,
                    Err(_) => return err(-9),
                },
                Err(e) => match i64::try_from(e.duration().as_nanos()) {
                    Ok(x) => -x,
                    Err(_) => return err(-9),
                },
            },
            Err(_) => i64::MIN,
        };
        FileInfo {
            code: 0,
            kind,
            size,
            modified_ns: modified,
        }
    }
    pub fn exists(path: &str) -> bool {
        Self::stat(path).valid()
    }
    pub fn mkdir(path: &str, recursive: bool) -> i64 {
        if !fs_path_valid(path) {
            return -1;
        }
        fs_unit(if recursive {
            fs::create_dir_all(path)
        } else {
            fs::create_dir(path)
        })
    }
    pub fn remove_dir(path: &str) -> i64 {
        if !fs_path_valid(path) {
            -1
        } else {
            fs_unit(fs::remove_dir(path))
        }
    }
    pub fn remove_file(path: &str) -> i64 {
        if !fs_path_valid(path) {
            -1
        } else {
            fs_unit(fs::remove_file(path))
        }
    }
    pub fn rename(source: &str, target: &str) -> i64 {
        if !fs_path_valid(source) || !fs_path_valid(target) {
            return -1;
        }
        fs_unit(fs::rename(source, target))
    }
    pub fn copy(source: &str, target: &str) -> i64 {
        if !fs_path_valid(source) || !fs_path_valid(target) {
            return -1;
        }
        match copy_exclusive(source, target) {
            Ok(n) => i64::try_from(n).unwrap_or(-9),
            Err(e) => fs_status(e),
        }
    }
    fn store_text(path: &str, text: &str, append: bool) -> i64 {
        if text.len() > 262144 {
            return -9;
        }
        if !fs_path_valid(path) {
            return -1;
        }
        let result = OpenOptions::new()
            .create(true)
            .write(true)
            .append(append)
            .truncate(!append)
            .open(path)
            .and_then(|mut file| file.write_all(text.as_bytes()));
        result.map(|_| text.len() as i64).unwrap_or_else(fs_status)
    }
    pub fn write_text(path: &str, text: &str) -> i64 {
        Self::store_text(path, text, false)
    }
    pub fn append_text(path: &str, text: &str) -> i64 {
        Self::store_text(path, text, true)
    }
}

/// What `fs::list` returns: the names, printing as the other backends do.
pub struct Names(pub Vec<String>);

impl std::ops::Deref for Names {
    type Target = Vec<String>;
    fn deref(&self) -> &Vec<String> {
        &self.0
    }
}

impl std::fmt::Display for Names {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}]", self.0.join(", "))
    }
}
