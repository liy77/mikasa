// Shared lexical path implementation; never performs I/O.
use std::path::{Path, PathBuf, MAIN_SEPARATOR_STR};

pub const LIMIT: usize = 32_768;
pub const INVALID: i64 = -1;
pub const TOO_LONG: i64 = -9;
pub const ENCODING: i64 = -10;

fn validate(text: &str) -> Result<(), i64> {
    if text.len() > LIMIT {
        return Err(TOO_LONG);
    }
    if text.as_bytes().contains(&0) {
        return Err(INVALID);
    }
    Ok(())
}

pub fn path_text(op: i64, text: &str) -> Result<String, i64> {
    validate(text)?;
    let p = Path::new(text);
    let result = match op {
        // Preserve parent components. Folding them can change symlink paths.
        736 => p
            .components()
            .collect::<PathBuf>()
            .to_str()
            .ok_or(ENCODING)?
            .to_owned(),
        737 => p.parent().and_then(Path::to_str).unwrap_or("").to_owned(),
        738 => p
            .file_name()
            .and_then(|x| x.to_str())
            .unwrap_or("")
            .to_owned(),
        739 => p
            .file_stem()
            .and_then(|x| x.to_str())
            .unwrap_or("")
            .to_owned(),
        740 => p
            .extension()
            .and_then(|x| x.to_str())
            .unwrap_or("")
            .to_owned(),
        _ => return Err(INVALID),
    };
    validate(&result)?;
    Ok(result)
}

pub fn path_join(base: &str, child: &str) -> Result<String, i64> {
    validate(base)?;
    validate(child)?;
    let joined = Path::new(base).join(child);
    let text = joined.to_str().ok_or(ENCODING)?;
    validate(text)?;
    Ok(text.to_owned())
}

pub fn path_predicate(op: i64, text: &str) -> Result<bool, i64> {
    validate(text)?;
    let p = Path::new(text);
    match op {
        742 => Ok(p.is_absolute()),
        743 => Ok(p.is_relative()),
        _ => Err(INVALID),
    }
}

pub fn separator() -> &'static str {
    MAIN_SEPARATOR_STR
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classifies_and_joins_using_host_grammar_without_io() {
        let root = if cfg!(windows) { "C:\\tmp" } else { "/tmp" };
        assert!(path_predicate(742, root).unwrap());
        assert!(path_predicate(743, "").unwrap());
        assert!(!path_predicate(742, "").unwrap());
        assert_eq!(path_join("relative", root).unwrap(), root);
        assert_eq!(path_text(738, "").unwrap(), "");
        assert_eq!(path_text(738, "bad\0name"), Err(INVALID));
        assert_eq!(
            path_text(736, "a/../b").unwrap(),
            format!("a{0}..{0}b", separator())
        );
        assert_eq!(path_text(740, ".gitignore").unwrap(), "");
        assert_eq!(path_text(739, "café.tar.gz").unwrap(), "café.tar");
    }
}
