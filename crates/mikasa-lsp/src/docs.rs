//! Immutable, revisioned document snapshots. Edit traffic only changes the
//! persistent Rope; parser/feature caches are populated once on demand and no
//! document-map lock is held while inspecting source.
#![forbid(unsafe_code)]

use dashmap::{mapref::entry::Entry, DashMap};
use mikasa_syntax::{
    ast::{AstNode, ClassMember, ParsedFile, Span},
    tokenizer::{tokenizer::Tokenizer, tokens::Token},
};
use ropey::Rope;
use std::{
    collections::BTreeMap,
    ops::Range as ByteRange,
    sync::{Arc, Mutex, OnceLock},
};
use tower_lsp::lsp_types::{
    FoldingRange, Position, Range, SemanticToken, TextDocumentContentChangeEvent, Url,
};

use crate::imports::{self, ImportRef};

fn editor_program(source: &str) -> mikasa_syntax::program::Program {
    mikasa_syntax::program::parse_editor(source, mikasa_syntax::config::ConfigTarget::host("rust"))
}

#[derive(Clone, Default)]
pub struct DocumentMap {
    docs: Arc<DashMap<Url, Arc<Document>>>,
}

pub struct Document {
    pub text: Rope,
    pub version: i32,
    pub path: Option<std::path::PathBuf>,
    program: OnceLock<mikasa_syntax::program::Program>,
    pub deprecations: OnceLock<Vec<mikasa_syntax::deprecated::Warning>>,
    pub deprecated_notes: OnceLock<BTreeMap<String, String>>,
    scopes: DashMap<u32, Arc<mikasa_syntax::program::Program>>,
    resolutions: OnceLock<BTreeMap<String, imports::Resolution>>,
    modules: DashMap<String, (std::time::Instant, Option<Arc<Document>>, u64)>,
    source: OnceLock<String>,
    parsed: OnceLock<ParsedFile>,
    inherited_members: OnceLock<BTreeMap<String, Vec<ClassMember>>>,
    imports: OnceLock<Vec<ImportRef>>,
    lexemes: OnceLock<Vec<(Token, ByteRange<usize>)>>,
    pub semantic: OnceLock<Vec<SemanticToken>>,
    pub folding: OnceLock<Vec<FoldingRange>>,
    pub diagnostic_worker: Arc<Mutex<bool>>,
    pub diagnostic_again: Arc<std::sync::atomic::AtomicBool>,
    pub outline: OnceLock<crate::outline::Outline>,
    files: DashMap<std::path::PathBuf, (std::time::Instant, Option<Arc<Document>>, u64)>,
}

impl Document {
    fn from_rope(text: Rope, version: i32, diagnostic_worker: Arc<Mutex<bool>>) -> Self {
        Self {
            text,
            version,
            path: None,
            program: OnceLock::new(),
            deprecations: OnceLock::new(),
            deprecated_notes: OnceLock::new(),
            scopes: DashMap::new(),
            resolutions: OnceLock::new(),
            modules: DashMap::new(),
            source: OnceLock::new(),
            parsed: OnceLock::new(),
            inherited_members: OnceLock::new(),
            imports: OnceLock::new(),
            lexemes: OnceLock::new(),
            semantic: OnceLock::new(),
            folding: OnceLock::new(),
            diagnostic_worker,
            diagnostic_again: Arc::default(),
            outline: OnceLock::new(),
            files: DashMap::new(),
        }
    }

    pub fn new(text: String, version: i32) -> Self {
        let mut doc = Self::from_rope(Rope::from_str(&text), version, Arc::new(Mutex::new(false)));
        doc.source = OnceLock::from(text);
        doc
    }

    pub fn source(&self) -> &str {
        self.source.get_or_init(|| self.text.to_string())
    }

    pub fn parsed(&self) -> &ParsedFile {
        self.parsed
            .get_or_init(|| mikasa_syntax::ast::parse(self.source()))
    }
    pub fn class_members(&self, name: &str) -> Option<&[ClassMember]> {
        let classes = self.inherited_members.get_or_init(|| {
            mikasa_syntax::inheritance::lower_source(self.source())
                .map(|lowered| lowered.classes)
                .unwrap_or_default()
        });
        if let Some(members) = classes.get(name) {
            return Some(members);
        }
        self.parsed().nodes.iter().find_map(|node| match node {
            AstNode::Class {
                name: class_name,
                members,
                ..
            } if class_name == name => Some(members.as_slice()),
            _ => None,
        })
    }

