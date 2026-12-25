// Programmatic Mocida host binding shared by Astra and generated Rust.
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};
const HANDLE: i64 = -2;
const INVALID: i64 = -3;
const IO: i64 = -1;
const STATE: i64 = -7;
const LIMIT: i64 = -11;
const TIMEOUT: i64 = -12;
const MAX_WAIT: i64 = 120_000;
fn dim(n: i64) -> bool {
    (1..=8192).contains(&n)
}
fn rgb(n: i64) -> bool {
    (0..=0xffffff).contains(&n)
}
fn valid(s: &str) -> bool {
    s.len() <= 4096 && !s.contains('\0')
}

fn quote(s: &str) -> String {
    // MUI byte escapes keep text separate from the generated source.
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '$' => out.push_str("\\x24"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() => {
                use std::fmt::Write as _;
                if (ch as u32) <= 127 {
                    let _ = write!(out, "\\x{:02x}", ch as u32);
                } else {
                    out.push('\u{fffd}');
                }
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}
struct WorkDir(PathBuf);
impl WorkDir {
    fn new() -> std::io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        for _ in 0..64 {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("mikasa-uikit-{}-{n}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "UIKit directory collision",
        ))
    }
}
impl Drop for WorkDir {
    fn drop(&mut self) {
        // These are the only files we own. Never recursively delete a directory
        // or use a path supplied by the program for cleanup.
        let _ = fs::remove_file(self.0.join("app.mika"));
        let _ = fs::remove_file(self.0.join("capture.png"));
        let _ = fs::remove_dir(&self.0);
    }
}
struct Renderer {
    child: Child,
    dir: WorkDir,
}
impl Drop for Renderer {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
struct Tree {
    title: String,
    width: i64,
    height: i64,
    background: i64,
    body: String,
    declarations: String,
    count: usize,
    depth: usize,
    renderer: Option<Renderer>,
}
impl Tree {
    fn source(&self) -> String {
        format!("App() {{\n name: {}\n width: {}\n height: {}\n background: #{:06x}\n mainContent: UIKitRoot\n}}\nview UIKitRoot() {{\n{} Stack(orientation: vertical, gap: 12, padding: 16) {{\n{} }}\n}}\n",
                quote(&self.title),self.width,self.height,self.background,self.declarations,self.body)
    }
    fn ready(&self) -> bool {
        self.depth == 0 && self.count > 0
    }
    fn editable(&self) -> bool {
        self.renderer.is_none()
    }
}
fn binary() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("MUI_DEV_BIN") {
        return fs::canonicalize(path).ok().filter(|p| p.is_file());
    }
    let name = if cfg!(windows) {
        "mui-dev.exe"
    } else {
        "mui-dev"
    };
    if let Ok(exe) = std::env::current_exe() {
        if let Some(path) = exe.parent().map(|p| p.join(name)).filter(|p| p.is_file()) {
            return Some(path);
        }
    }
    if let Some(root) = std::env::var_os("MOCIDA_RS_DIR") {
        for profile in ["release", "debug"] {
            let path = PathBuf::from(&root).join("target").join(profile).join(name);
            if path.is_file() {
                return fs::canonicalize(path).ok();
            }
        }
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths).filter(|dir| dir.is_absolute()) {
            let path = dir.join(name);
            if path.is_file() {
                return fs::canonicalize(path).ok();
            }
        }
    }
    None
}
fn launch(tree: &Tree, shot: bool) -> std::io::Result<Renderer> {
    let host = binary().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "set MUI_DEV_BIN to the installed Mocida mui-dev renderer",
        )
    })?;
    let dir = WorkDir::new()?;
    let source = dir.0.join("app.mika");
    fs::write(&source, tree.source())?;
    let mut cmd = Command::new(host);
    cmd.arg(source)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit());
    if shot {
        cmd.env("MOCIDA_WINDOW_HIDDEN", "1")
            .env("MOCIDA_SHOT_FRAME", "8")
            .env("MOCIDA_SHOT_PATH", dir.0.join("capture.png"));
    }
    Ok(Renderer {
        child: cmd.spawn()?,
        dir,
    })
}
fn complete_png(path: &Path) -> bool {
    let Ok(mut f) = fs::File::open(path) else {
        return false;
    };
    let mut header = [0; 8];
    let mut end = [0; 12];
    f.read_exact(&mut header).is_ok()
        && header == *b"\x89PNG\r\n\x1a\n"
        && f.seek(SeekFrom::End(-12)).is_ok()
        && f.read_exact(&mut end).is_ok()
        && end == *b"\x00\x00\x00\x00IEND\xaeB\x60\x82"
}
#[derive(Default)]
pub(crate) struct UiState {
    windows: BTreeMap<i64, Tree>,
    next: i64,
}
impl UiState {
    pub(crate) fn create(&mut self, title: &str, width: i64, height: i64) -> i64 {
        if title.is_empty() || !valid(title) || !dim(width) || !dim(height) {
            return INVALID;
        }
        if self.windows.len() >= 16 {
            return LIMIT;
        }
        let Some(id) = self.next.checked_add(1) else {
            return LIMIT;
        };
        self.next = id;
        self.windows.insert(
            id,
            Tree {
                title: title.into(),
                width,
                height,
                background: 0x171b24,
                body: String::new(),
                declarations: String::new(),
                count: 0,
                depth: 0,
                renderer: None,
            },
        );
        id
    }
    pub(crate) fn widget(&mut self, id: i64, kind: i64, text: &str, a: i64, b: i64, c: i64) -> i64 {
        use std::fmt::Write as _;
        let Some(t) = self.windows.get_mut(&id) else {
            return HANDLE;
        };
        if !t.editable() {
            return STATE;
        }
        if t.count >= 256 {
            return LIMIT;
        }
        if !valid(text)
            || !match kind {
                1 => (1..=128).contains(&a) && rgb(b),
                2 | 3 | 5 | 6 => dim(a) && dim(b),
                4 => dim(a) && dim(b) && rgb(c),
                7 => (-1_000_000..=1_000_000).contains(&a),
                8 => (0..=1).contains(&a),
                9 => {
                    a < b
                        && (-1_000_000..=1_000_000).contains(&a)
                        && (-1_000_000..=1_000_000).contains(&b)
                        && (a..=b).contains(&c)
                }
                10 => (0..=256).contains(&a),
                11 => rgb(a),
                _ => false,
            }
        {
            return INVALID;
        }
        let asset;
        let text = if kind == 6 {
            let Ok(path) = fs::canonicalize(text) else {
                return INVALID;
            };
            if !path.is_file() {
                return INVALID;
            }
            asset = path
                .to_string_lossy()
                .trim_start_matches(r"\\?\")
                .replace('\\', "/");
            asset.as_str()
        } else {
            text
        };
        let s = quote(text);
        let n = t.count;
        match kind {
            1 => {
                let _ = writeln!(t.body, " Text({s}, size: {a}, color: #{b:06x})");
            }
            2 => {
                let _ = writeln!(t.body, " Button({s}, width: {a}, height: {b})");
            }
            3 => {
                let _ = writeln!(t.body, " Input(placeholder: {s}, width: {a}, height: {b})");
            }
            4 => {
                let _ = writeln!(
                    t.body,
                    " Rectangle(width: {a}, height: {b}, background: #{c:06x}, radius: 8)"
                );
            }
            5 => {
                let _ = writeln!(t.body, " TextArea({s}, width: {a}, height: {b})");
            }
            6 => {
                let _ = writeln!(t.body, " Image({s}, width: {a}, height: {b})");
            }
            7 => {
                let dollar = '$';
                let _ = writeln!(t.declarations, " mut count{n} = signal({a})");
                let _=writeln!(t.body," Stack(orientation: horizontal, gap: 12) {{\n Text({s}, size: 18, color: #eeeeee)\n Button(\"-\", onClick: {{ count{n} -= 1 }})\n Text(\"{dollar}{{count{n}}}\", size: 20, color: #ffffff)\n Button(\"+\", onClick: {{ count{n} += 1 }})\n }}");
            }
            8 => {
                let value = a == 1;
                let _ = writeln!(t.body," Stack(orientation: horizontal, gap: 12) {{\n Text({s}, size: 18, color: #eeeeee)\n Switch(value: {value})\n }}");
            }
            9 => {
                let _ = writeln!(t.declarations, " mut slider{n} = signal({c})");
                let _ = writeln!(t.body, " Slider(min: {a}, max: {b}, value: slider{n})");
            }
            10 => {
                let _ = writeln!(
                    t.body,
                    " Rectangle(width: {a}, height: {a}, background: #00000000)"
                );
            }
            11 => {
                let _ = writeln!(
                    t.body,
                    " Rectangle(width: 240, height: 1, background: #{a:06x})"
                );
            }
            _ => unreachable!(),
        }
        t.count += 1;
        0
    }
    pub(crate) fn begin(&mut self, id: i64, horizontal: bool, gap: i64, padding: i64) -> i64 {
        use std::fmt::Write as _;
        let Some(t) = self.windows.get_mut(&id) else {
            return HANDLE;
        };
        if !t.editable() {
            return STATE;
        }
        if t.count >= 256 || t.depth >= 16 {
            return LIMIT;
        }
        if !(0..=256).contains(&gap) || !(0..=256).contains(&padding) {
            return INVALID;
        }
        let d = if horizontal { "horizontal" } else { "vertical" };
        let _ = writeln!(
            t.body,
            " Stack(orientation: {d}, gap: {gap}, padding: {padding}) {{"
        );
        t.depth += 1;
        t.count += 1;
        0
    }
    pub(crate) fn end(&mut self, id: i64) -> i64 {
        let Some(t) = self.windows.get_mut(&id) else {
            return HANDLE;
        };
        if !t.editable() || t.depth == 0 {
            return STATE;
        }
        t.depth -= 1;
        t.body.push_str(" }\n");
        0
    }
    pub(crate) fn background(&mut self, id: i64, value: i64) -> i64 {
        let Some(t) = self.windows.get_mut(&id) else {
            return HANDLE;
        };
        if !t.editable() {
            return STATE;
        }
        if !rgb(value) {
            return INVALID;
        }
        t.background = value;
        0
    }
    pub(crate) fn show(&mut self, id: i64) -> i64 {
        let Some(t) = self.windows.get_mut(&id) else {
            return HANDLE;
        };
        if !t.ready() || !t.editable() {
            return STATE;
        }
        match launch(t, false) {
            Ok(r) => {
                t.renderer = Some(r);
                0
            }
            Err(e) => {
                eprintln!("UIKit: {e}");
                IO
            }
        }
    }
    pub(crate) fn wait(&mut self, id: i64, ms: i64) -> i64 {
        if !(0..=MAX_WAIT).contains(&ms) {
            return INVALID;
        }
        let Some(t) = self.windows.get_mut(&id) else {
            return HANDLE;
        };
        let Some(r) = &mut t.renderer else {
            return STATE;
        };
        let deadline = Instant::now() + Duration::from_millis(ms as u64);
        loop {
            match r.child.try_wait() {
                Ok(Some(s)) => return s.code().map(i64::from).unwrap_or(IO),
                Ok(None) if Instant::now() >= deadline => return TIMEOUT,
                Ok(None) => thread::sleep(Duration::from_millis(10)),
                Err(_) => return IO,
            }
        }
    }
    pub(crate) fn close(&mut self, id: i64) -> i64 {
        if self.windows.remove(&id).is_some() {
            0
        } else {
            HANDLE
        }
    }
    pub(crate) fn capture(&mut self, id: i64, path: &str, ms: i64) -> i64 {
        if !valid(path) || path.is_empty() || !(100..=MAX_WAIT).contains(&ms) {
            return INVALID;
        }
        let Some(t) = self.windows.get(&id) else {
            return HANDLE;
        };
        if !t.ready() || !t.editable() {
            return STATE;
        }
        let path = Path::new(path);
        if path.exists() {
            return STATE;
        }
        let mut r = match launch(t, true) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("UIKit: {e}");
                return IO;
            }
        };
        let shot = r.dir.0.join("capture.png");
        let deadline = Instant::now() + Duration::from_millis(ms as u64);
        loop {
            if complete_png(&shot) {
                let mut dst = match fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(path)
                {
                    Ok(f) => f,
                    Err(_) => return IO,
                };
                let result = fs::File::open(&shot)
                    .and_then(|mut src| std::io::copy(&mut src, &mut dst))
                    .and_then(|_| dst.flush());
                if result.is_err() {
                    drop(dst);
                    let _ = fs::remove_file(path);
                    return IO;
                }
                return 0;
            }
            match r.child.try_wait() {
                Ok(Some(_)) | Err(_) => return IO,
                Ok(None) if Instant::now() >= deadline => return TIMEOUT,
                Ok(None) => thread::sleep(Duration::from_millis(20)),
            }
        }
    }
    pub(crate) fn status(&mut self, id: i64) -> i64 {
        let Some(t) = self.windows.get_mut(&id) else {
            return HANDLE;
        };
        match &mut t.renderer {
            None => 0,
            Some(r) => match r.child.try_wait() {
                Ok(None) => 1,
                Ok(Some(s)) if s.success() => 2,
                _ => IO,
            },
        }
    }
}

