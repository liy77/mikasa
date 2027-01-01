//! Whole-program AST for Mikasa — top-level [`Item`]s with **real bodies**.
//!
//! Where the other modules sit
//! ---------------------------
//! * [`crate::ast`] is a span-based, declaration-level tree used by the LSP for
//!   document symbols; bodies are opaque spans.
//! * [`crate::expr`] is the typed expression/statement layer ([`Expr`],
//!   [`Stmt`], [`Block`]) — the surface MUI bindings and the JIT need.
//! * **This module** ties them together: it parses a `.crs` file into a
//!   [`Program`] of [`Item`]s (`func` / `struct` / `class` / `impl` / `trait`
//!   / `enum` / `import`), each carrying a fully-parsed [`Block`] body. It is
//!   the faithful program AST a backend (Cranelift, or a re-emitter) can walk.
//!
//! It reuses the [`expr`](crate::expr) parser for bodies via
//! [`expr::parse_stmts`], so item bodies and embedded expressions share one
//! grammar and cannot drift from each other.

use crate::ast::Span;
use crate::contracts::{self, Clause};
use crate::expr::{self, Block, Type};
use crate::tokenizer::kind::TokenKind;
use crate::tokenizer::tokenizer::Tokenizer;
use crate::tokenizer::tokens::Token;

/// A parsed Mikasa source file.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct Program {
    pub items: Vec<Item>,
    pub errors: Vec<ProgramError>,
    /// The source that was parsed, so a byte span can be mapped back to a
    /// line. Empty for a program built by hand.
    #[serde(default)]
    pub source: String,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct ProgramError {
    pub span: Span,
    pub message: String,
}

/// Internal receiver marker for the checked scalar resource subset.
pub const DROP_SELF_MARKER: &str = "<checked Drop receiver>";

/// Prefix of the reserved first field that carries the type parameters of
/// `class Name<A, B>`. Keeping them in a field leaves the serialized layout
/// of [`Item::Class`] unchanged, and loaders specialize the class before use.
pub const CLASS_GENERICS_MARKER: &str = "@class generics ";

/// A function / method parameter: `name: Type`. A `self` / `&self` / `&mut
/// self` receiver is captured as a param named `self` with no type.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Param {
    pub name: String,
    pub ty: Option<Type>,
    pub span: Span,
    #[serde(default)]
    pub has_default: bool,
}

impl Param {
    #[must_use]
    pub fn new(name: impl Into<String>, ty: Option<Type>, span: Span) -> Self {
        Self {
            name: name.into(),
            ty,
            span,
            has_default: false,
        }
    }
}

/// A `struct` / `class` field: `name: Type`.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Field {
    pub name: String,
    pub ty: Option<Type>,
    pub span: Span,
}

/// A member inside a `class` body.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub enum ClassMember {
    Field(Field),
    /// `ClassName(params) { body }` — the constructor.
    Constructor {
        params: Vec<Param>,
        body: Block,
        span: Span,
    },
    /// `RetType name(params) { body }`.
    Method {
        name: String,
        params: Vec<Param>,
        return_type: Option<Type>,
        body: Block,
        span: Span,
    },
}

/// One import binding form.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum ImportKind {
    /// `import name from path` → bring `path` in under alias `name`.
    Alias(String),
    /// `import { a, b } from path`.
    Items(Vec<String>),
    /// `import * from path`.
    Glob,
    /// `import("file.mika")` — include that source file (dynamic file import).
    /// The path is stored on [`Item::Import::path`].
    File,
    /// Named imports with explicit local aliases. Appended for compatibility
    /// with previously serialized import discriminants. Flat backends lower
    /// these before resolving, checking, or serializing imports.
    AliasedItems(Vec<crate::named_imports::NamedBinding>),
}

/// A top-level item.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub enum Item {
    /// `func RetType name(params) { body }` (or `unsafe func ...`).
    Function {
        name: String,
        params: Vec<Param>,
        return_type: Option<Type>,
        is_unsafe: bool,
        body: Block,
        span: Span,
    },
    /// `struct Name { fields }`. `generics` keeps the raw `<...>` source.
    Struct {
        name: String,
        generics: Option<String>,
        fields: Vec<Field>,
        span: Span,
    },
    /// `class Name { members }` (Mikasa-specific; lowers to struct + impl).
    Class {
        name: String,
        members: Vec<ClassMember>,
        span: Span,
    },
    /// `impl Target { items }` / `impl Trait for Target { items }`.
    Impl {
        trait_name: Option<String>,
        target: String,
        items: Vec<Item>,
        span: Span,
    },
    /// `trait Name { items }`.
    Trait {
        name: String,
        items: Vec<Item>,
        span: Span,
    },
    /// `enum Name { Variant, Variant(T), ... }` — variants kept as raw source.
    Enum {
        name: String,
        variants: Vec<String>,
        span: Span,
    },
    /// `import ... from path`.
    Import {
        kind: ImportKind,
        path: String,
        span: Span,
    },
    /// A top-level statement (Mikasa allows free-standing statements, which the
    /// transpiler wraps into `fn main`). Carries the expr-layer statement.
    Stmt(expr::Stmt),
    /// Kept last so existing serialized Item discriminants are unchanged.
    /// Native/JIT/VM source loaders specialize this before emission.
    GenericFunction {
        name: String,
        type_params: String,
        params: Vec<Param>,
        return_type: Option<Type>,
        is_unsafe: bool,
        body: Block,
        span: Span,
    },
    /// Transparent alias, erased before Astra execution and bytecode emission.
    TypeAlias {
        name: String,
        type_params: Option<String>,
        value: Type,
        span: Span,
    },
    /// A sealed named struct. Appended for legacy bytecode compatibility.
    InvariantStruct(crate::invariants::Spec),
    /// `test "name" { ... }` or `test "name" (seed: int) { ... }`.
    /// Appended so older bytecode discriminants stay unchanged. Builders strip
    /// tests before writing an artifact.
    Test {
        name: String,
        /// `Some("seed")` when the test draws integer cases from a seed.
        seed: Option<String>,
        body: Block,
        span: Span,
    },
    /// `const NAME: T = value`, or `static` when `changes`. `rust_forms` puts the value where
    /// the name is used, so no backend receives it.
    Const {
        name: String,
        ty: Type,
        value: expr::Expr,
        changes: bool,
        span: Span,
    },
}

/// Parse a whole Mikasa source file into a [`Program`]. Never panics.
pub fn parse_program(source: &str) -> Program {
    parse_program_mode(source, false, false)
}

/// Astra admits only task-forwarding async declarations, not general coroutines.
pub fn parse_native_program(source: &str) -> Program {
    parse_program_mode(source, true, false)
}

/// Parse for the managed AOT profile. Built-in imports keep a leading `@`
/// followed by their stable module identity, so they never collide with files.
pub fn parse_managed_program(source: &str) -> Program {
    parse_program_mode(source, true, true)
}

fn parse_program_mode(source: &str, native_async: bool, managed: bool) -> Program {
    match crate::macros::expand_source(source) {
        Ok(expansion) => {
            let wrappers = match crate::property_wrappers::lower_source(&expansion.source) {
                Ok(lowered) => lowered,
                Err(error) => {
                    return Program {
                        items: vec![],
                        errors: vec![ProgramError {
                            span: expansion.original_span(error.span),
                            message: error.message,
                        }],
                        source: source.to_owned(),
                    }
                }
            };
            // The managed profile lowers these declarations itself.
            let observed = if !managed {
                crate::sugar::observers(wrappers.source.as_ref())
            } else {
                crate::labels::Lowered::unchanged(wrappers.source.as_ref())
            };
            let inheritance = match crate::inheritance::lower_source(&observed.source) {
                Ok(lowered) => lowered,
                Err(error) => {
                    return Program {
                        items: vec![],
                        errors: vec![ProgramError {
                            span: expansion.original_span(
                                wrappers.original_span(observed.original_span(error.span)),
                            ),
                            message: error.message,
                        }],
                        source: source.to_owned(),
                    }
                }
            };
            let links = match crate::link::lower_source(&inheritance.source) {
                Ok(lowered) => lowered,
                Err(error) => {
                    return Program {
                        items: vec![],
                        errors: vec![ProgramError {
                            span: expansion.original_span(wrappers.original_span(
                                observed.original_span(inheritance.original_span(error.span)),
                            )),
                            message: error.message,
                        }],
                        source: source.to_owned(),
                    }
                }
            };
            let sugar = if !managed {
                crate::sugar::lower_source(links.source.as_ref())
            } else {
                crate::labels::Lowered::unchanged(links.source.as_ref())
            };
            let labels = crate::labels::lower_source(sugar.source.as_ref());
            let mutating = crate::sugar::mutating_methods(labels.source.as_ref());
            let text = mutating.source.as_ref();
            let tokens = if managed {
                let mut tokens: Vec<Token> = Tokenizer::source_tokens(text)
                    .map(|(mut token, range)| {
                        if let Some(info) = &mut token.location_data {
                            info.range = (range.start, range.end);
                        }
                        token
                    })
                    .collect();
                crate::module_access::lower(&mut tokens);
                tokens
            } else {
                Tokenizer::new(text.to_owned()).into_tokens()
            };
            let parse = || parse_tokens_mode(text, tokens, false, native_async, false, managed);
            let mut program = if managed {
                expr::with_line_statements(parse)
            } else {
                parse()
            };
            // Managed codegen resolves each alias in the importing module's scope.
            if !managed {
                crate::import_aliases::lower_flat(&mut program);
            }
            for error in &mut program.errors {
                let span = labels.original_span(mutating.original_span(error.span));
                let span = sugar.original_span(span);
                let span = inheritance.original_span(links.original_span(span));
                error.span =
                    expansion.original_span(wrappers.original_span(observed.original_span(span)));
            }
            program
        }
        Err(error) => Program {
            items: vec![],
            errors: vec![ProgramError {
                span: error.span,
                message: error.message,
            }],
            source: source.to_owned(),
        },
    }
}