    /// Both syntax diagnostics and editor features need the declaration AST.
    /// When diagnostics have already lexed the same source, populate it from
    /// that token stream rather than running the lexer a second time.
    pub fn parsed_from(&self, tokens: &[Token]) -> &ParsedFile {
        self.parsed
            .get_or_init(|| mikasa_syntax::ast::parse_tokenized(self.source(), tokens.to_vec()))
    }

    pub fn cached_program(&self) -> Option<&mikasa_syntax::program::Program> {
        self.program.get()
    }

    /// One top-level declaration parsed on its own, so completion does not
    /// wait for the whole file after each keystroke.
    pub fn scoped_program(&self, at: usize) -> Option<(u32, Arc<mikasa_syntax::program::Program>)> {
        let source = self.source();
        let span = self.parsed().nodes.iter().find_map(|node| {
            let span = node.span();
            (matches!(node, AstNode::Function { .. } | AstNode::Class { .. })
                && span.contains(at as u32))
            .then_some(span)
        })?;
        let start = source[..span.start as usize]
            .rfind('\n')
            .map_or(0, |i| i + 1);
        let slice = source.get(start..span.end as usize)?;
        let program = self
            .scopes
            .entry(start as u32)
            .or_insert_with(|| Arc::new(editor_program(slice)))
            .clone();
        (!program.items.is_empty()).then_some((start as u32, program))
    }

    pub fn program(&self) -> &mikasa_syntax::program::Program {
        self.program.get_or_init(|| editor_program(self.source()))
    }

    fn resolutions(&self) -> &BTreeMap<String, imports::Resolution> {
        self.resolutions.get_or_init(|| {
            let dir = self.path.as_deref().and_then(std::path::Path::parent);
            let mut resolver = imports::Resolver::new(dir);
            self.imports()
                .iter()
                .map(|imp| (imp.module.clone(), resolver.lookup(&imp.module).clone()))
                .collect()
        })
    }

    /// Import resolution for this revision's interactive editor requests.
    pub fn resolution(&self, spelling: &str) -> imports::Resolution {
        self.resolutions()
            .get(spelling)
            .cloned()
            .unwrap_or_else(|| {
                imports::resolve(
                    spelling,
                    self.path.as_deref().and_then(std::path::Path::parent),
                )
            })
    }

    /// A local Mikasa module imported by this document.
    pub fn local_module(&self, spelling: &str) -> Option<Arc<Document>> {
        if spelling.starts_with('@') {
            return None;
        }
        if let Some(found) = self.modules.get(spelling) {
            if found.2 == generation() && found.0.elapsed() < std::time::Duration::from_secs(2) {
                return found.1.clone();
            }
        }
        let seen = generation();
        let found = self.read_module(spelling);
        self.modules.insert(
            spelling.to_owned(),
            (std::time::Instant::now(), found.clone(), seen),
        );
        found
    }

    fn read_module(&self, spelling: &str) -> Option<Arc<Document>> {
        let dir = self.path.as_deref().and_then(std::path::Path::parent)?;
        if !matches!(self.resolution(spelling), imports::Resolution::Local(_)) {
            return None;
        }
        let (path, source) = imports::local_mikasa_source(spelling, Some(dir))?;
        Some(Self::shared_module(path, source))
    }

    /// Memoize a module lookup for this revision.
    pub fn memo_module(
        &self,
        key: &str,
        find: impl FnOnce() -> Option<Arc<Document>>,
    ) -> Option<Arc<Document>> {
        if let Some(found) = self.modules.get(key) {
            if found.2 == generation() && found.0.elapsed() < std::time::Duration::from_secs(2) {
                return found.1.clone();
            }
        }
        let seen = generation();
        let found = find();
        self.modules.insert(
            key.to_owned(),
            (std::time::Instant::now(), found.clone(), seen),
        );
        found
    }

    /// A Mikasa module read from `path`.
    pub fn module_file(&self, path: &std::path::Path) -> Option<Arc<Document>> {
        if let Some(found) = self.files.get(path) {
            if found.2 == generation() && found.0.elapsed() < std::time::Duration::from_secs(2) {
                return found.1.clone();
            }
        }
        let seen = generation();
        let found = std::fs::metadata(path)
            .ok()
            .filter(|m| m.len() <= 2 * 1024 * 1024)
            .and_then(|_| imports::open_source(path).or_else(|| std::fs::read_to_string(path).ok()))
            .map(|source| Self::shared_module(path.to_path_buf(), source));
        self.files.insert(
            path.to_path_buf(),
            (std::time::Instant::now(), found.clone(), seen),
        );
        found
    }

