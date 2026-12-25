//! Root-anchored named project imports, not Rust's complete `use` grammar.
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Mikasa,
    Rust,
    Cargo,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub kind: Kind,
    pub path: PathBuf,
}

/// Parse extensionless ASCII identifier segments; never allow separators,
/// empty segments, `..`, drive prefixes or Rust `self/super` path traversal.
pub fn parse(module: &str) -> Result<Option<PathBuf>, String> {
    let Some(rest) = module.strip_prefix("crate::") else {
        return Ok(None);
    };
    if rest.len() > 4096 {
        return Err("crate:: namespace exceeds 4096 bytes".into());
    }
    let mut result = PathBuf::new();
    for (i, segment) in rest.split("::").enumerate() {
        if i >= 64
            || segment.is_empty()
            || segment.len() > 255
            || !segment
                .as_bytes()
                .first()
                .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
            || !segment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
            || matches!(segment, "crate" | "self" | "super")
        {
            return Err(format!(
                "invalid crate:: namespace {module:?}; use extensionless identifier segments"
            ));
        }
        result.push(segment);
    }
    Ok(Some(result))
}

/// The exact same bounded candidate set is probed by loader and editor.
/// Multiple existing files are an error, never a backend-dependent fallback.
pub fn select(
    root: &Path,
    module: &str,
    mut is_file: impl FnMut(&Path) -> bool,
) -> Result<Option<Candidate>, String> {
    let Some(relative) = parse(module)? else {
        return Ok(None);
    };
    let base = root.join(relative);
    let candidates = [
        Candidate {
            kind: Kind::Mikasa,
            path: base.with_extension("mika"),
        },
        Candidate {
            kind: Kind::Mikasa,
            path: base.with_extension("crs"),
        },
        Candidate {
            kind: Kind::Rust,
            path: base.with_extension("rs"),
        },
        Candidate {
            kind: Kind::Mikasa,
            path: base.join("mod.mika"),
        },
        Candidate {
            kind: Kind::Mikasa,
            path: base.join("mod.crs"),
        },
        Candidate {
            kind: Kind::Rust,
            path: base.join("mod.rs"),
        },
        Candidate {
            kind: Kind::Cargo,
            path: base.join("Cargo.toml"),
        },
    ];
    let mut found = candidates
        .into_iter()
        .filter(|candidate| is_file(&candidate.path))
        .collect::<Vec<_>>();
    if found.len() > 1 {
        return Err(format!(
            "ambiguous crate:: namespace {module:?}: {}; select an explicit file/directory import",
            found
                .iter()
                .map(|c| c.path.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    found.pop().map(Some).ok_or_else(|| {
        format!(
            "crate:: namespace {module:?} not found under {}",
            root.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn extensionless_only() {
        assert_eq!(
            parse("crate::math::vector_2").unwrap(),
            Some(PathBuf::from("math").join("vector_2"))
        );
        for x in [
            "crate::",
            "crate::..::x",
            "crate::foo/bar",
            "crate::C:\\x",
            "crate::super::x",
            "crate::x.rs",
            "crate::foo::::bar",
            "crate::foo-bar",
        ] {
            assert!(parse(x).is_err(), "{x}");
        }
        assert_eq!(parse("std::io").unwrap(), None);
    }
    #[test]
    fn no_candidate_fallback() {
        let root = Path::new("root");
        assert_eq!(
            select(root, "crate::net::state", |p| p.ends_with("mod.rs"))
                .unwrap()
                .unwrap()
                .kind,
            Kind::Rust
        );
        assert!(select(root, "crate::net::state", |_| true)
            .unwrap_err()
            .contains("ambiguous"));
        assert!(select(root, "crate::net::state", |_| false)
            .unwrap_err()
            .contains("not found"));
    }
}
