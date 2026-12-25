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
    pub fn fileName(text: &str) -> String {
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
    pub fn isAbsolute(text: &str) -> bool {
        path_is_absolute(text)
    }
    pub fn isRelative(text: &str) -> bool {
        path_is_relative(text)
    }
    pub fn separator() -> String {
        path_separator()
    }
}
