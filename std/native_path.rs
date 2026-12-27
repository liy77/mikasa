// Generated-Rust text-only path facade. Into(Buffer) is an Astra-only API.
pub fn path_normalize(text: &str) -> String {
    shared_path::path_text(736, text).unwrap_or_default()
}
pub fn path_parent(text: &str) -> String {
    shared_path::path_text(737, text).unwrap_or_default()
}
pub fn path_basename(text: &str) -> String {
    shared_path::path_text(738, text).unwrap_or_default()
}
pub fn path_stem(text: &str) -> String {
    shared_path::path_text(739, text).unwrap_or_default()
}
pub fn path_extension(text: &str) -> String {
    shared_path::path_text(740, text).unwrap_or_default()
}
pub fn path_join(base: &str, child: &str) -> String {
    shared_path::path_join(base, child).unwrap_or_default()
}
pub fn path_is_absolute(text: &str) -> bool {
    shared_path::path_predicate(742, text).unwrap_or(false)
}
pub fn path_is_relative(text: &str) -> bool {
    shared_path::path_predicate(743, text).unwrap_or(false)
}
pub fn path_separator() -> String {
    shared_path::separator().to_owned()
}
pub struct Path;
#[allow(non_snake_case)]
impl Path {
    pub fn normalize(text: &str) -> String {
        path_normalize(text)
    }
    pub fn parent(text: &str) -> String {
        path_parent(text)
    }
    pub fn basename(text: &str) -> String {
        path_basename(text)
    }
    pub fn file_name(text: &str) -> String {
        path_basename(text)
    }
    pub fn stem(text: &str) -> String {
        path_stem(text)
    }
    pub fn extension(text: &str) -> String {
        path_extension(text)
    }
    pub fn join(base: &str, child: &str) -> String {
        path_join(base, child)
    }
    pub fn is_absolute(text: &str) -> bool {
        path_is_absolute(text)
    }
    pub fn is_relative(text: &str) -> bool {
        path_is_relative(text)
    }
    pub fn separator() -> String {
        path_separator()
    }
}

// Rust-generated PathBuf has the same bounded handle semantics as Astra.
fn pathbuf_state() -> &'static std::sync::Mutex<shared_path::PathBufState> {
    static STATE: std::sync::OnceLock<std::sync::Mutex<shared_path::PathBufState>> =
        std::sync::OnceLock::new();
    STATE.get_or_init(Default::default)
}
#[derive(Clone, Copy)]
pub struct PathBuf {
    handle: i64,
}
#[allow(non_snake_case)]
impl PathBuf {
    fn with_state<T>(
        f: impl FnOnce(&mut shared_path::PathBufState) -> Result<T, i64>,
        fallback: T,
    ) -> T {
        match pathbuf_state().lock() {
            Ok(mut s) => f(&mut s).unwrap_or(fallback),
            Err(_) => fallback,
        }
    }
    fn created(f: impl FnOnce(&mut shared_path::PathBufState) -> Result<i64, i64>) -> Self {
        Self {
            handle: Self::with_state(|s| Ok(f(s).unwrap_or_else(|e| e)), -1),
        }
    }
    pub fn new() -> Self {
        Self::from("")
    }
    pub fn from(text: &str) -> Self {
        Self::created(|s| s.create(text))
    }
    pub fn valid(&self) -> bool {
        Self::with_state(|s| s.predicate(self.handle, 5, ""), false)
    }
    pub fn status(&self) -> i64 {
        if self.handle < 0 {
            self.handle
        } else if self.valid() {
            0
        } else {
            -1
        }
    }
    pub fn to_string(&self) -> String {
        self.text(0)
    }
    pub fn as_path(&self) -> String {
        self.to_string()
    }
    pub fn clone(&self) -> Self {
        Self::created(|s| s.copy(self.handle))
    }
    pub fn close(&self) -> i64 {
        Self::with_state(|s| Ok(s.close(self.handle).unwrap_or_else(|e| e)), -1)
    }
    fn mutate(&self, mode: i64, text: &str) -> i64 {
        Self::with_state(
            |s| Ok(s.mutate(self.handle, mode, text).unwrap_or_else(|e| e)),
            -1,
        )
    }
    pub fn push(&self, child: &str) -> i64 {
        self.mutate(0, child)
    }
    pub fn pop(&self) -> bool {
        Self::with_state(|s| s.pop(self.handle), false)
    }
    pub fn clear(&self) -> i64 {
        Self::with_state(|s| Ok(s.clear(self.handle).unwrap_or_else(|e| e)), -1)
    }
    fn derived(&self, mode: i64, text: &str) -> Self {
        Self::created(|s| s.derived(self.handle, mode, text))
    }
    pub fn join(&self, child: &str) -> Self {
        self.derived(0, child)
    }
    pub fn parent(&self) -> Self {
        Self::created(|s| s.parent(self.handle))
    }
    fn text(&self, mode: i64) -> String {
        Self::with_state(|s| s.text(self.handle, mode), String::new())
    }
    pub fn file_name(&self) -> String {
        self.text(2)
    }
    pub fn file_stem(&self) -> String {
        self.text(3)
    }
    pub fn extension(&self) -> String {
        self.text(4)
    }
    pub fn normalize(&self) -> String {
        self.text(5)
    }
    pub fn set_file_name(&self, text: &str) -> i64 {
        self.mutate(1, text)
    }
    pub fn set_extension(&self, text: &str) -> i64 {
        self.mutate(2, text)
    }
    pub fn with_file_name(&self, text: &str) -> Self {
        self.derived(1, text)
    }
    pub fn with_extension(&self, text: &str) -> Self {
        self.derived(2, text)
    }
    pub fn strip_prefix(&self, text: &str) -> Self {
        self.derived(3, text)
    }
    fn predicate(&self, mode: i64, text: &str) -> bool {
        Self::with_state(|s| s.predicate(self.handle, mode, text), false)
    }
    pub fn is_absolute(&self) -> bool {
        self.predicate(0, "")
    }
    pub fn is_relative(&self) -> bool {
        self.predicate(1, "")
    }
    pub fn has_root(&self) -> bool {
        self.predicate(2, "")
    }
    pub fn starts_with(&self, text: &str) -> bool {
        self.predicate(3, text)
    }
    pub fn ends_with(&self, text: &str) -> bool {
        self.predicate(4, text)
    }
    pub fn component_count(&self) -> i64 {
        Self::with_state(|s| s.components(self.handle), -1)
    }
    pub fn component_at(&self, index: i64) -> String {
        Self::with_state(|s| s.component(self.handle, index), String::new())
    }
}
