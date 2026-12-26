use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};

const INVALID: i64 = -1;
const NOT_FOUND: i64 = -2;
const PERMISSION: i64 = -3;
const EXISTS: i64 = -4;
const IO_ERROR: i64 = -5;
const CAPACITY: i64 = -6;
const BAD_HANDLE: i64 = -7;
const TIMEOUT: i64 = -8;
const LIMIT: i64 = -9;
const ENCODING: i64 = -10;
const MAX_HANDLES: usize = 1024;
const MAX_OUTPUT: u64 = 8 * 1024 * 1024;
const MAX_CAPTURED: usize = 32 * 1024 * 1024;
static TEMP_ID: AtomicU64 = AtomicU64::new(0);

enum Resource {
    File(File),
    Process {
        status: i64,
        stdout: Vec<u8>,
        stderr: Vec<u8>,
    },
}

#[derive(Default)]
pub(crate) struct IoState {
    next: i64,
    resources: HashMap<i64, Resource>,
    env: BTreeMap<String, Option<String>>,
}

fn error(err: io::Error) -> i64 {
    match err.kind() {
        io::ErrorKind::NotFound => NOT_FOUND,
        io::ErrorKind::PermissionDenied => PERMISSION,
        io::ErrorKind::AlreadyExists => EXISTS,
        io::ErrorKind::InvalidInput | io::ErrorKind::InvalidData => INVALID,
        _ => IO_ERROR,
    }
}

fn range(bank: &[u8], off: i64, len: i64) -> Result<std::ops::Range<usize>, i64> {
    let off = usize::try_from(off).map_err(|_| INVALID)?;
    let len = usize::try_from(len).map_err(|_| INVALID)?;
    let end = off.checked_add(len).ok_or(INVALID)?;
    if end > bank.len() {
        return Err(INVALID);
    }
    Ok(off..end)
}

fn output(bank: &mut [u8], off: i64, capacity: i64, bytes: &[u8]) -> Result<i64, i64> {
    let dst = range(bank, off, capacity)?;
    if dst.len() < bytes.len() {
        return Err(CAPACITY);
    }
    bank[dst.start..dst.start + bytes.len()].copy_from_slice(bytes);
    i64::try_from(bytes.len()).map_err(|_| LIMIT)
}

fn string(bank: &[u8], off: i64, len: i64) -> Result<String, i64> {
    let bytes = &bank[range(bank, off, len)?];
    let s = std::str::from_utf8(bytes).map_err(|_| ENCODING)?;
    if s.contains('\0') {
        return Err(INVALID);
    }
    Ok(s.to_owned())
}

fn key(bank: &[u8], off: i64, len: i64) -> Result<String, i64> {
    let mut s = string(bank, off, len)?;
    if s.is_empty() || s.contains('=') {
        return Err(INVALID);
    }
    if cfg!(windows) {
        s.make_ascii_uppercase();
    }
    Ok(s)
}

fn metadata_bytes(m: fs::Metadata) -> Result<[u8; 24], i64> {
    // Windows junctions and other reparse points are redirections even if
    // std's file type exposes them as directories rather than symlinks.
    #[cfg(windows)]
    let redirected = {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & 0x400 != 0
    };
    #[cfg(not(windows))]
    let redirected = m.file_type().is_symlink();
    let kind: i64 = if redirected {
        3
    } else if m.is_file() {
        1
    } else if m.is_dir() {
        2
    } else {
        0
    };
    let len = i64::try_from(m.len()).map_err(|_| LIMIT)?;
    let modified = match m.modified() {
        Ok(t) => match t.duration_since(UNIX_EPOCH) {
            Ok(d) => i64::try_from(d.as_nanos()).map_err(|_| LIMIT)?,
            Err(e) => -i64::try_from(e.duration().as_nanos()).map_err(|_| LIMIT)?,
        },
        Err(_) => i64::MIN,
    };
    let mut result = [0; 24];
    result[..8].copy_from_slice(&kind.to_le_bytes());
    result[8..16].copy_from_slice(&len.to_le_bytes());
    result[16..24].copy_from_slice(&modified.to_le_bytes());
    Ok(result)
}