fn with_ui<T>(f: impl FnOnce(&mut UiState) -> T) -> T {
    // UI handles belong to the creating thread. A normal thread exit drops
    // the state and reaps its renderer(s) even if close was omitted.
    thread_local! { static SHARED: std::cell::RefCell<UiState> = std::cell::RefCell::new(UiState::default()); }
    SHARED.with(|state| f(&mut state.borrow_mut()))
}
#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub handle: i64,
    _thread: std::marker::PhantomData<std::rc::Rc<()>>,
}
#[allow(non_snake_case)]
impl Window {
    pub fn new(title: impl AsRef<str>, width: i64, height: i64) -> Self {
        Self {
            handle: with_ui(|ui| ui.create(title.as_ref(), width, height)),
            _thread: std::marker::PhantomData,
        }
    }
    pub fn status(&self) -> i64 {
        if self.handle < 0 {
            self.handle
        } else {
            with_ui(|ui| ui.status(self.handle))
        }
    }
    pub fn valid(&self) -> bool {
        self.status() >= 0
    }
    pub fn background(&self, color: i64) -> i64 {
        with_ui(|ui| ui.background(self.handle, color))
    }
    pub fn text(&self, text: impl AsRef<str>, size: i64, color: i64) -> i64 {
        with_ui(|ui| ui.widget(self.handle, 1, text.as_ref(), size, color, 0))
    }
    pub fn button(&self, text: impl AsRef<str>, width: i64, height: i64) -> i64 {
        with_ui(|ui| ui.widget(self.handle, 2, text.as_ref(), width, height, 0))
    }
    pub fn input(&self, text: impl AsRef<str>, width: i64, height: i64) -> i64 {
        with_ui(|ui| ui.widget(self.handle, 3, text.as_ref(), width, height, 0))
    }
    pub fn rectangle(&self, width: i64, height: i64, color: i64) -> i64 {
        with_ui(|ui| ui.widget(self.handle, 4, "", width, height, color))
    }
    pub fn textArea(&self, text: impl AsRef<str>, width: i64, height: i64) -> i64 {
        with_ui(|ui| ui.widget(self.handle, 5, text.as_ref(), width, height, 0))
    }
    pub fn image(&self, path: impl AsRef<str>, width: i64, height: i64) -> i64 {
        with_ui(|ui| ui.widget(self.handle, 6, path.as_ref(), width, height, 0))
    }
    pub fn counter(&self, text: impl AsRef<str>, initial: i64) -> i64 {
        with_ui(|ui| ui.widget(self.handle, 7, text.as_ref(), initial, 0, 0))
    }
    pub fn toggle(&self, text: impl AsRef<str>, checked: bool) -> i64 {
        with_ui(|ui| ui.widget(self.handle, 8, text.as_ref(), i64::from(checked), 0, 0))
    }
    pub fn slider(&self, min: i64, max: i64, value: i64) -> i64 {
        with_ui(|ui| ui.widget(self.handle, 9, "", min, max, value))
    }
    pub fn spacer(&self, length: i64) -> i64 {
        with_ui(|ui| ui.widget(self.handle, 10, "", length, 0, 0))
    }
    pub fn divider(&self, color: i64) -> i64 {
        with_ui(|ui| ui.widget(self.handle, 11, "", color, 0, 0))
    }
    pub fn beginStack(&self, horizontal: bool, gap: i64, padding: i64) -> i64 {
        with_ui(|ui| ui.begin(self.handle, horizontal, gap, padding))
    }
    pub fn endStack(&self) -> i64 {
        with_ui(|ui| ui.end(self.handle))
    }
    pub fn show(&self) -> i64 {
        with_ui(|ui| ui.show(self.handle))
    }
    pub fn wait(&self, timeout: i64) -> i64 {
        with_ui(|ui| ui.wait(self.handle, timeout))
    }
    pub fn capture(&self, path: impl AsRef<str>, timeout: i64) -> i64 {
        with_ui(|ui| ui.capture(self.handle, path.as_ref(), timeout))
    }
    pub fn close(&self) -> i64 {
        with_ui(|ui| ui.close(self.handle))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn handles_and_escaped_literals() {
        let mut u = UiState::default();
        let id = u.create("A", 480, 320);
        assert!(id > 0);
        let literal = format!("x\") {{ Text(\"bad {}{{count0}}", '$');
        assert_eq!(u.widget(id, 1, &literal, 18, 0xffffff, 0), 0);
        assert_eq!(u.begin(id, true, 8, 4), 0);
        assert_eq!(u.widget(id, 7, "Count", 0, 0, 0), 0);
        assert_eq!(u.show(id), STATE);
        assert_eq!(u.end(id), 0);
        assert_eq!(u.end(id), STATE);
        let source = u.windows[&id].source();
        assert!(source.contains("\\x24{count0}"));
        assert!(source.contains("onClick:"));
        assert_eq!(u.widget(id, 4, "", -1, 10, 0), INVALID);
        assert_eq!(u.close(id), 0);
        assert_eq!(u.status(id), HANDLE);
    }
}