/// Parse the ordinary language with exact source byte spans for diagnostics.
pub fn parse_diagnostics(source: &str) -> Program {
    parse_diagnostics_for_target(source, crate::config::ConfigTarget::host("rust"))
}

/// Target-aware diagnostics for editor cross-target previews. This preserves
/// the same compiler config filtering and source mapping.
pub fn parse_diagnostics_for_target(
    source: &str,
    target: crate::config::ConfigTarget<'_>,
) -> Program {
    parse_diagnostics_mode(source, target, false)
}

/// Diagnostics parse for the language server. Bodies also keep bindings
/// written in Rust spellings and inline modules contribute their items.
/// Use it for editor analysis only.
pub fn parse_editor(source: &str, target: crate::config::ConfigTarget<'_>) -> Program {
    parse_diagnostics_mode(source, target, true)
}

fn parse_diagnostics_mode(
    source: &str,
    target: crate::config::ConfigTarget<'_>,
    editor: bool,
) -> Program {
    let expansion = match crate::macros::expand_source(source) {
        Ok(expansion) => expansion,
        Err(error) => {
            return Program {
                items: vec![],
                errors: vec![ProgramError {
                    span: error.span,
                    message: error.message,
                }],
                source: source.to_owned(),
            }
        }
    };
    // Comptime diagnostics use exactly the same bounded evaluation as the
    // compiler. Target attributes emitted by macros remain byte-masked.
    let configured = if expansion.source.contains("comptime") {
        crate::config::filter_source(&expansion.source, target)
    } else {
        Ok(std::borrow::Cow::Borrowed(expansion.source.as_ref()))
    };
    let selected = match configured {
        Ok(selected) => selected,
        Err(error) => {
            return Program {
                items: vec![],
                errors: vec![ProgramError {
                    span: expansion.original_span(error.span),
                    message: error.message,
                }],
                source: source.to_owned(),
            }
        }
    };
    let comptime = match crate::comptime::lower_source_mapped(&selected) {
        Ok(lowered) => lowered,
        Err(error) => {
            return Program {
                items: vec![],
                errors: vec![ProgramError {
                    span: expansion.original_span(error.span),
                    message: error.message,
                }],
                source: source.to_owned(),
            }
        }
    };
    let wrappers = match crate::property_wrappers::lower_source(&comptime.source) {
        Ok(lowered) => lowered,
        Err(error) => {
            return Program {
                items: vec![],
                errors: vec![ProgramError {
                    span: expansion.original_span(comptime.original_span(error.span)),
                    message: error.message,
                }],
                source: source.to_owned(),
            }
        }
    };
    // The editor keeps what was written; `check` sees what will run.
    let unchanged = crate::labels::Lowered::unchanged;
    let observed = if editor {
        unchanged(wrappers.source.as_ref())
    } else {
        crate::sugar::observers(wrappers.source.as_ref())
    };
    let inheritance =
        match crate::inheritance::lower_source(&observed.source) {
            Ok(lowered) => lowered,
            Err(error) => {
                return Program {
                    items: vec![],
                    errors: vec![ProgramError {
                        span: expansion.original_span(comptime.original_span(
                            wrappers.original_span(observed.original_span(error.span)),
                        )),
                        message: error.message,
                    }],
                    source: source.to_owned(),
                }
            }
        };
    let links = match crate::link::lower_source(&inheritance.source) {
        Ok(lowered) => lowered,
        Err(error) => {
            return Program {
                items: vec![],
                errors: vec![ProgramError {
                    span: expansion.original_span(comptime.original_span(
                        wrappers.original_span(inheritance.original_span(error.span)),
                    )),
                    message: error.message,
                }],
                source: source.to_owned(),
            }
        }
    };
    let sugar = if editor {
        unchanged(links.source.as_ref())
    } else {
        crate::sugar::lower_source(links.source.as_ref())
    };
    let labels = crate::labels::lower_source(sugar.source.as_ref());
    let mutating = crate::sugar::mutating_methods(labels.source.as_ref());
    let expanded = mutating.source.as_ref();
    let tokens = Tokenizer::source_tokens(expanded)
        .map(|(mut token, range)| {
            if let Some(info) = &mut token.location_data {
                info.range = (range.start, range.end);
            }
            token
        })
        .collect();
    let mut program = parse_tokens_mode(expanded, tokens, false, false, editor, false);
    // The editor is backend-neutral; well-formed async function bodies are
    // allowed in Rust and checked again by the native-specific loader.
    // Do not suppress syntax errors or capability-checking diagnostics.
    program
        .errors
        .retain(|error| error.message != "async declarations require a backend-specific lowering");
    for error in &mut program.errors {
        let span = labels.original_span(mutating.original_span(error.span));
        let span = links.original_span(sugar.original_span(span));
        let span = observed.original_span(inheritance.original_span(span));
        error.span = expansion.original_span(comptime.original_span(wrappers.original_span(span)));
    }
    program
}

/// Parse a complete, unfiltered lexer stream for this exact source. The
/// normal trivia rules and body parser are identical to [`parse_program`].
/// Effect verification still uses its separate byte-accurate token stream.
pub fn parse_tokenized(source: &str, tokens: Vec<Token>) -> Program {
    parse_tokens(source, tokens, false, false)
}

/// Effect checking uses exactly the same grammar, but byte-accurate source
/// ranges to validate agreement between the annotation and the AST node.
pub(crate) fn parse_effect_tokens(source: &str, tokens: Vec<Token>) -> Program {
    let mut program = parse_tokens(source, tokens, true, false);
    crate::import_aliases::lower_flat(&mut program);
    program
}

/// Attributes that only advise the Rust compiler or its lints. They never change what a
/// program does, so every backend may ignore them.
fn is_hint(attribute: &str) -> bool {
    let Some(rest) = attribute
        .strip_prefix("#![")
        .or_else(|| attribute.strip_prefix("#["))
    else {
        return false;
    };
    let name: String = rest
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    matches!(
        name.as_str(),
        "inline" | "cold" | "must_use" | "allow" | "warn" | "expect" | "doc"
    )
}

/// Attributes the editor reads through so the item they decorate is still analysed.
fn is_editor_hint(attribute: &str) -> bool {
    let Some(rest) = attribute.strip_prefix("#[") else {
        return attribute.starts_with("#![");
    };
    let name: String = rest
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    matches!(
        name.as_str(),
        "cfg"
            | "cfg_attr"
            | "test"
            | "ignore"
            | "should_panic"
            | "path"
            | "macro_use"
            | "macro_export"
            | "no_mangle"
            | "serde"
            | "default"
            | "track_caller"
            | "unsafe"
            | "link"
            | "link_name"
            | "tokio"
            | "windows"
            | "windows_subsystem"
    )
}

fn parse_tokens(source: &str, raw: Vec<Token>, check_effects: bool, native_async: bool) -> Program {
    parse_tokens_mode(source, raw, check_effects, native_async, false, false)
}

fn parse_tokens_mode(
    source: &str,
    raw: Vec<Token>,
    check_effects: bool,
    native_async: bool,
    editor: bool,
    managed: bool,
) -> Program {
    let field_schemas = contracts::FieldSchemas::scan(&raw);
    let toks: Vec<Token> = raw
        .into_iter()
        .filter(|t| {
            let trivia = matches!(
                t.kind,
                TokenKind::Whitespace | TokenKind::Comment | TokenKind::DocComment | TokenKind::Eof
            ) || (t.kind == TokenKind::Attribute
                && (is_hint(&t.value) || (editor && is_editor_hint(&t.value))));
            let empty_nl = t.kind != TokenKind::Newline && t.value.trim().is_empty();
            !(trivia || empty_nl)
        })
        .collect();
    let mut p = ItemParser {
        toks,
        pos: 0,
        errors: Vec::new(),
        check_effects,
        native_async,
        editor,
        managed,
        nested_items: 0,
        field_schemas,
    };
    let items = p.parse_items(usize::MAX);
    if let Some(error) = crate::repr::diagnostic(source) {
        p.errors.push(error);
    }
    if let Some(span) = crate::visibility::unsupported_member_visibility(source) {
        p.errors.push(ProgramError {
            span,
            message: crate::visibility::MEMBER_VISIBILITY_ERROR.into(),
        });
    }
    p.errors.extend(
        crate::spelling::check(source)
            .into_iter()
            .map(|one| ProgramError {
                span: one.span,
                message: one.message,
            }),
    );
    let mut program = Program {
        items,
        errors: p.errors,
        source: source.to_string(),
    };
    crate::import_aliases::validate(&mut program);
    program
}

struct ItemParser {
    toks: Vec<Token>,
    pos: usize,
    errors: Vec<ProgramError>,
    check_effects: bool,
    native_async: bool,
    editor: bool,
    managed: bool,
    nested_items: usize,
    field_schemas: contracts::FieldSchemas,
}