    fn shared_module(path: std::path::PathBuf, source: String) -> Arc<Document> {
        static MODULES: once_cell::sync::Lazy<DashMap<std::path::PathBuf, Arc<Document>>> =
            once_cell::sync::Lazy::new(DashMap::new);
        if let Some(found) = MODULES.get(&path) {
            if found.source() == source {
                return found.clone();
            }
        }
        let mut module = Document::new(source, 0);
        module.path = Some(clean_path(path.clone()));
        let module = Arc::new(module);
        if MODULES.len() > 256 {
            MODULES.clear();
        }
        MODULES.insert(path, module.clone());
        module
    }

    /// Use the matched declaration span and walk only contiguous comment
    /// lines. This cannot attach a comment to a different function with a
    /// similar spelling.
    pub fn preceding_doc_comment(&self, declaration: Span) -> Option<String> {
        self.text
            .try_byte_to_line(declaration.start as usize)
            .ok()?;
        crate::library_info::declaration_comment(self.source(), declaration.start as usize)
    }

    pub fn imports(&self) -> &[ImportRef] {
        self.imports
            .get_or_init(|| imports::parse_imports(self.source()))
    }

    pub fn lexemes(&self) -> &[(Token, ByteRange<usize>)] {
        self.lexemes
            .get_or_init(|| Tokenizer::source_tokens(self.source()).collect())
    }

    pub fn span_to_range(&self, span: Span) -> Range {
        Range {
            start: self.byte_to_position_pub(span.start as usize),
            end: self.byte_to_position_pub(span.end as usize),
        }
    }

    pub fn byte_to_position_pub(&self, byte: usize) -> Position {
        let char_idx = self.text.byte_to_char(byte.min(self.text.len_bytes()));
        let line = self.text.char_to_line(char_idx);
        let character = self.text.char_to_utf16_cu(char_idx)
            - self.text.char_to_utf16_cu(self.text.line_to_char(line));
        Position::new(line as u32, character as u32)
    }

    fn updated(&self, version: i32, changes: Vec<TextDocumentContentChangeEvent>) -> Self {
        let mut rope = self.text.clone();
        for change in changes {
            apply_change(&mut rope, change);
        }
        let mut doc = Self::from_rope(rope, version, self.diagnostic_worker.clone());
        doc.path = self.path.clone();
        doc.diagnostic_again = self.diagnostic_again.clone();
        doc
    }
}

/// Drop the verbatim Windows prefix that `canonicalize` adds.
fn clean_path(path: std::path::PathBuf) -> std::path::PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => rest.into(),
        _ => path,
    }
}

/// Convert a UTF-16 LSP position without materializing the line or rescanning
/// its prefix. Overlong columns clamp before the CR/LF line terminator.
pub fn position_to_char(rope: &Rope, pos: Position) -> Option<usize> {
    let line = pos.line as usize;
    let content = rope.get_line(line)?;
    let start = rope.line_to_char(line);
    let mut tail = 0;
    let mut chars = content.chars_at(content.len_chars());
    while chars.prev().is_some_and(|c| matches!(c, '\r' | '\n')) {
        tail += 1;
    }
    let end = start + content.len_chars() - tail;
    let column = rope
        .char_to_utf16_cu(start)
        .saturating_add(pos.character as usize);
    Some(rope.utf16_cu_to_char(column.min(rope.char_to_utf16_cu(end))))
}

fn apply_change(rope: &mut Rope, change: TextDocumentContentChangeEvent) {
    if let Some(range) = change.range {
        let Some(start) = position_to_char(rope, range.start) else {
            return;
        };
        let Some(end) = position_to_char(rope, range.end) else {
            return;
        };
        if start <= end {
            rope.remove(start..end);
            rope.insert(start, &change.text);
        }
    } else {
        *rope = Rope::from_str(&change.text);
    }
}

static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Changes whenever the text of any module may have changed.
pub fn generation() -> u64 {
    GENERATION.load(std::sync::atomic::Ordering::SeqCst)
}