struct CaptureDir(PathBuf);
impl CaptureDir {
    fn create() -> Result<Self, i64> {
        for _ in 0..64 {
            let id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("mikasa-io-{}-{}", std::process::id(), id));
            #[allow(unused_mut)]
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            match builder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(error(e)),
            }
        }
        Err(LIMIT)
    }
}
impl Drop for CaptureDir {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("stdin"));
        let _ = fs::remove_file(self.0.join("stdout"));
        let _ = fs::remove_file(self.0.join("stderr"));
        let _ = fs::remove_dir(&self.0);
    }
}

impl IoState {
    fn insert(&mut self, r: Resource) -> Result<i64, i64> {
        if self.resources.len() >= MAX_HANDLES {
            return Err(LIMIT);
        }
        self.next = self.next.checked_add(1).ok_or(LIMIT)?;
        self.resources.insert(self.next, r);
        Ok(self.next)
    }

    fn file(&mut self, h: i64) -> Result<&mut File, i64> {
        match self.resources.get_mut(&h) {
            Some(Resource::File(f)) => Ok(f),
            _ => Err(BAD_HANDLE),
        }
    }

    fn process(
        &mut self,
        manifest: &[u8],
        timeout_ms: i64,
        input: Option<&[u8]>,
    ) -> Result<i64, i64> {
        if !(1..=60_000).contains(&timeout_ms) || manifest.is_empty() || manifest.len() > 65536 {
            return Err(INVALID);
        }
        if self.resources.len() >= MAX_HANDLES || self.next == i64::MAX {
            return Err(LIMIT);
        }
        let captured = self
            .resources
            .values()
            .map(|r| match r {
                Resource::Process { stdout, stderr, .. } => stdout.len() + stderr.len(),
                _ => 0,
            })
            .sum::<usize>();
        let allowance = MAX_OUTPUT.min(MAX_CAPTURED.saturating_sub(captured) as u64);
        let mut fields = manifest
            .split(|b| *b == 0)
            .map(|f| std::str::from_utf8(f).map_err(|_| ENCODING));
        let program = fields.next().ok_or(INVALID)??;
        if program.is_empty() {
            return Err(INVALID);
        }
        let mut cmd = Command::new(program);
        for arg in fields {
            cmd.arg(arg?);
        }
        for (k, v) in &self.env {
            if let Some(v) = v {
                cmd.env(k, v);
            } else {
                cmd.env_remove(k);
            }
        }
        // Never invoke a shell or inherit the caller's interactive stdin.
        // Windows's process layer may launch batch files through cmd.exe implicitly:
        // reject script suffixes, requiring a real executable instead.
        #[cfg(windows)]
        {
            let p = std::path::Path::new(program);
            if !p
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("com"))
            {
                return Err(INVALID);
            }
        }
        let dir = CaptureDir::create()?;
        let outpath = dir.0.join("stdout");
        let errpath = dir.0.join("stderr");
        let out = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&outpath)
            .map_err(error)?;
        let err = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&errpath)
            .map_err(error)?;
        let stdin = if let Some(bytes) = input {
            if bytes.len() > 1024 * 1024 {
                return Err(LIMIT);
            }
            let mut file = OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(dir.0.join("stdin"))
                .map_err(error)?;
            file.write_all(bytes).map_err(error)?;
            file.seek(SeekFrom::Start(0)).map_err(error)?;
            Stdio::from(file)
        } else {
            Stdio::null()
        };
        cmd.stdin(stdin)
            .stdout(Stdio::from(out))
            .stderr(Stdio::from(err));
        let mut child = cmd.spawn().map_err(error)?;
        let start = Instant::now();
        let result = loop {
            let sizes = fs::metadata(&outpath)
                .and_then(|o| fs::metadata(&errpath).map(|e| o.len().saturating_add(e.len())));
            match sizes {
                Ok(size) if size > allowance => break Err(LIMIT),
                Err(e) => break Err(error(e)),
                _ => {}
            }
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Err(e) => break Err(error(e)),
                Ok(None) => {}
            }
            if start.elapsed() >= Duration::from_millis(timeout_ms as u64) {
                break Err(TIMEOUT);
            }
            thread::sleep(Duration::from_millis(2));
        };
        let status = match result {
            Ok(s) => s,
            Err(code) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(code);
            }
        };
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        File::open(&outpath)
            .map_err(error)?
            .take(allowance + 1)
            .read_to_end(&mut stdout)
            .map_err(error)?;
        File::open(&errpath)
            .map_err(error)?
            .take(allowance + 1 - (stdout.len() as u64).min(allowance + 1))
            .read_to_end(&mut stderr)
            .map_err(error)?;
        if stdout.len().saturating_add(stderr.len()) as u64 > allowance {
            return Err(LIMIT);
        }
        self.insert(Resource::Process {
            status: status
                .code()
                .map(|code| {
                    if cfg!(windows) {
                        i64::from(code as u32)
                    } else {
                        i64::from(code)
                    }
                })
                .unwrap_or(-256),
            stdout,
            stderr,
        })
    }

    pub(crate) fn invoke(
        &mut self,
        op: i64,
        args: [i64; 4],
        bank: &mut [u8],
    ) -> Result<i64, String> {
        if !(200..=231).contains(&op) {
            return Err(format!("unknown native I/O operation {op}"));
        }
        Ok(self.dispatch(op, args, bank).unwrap_or_else(|code| code))
    }

    fn dispatch(&mut self, op: i64, [a, b, c, d]: [i64; 4], bank: &mut [u8]) -> Result<i64, i64> {
        match op {
            // flags: read=1, write=2, append=4, truncate=8, create=16, exclusive create=32
            200 => {
                let path = string(bank, a, b)?;
                if !(1..=63).contains(&c)
                    || c & 3 == 0
                    || (c & 60 != 0 && c & 2 == 0)
                    || (c & 4 != 0 && c & 8 != 0)
                {
                    return Err(INVALID);
                }
                if self.resources.len() >= MAX_HANDLES || self.next == i64::MAX {
                    return Err(LIMIT);
                }
                let f = OpenOptions::new()
                    .read(c & 1 != 0)
                    .write(c & 2 != 0)
                    .append(c & 4 != 0)
                    .truncate(c & 8 != 0)
                    .create(c & 16 != 0)
                    .create_new(c & 32 != 0)
                    .open(path)
                    .map_err(error)?;
                self.insert(Resource::File(f))
            }
            201 => {
                let dst = range(bank, b, c)?;
                self.file(a)?
                    .read(&mut bank[dst])
                    .map(|n| n as i64)
                    .map_err(error)
            }
            231 => {
                if d != 0 {
                    return Err(INVALID);
                }
                let dst = range(bank, b, c)?;
                let file = self.file(a)?;
                // A short read advances the file cursor, but never publishes a
                // partial record into the destination. The live bank bounds
                // the temporary allocation.
                let mut record = vec![0; dst.len()];
                match file.read_exact(&mut record) {
                    Ok(()) => {
                        bank[dst].copy_from_slice(&record);
                        Ok(c)
                    }
                    Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Err(CAPACITY),
                    Err(e) => Err(error(e)),
                }
            }
            202 => {
                let src = range(bank, b, c)?;
                self.file(a)?.write_all(&bank[src]).map_err(error)?;
                Ok(c)
            }
            203 => {
                let from = match c {
                    0 => SeekFrom::Start(u64::try_from(b).map_err(|_| INVALID)?),
                    1 => SeekFrom::Current(b),
                    2 => SeekFrom::End(b),
                    _ => return Err(INVALID),
                };
                i64::try_from(self.file(a)?.seek(from).map_err(error)?).map_err(|_| LIMIT)
            }
            204 => {
                self.file(a)?.flush().map_err(error)?;
                Ok(0)
            }
            205 => {
                self.resources.remove(&a).ok_or(BAD_HANDLE)?;
                Ok(0)
            }
            206 => {
                let m = metadata_bytes(fs::symlink_metadata(string(bank, a, b)?).map_err(error)?)?;
                output(bank, c, d, &m)
            }
            207 => {
                let m = metadata_bytes(self.file(a)?.metadata().map_err(error)?)?;
                output(bank, b, c, &m)
            }
            208 => {
                let path = string(bank, a, b)?;
                match c {
                    0 => fs::create_dir(path),
                    1 => fs::create_dir_all(path),
                    _ => return Err(INVALID),
                }
                .map_err(error)?;
                Ok(0)
            }
            209 => {
                let path = string(bank, a, b)?;
                let capacity = range(bank, c, d)?.len();
                let mut names = Vec::new();
                let mut required = 0usize;
                for e in fs::read_dir(path).map_err(error)? {
                    let s = e
                        .map_err(error)?
                        .file_name()
                        .into_string()
                        .map_err(|_| ENCODING)?;
                    required = required.checked_add(s.len() + 1).ok_or(LIMIT)?;
                    if required > capacity {
                        return Err(CAPACITY);
                    }
                    names.push(s);
                }
                names.sort_unstable();
                let mut bytes = Vec::with_capacity(required);
                for name in names {
                    bytes.extend_from_slice(name.as_bytes());
                    bytes.push(0);
                }
                output(bank, c, d, &bytes)
            }
            210 => {
                fs::remove_file(string(bank, a, b)?).map_err(error)?;
                Ok(0)
            }
            211 => {
                fs::remove_dir(string(bank, a, b)?).map_err(error)?;
                Ok(0)
            }
            212 => {
                let k = key(bank, a, b)?;
                let value = match self.env.get(&k) {
                    Some(Some(v)) => v.clone(),
                    Some(None) => return Err(NOT_FOUND),
                    None => std::env::var(k).map_err(|e| match e {
                        std::env::VarError::NotPresent => NOT_FOUND,
                        _ => ENCODING,
                    })?,
                };
                output(bank, c, d, value.as_bytes())
            }
            213 => {
                let k = key(bank, a, b)?;
                let v = string(bank, c, d)?;
                if k.len() + v.len() > 65536
                    || (!self.env.contains_key(&k) && self.env.len() >= 1024)
                {
                    return Err(LIMIT);
                }
                self.env.insert(k, Some(v));
                Ok(0)
            }
            214 => {
                let k = key(bank, a, b)?;
                if k.len() > 65536 || (!self.env.contains_key(&k) && self.env.len() >= 1024) {
                    return Err(LIMIT);
                }
                self.env.insert(k, None);
                Ok(0)
            }
            215 => {
                if d != 0 {
                    return Err(INVALID);
                }
                let r = range(bank, a, b)?;
                self.process(&bank[r], c, None)
            }
            216 => match self.resources.get(&a) {
                Some(Resource::Process { status, .. }) => Ok(*status),
                _ => Err(BAD_HANDLE),
            },
            217 | 218 => {
                let bytes = match self.resources.get(&a) {
                    Some(Resource::Process { stdout, stderr, .. }) => {
                        if op == 217 {
                            stdout
                        } else {
                            stderr
                        }
                    }
                    _ => return Err(BAD_HANDLE),
                };
                let offset = usize::try_from(b).map_err(|_| INVALID)?;
                let dst = range(bank, c, d)?;
                if offset > bytes.len() {
                    return Err(INVALID);
                }
                let len = dst.len().min(bytes.len() - offset);
                bank[dst.start..dst.start + len].copy_from_slice(&bytes[offset..offset + len]);
                Ok(len as i64)
            }
            219 => {
                self.file(a)?.sync_all().map_err(error)?;
                Ok(0)
            }
            220 => {
                self.file(a)?
                    .set_len(u64::try_from(b).map_err(|_| INVALID)?)
                    .map_err(error)?;
                Ok(0)
            }
            221 => {
                fs::rename(string(bank, a, b)?, string(bank, c, d)?).map_err(error)?;
                Ok(0)
            }
            222 => match self.resources.get(&a) {
                Some(Resource::Process { stdout, stderr, .. }) => match b {
                    0 => Ok(stdout.len() as i64),
                    1 => Ok(stderr.len() as i64),
                    _ => Err(INVALID),
                },
                _ => Err(BAD_HANDLE),
            },
            223 => {
                let manifest = range(bank, a, b)?;
                let desc = range(bank, c, 16)?;
                let offset =
                    i64::from_le_bytes(bank[desc.start..desc.start + 8].try_into().unwrap());
                let len = i64::from_le_bytes(bank[desc.start + 8..desc.end].try_into().unwrap());
                let input = range(bank, offset, len)?;
                self.process(&bank[manifest], d, Some(&bank[input]))
            }
            224 => {
                if c != 0 || d != 0 {
                    return Err(INVALID);
                }
                let dest = range(bank, a, b)?;
                crate::stdin_peek::read(&mut bank[dest])
                    .map(|n| n as i64)
                    .map_err(error)
            }
            225 | 226 => {
                if c != 0 || d != 0 {
                    return Err(INVALID);
                }
                let src = range(bank, a, b)?;
                if op == 225 {
                    io::stdout().lock().write_all(&bank[src])
                } else {
                    io::stderr().lock().write_all(&bank[src])
                }
                .map_err(error)?;
                Ok(b)
            }
            // Bytes a read of stdin can take without waiting: a resident tool
            // checks this between steps so a newer request interrupts the old one.
            230 => {
                if [a, b, c, d] != [0; 4] {
                    return Err(INVALID);
                }
                Ok(crate::stdin_peek::pending())
            }
            229 => {
                let bytes = crate::stdlib::fs_portable::copy_exclusive(
                    &string(bank, a, b)?,
                    &string(bank, c, d)?,
                )
                .map_err(error)?;
                i64::try_from(bytes).map_err(|_| LIMIT)
            }
            227 | 228 => {
                if [a, b, c, d] != [0; 4] {
                    return Err(INVALID);
                }
                if op == 227 {
                    io::stdout().lock().flush()
                } else {
                    io::stderr().lock().flush()
                }
                .map_err(error)?;
                Ok(0)
            }
            _ => Err(INVALID),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(io: &mut IoState, bank: &mut [u8], op: i64, args: [i64; 4]) -> i64 {
        io.invoke(op, args, bank).unwrap()
    }
    fn put(bank: &mut [u8], offset: i64, text: &[u8]) -> i64 {
        let pos = offset as usize;
        bank[pos..pos + text.len()].copy_from_slice(text);
        text.len() as i64
    }

    #[test]
    fn multiple_files_seek_and_metadata() {
        let dir = CaptureDir::create().unwrap();
        let p1 = dir.0.join("file1");
        let p2 = dir.0.join("file2");
        let mut bank = [0u8; 4096];
        let mut s = IoState::default();
        let n1 = put(&mut bank, 0, p1.to_str().unwrap().as_bytes());
        let n2 = put(&mut bank, 1024, p2.to_str().unwrap().as_bytes());
        let h1 = call(&mut s, &mut bank, 200, [0, n1, 35, 0]);
        let h2 = call(&mut s, &mut bank, 200, [1024, n2, 35, 0]);
        assert!(h1 > 0 && h2 > h1);
        assert_eq!(call(&mut s, &mut bank, 200, [0, n1, 35, 0]), EXISTS);
        put(&mut bank, 2048, &[0, 255, 3, 4, 5]);
        assert_eq!(call(&mut s, &mut bank, 202, [h1, 2048, 5, 0]), 5);
        assert_eq!(call(&mut s, &mut bank, 202, [h2, 2048, 1, 0]), 1);
        assert_eq!(call(&mut s, &mut bank, 204, [h1, 0, 0, 0]), 0);
        assert_eq!(call(&mut s, &mut bank, 219, [h1, 0, 0, 0]), 0);
        assert_eq!(call(&mut s, &mut bank, 203, [h1, -3, 2, 0]), 2);
        assert_eq!(call(&mut s, &mut bank, 201, [h1, 2055, 4, 0]), 3);
        assert_eq!(&bank[2055..2058], &[3, 4, 5]);
        assert_eq!(call(&mut s, &mut bank, 201, [h1, 2055, 4, 0]), 0);
        bank[2055..2059].fill(77);
        assert_eq!(call(&mut s, &mut bank, 203, [h1, 2, 0, 0]), 2);
        assert_eq!(call(&mut s, &mut bank, 231, [h1, 2055, 4, 0]), CAPACITY);
        assert_eq!(&bank[2055..2059], &[77; 4]);
        assert_eq!(call(&mut s, &mut bank, 203, [h1, 0, 1, 0]), 5);
        assert_eq!(call(&mut s, &mut bank, 203, [h1, 2, 0, 0]), 2);
        assert_eq!(call(&mut s, &mut bank, 231, [h1, 2055, 3, 0]), 3);
        assert_eq!(&bank[2055..2059], &[3, 4, 5, 77]);
        assert_eq!(call(&mut s, &mut bank, 207, [h1, 2070, 24, 0]), 24);
        assert_eq!(i64::from_le_bytes(bank[2070..2078].try_into().unwrap()), 1);
        assert_eq!(i64::from_le_bytes(bank[2078..2086].try_into().unwrap()), 5);
        assert_eq!(call(&mut s, &mut bank, 220, [h1, 2, 0, 0]), 0);
        assert_eq!(call(&mut s, &mut bank, 206, [0, n1, 2070, 24]), 24);
        assert_eq!(i64::from_le_bytes(bank[2078..2086].try_into().unwrap()), 2);
        assert_eq!(call(&mut s, &mut bank, 205, [h1, 0, 0, 0]), 0);
        assert_eq!(call(&mut s, &mut bank, 201, [h1, 2055, 1, 0]), BAD_HANDLE);
        assert_eq!(call(&mut s, &mut bank, 205, [h2, 0, 0, 0]), 0);
        let h3 = call(&mut s, &mut bank, 200, [0, n1, 1, 0]);
        assert!(h3 > h2);
        assert_eq!(
            call(&mut s, &mut bank, 201, [h3, i64::MAX, i64::MAX, 0]),
            INVALID
        );
        assert_eq!(call(&mut s, &mut bank, 205, [h3, 0, 0, 0]), 0);
        assert_eq!(call(&mut s, &mut bank, 210, [0, n1, 0, 0]), 0);
        assert_eq!(call(&mut s, &mut bank, 210, [1024, n2, 0, 0]), 0);
    }

    #[test]
    fn copy_is_exclusive_and_preserves_existing_file() {
        let dir = CaptureDir::create().unwrap();
        let source = dir.0.join("source");
        let target = dir.0.join("target");
        fs::write(&source, b"original").unwrap();
        let mut bank = [0; 4096];
        let mut state = IoState::default();
        let a = put(&mut bank, 0, source.to_str().unwrap().as_bytes());
        let b = put(&mut bank, 1024, target.to_str().unwrap().as_bytes());
        assert_eq!(call(&mut state, &mut bank, 229, [0, a, 1024, b]), 8);
        assert_eq!(fs::read(&target).unwrap(), b"original");
        fs::write(&target, b"keep").unwrap();
        assert_eq!(call(&mut state, &mut bank, 229, [0, a, 1024, b]), EXISTS);
        assert_eq!(call(&mut state, &mut bank, 229, [0, a, 0, a]), EXISTS);
        assert_eq!(fs::read(&target).unwrap(), b"keep");
        assert_eq!(fs::read(&source).unwrap(), b"original");
        fs::remove_file(source).unwrap();
        fs::remove_file(target).unwrap();
    }

    #[test]
    fn directories_and_env() {
        let dir = CaptureDir::create().unwrap();
        let sub = dir.0.join("child");
        let mut bank = [0; 4096];
        let mut s = IoState::default();
        let n = put(&mut bank, 0, sub.to_str().unwrap().as_bytes());
        assert_eq!(call(&mut s, &mut bank, 208, [0, n, 0, 0]), 0);
        let childfile = sub.join("one");
        fs::write(&childfile, b"test").unwrap();
        assert_eq!(call(&mut s, &mut bank, 209, [0, n, 1024, 3]), CAPACITY);
        assert_eq!(call(&mut s, &mut bank, 209, [0, n, 1024, 4]), 4);
        assert_eq!(&bank[1024..1028], b"one\0");
        fs::remove_file(childfile).unwrap();
        assert_eq!(call(&mut s, &mut bank, 211, [0, n, 0, 0]), 0);
        let k = put(&mut bank, 1024, b"MIKASA_TEST_ENV_OVERLAY");
        let v = put(&mut bank, 2048, b"a&b|c");
        assert_eq!(call(&mut s, &mut bank, 213, [1024, k, 2048, v]), 0);
        assert_eq!(call(&mut s, &mut bank, 212, [1024, k, 3000, 4]), CAPACITY);
        assert_eq!(call(&mut s, &mut bank, 212, [1024, k, 3000, 5]), 5);
        assert_eq!(&bank[3000..3005], b"a&b|c");
        assert_eq!(call(&mut s, &mut bank, 214, [1024, k, 0, 0]), 0);
        assert_eq!(call(&mut s, &mut bank, 212, [1024, k, 3000, 8]), NOT_FOUND);
    }

    #[test]
    fn fixture_child() {
        if let Ok(mode) = std::env::var("MIKASA_IO_FIXTURE_MODE") {
            if mode == "input" {
                let mut state = IoState::default();
                let mut bank = [0; 8];
                loop {
                    let n = call(&mut state, &mut bank, 224, [0, 8, 0, 0]);
                    assert!(n >= 0);
                    if n == 0 {
                        break;
                    }
                    assert_eq!(call(&mut state, &mut bank, 225, [0, n, 0, 0]), n);
                    assert_eq!(call(&mut state, &mut bank, 226, [0, n, 0, 0]), n);
                }
                assert_eq!(call(&mut state, &mut bank, 227, [0; 4]), 0);
                assert_eq!(call(&mut state, &mut bank, 228, [0; 4]), 0);
                return;
            }
            if mode == "sleep" {
                thread::sleep(Duration::from_secs(5));
            }
            if mode == "large" {
                for _ in 0..1025 {
                    std::io::stdout().write_all(&[b'x'; 8192]).unwrap();
                }
            }
            print!("child-out:{mode}");
            eprint!("child-err:{mode}");
            if mode == "fail" {
                std::process::exit(73);
            }
        }
    }

    #[test]
    fn subprocess_capture_and_timeout() {
        let exe = std::env::current_exe().unwrap();
        let test_module = module_path!()
            .split_once("::")
            .map_or(module_path!(), |(_, module)| module);
        let manifest = format!(
            "{}\0--exact\0{}::fixture_child\0--nocapture",
            exe.to_str().unwrap(),
            test_module
        );
        let mut bank = [0; 16384];
        let mut s = IoState::default();
        let m = put(&mut bank, 0, manifest.as_bytes());
        let k = put(&mut bank, 8192, b"MIKASA_IO_FIXTURE_MODE");
        for mode in ["a&b|c", "fail", "sleep", "large"] {
            let v = put(&mut bank, 9000, mode.as_bytes());
            assert_eq!(call(&mut s, &mut bank, 213, [8192, k, 9000, v]), 0);
            let start = Instant::now();
            let h = call(
                &mut s,
                &mut bank,
                215,
                [0, m, if mode == "sleep" { 100 } else { 3000 }, 0],
            );
            if mode == "sleep" {
                assert_eq!(h, TIMEOUT);
                assert!(start.elapsed() < Duration::from_secs(3));
                continue;
            }
            if mode == "large" {
                assert_eq!(h, LIMIT);
                continue;
            }
            assert!(h > 0, "process result={h}");
            assert_eq!(
                call(&mut s, &mut bank, 216, [h, 0, 0, 0]),
                if mode == "fail" { 73 } else { 0 }
            );
            // stdout buffered at failure is not guaranteed; stderr is immediate.
            let n = call(&mut s, &mut bank, 217, [h, 0, 10000, 2000]);
            assert_eq!(call(&mut s, &mut bank, 222, [h, 0, 0, 0]), n);
            if mode != "fail" {
                assert!(String::from_utf8_lossy(&bank[10000..10000 + n as usize])
                    .contains("child-out:a&b|c"));
            }
            let n = call(&mut s, &mut bank, 218, [h, 0, 12000, 2000]);
            assert!(String::from_utf8_lossy(&bank[12000..12000 + n as usize])
                .contains(&format!("child-err:{mode}")));
            assert_eq!(call(&mut s, &mut bank, 201, [h, 10000, 1, 0]), BAD_HANDLE);
            assert_eq!(call(&mut s, &mut bank, 205, [h, 0, 0, 0]), 0);
        }
        let v = put(&mut bank, 9000, b"input");
        assert_eq!(call(&mut s, &mut bank, 213, [8192, k, 9000, v]), 0);
        let bytes = [0, 255, 128, 10, 42, 23, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
        put(&mut bank, 4000, &bytes);
        bank[5000..5008].copy_from_slice(&4000i64.to_le_bytes());
        bank[5008..5016].copy_from_slice(&(bytes.len() as i64).to_le_bytes());
        assert_eq!(call(&mut s, &mut bank, 223, [0, m, 16380, 3000]), INVALID);
        assert_eq!(call(&mut s, &mut bank, 224, [-1, 1, 0, 0]), INVALID);
        assert_eq!(call(&mut s, &mut bank, 225, [16384, 1, 0, 0]), INVALID);
        assert_eq!(call(&mut s, &mut bank, 226, [0, -1, 0, 0]), INVALID);
        assert_eq!(call(&mut s, &mut bank, 227, [1, 0, 0, 0]), INVALID);
        assert_eq!(call(&mut s, &mut bank, 228, [0, 1, 0, 0]), INVALID);
        let h = call(&mut s, &mut bank, 223, [0, m, 5000, 3000]);
        assert!(h > 0, "input process result={h}");
        assert_eq!(call(&mut s, &mut bank, 216, [h, 0, 0, 0]), 0);
        let n = call(&mut s, &mut bank, 217, [h, 0, 10000, 2000]) as usize;
        assert!(bank[10000..10000 + n]
            .windows(bytes.len())
            .any(|x| x == bytes));
        let n = call(&mut s, &mut bank, 218, [h, 0, 12000, 2000]) as usize;
        assert_eq!(&bank[12000..12000 + n], bytes.as_slice());
        assert_eq!(call(&mut s, &mut bank, 205, [h, 0, 0, 0]), 0);
        assert_eq!(call(&mut s, &mut bank, 215, [0, m, 0, 0]), INVALID);
        assert!(s.invoke(299, [0; 4], &mut bank).is_err());
    }
}
