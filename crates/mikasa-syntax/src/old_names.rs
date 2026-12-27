//! The library once spelled its names in camelCase. Programs written then still build: a member
//! or path that ends in an old name means the current one, and the source gets one warning
//! for each name it still uses. A name the program declares itself is never touched.
use crate::{
    ast::Span,
    program::{ClassMember, ImportKind, Item, Program},
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};
use once_cell::sync::Lazy;
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, HashMap},
    path::Path,
};

static NAMES: Lazy<HashMap<&'static str, &'static str>> = Lazy::new(|| {
    include_str!("old_names.txt")
        .lines()
        .filter_map(|line| line.split_once(' '))
        .collect()
});

/// The present name of a library function or field that used to be called `name`.
pub fn current(name: &str) -> Option<&'static str> {
    if !name.bytes().any(|b| b.is_ascii_uppercase()) {
        return None;
    }
    NAMES.get(name).copied()
}

/// The present spelling of a word of the language itself, for the property
/// observers that were camelCase. Any other word comes back as it is.
pub fn word(text: &str) -> &str {
    match text {
        "willSet" => "will_set",
        "didSet" => "did_set",
        _ => text,
    }
}

/// Members and functions that `items` declare.
pub fn declared(items: &[Item], own: &mut BTreeSet<String>) {
    for item in items {
        match item {
            Item::Function { name, .. } | Item::GenericFunction { name, .. } => {
                own.insert(name.clone());
            }
            Item::Struct { fields, .. } => own.extend(fields.iter().map(|f| f.name.clone())),
            Item::Class { members, .. } => own.extend(members.iter().filter_map(|m| match m {
                ClassMember::Field(field) => Some(field.name.clone()),
                ClassMember::Method { name, .. } => Some(name.clone()),
                ClassMember::Constructor { .. } => None,
            })),
            Item::InvariantStruct(spec) => own.extend(spec.fields.iter().map(|(n, _)| n.clone())),
            Item::Impl { items, .. } | Item::Trait { items, .. } => declared(items, own),
            _ => {}
        }
    }
}

/// What `source` and the Mikasa files around it declare. A backend that selects one file at a
/// time asks for this only when the file has an old name.
pub fn declared_near(path: &Path, source: &str) -> BTreeSet<String> {
    let mut own = BTreeSet::new();
    declared(&crate::program::parse_program(source).items, &mut own);
    let mut folders = vec![path.parent().unwrap_or(Path::new(".")).to_path_buf()];
    let mut files = 0;
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let (path, name) = (entry.path(), entry.file_name());
            let name = name.to_string_lossy();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                if !name.starts_with('.') && !matches!(&*name, "target" | "dist" | "node_modules") {
                    folders.push(path);
                }
            } else if name.ends_with(".mika") && files < 512 {
                files += 1;
                if let Ok(text) = std::fs::read_to_string(&path) {
                    declared(&crate::program::parse_program(&text).items, &mut own);
                }
            }
        }
    }
    own
}

/// Each old name in `source`, where it first stands and how often it does.
pub fn uses(source: &str) -> Vec<(&'static str, &'static str, Span, usize)> {
    // Most sources have none: look at the words before asking the tokenizer.
    let mut words = source.split(|c: char| !c.is_alphanumeric() && c != '_');
    if !words.any(|word| current(word).is_some()) {
        return Vec::new();
    }
    let mut found: BTreeMap<&'static str, (&'static str, Span, usize)> = BTreeMap::new();
    let mut after = false;
    for (token, range) in Tokenizer::source_tokens(source) {
        if matches!(token.kind, TokenKind::Whitespace | TokenKind::Newline) {
            continue;
        }
        if after {
            if let Some((old, new)) = NAMES.get_key_value(token.value.as_str()) {
                found
                    .entry(*old)
                    .or_insert((*new, Span::new(range.start as u32, range.end as u32), 0))
                    .2 += 1;
            }
        }
        after = matches!(token.value.as_str(), "." | "::" | "?.");
    }
    let mut out: Vec<_> = found
        .into_iter()
        .map(|(old, (new, span, count))| (old, new, span, count))
        .collect();
    out.sort_by_key(|(_, _, span, _)| span.start);
    out
}

