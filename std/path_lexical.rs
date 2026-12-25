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

// Bounded registry of independent owned UTF-8 PathBufs. Handles never recycle.
// Like other Mikasa managed resources, copied handles alias; explicit copy
// creates a distinct value. No filesystem calls are performed.
#[derive(Default)]
pub struct PathBufState {
    values: std::collections::BTreeMap<i64, PathBuf>,
    next: i64,
    bytes: usize,
}

impl PathBufState {
    fn insert(&mut self, value: PathBuf) -> Result<i64, i64> {
        let text = value.to_str().ok_or(ENCODING)?;
        validate(text)?;
        if self.values.len() >= 256 || self.bytes + text.len() > 1_048_576 {
            return Err(TOO_LONG);
        }
        let id = self.next.checked_add(1).ok_or(TOO_LONG)?;
        self.next = id;
        self.bytes += text.len();
        self.values.insert(id, value);
        Ok(id)
    }

    fn get(&self, id: i64) -> Result<&PathBuf, i64> {
        self.values.get(&id).ok_or(INVALID)
    }

    pub fn create(&mut self, text: &str) -> Result<i64, i64> {
        validate(text)?;
        self.insert(PathBuf::from(text))
    }

    pub fn copy(&mut self, id: i64) -> Result<i64, i64> {
        let p = self.get(id)?.clone();
        self.insert(p)
    }

    pub fn close(&mut self, id: i64) -> Result<i64, i64> {
        let p = self.values.remove(&id).ok_or(INVALID)?;
        self.bytes -= p.to_str().ok_or(ENCODING)?.len();
        Ok(0)
    }

    fn replace(&mut self, id: i64, next: PathBuf) -> Result<(), i64> {
        let size = next.to_str().ok_or(ENCODING)?.len();
        validate(next.to_str().ok_or(ENCODING)?)?;
        let previous = self.get(id)?.to_str().ok_or(ENCODING)?.len();
        if self.bytes - previous + size > 1_048_576 {
            return Err(TOO_LONG);
        }
        self.values.insert(id, next);
        self.bytes = self.bytes - previous + size;
        Ok(())
    }

    pub fn text(&self, id: i64, selector: i64) -> Result<String, i64> {
        let p = self.get(id)?;
        let text = p.to_str().ok_or(ENCODING)?;
        match selector {
            0 => Ok(text.to_owned()),
            1 => path_text(737, text),
            2 => path_text(738, text),
            3 => path_text(739, text),
            4 => path_text(740, text),
            5 => path_text(736, text),
            _ => Err(INVALID),
        }
    }

    fn altered(&self, id: i64, mode: i64, text: &str) -> Result<PathBuf, i64> {
        validate(text)?;
        let p = self.get(id)?;
        let mut next = p.clone();
        match mode {
            0 => next.push(text),
            1 => next.set_file_name(text),
            2 => {
                // Rust set_extension panics on a separator; Mikasa rejects
                // it without changing the original or unwinding.
                if text.chars().any(std::path::is_separator) {
                    return Err(INVALID);
                }
                if !next.set_extension(text) {
                    return Err(INVALID);
                }
            }
            3 => next = p.strip_prefix(text).map_err(|_| INVALID)?.to_path_buf(),
            _ => return Err(INVALID),
        }
        validate(next.to_str().ok_or(ENCODING)?)?;
        Ok(next)
    }

    pub fn mutate(&mut self, id: i64, mode: i64, text: &str) -> Result<i64, i64> {
        let next = self.altered(id, mode, text)?;
        self.replace(id, next)?;
        Ok(0)
    }

    pub fn derived(&mut self, id: i64, mode: i64, text: &str) -> Result<i64, i64> {
        let next = self.altered(id, mode, text)?;
        self.insert(next)
    }

    pub fn pop(&mut self, id: i64) -> Result<bool, i64> {
        let mut next = self.get(id)?.clone();
        if !next.pop() {
            return Ok(false);
        }
        self.replace(id, next)?;
        Ok(true)
    }

    pub fn parent(&mut self, id: i64) -> Result<i64, i64> {
        let next = self.get(id)?.parent().ok_or(INVALID)?.to_path_buf();
        self.insert(next)
    }

    pub fn clear(&mut self, id: i64) -> Result<i64, i64> {
        self.replace(id, PathBuf::new())?;
        Ok(0)
    }

    pub fn predicate(&self, id: i64, mode: i64, text: &str) -> Result<bool, i64> {
        if mode == 5 {
            return Ok(self.values.contains_key(&id));
        }
        let p = self.get(id)?;
        validate(text)?;
        match mode {
            0 => Ok(p.is_absolute()),
            1 => Ok(p.is_relative()),
            2 => Ok(p.has_root()),
            3 => Ok(p.starts_with(text)),
            4 => Ok(p.ends_with(text)),
            _ => Err(INVALID),
        }
    }

    pub fn components(&self, id: i64) -> Result<i64, i64> {
        Ok(self.get(id)?.components().count() as i64)
    }

    pub fn component(&self, id: i64, index: i64) -> Result<String, i64> {
        let i = usize::try_from(index).map_err(|_| INVALID)?;
        Ok(self
            .get(id)?
            .components()
            .nth(i)
            .ok_or(INVALID)?
            .as_os_str()
            .to_str()
            .ok_or(ENCODING)?
            .to_owned())
    }
}

#[cfg(test)]
mod pathbuf_tests {
    use super::*;
    #[test]
    fn owned_mutation_and_limits() {
        let mut state = PathBufState::default();
        let a = state.create("foo.txt").unwrap();
        let b = state.copy(a).unwrap();
        assert_eq!(state.mutate(a, 2, "zip"), Ok(0));
        assert_eq!(state.text(a, 0).unwrap(), "foo.zip");
        assert_eq!(state.text(b, 0).unwrap(), "foo.txt");
        assert_eq!(state.mutate(a, 2, "bad/ext"), Err(INVALID));
        assert_eq!(state.text(a, 0).unwrap(), "foo.zip");
        assert_eq!(state.mutate(a, 1, "bad\0name"), Err(INVALID));
        assert_eq!(state.create(&"x".repeat(LIMIT + 1)), Err(TOO_LONG));
        assert_eq!(state.close(a), Ok(0));
        assert!(!state.predicate(a, 5, "").unwrap());
        assert_eq!(state.close(a), Err(INVALID));
        assert!(state.create("").unwrap() > b);
        let mut count = PathBufState::default();
        for _ in 0..256 {
            count.create("").unwrap();
        }
        assert_eq!(count.create(""), Err(TOO_LONG));
        assert_eq!(count.close(1), Ok(0));
        assert_eq!(count.create(""), Ok(257));
        let mut bytes = PathBufState::default();
        let text = "x".repeat(LIMIT);
        for _ in 0..32 {
            bytes.create(&text).unwrap();
        }
        assert_eq!(bytes.create("a"), Err(TOO_LONG));
        assert_eq!(bytes.clear(1), Ok(0));
        assert!(bytes.create("a").is_ok());
    }
}