impl ItemParser {
    // --- cursor helpers ---------------------------------------------------
    fn peek_val(&self) -> Option<&str> {
        self.toks.get(self.pos).map(|t| t.value.as_str())
    }
    fn peek_kind(&self) -> Option<TokenKind> {
        self.toks.get(self.pos).map(|t| t.kind)
    }
    fn bump(&mut self) -> Option<Token> {
        let t = self.toks.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }
    fn eat(&mut self, v: &str) -> bool {
        if self.peek_val() == Some(v) {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn at(&self, idx: usize) -> Option<&Token> {
        self.toks.get(idx)
    }
    fn cur_span(&self) -> Span {
        self.toks
            .get(self.pos)
            .map(span_of)
            .or_else(|| self.toks.last().map(span_of))
            .unwrap_or_default()
    }
    fn prev_end_span(&self) -> Span {
        self.toks
            .get(self.pos.saturating_sub(1))
            .map(span_of)
            .unwrap_or_default()
    }
    fn err(&mut self, message: impl Into<String>) {
        let span = self.cur_span();
        self.errors.push(ProgramError {
            span,
            message: message.into(),
        });
    }
    fn is_ident(&self) -> bool {
        matches!(
            self.peek_kind(),
            Some(TokenKind::Identifier)
                | Some(TokenKind::Keyword)
                | Some(TokenKind::Type)
                | Some(TokenKind::Param)
                | Some(TokenKind::ParamType)
                | Some(TokenKind::ReturnType)
        )
    }

    /// Parse items until `}` or end-of-range (`limit` is an absolute token
    /// index ceiling, `usize::MAX` for the whole file).
    fn parse_items(&mut self, limit: usize) -> Vec<Item> {
        let mut items = Vec::new();
        while self.pos < self.toks.len() && self.pos < limit {
            match self.peek_val() {
                Some("}") => break,
                Some(";") | Some(",") => {
                    self.bump();
                    continue;
                }
                _ => {}
            }
            // Newline tokens are statement separators between items.
            if self.peek_kind() == Some(TokenKind::Newline) {
                self.bump();
                continue;
            }
            let before = self.pos;
            self.parse_item_into(&mut items);
            if self.pos == before {
                self.bump(); // guarantee progress
            }
        }
        items
    }

    fn parse_item_into(&mut self, out: &mut Vec<Item>) {
        let mut opaque_attr = false;
        // The declaration AST also drives Rust-side diagnostics. Recognize
        // explicit derives on items here, instead of treating them as stray
        // expression statements. Config and Astra admission remain separate.
        let prefix_end = self.toks[self.pos..]
            .iter()
            .position(|token| {
                !matches!(
                    token.kind,
                    TokenKind::DocComment | TokenKind::Attribute | TokenKind::Newline
                )
            })
            .map_or(self.toks.len(), |offset| self.pos + offset);
        let derive_span = self.toks[self.pos..prefix_end].iter().find_map(|token| {
            (token.kind == TokenKind::Attribute && crate::derives::names(&token.value).is_some())
                .then_some(span_of(token))
        });
        let repr_span = self.toks[self.pos..prefix_end].iter().find_map(|token| {
            (token.kind == TokenKind::Attribute && crate::repr::is_repr(&token.value))
                .then_some(span_of(token))
        });
        if self.check_effects || derive_span.is_some() || repr_span.is_some() {
            while matches!(
                self.peek_kind(),
                Some(TokenKind::DocComment | TokenKind::Attribute)
            ) {
                let token = self.bump().unwrap();
                opaque_attr |= token.kind == TokenKind::Attribute;
                if let Some(Err(message)) = crate::derives::names(&token.value) {
                    self.errors.push(ProgramError {
                        span: span_of(&token),
                        message: message.into(),
                    });
                }
                while self.peek_kind() == Some(TokenKind::Newline) {
                    self.bump();
                }
            }
        }
        // The loader retains visibility separately from the execution AST.
        // Accept one explicit modifier only on a named declaration.
        let visibility = if matches!(self.peek_val(), Some("pub" | "public" | "private")) {
            let token = self.bump().unwrap();
            if token.value != "private" && self.eat("(") && (!self.eat("crate") || !self.eat(")")) {
                self.err("expected pub(crate) visibility");
                return;
            }
            Some(span_of(&token))
        } else {
            None
        };
        if let Some(span) = derive_span.or(repr_span) {
            while self.peek_val() == Some("codable") {
                self.bump();
            }
            if !matches!(self.peek_val(), Some("struct" | "class" | "enum")) {
                self.errors.push(ProgramError {
                    span,
                    message: "derive/repr is allowed on a struct, class or enum".into(),
                });
            }
        }
        if self.editor && self.parse_editor_item(out) {
            return;
        }
        if let Some(span) = visibility {
            if !matches!(
                self.peek_val(),
                Some(
                    "func"
                        | "async"
                        | "unsafe"
                        | "type"
                        | "struct"
                        | "class"
                        | "enum"
                        | "trait"
                        | "const"
                        | "static"
                )
            ) {
                self.errors.push(ProgramError {
                    span,
                    message: "visibility modifier must precede a named declaration".into(),
                });
            }
        }
        let item = match self.peek_val() {
            Some("import") | Some("use") => self.parse_import(),
            Some("async") => self.parse_async_function(),
            Some("func") => self.parse_function(false),
            Some("unsafe") if self.at(self.pos + 1).map(|t| t.value.as_str()) == Some("func") => {
                self.bump(); // unsafe
                self.parse_function(true)
            }
            Some("type") if self.at(self.pos + 1).is_some_and(is_ident_tok) => self.parse_alias(),
            Some("struct") => self.parse_struct(),
            Some("class") => self.parse_class(),
            Some("impl") => self.parse_impl(),
            Some("trait") => self.parse_trait(),
            Some("enum") => self.parse_enum(),
            Some("test") => self.parse_test(),
            Some("const" | "static")
                if self
                    .at(self.pos + 1)
                    .is_some_and(|t| is_ident_tok(t) || t.value == "mut") =>
            {
                self.parse_const()
            }
            // Anything else is one or more free-standing statements (the
            // transpiler wraps these into `fn main`). These can yield several
            // `Item::Stmt`s from a single slice, so push directly.
            _ => {
                self.parse_free_stmts(out);
                return;
            }
        };
        if let Some(mut item) = item {
            if opaque_attr {
                if let Item::Function { body, span, .. }
                | Item::GenericFunction { body, span, .. } = &mut item
                {
                    *body =
                        opaque_effect_body(*span, "function attribute may transform its behavior");
                }
            }
            out.push(item);
        }
    }

    /// Item forms the editor reads through: inline modules, extern blocks and
    /// extra function qualifiers. Returns true when the item was consumed.
    fn parse_editor_item(&mut self, out: &mut Vec<Item>) -> bool {
        let next = self.at(self.pos + 1).map(|t| t.value.clone());
        match self.peek_val() {
            Some("mod") if next.is_some() => {
                self.bump(); // mod
                self.bump(); // name
                if self.peek_val() == Some("{") {
                    let items = self.parse_braced_items();
                    out.extend(items);
                } else {
                    self.eat(";");
                }
                true
            }
            Some("extern") | Some("unsafe")
                if self.peek_val() == Some("extern") || next.as_deref() == Some("extern") =>
            {
                self.eat("unsafe");
                self.eat("extern");
                if self.peek_val() == Some("crate") {
                    self.bump();
                    if let Some(t) = self.bump() {
                        out.push(Item::Import {
                            kind: ImportKind::Alias(t.value),
                            path: String::new(),
                            span: self.prev_end_span(),
                        });
                    }
                    return true;
                }
                if matches!(
                    self.peek_kind(),
                    Some(TokenKind::String | TokenKind::InterpolatedString)
                ) {
                    self.bump();
                }
                if self.peek_val() == Some("{") {
                    let items = self.parse_braced_items();
                    out.extend(items);
                    return true;
                }
                false
            }
            Some("const" | "unsafe" | "async")
                if matches!(next.as_deref(), Some("unsafe" | "extern" | "async"))
                    || (self.peek_val() == Some("const") && next.as_deref() == Some("func")) =>
            {
                self.bump();
                self.parse_editor_item(out)
            }
            _ => false,
        }
    }

    // --- import -----------------------------------------------------------
    fn parse_import(&mut self) -> Option<Item> {
        let start = self.cur_span();
        self.bump(); // import / use

        // Dynamic file form: `import("file.mika")` / `import('file.mika')`.
        if self.eat("(") {
            let path = self
                .bump()
                .map(|t| t.value.trim_matches('"').trim_matches('\'').to_string())
                .unwrap_or_default();
            self.eat(")");
            let _ = self.eat(";");
            let span = Span::merge(start, self.prev_end_span());
            return Some(Item::Import {
                kind: ImportKind::File,
                path,
                span,
            });
        }

        let kind;
        if self.eat("{") {
            // Inside an import list the tokenizer tags names as `ModuleVar`,
            // not `Identifier` — collect any token that isn't a delimiter.
            let mut parts = Vec::new();
            while let Some(v) = self.peek_val() {
                if v == "}" {
                    break;
                }
                let token = self.bump().unwrap();
                if token.kind != TokenKind::Newline {
                    parts.push(token.value);
                }
            }
            if !self.eat("}") {
                self.err("expected closing brace in named import");
            }
            // `{*}` is every export; `self` is the module under its own name.
            let own = parts.iter().position(|part| part == "self");
            if let Some(own) = own {
                parts.remove(own);
            }
            let kind_of = if parts == ["*"] {
                return Some(self.finish_import(start, ImportKind::Glob));
            } else {
                crate::named_imports::parse(&parts).map(|mut bindings| {
                    if own.is_some() {
                        bindings.push(crate::named_imports::NamedBinding {
                            name: "self".into(),
                            alias: None,
                        });
                    }
                    bindings
                })
            };
            kind = match kind_of {
                Ok(bindings) if bindings.iter().any(|b| b.alias.is_some()) => {
                    ImportKind::AliasedItems(bindings)
                }
                Ok(bindings) => ImportKind::Items(bindings.into_iter().map(|b| b.name).collect()),
                Err(message) => {
                    self.errors.push(ProgramError {
                        span: Span::merge(start, self.prev_end_span()),
                        message,
                    });
                    ImportKind::Items(Vec::new())
                }
            };
        } else if self.peek_val() == Some("*") {
            self.bump();
            kind = ImportKind::Glob;
        } else if self.peek_val() != Some("from") {
            // Alias form `import name from path` — the name is a single token
            // (Identifier or ModuleVar).
            kind = ImportKind::Alias(self.bump().map(|t| t.value).unwrap_or_default());
        } else {
            kind = ImportKind::Glob;
        }
        Some(self.finish_import(start, kind))
    }

    fn finish_import(&mut self, start: Span, kind: ImportKind) -> Item {
        // `from <path>` — path may be dotted (`std.io`) or `::`-pathed.
        let mut path = String::new();
        if self.eat("from") {
            while let Some(t) = self.toks.get(self.pos) {
                if t.kind == TokenKind::Newline || matches!(t.value.as_str(), ";") {
                    break;
                }
                path.push_str(&t.value);
                self.pos += 1;
            }
        }
        let span = Span::merge(start, self.prev_end_span());
        if let Err(message) =
            crate::crate_namespace::parse(path.trim_matches('"').trim_matches('\''))
        {
            self.errors.push(ProgramError { span, message });
        }
        // A bare utility name may be a sibling file; the loader decides that.
        if !crate::builtin_imports::is_bare_utility(&path) {
            if let Some(message) = crate::builtin_imports::bare_message(&path) {
                self.errors.push(ProgramError { span, message });
            }
        }
        if self.managed && path.starts_with('@') {
            match crate::builtin_imports::resolve(&path) {
                Some(module) => path = format!("@{module}"),
                None => self.errors.push(ProgramError {
                    span,
                    message: crate::builtin_imports::unknown_message(&path),
                }),
            }
        } else if path.starts_with('@')
            && crate::builtin_imports::cargo_adapter_alias(&path).is_none()
        {
            if let Some(module) = crate::builtin_imports::resolve(&path) {
                // Explicit built-in utilities must bypass the legacy sibling
                // fallback. The loader clears this marker when merging them;
                // the capability-only AST uses their stable canonical names.
                if self.check_effects || !crate::builtin_imports::is_fallback_utility(module) {
                    path = module.to_owned();
                }
            } else {
                self.errors.push(ProgramError {
                    span,
                    message: crate::builtin_imports::unknown_message(&path),
                });
            }
        }
        Item::Import { kind, path, span }
    }

    fn parse_test(&mut self) -> Option<Item> {
        let start = self.cur_span();
        self.bump(); // test
        let name = match self.toks.get(self.pos) {
            Some(token) if token.kind == TokenKind::String => {
                let raw = self.bump().unwrap().value;
                raw.trim_matches('"').to_string()
            }
            _ => {
                self.err("expected a test name in quotes");
                return None;
            }
        };
        let mut seed = None;
        if self.eat("(") {
            let param = self.expect_ident("seed name");
            if self.eat(":") {
                let ty = self.parse_type_until(&[")"]);
                if ty != Type::Int && ty != Type::Unknown {
                    self.err("a property test seed must be an int");
                }
            }
            if !self.eat(")") {
                self.err("expected `)` after the test seed");
            }
            seed = Some(param);
        }
        let body = self.parse_braced_block();
        Some(Item::Test {
            name,
            seed,
            span: Span::merge(start, body.span),
            body,
        })
    }

    // --- function ---------------------------------------------------------
    /// Tail delegation is a real hot Task, not a fake blocking coroutine.
    /// Retype the sole return to Task; evaluating the supported constructor
    /// schedules work immediately and caller-side await waits for its result.
    fn parse_async_function(&mut self) -> Option<Item> {
        let start = self.cur_span();
        let first_token = self.pos;
        self.bump(); // async
        if self.peek_val() != Some("func") {
            self.err("expected `func` after `async`");
            return None;
        }
        let mut item = self.parse_function(false)?;
        let native_async = self.native_async;
        let fail = |errors: &mut Vec<ProgramError>| {
            errors.push(ProgramError {
                span: start,
                message: if native_async {
                    "native async func requires TaskResult and a single `return await Task::sleep/sum/hash(...)`; arbitrary coroutine bodies are unsupported"
                } else {
                    "async declarations require a backend-specific lowering"
                }.into(),
            });
        };
        let Item::Function {
            name,
            return_type,
            body,
            span,
            ..
        } = &mut item
        else {
            fail(&mut self.errors);
            return Some(item);
        };
        // The entry point may use the same `async func main` spelling on
        // every backend. Astra's entry drives the checked task runtime; its
        // await expressions are lowered to the portable task wait operation.
        if name == "main"
            && self.nested_items == 0
            && matches!(return_type, None | Some(Type::Int) | Some(Type::Unit))
        {
            *span = Span::merge(start, *span);
            return Some(item);
        }
        if name == "main"
            || self.nested_items != 0
            || body.tail.is_some()
            || !matches!(return_type, Some(Type::Named(n, args)) if n == "TaskResult" && args.is_empty())
        {
            fail(&mut self.errors);
            return Some(item);
        }
        let [expr::Stmt::Return {
            value: Some(value), ..
        }] = body.stmts.as_mut_slice()
        else {
            fail(&mut self.errors);
            return Some(item);
        };
        let expr::ExprKind::Call {
            callee,
            args,
            turbofish: None,
        } = &value.kind
        else {
            fail(&mut self.errors);
            return Some(item);
        };
        let [task] = args.as_slice() else {
            fail(&mut self.errors);
            return Some(item);
        };
        let allowed = matches!(&callee.kind, expr::ExprKind::Ident(n) if n == "await_task")
            && self.toks[first_token..self.pos.min(self.toks.len())]
                .iter()
                .any(|token| token.value == "await" && span_of(token) == callee.span)
            && matches!(&task.kind, expr::ExprKind::Call { callee, args, turbofish: None }
                if args.iter().all(Self::task_argument) && matches!(&callee.kind, expr::ExprKind::Path { segments }
                    if segments.len() == 2 && segments[0] == "Task" && matches!(segments[1].as_str(), "sleep" | "sum" | "hash")));
        if !allowed {
            fail(&mut self.errors);
            return Some(item);
        }
        *value = task.clone();
        *return_type = Some(Type::Named("Task".into(), vec![]));
        *span = Span::merge(start, *span);
        Some(item)
    }

    fn task_argument(arg: &expr::Expr) -> bool {
        match &arg.kind {
            expr::ExprKind::Ident(_) | expr::ExprKind::Literal(expr::Literal::Int(_)) => true,
            expr::ExprKind::Unary {
                op: expr::UnOp::Neg,
                expr,
            } => Self::task_argument(expr),
            expr::ExprKind::Binary { lhs, rhs, .. } => {
                Self::task_argument(lhs) && Self::task_argument(rhs)
            }
            _ => false,
        }
    }
    /// Index of the function name in `func RET name(...)`, whatever `RET` spells.
    fn editor_function_name(&self) -> Option<usize> {
        let mut i = self.pos;
        let mut depth = 0i32;
        let value = |i: usize| self.at(i).map(|t| t.value.as_str()).unwrap_or("");
        while let Some(t) = self.at(i) {
            match t.value.as_str() {
                "<" | "(" | "[" => depth += 1,
                ">" if i > 0 && value(i - 1) == "-" => {}
                ">" | ")" | "]" => depth -= 1,
                ">>" => depth -= 2,
                "{" | ";" => return None,
                _ if t.kind == TokenKind::Newline && depth == 0 => return None,
                name if depth == 0
                    && name
                        .chars()
                        .next()
                        .is_some_and(|c| c == '_' || c.is_alphabetic())
                    && !matches!(
                        name,
                        "fn" | "mut" | "dyn" | "impl" | "const" | "unsafe" | "extern"
                    ) =>
                {
                    let after = value(i + 1);
                    if after == "(" {
                        return Some(i);
                    }
                    if after == "<" {
                        let mut j = i + 1;
                        let mut angles = 0i32;
                        while let Some(n) = self.at(j) {
                            match n.value.as_str() {
                                "<" => angles += 1,
                                ">" if value(j - 1) != "-" => angles -= 1,
                                ">>" => angles -= 2,
                                "{" | ";" => break,
                                _ => {}
                            }
                            j += 1;
                            if angles <= 0 {
                                if value(j) == "(" {
                                    return Some(i);
                                }
                                break;
                            }
                        }
                    }
                }
                _ => {}
            }
            i += 1;
        }
        None
    }

    fn parse_function(&mut self, is_unsafe: bool) -> Option<Item> {
        let start = self.cur_span();
        let token_start = self.pos;
        self.bump(); // func
                     // The established Mikasa spelling is func<T> T name(...).
                     // Also recognize a declaration-side Rust-style name<T>.
        let mut type_params =
            (self.peek_val() == Some("<")).then(|| self.collect_balanced_angles());
        let mut return_type = None;
        let declared = self.editor.then(|| self.editor_function_name()).flatten();
        let name = if let Some(at) = declared {
            if at > self.pos {
                let spelling: String = self.toks[self.pos..at]
                    .iter()
                    .map(|t| t.value.as_str())
                    .collect();
                return_type = Some(expr::type_from_source(&spelling));
            }
            self.pos = at;
            self.bump().map(|t| t.value).unwrap_or_default()
        } else if self.peek_kind() == Some(TokenKind::ReturnType) {
            let candidate = self.bump().unwrap().value;
            let angles = (self.peek_val() == Some("<")).then(|| self.collect_balanced_angles());
            if angles.is_some() && self.peek_val() == Some("(") {
                if type_params.is_some() {
                    self.err("generic parameters declared twice");
                }
                type_params = angles;
                candidate
            } else {
                let mut spelling = candidate;
                if let Some(angles) = angles {
                    spelling.push_str(&angles);
                }
                return_type = Some(expr::type_from_source(&spelling));
                self.expect_ident("function name")
            }
        } else {
            if self.peek_val() == Some("&") {
                return_type = self.reference_before_name();
            }
            self.expect_ident("function name")
        };
        if self.peek_val() == Some("<") {
            if type_params.is_some() {
                self.err("generic parameters declared twice");
            }
            type_params = Some(self.collect_balanced_angles());
        }
        let params = self.parse_params();
        if return_type.is_none()
            && self.peek_val() == Some("-")
            && self.at(self.pos + 1).map(|t| t.value.as_str()) == Some(">")
        {
            self.bump(); // -
            self.bump(); // >
            let end = contracts::arrow_type_end(&self.toks, self.pos);
            let ty: String = self.toks[self.pos..end]
                .iter()
                .filter(|t| t.kind != TokenKind::Newline)
                .map(|t| t.value.as_str())
                .collect();
            self.pos = end;
            return_type = Some(expr::type_from_source(&ty));
        }
        // A brace on the next line still belongs to the function. Only
        // consume intervening newlines if there is a braced body to attach.
        let mut after_newlines = self.pos;
        while self
            .at(after_newlines)
            .is_some_and(|t| t.kind == TokenKind::Newline)
        {
            after_newlines += 1;
        }
        if self.at(after_newlines).is_some_and(|t| t.value == "{") {
            self.pos = after_newlines;
        }
        if self.editor && self.peek_val() == Some("where") {
            let mut depth = 0i32;
            while let Some(v) = self.peek_val() {
                match v {
                    "(" | "[" | "<" => depth += 1,
                    ")" | "]" | ">" => depth -= 1,
                    "{" | ";" if depth <= 0 => break,
                    _ => {}
                }
                self.bump();
            }
        }
        let clauses = self.contract_header(&params);
        if !clauses.is_empty() && type_params.is_some() {
            self.err("requires/ensures/ghost are not supported on generic functions");
        }
        if !clauses.is_empty() && self.nested_items > 0 {
            self.err("contracts are supported on free functions only");
        }
        let body_start = self.pos;
        let mut body = if self.peek_val() == Some("=")
            && self.at(self.pos + 1).map(|t| t.value.as_str()) == Some(">")
        {
            let arrow_span = self.cur_span();
            self.bump(); // =
            self.bump(); // >
            let end = self.find_expr_stmt_end();
            let slice = &self.toks[self.pos..end];
            let (mut stmts, tail, errs) = {
                let (b, e) = self.parse_body_tokens(slice);
                (b.stmts, b.tail.map(|t| *t), e)
            };
            for e in errs {
                self.errors.push(ProgramError {
                    span: e.span,
                    message: e.message,
                });
            }
            self.pos = end;
            let ret_expr = tail.or_else(|| {
                if let Some(expr::Stmt::Expr(e)) = stmts.pop() {
                    Some(e)
                } else {
                    None
                }
            });
            Block {
                stmts: if let Some(e) = ret_expr {
                    vec![expr::Stmt::Return {
                        value: Some(e),
                        span: arrow_span,
                    }]
                } else {
                    stmts
                },
                tail: None,
                span: Span::merge(arrow_span, self.prev_end_span()),
            }
        } else {
            self.parse_braced_block()
        };
        if let (Some(first), Some(last)) = (clauses.first(), clauses.last()) {
            let span = Span::merge(first.span, last.span);
            if let Err(err) = contracts::check_body(&self.toks[body_start..self.pos], &clauses) {
                self.errors.push(ProgramError {
                    span: err.span,
                    message: err.message,
                });
            }
            body.stmts
                .insert(0, expr::Stmt::Contracts { clauses, span });
        }
        let span = Span::merge(start, self.prev_end_span());
        if self.check_effects {
            if let Some(reason) = crate::capabilities::opaque_function_tokens(
                &self.toks[token_start..self.pos.min(self.toks.len())],
            ) {
                body = opaque_effect_body(span, reason);
            }
        }
        Some(if let Some(type_params) = type_params {
            Item::GenericFunction {
                name,
                type_params,
                params,
                return_type,
                is_unsafe,
                body,
                span,
            }
        } else {
            Item::Function {
                name,
                params,
                return_type,
                is_unsafe,
                body,
                span,
            }
        })
    }

    /// The `&'a int` of `func<'a> &'a int read(...)`, up to the name, which
    /// is the word before the parameter list.
    fn reference_before_name(&mut self) -> Option<Type> {
        let open = (self.pos..self.toks.len())
            .take_while(|&at| !matches!(self.toks[at].value.as_str(), "{" | "}" | ";"))
            .find(|&at| self.toks[at].value == "(")?;
        let name = open.checked_sub(1).filter(|&name| name > self.pos)?;
        let mut spelling = String::new();
        for token in &self.toks[self.pos..name] {
            let word = |c: char| c.is_alphanumeric() || c == '_';
            if spelling.ends_with(word) && token.value.starts_with(word) {
                spelling.push(' ');
            }
            spelling.push_str(&token.value);
        }
        self.pos = name;
        Some(expr::type_from_source(&spelling))
    }

    fn contract_header(&mut self, params: &[Param]) -> Vec<Clause> {
        let names: Vec<_> = params.iter().map(|p| p.name.clone()).collect();
        let roots = contracts::field_roots_for_params(params);
        match contracts::read_header_with_fields(
            &self.toks,
            self.pos,
            &names,
            &roots,
            &self.field_schemas,
        ) {
            Ok(Some((clauses, end))) => {
                self.pos = end;
                clauses
            }
            Ok(None) => Vec::new(),
            Err(err) => {
                self.errors.push(ProgramError {
                    span: err.span,
                    message: err.message,
                });
                Vec::new()
            }
        }
    }

    /// Parse `( ... )` parameters: `name: Type` comma-separated. Tolerates
    /// `self` / `&self` / `&mut self` receivers.
    fn parse_params(&mut self) -> Vec<Param> {
        let mut params = Vec::new();
        if !self.eat("(") {
            return params;
        }
        while let Some(v) = self.peek_val() {
            if v == ")" {
                break;
            }
            // Skip `&` / `&mut` / `mut` before a receiver or parameter name.
            if v == "&" {
                self.bump();
                self.eat("mut");
            } else if v == "mut"
                && !matches!(
                    self.at(self.pos + 1).map(|t| t.value.as_str()),
                    Some(":" | "," | ")")
                )
            {
                self.bump();
            }
            if self.editor && self.peek_val() == Some("(") {
                self.bump();
                let mut depth = 1;
                while depth > 0 {
                    let Some(t) = self.bump() else { break };
                    match t.value.as_str() {
                        "(" => depth += 1,
                        ")" => depth -= 1,
                        "mut" | "," | "&" => {}
                        _ if t.kind != TokenKind::Newline => params.push(Param {
                            span: span_of(&t),
                            name: t.value,
                            ty: None,
                            has_default: false,
                        }),
                        _ => {}
                    }
                }
                if self.eat(":") {
                    self.parse_type_until(&[",", ")"]);
                }
                self.eat(",");
                continue;
            }
            if !self.is_ident() {
                self.bump();
                continue;
            }
            let p_start = self.cur_span();
            let name = self.bump().unwrap().value;
            let ty = if self.eat(":") {
                Some(self.parse_type_until(&[",", ")", "="]))
            } else {
                None
            };
            // Skip optional `= default_expr` in param list.
            let mut has_default = false;
            if self.eat("=") {
                has_default = true;
                let mut depth = 0i32;
                while let Some(t) = self.toks.get(self.pos) {
                    let v = t.value.as_str();
                    if depth == 0 && (v == "," || v == ")") {
                        break;
                    }
                    match v {
                        "(" | "[" | "{" => depth += 1,
                        ")" | "]" | "}" => depth -= 1,
                        _ => {}
                    }
                    self.pos += 1;
                }
            }
            params.push(Param {
                name,
                ty,
                span: Span::merge(p_start, self.prev_end_span()),
                has_default,
            });
            self.eat(",");
        }
        self.eat(")");
        params
    }

    fn parse_alias(&mut self) -> Option<Item> {
        let start = self.cur_span();
        self.bump(); // type
        let name = self.expect_ident("type alias name");
        let type_params = (self.peek_val() == Some("<")).then(|| self.collect_balanced_angles());
        if !self.eat("=") {
            self.err("expected `=` in type alias");
            return None;
        }
        let value = self.parse_type_until(&[";", "}"]);
        if value == Type::Unknown {
            self.err("expected a type on the right of `=`");
            return None;
        }
        self.eat(";");
        Some(Item::TypeAlias {
            name,
            type_params,
            value,
            span: Span::merge(start, self.prev_end_span()),
        })
    }

    // --- struct -----------------------------------------------------------
    fn parse_struct(&mut self) -> Option<Item> {
        match crate::invariants::read_at(&self.toks, self.pos) {
            Ok(Some((spec, end))) => {
                self.pos = end;
                return Some(Item::InvariantStruct(spec));
            }
            Err(err) => {
                self.errors.push(ProgramError {
                    span: err.span,
                    message: err.message,
                });
            }
            Ok(None) => {}
        }
        let start = self.cur_span();
        self.bump(); // struct
        let name = self.expect_ident("struct name");
        let generics = if self.peek_val() == Some("<") {
            Some(self.collect_balanced_angles())
        } else {
            None
        };
        let fields = self.parse_fields();
        let span = Span::merge(start, self.prev_end_span());
        Some(Item::Struct {
            name,
            generics,
            fields,
            span,
        })
    }

    /// Parse a `{ name: Type, ... }` field list.
    fn parse_fields(&mut self) -> Vec<Field> {
        let mut fields = Vec::new();
        if !self.eat("{") {
            return fields;
        }
        while let Some(v) = self.peek_val() {
            if v == "}" {
                break;
            }
            if v == "," || v == ";" || self.peek_kind() == Some(TokenKind::Newline) {
                self.bump();
                continue;
            }
            if !self.is_ident() {
                self.bump();
                continue;
            }
            // Every field is visible here; `pub` only matters to the Rust backend.
            if self.peek_val() == Some("pub")
                && self.at(self.pos + 1).is_some_and(|t| t.value != ":")
            {
                self.bump();
                if self.eat("(") {
                    self.bump();
                    self.eat(")");
                }
                continue;
            }
            let f_start = self.cur_span();
            let name = self.bump().unwrap().value;
            // A phantom parameter is an AST marker, not a runtime field.
            // Use a reserved non-source identifier to preserve the existing
            // serialized Field shape while preventing fabricated markers.
            if name == "phantom" && self.peek_val() != Some(":") {
                loop {
                    let marker = self.expect_ident("phantom type parameter");
                    if marker.is_empty() {
                        break;
                    }
                    fields.push(Field {
                        name: format!("@phantom {marker}"),
                        ty: None,
                        span: Span::merge(f_start, self.prev_end_span()),
                    });
                    if !self.eat(",") {
                        break;
                    }
                    // A comma can delimit the final marker from a named
                    // field on the same line.
                    if self.toks.get(self.pos + 1).is_some_and(|t| t.value == ":")
                        || self.peek_kind() == Some(TokenKind::Newline)
                        || self.peek_val() == Some("}")
                    {
                        break;
                    }
                }
                continue;
            }
            let ty = if self.eat(":") {
                Some(self.parse_type_until(&[",", ";", "}"]))
            } else {
                None
            };
            fields.push(Field {
                name,
                ty,
                span: Span::merge(f_start, self.prev_end_span()),
            });
            self.eat(",");
        }
        self.eat("}");
        fields
    }

    // --- class ------------------------------------------------------------
    fn parse_class(&mut self) -> Option<Item> {
        if let Err(err) = crate::invariants::read_at(&self.toks, self.pos) {
            self.errors.push(ProgramError {
                span: err.span,
                message: err.message,
            });
        }
        let start = self.cur_span();
        self.bump(); // class
        let name = self.expect_ident("class name");
        let mut members = Vec::new();
        if self.native_async
            && !self.managed
            && self.nested_items == 0
            && self.peek_val() == Some("<")
        {
            let open = self.cur_span();
            let generics = self.collect_balanced_angles();
            members.push(ClassMember::Field(Field {
                name: format!("{CLASS_GENERICS_MARKER}{generics}"),
                ty: None,
                span: Span::merge(open, self.prev_end_span()),
            }));
        }
        if self.eat("{") {
            while let Some(v) = self.peek_val() {
                if v == "}" {
                    break;
                }
                if v == "," || v == ";" || self.peek_kind() == Some(TokenKind::Newline) {
                    self.bump();
                    continue;
                }
                let before = self.pos;
                if let Some(m) = self.parse_class_member(&name) {
                    members.push(m);
                }
                if self.pos == before {
                    self.bump();
                }
            }
            self.eat("}");
        }
        let span = Span::merge(start, self.prev_end_span());
        Some(Item::Class {
            name,
            members,
            span,
        })
    }

    /// One class member. Disambiguates:
    ///   * `Name (`          → constructor (same name as the class)
    ///   * `RetType Name (`  → method
    ///   * `name :`          → field
    fn parse_class_member(&mut self, class_name: &str) -> Option<ClassMember> {
        let start = self.cur_span();
        // Constructor: `ClassName(`.
        if self.peek_val() == Some(class_name)
            && self.at(self.pos + 1).map(|t| t.value.as_str()) == Some("(")
        {
            self.bump(); // class name
            let params = self.parse_params();
            if !self.contract_header(&params).is_empty() {
                self.err("contracts are supported on free functions only");
            }
            let body = self.parse_braced_block();
            return Some(ClassMember::Constructor {
                params,
                body,
                span: Span::merge(start, self.prev_end_span()),
            });
        }
        // Method: a return type, including a balanced generic type such as
        // Vec<int>, followed by the method name and parameter list. Look
        // ahead without consuming tokens so fields keep their old parsing.
        let n1 = self.at(self.pos + 1).map(|t| t.value.as_str());
        let mut method_at = self.pos + 1;
        if n1 == Some("<") {
            let mut depth = 0i32;
            while let Some(token) = self.at(method_at) {
                match token.value.as_str() {
                    "<" => depth += 1,
                    ">" => depth -= 1,
                    _ => {}
                }
                method_at += 1;
                if depth <= 0 {
                    break;
                }
                if token.kind == TokenKind::Newline {
                    break;
                }
            }
        }
        let looks_method = self.is_ident()
            && self.at(method_at).is_some_and(is_ident_tok)
            && self.at(method_at + 1).map(|t| t.value.as_str()) == Some("(");
        if looks_method {
            let mut raw_type = self.bump().unwrap().value;
            if self.peek_val() == Some("<") {
                raw_type.push_str(&self.collect_balanced_angles());
            }
            let return_type = Some(expr::type_from_source(&raw_type));
            let name = self.bump().unwrap().value;
            let params = self.parse_params();
            if !self.contract_header(&params).is_empty() {
                self.err("contracts are supported on free functions only");
            }
            let body = self.parse_braced_block();
            return Some(ClassMember::Method {
                name,
                params,
                return_type,
                body,
                span: Span::merge(start, self.prev_end_span()),
            });
        }
        // Field: `name : Type`.
        if self.is_ident() && n1 == Some(":") {
            let name = self.bump().unwrap().value;
            self.eat(":");
            let ty = Some(self.parse_type_until(&[",", ";", "}"]));
            return Some(ClassMember::Field(Field {
                name,
                ty,
                span: Span::merge(start, self.prev_end_span()),
            }));
        }
        None
    }

    // --- impl / trait -----------------------------------------------------
    fn parse_impl(&mut self) -> Option<Item> {
        let start = self.cur_span();
        self.bump(); // impl
                     // Optional generics on the impl itself: `impl<T> ...` — skip them.
        let generic_impl = self.peek_val() == Some("<");
        if generic_impl {
            self.collect_balanced_angles();
        }
        let first = self.expect_ident("impl target");
        // `impl Trait for Target`.
        let (trait_name, target) = if self.eat("for") {
            (Some(first), self.expect_ident("impl target after `for`"))
        } else {
            (None, first)
        };
        // Skip any generics on the target.
        let generic_target = self.peek_val() == Some("<");
        if generic_target {
            self.collect_balanced_angles();
        }
        // The AST ordinarily erases the receiver mode. Preserve exactly
        // the supported safe Drop receiver without changing Param layout.
        let checked_drop_receiver = trait_name.as_deref() == Some("Drop")
            && !generic_impl
            && !generic_target
            && self.toks[self.pos..]
                .iter()
                .filter(|t| {
                    !matches!(
                        t.kind,
                        TokenKind::Newline | TokenKind::Comment | TokenKind::DocComment
                    )
                })
                .take(9)
                .map(|t| t.value.as_str())
                .eq(["{", "func", "void", "drop", "(", "&", "mut", "self", ")"]);
        if self.editor && self.peek_val() != Some("{") {
            while self.peek_val().is_some_and(|v| v != "{" && v != ";") {
                self.bump();
            }
        }
        let mut items = self.parse_braced_items();
        if checked_drop_receiver {
            if let [Item::Function { params, .. }] = items.as_mut_slice() {
                if let [param] = params.as_mut_slice() {
                    param.ty = Some(Type::Named(DROP_SELF_MARKER.into(), Vec::new()));
                }
            }
        }
        let span = Span::merge(start, self.prev_end_span());
        Some(Item::Impl {
            trait_name,
            target,
            items,
            span,
        })
    }

    fn parse_trait(&mut self) -> Option<Item> {
        let start = self.cur_span();
        self.bump(); // trait
        let name = self.expect_ident("trait name");
        if self.peek_val() == Some("<") {
            self.collect_balanced_angles();
        }
        if self.editor && self.peek_val() != Some("{") {
            while self.peek_val().is_some_and(|v| v != "{" && v != ";") {
                self.bump();
            }
        }
        let items = self.parse_braced_items();
        let span = Span::merge(start, self.prev_end_span());
        Some(Item::Trait { name, items, span })
    }

    // --- enum -------------------------------------------------------------
    fn parse_enum(&mut self) -> Option<Item> {
        let start = self.cur_span();
        self.bump(); // enum
        let name = self.expect_ident("enum name");
        if self.peek_val() == Some("<") {
            self.collect_balanced_angles();
        }
        let mut variants = Vec::new();
        if self.eat("{") {
            while let Some(v) = self.peek_val() {
                if v == "}" {
                    break;
                }
                if v == "," || self.peek_kind() == Some(TokenKind::Newline) {
                    self.bump();
                    continue;
                }
                if self.is_ident() {
                    let mut variant = self.bump().unwrap().value;
                    // Tuple/struct variant payload: keep it as raw source.
                    if matches!(self.peek_val(), Some("(") | Some("{")) {
                        let open = self.peek_val().unwrap().to_string();
                        let close = if open == "(" { ")" } else { "}" };
                        variant.push_str(&self.collect_balanced(&open, close));
                    }
                    variants.push(variant);
                } else {
                    self.bump();
                }
                self.eat(",");
            }
            self.eat("}");
        }
        let span = Span::merge(start, self.prev_end_span());
        Some(Item::Enum {
            name,
            variants,
            span,
        })
    }

    fn parse_const(&mut self) -> Option<Item> {
        let start = self.cur_span();
        let changes = self.bump().is_some_and(|t| t.value == "static");
        if changes {
            self.eat("mut");
        }
        let name = self.expect_ident("constant name");
        let from = self.pos;
        let end = self.stmt_slice_end(from);
        // The value may start on the next line.
        let (block, errs) = expr::parse_stmts_tokens(&self.const_tokens(&name, from, end));
        self.record_expr_errors(errs);
        self.pos = end;
        let span = Span::merge(start, self.prev_end_span());
        match block.stmts.into_iter().next() {
            Some(expr::Stmt::Let {
                ty,
                value: Some(value),
                ..
            }) => Some(Item::Const {
                name,
                ty: ty.unwrap_or(Type::Unknown),
                value,
                changes,
                span,
            }),
            _ => {
                self.err("expected `const NAME: Type = value`");
                None
            }
        }
    }

    /// The declaration after `const`, for the statement parser: `NAME: T = value`.
    fn const_tokens(&self, _name: &str, from: usize, end: usize) -> Vec<Token> {
        self.toks[from - 1..end].to_vec()
    }

    // --- free statement ---------------------------------------------------
    /// Parse free-standing statements (outside any item) by handing the token
    /// slice up to the next statement boundary to the expr layer — using the
    /// real tokens (no source reconstruction), so adjacency-sensitive forms
    /// like `x++` survive. Pushes every resulting statement as an `Item::Stmt`.
    fn parse_free_stmts(&mut self, out: &mut Vec<Item>) {
        let start = self.pos;
        let end = self.stmt_slice_end(start);
        if end <= start {
            self.bump();
            return;
        }
        let (block, errs) = if self.editor {
            expr::parse_editor_stmts(&self.toks[start..end])
        } else {
            expr::parse_stmts_tokens(&self.toks[start..end])
        };
        self.record_expr_errors(errs);
        self.pos = end;
        for stmt in block.stmts {
            out.push(Item::Stmt(stmt));
        }
        if let Some(e) = block.tail {
            out.push(Item::Stmt(expr::Stmt::Expr(*e)));
        }
    }

    /// Find the token index that ends a free statement starting at `from`:
    /// the matching close of any opened block, otherwise the next top-level
    /// Newline. Keeps multi-line constructs (if/while/match/closures) whole.
    fn stmt_slice_end(&self, from: usize) -> usize {
        let mut i = from;
        let mut depth = 0i32;
        while i < self.toks.len() {
            match self.toks[i].value.as_str() {
                "{" | "(" | "[" => depth += 1,
                "}" | ")" | "]" => {
                    if depth == 0 {
                        return i; // a closing brace of an enclosing item
                    }
                    depth -= 1;
                }
                _ => {}
            }
            if depth == 0 && self.toks[i].kind == TokenKind::Newline {
                return i + 1; // include the separator
            }
            i += 1;
        }
        self.toks.len()
    }

    fn find_expr_stmt_end(&self) -> usize {
        let mut depth = 0i32;
        let mut i = self.pos;
        while i < self.toks.len() {
            let t = &self.toks[i];
            if depth == 0 && (t.kind == TokenKind::Newline || t.value == ";") {
                return i;
            }
            match t.value.as_str() {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => {
                    if depth == 0 {
                        return i;
                    }
                    depth -= 1;
                }
                _ => {}
            }
            i += 1;
        }
        self.toks.len()
    }

    // --- shared body helpers ---------------------------------------------
    /// Parse a `{ ... }` body as a [`Block`] by handing the balanced token
    /// range straight to the expr-layer statement parser (no source
    /// reconstruction).
    fn parse_braced_block(&mut self) -> Block {
        let open = self.cur_span();
        if self.peek_val() != Some("{") {
            return empty_block(open);
        }
        let close = self.matching_brace(self.pos + 1);
        let (mut block, errs) = self.parse_body_tokens(&self.toks[self.pos + 1..close]);
        self.record_expr_errors(errs);
        block.span = Span::merge(open, self.at(close).map(span_of).unwrap_or(open));
        self.pos = close + 1; // past the `}`
        block
    }

    fn parse_body_tokens(&self, tokens: &[Token]) -> (Block, Vec<expr::ParseError>) {
        if self.check_effects {
            expr::parse_effect_stmts(tokens)
        } else if self.editor {
            expr::parse_editor_stmts(tokens)
        } else {
            expr::parse_stmts_tokens(tokens)
        }
    }

    /// Surface expr-layer parse errors (missing `)`, etc.) into the program's
    /// error list so `parse_program(...).errors` is non-empty on malformed input.
    fn record_expr_errors(&mut self, errs: Vec<expr::ParseError>) {
        for e in errs {
            self.errors.push(ProgramError {
                span: e.span,
                message: e.message,
            });
        }
    }

    /// Parse a `{ ... }` body as a list of items (impl / trait bodies).
    fn parse_braced_items(&mut self) -> Vec<Item> {
        if !self.eat("{") {
            return Vec::new();
        }
        let close = self.matching_brace(self.pos);
        self.nested_items += 1;
        let items = self.parse_items(close);
        self.nested_items -= 1;
        self.pos = close.max(self.pos);
        self.eat("}");
        items
    }

    /// Index of the `}` matching the `{` whose body starts at `from`.
    fn matching_brace(&self, from: usize) -> usize {
        let mut depth = 1i32;
        let mut i = from;
        while i < self.toks.len() {
            match self.toks[i].value.as_str() {
                "{" => depth += 1,
                "}" => {
                    depth -= 1;
                    if depth == 0 {
                        return i;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        self.toks.len()
    }

    /// Collect a balanced `<...>` run (generics) as raw text, including the
    /// angle brackets.
    fn collect_balanced_angles(&mut self) -> String {
        self.collect_balanced("<", ">")
    }

    fn collect_balanced(&mut self, open: &str, close: &str) -> String {
        let mut buf = String::new();
        if self.peek_val() != Some(open) {
            return buf;
        }
        let mut depth = 0i32;
        while let Some(t) = self.toks.get(self.pos) {
            let v = t.value.clone();
            if v == open {
                depth += 1;
            } else if v == close {
                depth -= 1;
            }
            buf.push_str(&v);
            self.pos += 1;
            if depth <= 0 {
                break;
            }
        }
        buf
    }

    /// Collect a type from tokens until one of `stops` (at depth 0) is hit, then
    /// resolve it through the shared lexicon.
    fn parse_type_until(&mut self, stops: &[&str]) -> Type {
        let mut buf = String::new();
        let mut depth = 0i32;
        while let Some(t) = self.toks.get(self.pos) {
            let v = t.value.as_str();
            if depth == 0 && (stops.contains(&v) || t.kind == TokenKind::Newline) {
                break;
            }
            match v {
                "<" | "(" | "[" => depth += 1,
                ">" if self.editor && self.pos > 0 && self.toks[self.pos - 1].value == "-" => {}
                ">>" if self.editor => depth -= 2,
                ">" | ")" | "]" => depth -= 1,
                _ => {}
            }
            // Preserve the keyword boundary in `&mut T`; gluing the
            // tokens yields the distinct shared reference type `&mutT`.
            let mut_ref = v == "mut";
            buf.push_str(v);
            if mut_ref || t.kind == TokenKind::Lifetime {
                buf.push(' ');
            }
            self.pos += 1;
        }
        expr::type_from_source(buf.trim())
    }

    fn expect_ident(&mut self, what: &str) -> String {
        if self.is_ident() {
            return self.bump().unwrap().value;
        }
        self.err(format!("expected {what}"));
        String::new()
    }
}

fn is_ident_tok(t: &Token) -> bool {
    matches!(
        t.kind,
        TokenKind::Identifier
            | TokenKind::Keyword
            | TokenKind::Type
            | TokenKind::Param
            | TokenKind::ParamType
            | TokenKind::ReturnType
    )
}

fn opaque_effect_body(span: Span, reason: &str) -> Block {
    Block {
        stmts: vec![expr::Stmt::Expr(expr::Expr::new(
            expr::ExprKind::Raw(reason.into()),
            span,
        ))],
        tail: None,
        span,
    }
}

fn empty_block(span: Span) -> Block {
    Block {
        stmts: Vec::new(),
        tail: None,
        span,
    }
}

fn span_of(t: &Token) -> Span {
    let (s, e) = t
        .location_data
        .as_ref()
        .map(|l| (l.range.0 as u32, l.range.1 as u32))
        .unwrap_or((0, t.length as u32));
    Span::new(s, e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doc_comments_and_compiler_hints_are_not_statements() {
        let program = parse_native_program(
            "//! About the file.\n/// A point.\npub struct Point { x: int }\n#[inline]\n/// Doubles.\n#[must_use]\npub(crate) func int twice(x: int) {\n    /// inside\n    return x*2\n}\n",
        );
        assert!(program.errors.is_empty(), "{:?}", program.errors);
        assert_eq!(program.items.len(), 2);
        // An attribute that would change the program is still refused.
        let program = parse_native_program("#[transform]\nfunc int f() { return 1 }\n");
        assert!(!program.errors.is_empty());
    }

    use crate::expr::Stmt;

    #[test]
    fn contextual_contract_words_are_valid_type_names() {
        for ty in ["ghost", "ensures", "requires"] {
            let parsed = parse_program(&format!("func {ty} identity(x: {ty}) {{ return x }}"));
            assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
            let Item::Function {
                return_type, body, ..
            } = &parsed.items[0]
            else {
                panic!("expected function");
            };
            assert_eq!(*return_type, Some(Type::Named(ty.into(), Vec::new())));
            assert!(!matches!(body.stmts.first(), Some(Stmt::Contracts { .. })));
        }
    }

    #[test]
    fn parses_auto_bindings_and_named_tests() {
        let program = parse_program(
            "auto n = 7\nfunc auto twice(x: auto) { return x + x }\ntest \"adds\" {\n  assert n == 7\n}\ntest \"seeded\" (seed: int) {\n  assert seed >= 1\n}\n",
        );
        assert!(program.errors.is_empty(), "{:?}", program.errors);
        assert!(matches!(program.items[0], Item::Stmt(Stmt::Let { .. })));
        let Item::Function {
            return_type,
            params,
            ..
        } = &program.items[1]
        else {
            panic!("expected function");
        };
        assert_eq!(*return_type, Some(Type::Unknown));
        assert_eq!(params[0].ty, Some(Type::Unknown));
        assert!(matches!(
            &program.items[2],
            Item::Test { name, seed: None, .. } if name == "adds"
        ));
        assert!(matches!(
            &program.items[3],
            Item::Test { seed: Some(seed), .. } if seed == "seed"
        ));
    }

    #[test]
    fn parses_function_with_body() {
        let p = parse_program("func i32 add(a: i32, b: i32) {\n  return a + b\n}\n");
        assert!(p.errors.is_empty(), "errors: {:?}", p.errors);
        assert_eq!(p.items.len(), 1, "items: {:?}", p.items);
        let Item::Function {
            name,
            params,
            return_type,
            body,
            ..
        } = &p.items[0]
        else {
            panic!("expected function, got {:?}", p.items[0]);
        };
        assert_eq!(name, "add");
        assert_eq!(params.len(), 2);
        assert_eq!(params[0].name, "a");
        assert_eq!(return_type.as_ref(), Some(&Type::Int));
        // Body has a real `return a + b` statement.
        assert!(
            matches!(
                body.stmts.first(),
                Some(Stmt::Return { value: Some(_), .. })
            ),
            "body stmts: {:?}",
            body.stmts
        );
    }

    #[test]
    fn a_mut_parameter_is_one_parameter() {
        let p = parse_program("func void f(mut lines: Vec<string>, mut: int) {}\n");
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        let Item::Function { params, .. } = &p.items[0] else {
            panic!("expected function {:?}", p.items[0]);
        };
        assert_eq!(params.len(), 2);
        assert_eq!(params[0].name, "lines");
        assert_eq!(params[1].name, "mut");
    }

    #[test]
    fn borrowed_slice_header_takes_its_type_before_the_name() {
        let refused = "func<'a> middle(src: &'a Vec<int>) -> &'a [int]";
        let p = parse_program(&format!("{refused} {{ return &src[1..3] }}"));
        assert_eq!(p.errors.len(), 1, "{:?}", p.errors);
        assert!(p.errors[0].message.contains("func &'a [int] middle(...)"));
        {
            let header = "func<'a> &'a [int] middle(src: &'a Vec<int>)";
            let p = parse_program(&format!("{header} {{ return &src[1..3] }}"));
            assert!(p.errors.is_empty(), "{:?}", p.errors);
            let [Item::GenericFunction {
                name, return_type, ..
            }] = p.items.as_slice()
            else {
                panic!("expected one function for {header}: {:?}", p.items);
            };
            assert_eq!(name, "middle");
            assert_eq!(return_type, &Some(expr::type_from_source("&'a [int]")));
        }
    }

    #[test]
    fn a_reference_return_type_comes_before_the_name() {
        for (header, ty) in [
            ("func<'a> &'a int read(x: &'a int)", "&'a int"),
            ("func &str name(x: &str)", "&str"),
        ] {
            let p = parse_program(&format!("{header} {{ return x }}"));
            assert!(p.errors.is_empty(), "{header}: {:?}", p.errors);
            let (Item::Function { return_type, .. } | Item::GenericFunction { return_type, .. }) =
                &p.items[0]
            else {
                panic!("expected a function: {:?}", p.items);
            };
            assert_eq!(return_type, &Some(expr::type_from_source(ty)));
        }
    }

    #[test]
    fn function_body_can_start_on_next_line() {
        for header in ["func int answer()", "func int  answer( )"] {
            let p = parse_program(&format!("{header}\r\n\r\n{{\r\n  return 42\r\n}}"));
            assert!(p.errors.is_empty(), "{:?}", p.errors);
            let [Item::Function {
                body, return_type, ..
            }] = p.items.as_slice()
            else {
                panic!("expected exactly one function, got {:?}", p.items);
            };
            assert_eq!(return_type.as_ref(), Some(&Type::Int));
            assert!(matches!(
                body.stmts.as_slice(),
                [Stmt::Return { value: Some(_), .. }]
            ));
        }
    }

    #[test]
    fn parses_struct_fields() {
        let p = parse_program("struct Point { x: int, y: int }\n");
        assert_eq!(p.items.len(), 1);
        let Item::Struct { name, fields, .. } = &p.items[0] else {
            panic!("expected struct");
        };
        assert_eq!(name, "Point");
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].name, "x");
        assert_eq!(fields[0].ty.as_ref(), Some(&Type::Int));
    }

    #[test]
    fn parses_class_with_ctor_and_method() {
        let src = "class Greeter {\n  name: string\n  Greeter(name: string) {\n    self.name = name\n  }\n  void hello(self) {\n    println!(\"hi\")\n  }\n}\n";
        let p = parse_program(src);
        let Item::Class { name, members, .. } = &p.items[0] else {
            panic!("expected class, got {:?}", p.items.first());
        };
        assert_eq!(name, "Greeter");
        assert_eq!(members.len(), 3, "members: {:?}", members);
        assert!(matches!(members[0], ClassMember::Field(_)));
        assert!(matches!(members[1], ClassMember::Constructor { .. }));
        assert!(matches!(members[2], ClassMember::Method { .. }));
    }

    #[test]
    fn parses_imports() {
        let p = parse_program(
            "import { input, exit } from @std\nimport * from std.io\nimport fs from std\n",
        );
        assert_eq!(p.items.len(), 3, "items: {:?}", p.items);
        assert!(
            matches!(&p.items[0], Item::Import { kind: ImportKind::Items(v), .. } if v.len() == 2)
        );
        assert!(matches!(
            &p.items[1],
            Item::Import {
                kind: ImportKind::Glob,
                ..
            }
        ));
        assert!(
            matches!(&p.items[2], Item::Import { kind: ImportKind::Alias(a), .. } if a == "fs")
        );
    }

    #[test]
    fn parses_file_import() {
        let p = parse_program("import(\"util.mika\")\nfunc main() {}\n");
        assert!(p.errors.is_empty(), "errors: {:?}", p.errors);
        assert!(
            matches!(
                &p.items[0],
                Item::Import {
                    kind: ImportKind::File,
                    path,
                    ..
                } if path == "util.mika"
            ),
            "items: {:?}",
            p.items
        );
    }

    #[test]
    fn parses_impl_block() {
        let p = parse_program(
            "impl Point {\n  func int sum(self) {\n    return self.x + self.y\n  }\n}\n",
        );
        let Item::Impl {
            target,
            items,
            trait_name,
            ..
        } = &p.items[0]
        else {
            panic!("expected impl, got {:?}", p.items.first());
        };
        assert_eq!(target, "Point");
        assert!(trait_name.is_none());
        assert_eq!(items.len(), 1);
        assert!(matches!(items[0], Item::Function { .. }));
    }

    #[test]
    fn parses_control_flow_in_body() {
        let src = "func void run() {\n  mut n = 5\n  while n > 0 {\n    n--\n  }\n  for i in 0..3 {\n    println!(\"{}\", i)\n  }\n}\n";
        let p = parse_program(src);
        let Item::Function { body, .. } = &p.items[0] else {
            panic!("expected function");
        };
        assert!(
            body.stmts.iter().any(|s| matches!(s, Stmt::While { .. })),
            "stmts: {:?}",
            body.stmts
        );
        assert!(body.stmts.iter().any(|s| matches!(s, Stmt::For { .. })));
    }

    #[test]
    fn parses_free_statements() {
        let p = parse_program("mut x = 1\nx++\nprintln!(\"{}\", x)\n");
        // Three top-level statements wrapped as items.
        let stmt_items = p
            .items
            .iter()
            .filter(|i| matches!(i, Item::Stmt(_)))
            .count();
        assert!(stmt_items >= 3, "items: {:?}", p.items);
    }
}

#[cfg(test)]
#[test]
fn class_method_generic_return_keeps_its_body_and_fields() {
    let p = parse_program("class Buffer {\n handle: int\n Vec<int> to_bytes() {\n mut bytes: Vec<int> = []\n bytes.push(self.handle)\n return bytes\n }\n int length() { return self.handle }\n}\n");
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    let Item::Class { members, .. } = &p.items[0] else {
        panic!("expected class")
    };
    assert_eq!(members.len(), 3, "{members:?}");
    assert!(matches!(&members[1], ClassMember::Method { name, .. } if name=="to_bytes"));
}

#[cfg(test)]
#[test]
fn diagnostics_expand_declarative_macros_and_preserve_error_locations() {
    let src = "macro call(x: expr) { println($x) }\nfunc main() {\n call!(42)\n}\n";
    let p = parse_diagnostics(src);
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    assert!(p.source.contains("println"));
    assert!(!p.source.contains("macro call"));
}

#[cfg(test)]
mod native_async_tests {
    use super::*;
    use crate::expr::{ExprKind, Stmt};

    #[test]
    fn diagnostics_accept_rust_async_syntax_without_claiming_native_coroutines() {
        let source = "async func int answer() { return 42 }";
        assert!(parse_diagnostics(source).errors.is_empty());
        assert!(!parse_native_program(source).errors.is_empty());
    }

    #[test]
    fn native_tail_task_is_forwarded_without_blocking() {
        let source = "async func TaskResult timer(ms: int, value: int) { return await Task::sleep(ms,value) }";
        let result = parse_native_program(source);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let [Item::Function {
            return_type, body, ..
        }] = result.items.as_slice()
        else {
            panic!("unexpected AST: {:?}", result.items)
        };
        assert_eq!(*return_type, Some(Type::Named("Task".into(), vec![])));
        let [Stmt::Return {
            value: Some(expr), ..
        }] = body.stmts.as_slice()
        else {
            panic!("unexpected body: {body:?}")
        };
        assert!(
            matches!(&expr.kind, ExprKind::Call { callee, args, .. } if args.len() == 2 && matches!(&callee.kind, ExprKind::Path { segments } if segments == &["Task", "sleep"]))
        );
        let diagnostics = parse_diagnostics(source);
        assert!(diagnostics.errors.is_empty(), "{:?}", diagnostics.errors);
        assert!(
            matches!(diagnostics.items.as_slice(), [Item::Function { return_type: Some(Type::Named(name, args)), .. }] if name == "Task" && args.is_empty())
        );
    }

    #[test]
    fn native_rejects_general_coroutines() {
        for source in [
            "async func int plain() { return 42 }",
            "async func TaskResult plain() { return await custom() }",
            "async func TaskResult plain() { return await_task(Task::sleep(5,1)) }",
            "async func TaskResult plain() { return await Task::sleep(blocking(),1) }",
            "async func TaskResult plain() { println(1) return await Task::sleep(5,1) }",
            "async func TaskResult main() { return await Task::sleep(5,1) }",
        ] {
            let parsed = parse_native_program(source);
            assert!(!parsed.errors.is_empty(), "accepted {source}");
        }
    }

    #[test]
    fn prefix_and_postfix_await_are_checked_calls() {
        for source in ["await task", "task.await", "await (Task::sleep(5, 1))"] {
            let (expr, errors) = crate::expr::parse_expr(source);
            assert!(errors.is_empty(), "{errors:?}");
            assert!(
                matches!(expr.unwrap().kind, ExprKind::Call { callee, args, .. } if args.len() == 1 && matches!(&callee.kind, ExprKind::Ident(n) if n == "await_task"))
            );
        }
    }
}