pub fn bump_generation() {
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

fn overlay(doc: &Document) {
    if let Some(path) = &doc.path {
        imports::set_open_source(path, Some(doc.text.clone()));
        bump_generation();
    }
}

impl DocumentMap {
    pub fn open(&self, uri: Url, text: String, version: i32) -> Arc<Document> {
        let mut doc = Document::new(text, version);
        doc.path = uri.to_file_path().ok();
        let doc = Arc::new(doc);
        overlay(&doc);
        self.docs.insert(uri, doc.clone());
        doc
    }

    pub fn change(
        &self,
        uri: &Url,
        version: i32,
        changes: Vec<TextDocumentContentChangeEvent>,
    ) -> Option<Arc<Document>> {
        let Entry::Occupied(mut entry) = self.docs.entry(uri.clone()) else {
            return None;
        };
        if version <= entry.get().version {
            return None;
        }
        let doc = Arc::new(entry.get().updated(version, changes));
        overlay(&doc);
        entry.insert(doc.clone());
        Some(doc)
    }

    pub fn close(&self, uri: &Url) -> Option<Arc<Document>> {
        let (_, doc) = self.docs.remove(uri)?;
        if let Some(path) = &doc.path {
            imports::set_open_source(path, None);
            bump_generation();
        }
        Some(doc)
    }

    pub fn get(&self, uri: &Url) -> Option<Arc<Document>> {
        self.docs.get(uri).map(|doc| doc.clone())
    }

    pub fn all(&self) -> Vec<(Url, Arc<Document>)> {
        self.docs
            .iter()
            .map(|e| (e.key().clone(), e.value().clone()))
            .collect()
    }

    pub fn current(&self, uri: &Url, doc: &Arc<Document>) -> bool {
        self.docs
            .get(uri)
            .is_some_and(|current| Arc::ptr_eq(&current, doc))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(start: Position, end: Position, text: &str) -> TextDocumentContentChangeEvent {
        TextDocumentContentChangeEvent {
            range: Some(Range::new(start, end)),
            range_length: None,
            text: text.to_owned(),
        }
    }

    #[test]
    fn positions_use_utf16_units_and_clamp_before_line_end() {
        let doc = Document::new("a😀b\r\nç\n".into(), 1);
        assert_eq!(doc.byte_to_position_pub(5), Position::new(0, 3));
        assert_eq!(position_to_char(&doc.text, Position::new(0, 3)), Some(2));
        assert_eq!(position_to_char(&doc.text, Position::new(0, 2)), Some(1));
        assert_eq!(position_to_char(&doc.text, Position::new(0, 15)), Some(3));
        assert_eq!(doc.byte_to_position_pub(8), Position::new(1, 0));
    }

    #[test]
    fn applies_incremental_changes_in_order_and_ignores_old_versions() {
        let docs = DocumentMap::default();
        let uri = Url::parse("file:///a.mika").unwrap();
        let initial = docs.open(uri.clone(), "a😀b".into(), 1);
        let next = docs
            .change(
                &uri,
                2,
                vec![
                    edit(Position::new(0, 1), Position::new(0, 3), "x"),
                    edit(Position::new(0, 2), Position::new(0, 3), "y"),
                ],
            )
            .unwrap();
        assert!(docs
            .change(
                &uri,
                1,
                vec![edit(Position::new(0, 0), Position::new(0, 1), "old")]
            )
            .is_none());
        assert_eq!(initial.source(), "a😀b");
        assert_eq!(next.source(), "axy");
        assert!(!docs.current(&uri, &initial));
        assert!(docs.current(&uri, &next));
    }

    #[test]
    fn invalidates_feature_caches_and_closed_documents_stay_closed() {
        let docs = DocumentMap::default();
        let uri = Url::parse("file:///a.mika").unwrap();
        let first = docs.open(uri.clone(), "func foo() {}\n".into(), 1);
        assert!(std::ptr::eq(first.parsed(), first.parsed()));
        assert!(first.source().contains("foo"));
        let second = docs
            .change(
                &uri,
                2,
                vec![TextDocumentContentChangeEvent {
                    range: None,
                    range_length: None,
                    text: "func bar() {}\n".into(),
                }],
            )
            .unwrap();
        assert!(second.parsed.get().is_none());
        assert!(second.lexemes.get().is_none());
        assert!(second.source().contains("bar"));
        docs.close(&uri);
        assert!(!docs.current(&uri, &second));
        assert!(docs.change(&uri, 3, vec![]).is_none());
        let reopened = docs.open(uri.clone(), "func new() {}\n".into(), 1);
        assert!(!Arc::ptr_eq(
            &second.diagnostic_worker,
            &reopened.diagnostic_worker
        ));
        assert!(!docs.current(&uri, &first));
    }
}