/// `source` with the present names, for a backend that works on text. Only a word after `.` or
/// `::` changes, in code and in the calls that a string interpolates.
pub fn rewrite<'s>(source: &'s str, own: &BTreeSet<String>) -> Cow<'s, str> {
    let mut out = String::new();
    let mut copied = 0;
    let mut replace = |range: std::ops::Range<usize>| {
        if let Some(new) =
            current(&source[range.clone()]).filter(|_| !own.contains(&source[range.clone()]))
        {
            out.push_str(&source[copied..range.start]);
            out.push_str(new);
            copied = range.end;
        }
    };
    let mut after = false;
    for (token, range) in Tokenizer::source_tokens(source) {
        match token.kind {
            TokenKind::Whitespace | TokenKind::Newline => continue,
            TokenKind::InterpolatedString => {
                let mut depth = 0;
                let (text, start) = (&source[range.clone()], range.start);
                let mut at = 0;
                while let Some(c) = text[at..].chars().next() {
                    let word = text[at..]
                        .find(|c: char| !c.is_alphanumeric() && c != '_')
                        .unwrap_or(text.len() - at);
                    if word > 0 {
                        if depth > 0 && text[..at].ends_with(['.', ':']) {
                            replace(start + at..start + at + word);
                        }
                        at += word;
                        continue;
                    }
                    match c {
                        '{' => depth += 1,
                        '}' => depth -= 1,
                        _ => {}
                    }
                    at += c.len_utf8();
                }
            }
            _ if after => replace(range),
            _ => {}
        }
        after = matches!(token.value.as_str(), "." | "::" | "?.");
    }
    if copied == 0 {
        return Cow::Borrowed(source);
    }
    out.push_str(&source[copied..]);
    Cow::Owned(out)
}

/// Prints one line for each old name in a file, at its first use. False when there is none.
pub fn warn(source: &str, path: &Path, own: &BTreeSet<String>) -> bool {
    let mut any = false;
    for (name, new, span, count) in uses(source) {
        if own.contains(name) {
            continue;
        }
        any = true;
        let prior = source.get(..span.start as usize).unwrap_or("");
        let line = prior.bytes().filter(|b| *b == b'\n').count() + 1;
        let column = prior.rsplit('\n').next().unwrap_or("").chars().count() + 1;
        let times = if count == 1 {
            String::new()
        } else {
            format!(" ({count} uses)")
        };
        eprintln!(
            "warning: {}:{line}:{column}: `{name}` is now `{new}`{times}",
            path.display()
        );
    }
    any
}

/// Imports of a renamed function, in the file that asks for them.
pub fn modernize_imports(program: &mut Program) {
    let mut functions = BTreeMap::new();
    for item in &mut program.items {
        let Item::Import { kind, .. } = item else {
            continue;
        };
        match kind {
            ImportKind::Items(names) => {
                for name in names {
                    if let Some(new) = current(name) {
                        functions.insert(std::mem::replace(name, new.into()), new.to_owned());
                    }
                }
            }
            ImportKind::AliasedItems(bindings) => {
                for binding in bindings {
                    if let Some(new) = current(&binding.name) {
                        let old = std::mem::replace(&mut binding.name, new.into());
                        if binding.alias.is_none() {
                            functions.insert(old, new.to_owned());
                        }
                    }
                }
            }
            _ => {}
        }
    }
    crate::import_aliases::lower_module_privates(program, &functions);
}

/// Members and paths that still use an old name, except the names in `own`.
pub fn modernize(program: &mut Program, own: &BTreeSet<String>) {
    crate::import_aliases::rename_members(program, &|name| {
        current(name).filter(|_| !own.contains(name))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::parse_program;

    #[test]
    fn every_old_name_has_one_present_spelling() {
        let mut seen = BTreeSet::new();
        for (old, new) in NAMES.iter() {
            assert!(!new.bytes().any(|b| b.is_ascii_uppercase()), "{new}");
            assert_ne!(old, new);
            assert!(seen.insert(*new), "{new} stands for two names");
        }
    }

    #[test]
    fn only_members_and_paths_of_the_library_change() {
        let source = "class Mine {\n int readBytes() { return 1 }\n}\n\
             func main() {\n toBytes = Fs::readBytes(\"toBytes\")\n b = toBytes.toBytes()\n}\n";
        let found: Vec<_> = uses(source)
            .into_iter()
            .map(|(o, n, _, c)| (o, n, c))
            .collect();
        assert_eq!(
            found,
            [("readBytes", "read_bytes", 1), ("toBytes", "to_bytes", 1)]
        );
        let mut program = parse_program(source);
        let mut own = BTreeSet::new();
        declared(&program.items, &mut own);
        modernize(&mut program, &own);
        let text = format!("{:?}", program.items);
        // Mine declares readBytes, so the name stays; the local `toBytes` does too.
        assert!(text.contains("\"Fs\", \"readBytes\""), "{text}");
        assert!(text.contains("field: \"to_bytes\""), "{text}");
        assert!(text.contains("Ident(\"toBytes\")"), "{text}");
        assert_eq!(
            rewrite(
                "a = b.toBytes() // .toBytes\nprintln(\"${b.toBytes()} .toBytes\")\n",
                &own
            ),
            "a = b.to_bytes() // .toBytes\nprintln(\"${b.to_bytes()} .toBytes\")\n"
        );
    }
}
