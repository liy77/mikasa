// Programmatic Mocida host binding shared by Astra and generated Rust.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};
// Validated programmatic properties for actual MUI runtime controls. No raw
// source, expressions, callbacks or property identifiers enter from the caller.
use serde_json::{Map, Value};
use std::fmt::Write as _;

fn widget_kind(kind: &str, container: bool) -> bool {
    if container {
        matches!(
            kind,
            "Stack"
                | "HStack"
                | "VStack"
                | "Grid"
                | "Scroll"
                | "ListView"
                | "GridView"
                | "Rectangle"
                | "Glass"
                | "Dialog"
                | "Popup"
                | "TabBar"
                | "SegmentedControl"
                | "NavBar"
        )
    } else {
        matches!(
            kind,
            "Text"
                | "Button"
                | "Input"
                | "TextArea"
                | "Checkbox"
                | "RadioButton"
                | "Switch"
                | "Slider"
                | "ProgressBar"
                | "Spinner"
                | "Image"
                | "Icon"
                | "Rectangle"
                | "TabItem"
                | "Segment"
                | "NavItem"
        )
    }
}
fn allowed(kind: &str, name: &str) -> bool {
    if matches!(name, "id" | "width" | "height" | "x" | "y" | "opacity") {
        return true;
    }
    match kind {
        "Stack" | "HStack" | "VStack" => matches!(
            name,
            "orientation"
                | "gap"
                | "padding"
                | "align"
                | "justify"
                | "wrap"
                | "rowGap"
                | "columnGap"
                | "paddingLeft"
                | "paddingRight"
                | "paddingTop"
                | "paddingBottom"
        ),
        "Rectangle" | "Popup" => matches!(
            name,
            "background"
                | "radius"
                | "borderColor"
                | "borderWidth"
                | "padding"
                | "gap"
                | "zIndex"
                | "visible"
        ),
        "Glass" => matches!(
            name,
            "background"
                | "radius"
                | "tint"
                | "tintOpacity"
                | "blur"
                | "refraction"
                | "noise"
                | "padding"
                | "gap"
                | "orientation"
                | "align"
                | "justify"
                | "visible"
        ),
        "Dialog" => matches!(
            name,
            "cardWidth"
                | "cardHeight"
                | "cardColor"
                | "backdropColor"
                | "radius"
                | "dismissOnBackdrop"
                | "visible"
        ),
        "Grid" => matches!(name, "columns" | "gap" | "cellHeight"),
        "Scroll" => matches!(
            name,
            "direction"
                | "gap"
                | "wheelSpeed"
                | "dragScroll"
                | "scrollbar"
                | "scrollbarColor"
                | "scrollbarTrackColor"
                | "scrollbarWidth"
        ),
        "ListView" => name == "itemHeight",
        "GridView" => matches!(name, "columns" | "cellWidth" | "cellHeight"),
        "Text" => matches!(
            name,
            "size" | "fontSize" | "color" | "fontFamily" | "weight" | "textAlign"
        ),
        "Button" => matches!(
            name,
            "size"
                | "fontSize"
                | "background"
                | "hoverBackground"
                | "textColor"
                | "radius"
                | "borderWidth"
                | "fontFamily"
                | "weight"
                | "textAlign"
                | "enabled"
                | "cursor"
        ),
        "Input" => matches!(
            name,
            "value"
                | "placeholder"
                | "size"
                | "fontSize"
                | "fontFamily"
                | "background"
                | "textColor"
                | "placeholderColor"
                | "caretColor"
                | "selectionColor"
                | "borderColor"
                | "borderColorFocused"
                | "borderWidth"
                | "radius"
                | "padding"
                | "maxLength"
                | "password"
                | "autofocus"
        ),
        "TextArea" => matches!(
            name,
            "value"
                | "placeholder"
                | "size"
                | "fontSize"
                | "fontFamily"
                | "background"
                | "textColor"
                | "selectionColor"
                | "borderColor"
                | "borderWidth"
                | "radius"
                | "padding"
                | "maxLength"
                | "lineSpacing"
                | "lineNumbers"
                | "cursor"
                | "highlight"
                | "wrap"
        ),
        "Checkbox" => matches!(
            name,
            "value"
                | "size"
                | "background"
                | "checkColor"
                | "borderColor"
                | "borderWidth"
                | "radius"
                | "labelSize"
                | "textColor"
        ),
        "RadioButton" => matches!(
            name,
            "selected"
                | "group"
                | "size"
                | "boxColor"
                | "dotColor"
                | "borderColor"
                | "borderWidth"
                | "labelSize"
                | "textColor"
                | "enabled"
        ),
        "Switch" => matches!(
            name,
            "value"
                | "onColor"
                | "offColor"
                | "knobColor"
                | "borderColor"
                | "borderWidth"
                | "labelSize"
                | "textColor"
        ),
        "Slider" => matches!(
            name,
            "min"
                | "max"
                | "value"
                | "trackColor"
                | "fillColor"
                | "knobColor"
                | "trackHeight"
                | "knobRadius"
        ),
        "ProgressBar" => matches!(
            name,
            "value" | "max" | "trackColor" | "fillColor" | "radius" | "indeterminate"
        ),
        "Spinner" => matches!(name, "radius" | "color" | "thickness" | "speed"),
        "Image" => matches!(name, "fillMode" | "radius"),
        "Icon" => matches!(name, "glyph" | "fontFamily" | "size" | "tint" | "fallback"),
        "TabBar" | "SegmentedControl" => matches!(
            name,
            "selected"
                | "background"
                | "selectedColor"
                | "selectedBackground"
                | "textColor"
                | "selectedTextColor"
                | "borderColor"
                | "borderWidth"
                | "radius"
                | "iconSize"
                | "fontSize"
        ),
        "NavBar" => matches!(
            name,
            "brand"
                | "selected"
                | "background"
                | "titleColor"
                | "textColor"
                | "selectedTextColor"
                | "fontSize"
                | "brandSize"
                | "fontFamily"
                | "borderColor"
                | "borderWidth"
        ),
        "TabItem" | "Segment" => matches!(name, "symbol" | "icon"),
        "NavItem" => name == "value",
        _ => false,
    }
}
fn asset(s: &str) -> Option<String> {
    let path = std::fs::canonicalize(s).ok()?;
    if !path.is_file() {
        return None;
    }
    Some(
        path.to_str()?
            .trim_start_matches(r"\\?\")
            .replace('\\', "/"),
    )
}
fn enum_token(name: &str, value: &str) -> bool {
    match name {
        "orientation" => matches!(value, "horizontal" | "vertical"),
        "direction" => matches!(value, "horizontal" | "vertical" | "both"),
        "align" => matches!(value, "start" | "center" | "end" | "stretch"),
        "justify" => matches!(value, "start" | "center" | "end" | "spaceBetween"),
        "textAlign" => matches!(value, "left" | "center" | "right"),
        "weight" => matches!(value, "normal" | "bold" | "light" | "medium" | "semibold"),
        "cursor" => matches!(value, "default" | "pointer" | "text"),
        "fillMode" => matches!(
            value,
            "none"
                | "stretch"
                | "scale"
                | "tile"
                | "center"
                | "fit"
                | "fitwidth"
                | "fitheight"
                | "cover"
        ),
        _ => false,
    }
}
fn color_prop(name: &str) -> bool {
    name.ends_with("Color")
        || matches!(
            name,
            "color"
                | "background"
                | "hoverBackground"
                | "selectedBackground"
                | "borderColorFocused"
                | "tint"
        )
}
fn rgba(value: &Value) -> Option<String> {
    if let Some(n) = value.as_u64().filter(|&n| n <= 0xffffff) {
        return Some(format!("#{n:06x}"));
    }
    let s = value.as_str()?;
    let h = s.strip_prefix('#')?;
    if matches!(h.len(), 6 | 8) && h.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(s.to_owned())
    } else {
        None
    }
}
fn render_property(kind: &str, name: &str, value: &Value) -> Option<String> {
    if kind == "TextArea" && name == "wrap" {
        let v = value.as_str()?;
        return matches!(v, "word" | "none" | "char").then(|| v.to_owned());
    }
    if name == "highlight" {
        let v = value.as_str()?;
        return (valid(v) && v.len() <= 64).then(|| quote(v));
    }
    if color_prop(name) {
        return rgba(value);
    }
    if matches!(
        name,
        "orientation"
            | "direction"
            | "align"
            | "justify"
            | "textAlign"
            | "weight"
            | "cursor"
            | "fillMode"
    ) {
        let token = value.as_str()?;
        return enum_token(name, token).then(|| token.to_owned());
    }
    if matches!(
        name,
        "id" | "fontFamily"
            | "placeholder"
            | "group"
            | "glyph"
            | "symbol"
            | "brand"
            | "icon"
            | "fallback"
    ) || name == "value" && matches!(kind, "Input" | "TextArea" | "NavItem")
    {
        let s = value.as_str()?;
        if !valid(s) {
            return None;
        }
        if name == "id"
            && (s.is_empty()
                || s.len() > 128
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
        {
            return None;
        }
        if matches!(name, "icon" | "fallback") {
            return Some(quote(&asset(s)?));
        }
        return Some(quote(s));
    }
    if matches!(
        name,
        "wrap"
            | "dragScroll"
            | "scrollbar"
            | "dismissOnBackdrop"
            | "visible"
            | "enabled"
            | "password"
            | "autofocus"
            | "indeterminate"
            | "lineNumbers"
    ) || (matches!(kind, "Checkbox" | "Switch") && name == "value")
        || (kind == "RadioButton" && name == "selected")
    {
        return Some(value.as_bool()?.to_string());
    }
    let n = value.as_f64()?;
    if !n.is_finite() {
        return None;
    }
    let valid = match name {
        "width" | "height" | "cardWidth" | "cardHeight" | "cellWidth" | "cellHeight"
        | "itemHeight" => (1.0..=8192.0).contains(&n),
        "columns" => (1.0..=64.0).contains(&n) && n.fract() == 0.0,
        "opacity" | "tintOpacity" => (0.0..=1.0).contains(&n),
        "x" | "y" | "zIndex" => (-8192.0..=8192.0).contains(&n),
        "min" | "max" | "value" => (-1000000.0..=1000000.0).contains(&n),
        "size" | "fontSize" | "labelSize" | "iconSize" => (1.0..=128.0).contains(&n),
        "selected" => (0.0..=63.0).contains(&n) && n.fract() == 0.0,
        "maxLength" => (1.0..=4096.0).contains(&n) && n.fract() == 0.0,
        _ => (0.0..=256.0).contains(&n),
    };
    valid.then(|| value.to_string())
}
fn element_props(kind: &str, props: &str) -> Option<Map<String, Value>> {
    if props.len() > 16384 {
        return None;
    }
    let Value::Object(map) = serde_json::from_str(props).ok()? else {
        return None;
    };
    if map.len() > 32
        || map.iter().any(|(name, value)| {
            name != "eventId"
                && (!allowed(kind, name) || render_property(kind, name, value).is_none())
        })
    {
        return None;
    }
    Some(map)
}
fn content_argument(kind: &str, label: &str) -> Option<String> {
    if !valid(label) {
        return None;
    }
    if kind == "Image" {
        return Some(quote(&asset(label)?));
    }
    if kind == "Icon" && !label.is_empty() {
        return Some(quote(label));
    }
    if matches!(
        kind,
        "Text"
            | "Button"
            | "Checkbox"
            | "RadioButton"
            | "Switch"
            | "TextArea"
            | "TabItem"
            | "Segment"
            | "NavItem"
    ) {
        return Some(quote(label));
    }
    if kind == "Input" && !label.is_empty() {
        return None;
    }
    label.is_empty().then(String::new)
}
fn prop_string(kind: &str, props: &Map<String, Value>) -> Option<String> {
    let mut out = String::new();
    for (name, value) in props {
        if name == "eventId" {
            continue;
        }
        if !out.is_empty() {
            out.push_str(", ");
        }
        write!(&mut out, "{name}: {}", render_property(kind, name, value)?).ok()?;
    }
    Some(out)
}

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
    events: Option<mpsc::Receiver<(i64, i64)>>,
    dropped: Arc<AtomicU64>,
    reader: Option<thread::JoinHandle<()>>,
}
impl Drop for Renderer {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        // Do not block close if the host inherited a stdout descriptor into another process.
        if let Some(reader) = self.reader.take().filter(|r| r.is_finished()) {
            let _ = reader.join();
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
    timers: String,
    parents: Vec<String>,
    ids: BTreeSet<String>,
    event_ids: BTreeSet<i64>,
    last_event: i64,
    count: usize,
    depth: usize,
    renderer: Option<Renderer>,
}
impl Tree {
    fn source(&self) -> String {
        format!("App() {{\n name: {}\n width: {}\n height: {}\n background: #{:06x}\n mainContent: UIKitRoot\n}}\nview UIKitRoot() {{\n{}{} Stack(orientation: vertical, gap: 12, padding: 16) {{\n{} }}\n}}\n",
                quote(&self.title),self.width,self.height,self.background,self.declarations,self.timers,self.body)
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
        .stdout(if shot { Stdio::null() } else { Stdio::piped() })
        .stderr(Stdio::inherit());
    if shot {
        cmd.env("MOCIDA_WINDOW_HIDDEN", "1")
            .env("MOCIDA_SHOT_FRAME", "8")
            .env("MOCIDA_SHOT_PATH", dir.0.join("capture.png"));
    }
    let mut child = cmd.spawn()?;
    let dropped = Arc::new(AtomicU64::new(0));
    let (events, reader) = if let Some(stdout) = child.stdout.take() {
        let (tx, rx) = mpsc::sync_channel(256);
        let dropped_thread = dropped.clone();
        let expected = tree.event_ids.clone();
        let reader = thread::spawn(move || {
            let mut input = BufReader::new(stdout);
            let mut oversized = false;
            loop {
                let mut line = Vec::new();
                let Ok(size) = (&mut input).take(4097).read_until(b'\n', &mut line) else {
                    break;
                };
                if size == 0 {
                    break;
                }
                let complete = line.last() == Some(&b'\n');
                if oversized || !complete || size > 4096 {
                    oversized = !complete;
                    continue;
                }
                let Ok(line) = std::str::from_utf8(&line) else {
                    continue;
                };
                let Some((id, value)) = line
                    .trim_end_matches(['\r', '\n'])
                    .strip_prefix("__MIKASA_UI_EVENT__:")
                    .and_then(|s| s.split_once(':'))
                else {
                    continue;
                };
                let (Ok(id), Ok(value)) = (id.parse::<i64>(), value.parse::<i64>()) else {
                    continue;
                };
                if !expected.contains(&id) {
                    continue;
                }
                match tx.try_send((id, value)) {
                    Ok(()) => {}
                    Err(mpsc::TrySendError::Full(_)) => {
                        dropped_thread.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(mpsc::TrySendError::Disconnected(_)) => break,
                }
            }
        });
        (Some(rx), Some(reader))
    } else {
        (None, None)
    };
    Ok(Renderer {
        child,
        dir,
        events,
        dropped,
        reader,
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
                timers: String::new(),
                parents: Vec::new(),
                ids: BTreeSet::new(),
                event_ids: BTreeSet::new(),
                last_event: 0,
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
        if t.parents
            .last()
            .is_some_and(|p| matches!(p.as_str(), "TabBar" | "SegmentedControl" | "NavBar"))
        {
            return STATE;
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
                let _ = writeln!(t.body, " TextArea(value: {s}, width: {a}, height: {b})");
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
        if t.parents
            .last()
            .is_some_and(|p| matches!(p.as_str(), "TabBar" | "SegmentedControl" | "NavBar"))
        {
            return STATE;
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
        t.parents.push("Stack".into());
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
        t.parents.pop();
        t.body.push_str(" }\n");
        0
    }
    pub(crate) fn element(
        &mut self,
        id: i64,
        kind: &str,
        label: &str,
        properties: &str,
        container: bool,
    ) -> i64 {
        let Some(t) = self.windows.get_mut(&id) else {
            return HANDLE;
        };
        if !t.editable() {
            return STATE;
        }
        if t.count >= 256 || (container && t.depth >= 16) {
            return LIMIT;
        }
        if !widget_kind(kind, container) {
            return INVALID;
        }
        let required_parent = match kind {
            "TabItem" => Some("TabBar"),
            "Segment" => Some("SegmentedControl"),
            "NavItem" => Some("NavBar"),
            _ => None,
        };
        let parent = t.parents.last().map(String::as_str);
        if (required_parent.is_some()
            || parent.is_some_and(|p| matches!(p, "TabBar" | "SegmentedControl" | "NavBar")))
            && required_parent != parent
        {
            return STATE;
        }
        let raw_label = label;
        let Some(mut label) = content_argument(kind, label) else {
            return INVALID;
        };
        let Some(mut props) = element_props(kind, properties) else {
            return INVALID;
        };
        if kind == "TextArea" {
            if !raw_label.is_empty() && !props.contains_key("value") {
                props.insert("value".into(), Value::String(raw_label.into()));
            }
            label.clear();
        }
        if kind == "Text" {
            if let Some(size) = props.remove("fontSize") {
                props.entry("size".to_owned()).or_insert(size);
            }
        }
        let ui_id = props.get("id").and_then(Value::as_str).map(str::to_owned);
        if ui_id.as_ref().is_some_and(|s| t.ids.contains(s)) {
            return INVALID;
        }
        let event = match props.remove("eventId") {
            Some(v) => match v.as_i64() {
                Some(n)
                    if (1..=i64::from(i32::MAX)).contains(&n)
                        && !t.event_ids.contains(&n)
                        && matches!(kind, "Button" | "Slider" | "TabBar" | "SegmentedControl") =>
                {
                    Some(n)
                }
                _ => return INVALID,
            },
            None => None,
        };
        if kind == "Slider" {
            let min = props.get("min").and_then(Value::as_f64).unwrap_or(0.0);
            let max = props.get("max").and_then(Value::as_f64).unwrap_or(100.0);
            let val = props.get("value").and_then(Value::as_f64).unwrap_or(min);
            if min >= max
                || val < min
                || val > max
                || event.is_some() && [min, max, val].iter().any(|v| v.fract() != 0.0)
            {
                return INVALID;
            }
        }
        if kind == "ProgressBar" {
            let max = props.get("max").and_then(Value::as_f64).unwrap_or(1.0);
            let val = props.get("value").and_then(Value::as_f64).unwrap_or(0.0);
            if max <= 0.0 || val < 0.0 || val > max {
                return INVALID;
            }
        }
        let mut event_props = String::new();
        let mut declarations = String::new();
        let mut timer = String::new();
        if let Some(event) = event {
            if kind == "Button" {
                event_props = format!("onClick: {{ println!(\"__MIKASA_UI_EVENT__:{event}:1\") }}");
            } else {
                let field = if kind == "Slider" {
                    "value"
                } else {
                    "selected"
                };
                let initial = props
                    .remove(field)
                    .and_then(|v| v.as_f64())
                    .unwrap_or_else(|| props.get("min").and_then(Value::as_f64).unwrap_or(0.0))
                    as i32;
                let sig = format!("mika_ui_value_{}", t.count);
                let old = format!("mika_ui_previous_{}", t.count);
                declarations =
                    format!(" mut {sig} = signal({initial})\n mut {old} = signal({initial})\n");
                event_props = format!("{field}: {sig}, onChange: {{ |v| {sig} = v }}");
                timer=format!(" Timer(interval: 50, onTick: {{ if {sig} != {old} {{ println!(\"__MIKASA_UI_EVENT__:{event}:{{}}\", {sig}); {old} = {sig} }} }})\n");
            }
        }
        let Some(properties) = prop_string(kind, &props) else {
            return INVALID;
        };
        let args = [label.as_str(), properties.as_str(), event_props.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        t.body.push_str(&format!(
            " {kind}({args}){}\n",
            if container { " {" } else { "" }
        ));
        t.declarations.push_str(&declarations);
        t.timers.push_str(&timer);
        t.count += 1;
        if let Some(ui_id) = ui_id {
            t.ids.insert(ui_id);
        }
        if let Some(event) = event {
            t.event_ids.insert(event);
        }
        if container {
            t.depth += 1;
            t.parents.push(kind.into());
        }
        0
    }
    pub(crate) fn convenience(
        &mut self,
        id: i64,
        kind: i64,
        label: &str,
        [a, b, c, d]: [i64; 4],
    ) -> i64 {
        use serde_json::json;
        let (kind, props, container) = match kind {
            1 if (0..=1).contains(&a) => ("Checkbox", json!({"value":a==1}), false),
            2 => (
                "ProgressBar",
                json!({"value":a,"max":b,"width":c,"height":d}),
                false,
            ),
            3 => ("Spinner", json!({"radius":a,"color":b}), false),
            4 => ("Button", json!({"width":a,"height":b,"eventId":c}), false),
            5 => (
                "Slider",
                json!({"min":a,"max":b,"value":c,"eventId":d}),
                false,
            ),
            6 => ("Grid", json!({"columns":a,"gap":b,"cellHeight":c}), true),
            7 => ("Scroll", json!({"width":a,"height":b,"gap":c}), true),
            8 => (
                "ListView",
                json!({"width":a,"height":b,"itemHeight":c}),
                true,
            ),
            9 => (
                "TabBar",
                json!({"width":a,"height":b,"selected":c,"eventId":d}),
                true,
            ),
            10 => ("TabItem", json!({}), false),
            _ => return INVALID,
        };
        self.element(id, kind, label, &props.to_string(), container)
    }
    pub(crate) fn poll_event(&mut self, id: i64, timeout: i64) -> i64 {
        if !(0..=MAX_WAIT).contains(&timeout) {
            return INVALID;
        }
        let Some(t) = self.windows.get_mut(&id) else {
            return HANDLE;
        };
        let Some(receiver) = t.renderer.as_ref().and_then(|r| r.events.as_ref()) else {
            return STATE;
        };
        let event = if timeout == 0 {
            receiver.try_recv().ok()
        } else {
            receiver
                .recv_timeout(Duration::from_millis(timeout as u64))
                .ok()
        };
        if let Some((event, value)) = event {
            t.last_event = value;
            event
        } else {
            0
        }
    }
    pub(crate) fn event_value(&self, id: i64) -> i64 {
        self.windows
            .get(&id)
            .map(|t| t.last_event)
            .unwrap_or(HANDLE)
    }
    pub(crate) fn event_dropped(&self, id: i64) -> i64 {
        self.windows
            .get(&id)
            .and_then(|t| t.renderer.as_ref())
            .map(|r| r.dropped.load(Ordering::Relaxed).min(i64::MAX as u64) as i64)
            .unwrap_or(STATE)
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
    pub fn checkbox(&self, label: impl AsRef<str>, checked: bool) -> i64 {
        with_ui(|ui| {
            ui.convenience(
                self.handle,
                1,
                label.as_ref(),
                [i64::from(checked), 0, 0, 0],
            )
        })
    }
    pub fn progress(&self, value: i64, max: i64, width: i64, height: i64) -> i64 {
        with_ui(|ui| ui.convenience(self.handle, 2, "", [value, max, width, height]))
    }
    pub fn spinner(&self, radius: i64, color: i64) -> i64 {
        with_ui(|ui| ui.convenience(self.handle, 3, "", [radius, color, 0, 0]))
    }
    pub fn buttonEvent(
        &self,
        label: impl AsRef<str>,
        width: i64,
        height: i64,
        eventId: i64,
    ) -> i64 {
        with_ui(|ui| ui.convenience(self.handle, 4, label.as_ref(), [width, height, eventId, 0]))
    }
    pub fn sliderEvent(&self, min: i64, max: i64, value: i64, eventId: i64) -> i64 {
        with_ui(|ui| ui.convenience(self.handle, 5, "", [min, max, value, eventId]))
    }
    pub fn beginGrid(&self, columns: i64, gap: i64, cellHeight: i64) -> i64 {
        with_ui(|ui| ui.convenience(self.handle, 6, "", [columns, gap, cellHeight, 0]))
    }
    pub fn beginScroll(&self, width: i64, height: i64, gap: i64) -> i64 {
        with_ui(|ui| ui.convenience(self.handle, 7, "", [width, height, gap, 0]))
    }
    pub fn beginList(&self, width: i64, height: i64, itemHeight: i64) -> i64 {
        with_ui(|ui| ui.convenience(self.handle, 8, "", [width, height, itemHeight, 0]))
    }
    pub fn beginTabs(&self, width: i64, height: i64, selected: i64, eventId: i64) -> i64 {
        with_ui(|ui| ui.convenience(self.handle, 9, "", [width, height, selected, eventId]))
    }
    pub fn tab(&self, label: impl AsRef<str>) -> i64 {
        with_ui(|ui| ui.convenience(self.handle, 10, label.as_ref(), [0, 0, 0, 0]))
    }
    pub fn widget(
        &self,
        kind: impl AsRef<str>,
        label: impl AsRef<str>,
        propertiesJson: impl AsRef<str>,
    ) -> i64 {
        with_ui(|ui| {
            ui.element(
                self.handle,
                kind.as_ref(),
                label.as_ref(),
                propertiesJson.as_ref(),
                false,
            )
        })
    }
    pub fn beginContainer(&self, kind: impl AsRef<str>, propertiesJson: impl AsRef<str>) -> i64 {
        with_ui(|ui| {
            ui.element(
                self.handle,
                kind.as_ref(),
                "",
                propertiesJson.as_ref(),
                true,
            )
        })
    }
    pub fn endContainer(&self) -> i64 {
        self.endStack()
    }
    pub fn pollEvent(&self, timeout: i64) -> i64 {
        with_ui(|ui| ui.poll_event(self.handle, timeout))
    }
    pub fn eventValue(&self) -> i64 {
        with_ui(|ui| ui.event_value(self.handle))
    }
    pub fn droppedEvents(&self) -> i64 {
        with_ui(|ui| ui.event_dropped(self.handle))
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
    fn validated_controls_and_unique_event_ids() {
        let mut ui = UiState::default();
        let a = ui.create("a", 480, 400);
        let b = ui.create("b", 480, 400);
        assert_eq!(
            ui.element(a, "Grid", "", r#"{"columns":2,"gap":8}"#, true),
            0
        );
        assert_eq!(
            ui.element(a, "Checkbox", "one", r#"{"id":"one","value":true}"#, false),
            0
        );
        assert_eq!(
            ui.element(a, "Checkbox", "duplicate", r#"{"id":"one"}"#, false),
            INVALID
        );
        assert_eq!(
            ui.element(b, "Checkbox", "one", r#"{"id":"one","value":false}"#, false),
            0
        );
        assert_eq!(
            ui.element(a, "Button", "bad", r#"{"onClick":"raw"}"#, false),
            INVALID
        );
        assert_eq!(
            ui.element(a, "Text", "bad", r##"{"color":"#12ff;bad"}"##, false),
            INVALID
        );
        assert_eq!(
            ui.element(
                a,
                "Button",
                "good",
                r##"{"eventId":42,"background":"#4169e1"}"##,
                false
            ),
            0
        );
        assert_eq!(
            ui.element(
                a,
                "Slider",
                "",
                r#"{"min":0,"max":100,"value":25,"eventId":42}"#,
                false
            ),
            INVALID
        );
        assert_eq!(
            ui.element(
                a,
                "Slider",
                "",
                r#"{"min":0,"max":100,"value":25,"eventId":43}"#,
                false
            ),
            0
        );
        assert_eq!(
            ui.element(a, "Slider", "", r#"{"min":2,"max":1}"#, false),
            INVALID
        );
        assert_eq!(ui.element(a, "TabItem", "bad", "{}", false), STATE);
        assert_eq!(ui.end(a), 0);
        assert_eq!(
            ui.element(a, "TabBar", "", r#"{"selected":0,"eventId":44}"#, true),
            0
        );
        assert_eq!(ui.widget(a, 1, "invalid child", 12, 0, 0), STATE);
        assert_eq!(ui.element(a, "TabItem", "real tab", "{}", false), 0);
        assert_eq!(ui.end(a), 0);
        let source = ui.windows[&a].source();
        assert!(source.contains("Grid("));
        assert!(source.contains("Checkbox("));
        assert!(source.contains("__MIKASA_UI_EVENT__:42:1"));
        assert!(source.contains("__MIKASA_UI_EVENT__:43:{}"));
        assert!(!source.contains("arbitrary"));
        assert_eq!(ui.poll_event(a, 0), STATE);
        assert_eq!(ui.close(a), 0);
        assert_eq!(ui.close(b), 0);
    }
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
