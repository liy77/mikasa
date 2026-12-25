//! Named import specifiers: the original export and its optional local name.
//! Parsed once with a shared grammar by the syntax parser and Rust emitter.
use std::collections::BTreeMap;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct NamedBinding {
    pub name: String,
    pub alias: Option<String>,
}
impl NamedBinding {
    pub fn local(&self) -> &str {
        self.alias.as_deref().unwrap_or(&self.name)
    }
    pub fn rust_spelling(&self) -> String {
        match &self.alias {
            Some(alias) => format!("{} as {alias}", self.name),
            None => self.name.clone(),
        }
    }
}
fn identifier(name: &str) -> bool {
    let mut c = name.chars();
    c.next().is_some_and(|c| c == '_' || c.is_alphabetic())
        && c.all(|c| c == '_' || c.is_alphanumeric())
        && !matches!(
            name,
            "_" | "as"
                | "from"
                | "import"
                | "use"
                | "fn"
                | "func"
                | "let"
                | "mut"
                | "self"
                | "Self"
                | "crate"
                | "super"
                | "return"
                | "break"
                | "continue"
                | "if"
                | "else"
                | "match"
                | "while"
                | "for"
                | "loop"
                | "in"
                | "struct"
                | "class"
                | "enum"
                | "trait"
                | "impl"
                | "type"
                | "pub"
                | "public"
                | "unsafe"
                | "extern"
                | "const"
                | "static"
                | "async"
                | "await"
                | "move"
                | "true"
                | "false"
                | "mod"
                | "ref"
                | "where"
        )
}
pub fn parse<T: AsRef<str>>(parts: &[T]) -> Result<Vec<NamedBinding>, String> {
    let mut result = Vec::new();
    let mut seen = BTreeMap::new();
    let mut i = 0;
    while i < parts.len() {
        let word = parts[i].as_ref();
        i += 1;
        if word == "," {
            continue;
        }
        if !identifier(word) {
            return Err(format!(
                "invalid named import {word:?}; expected an exported identifier"
            ));
        }
        let alias = if parts.get(i).is_some_and(|p| p.as_ref() == "as") {
            i += 1;
            let local = parts
                .get(i)
                .map(AsRef::as_ref)
                .filter(|s| identifier(s))
                .ok_or_else(|| format!("expected an identifier after as for import {word:?}"))?;
            i += 1;
            Some(local.to_owned())
        } else {
            None
        };
        let binding = NamedBinding {
            name: word.to_owned(),
            alias,
        };
        if let Some(previous) = seen.insert(binding.local().to_owned(), binding.name.clone()) {
            if previous == binding.name {
                // Preserve the original idempotent import behavior without emitting a duplicate Rust use.
                continue;
            }
            return Err(format!(
                "duplicate named import binding {:?}",
                binding.local()
            ));
        }
        result.push(binding);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn named_specs_keep_original_and_local_names() {
        let names = parse(&["a", "as", "A", ",", "b", ",", "c", "as", "C", ","]).unwrap();
        assert_eq!(
            names.iter().map(|n| n.local()).collect::<Vec<_>>(),
            ["A", "b", "C"]
        );
        assert_eq!(
            names.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(),
            ["a", "b", "c"]
        );
        assert_eq!(names[0].rust_spelling(), "a as A");
        let repeated = parse(&["score", ",", "score", ",", "score", "as", "score"]).unwrap();
        assert_eq!(repeated.len(), 1);
        assert_eq!(repeated[0].name, "score");
        for bad in [
            vec!["a", "as"],
            vec!["a", "as", ","],
            vec!["as", "b"],
            vec!["a", "as", "A", ",", "b", "as", "A"],
        ] {
            assert!(parse(&bad).is_err(), "{bad:?}");
        }
    }
}
