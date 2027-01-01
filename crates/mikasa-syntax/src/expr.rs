//! Typed expression / type AST for the Mikasa **subset** + a recursive Pratt
//! parser that builds it from the tokenizer's token stream.
//!
//! Why this exists
//! ---------------
//! `ast.rs` is a declaration-level, span-based tree: it knows where every
//! `func` / `struct` / `let` is, but bodies are captured as opaque `Span`s and
//! never turned into expression trees. That is enough for the LSP's document
//! symbols, but **not** enough to (a) embed Mikasa expressions in MUI markup or
//! (b) lower them to a JIT IR (Cranelift). Both need a real `Expr` tree with a
//! slot for a resolved type.
//!
//! Scope (subset, on purpose)
//! --------------------------
//! Literals, identifiers, member access, calls, indexing, unary/binary ops,
//! ternary, assignment, ranges, array literals, closures, struct literals, and
//! `if` / `match` as expressions. This is the surface MUI bindings + event
//! handlers use. It is intentionally NOT all of Mikasa — it grows as the JIT
//! does. Anything the subset can't form becomes [`ExprKind::Raw`] so a fallback
//! (the full Mikasa parser) can take over later.
//!
//! Every [`Expr`] carries a [`Span`] and a `ty: Option<Type>` slot. The parser
//! leaves `ty` as `None`; a later inference pass fills it in. That field is what
//! makes this a *typed* AST foundation rather than a bare CST.

use crate::ast::Span;
use crate::tokenizer::kind::TokenKind;
use crate::tokenizer::tokenizer::Tokenizer;
use crate::tokenizer::tokens::{Data, Token};

// ===========================================================================
// Types
// ===========================================================================

/// A (not-yet-resolved) Mikasa type. `Unknown` is the parser's default; an
/// inference pass replaces it. Cranelift lowering keys off the resolved form.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum Type {
    Int,
    Float,
    Bool,
    Str,
    Unit,
    /// A named/user type, optionally with generic args: `Result<T, E>`.
    Named(String, Vec<Type>),
    Option(Box<Type>),
    Vec(Box<Type>),
    Fn(Vec<Type>, Box<Type>),
    /// Placeholder until inference runs.
    Unknown,
    /// Preserve explicit binary32 precision without changing earlier serialized
    /// enum discriminants. Unsuffixed float literals remain binary64.
    Float32,
}

impl Type {
    /// Explicit lifetime markers are not interchangeable with inferred loans.
    pub fn has_named_lifetime(&self) -> bool {
        match self {
            Self::Named(name, args) => {
                name.contains('\'') || args.iter().any(Self::has_named_lifetime)
            }
            Self::Option(inner) | Self::Vec(inner) => inner.has_named_lifetime(),
            Self::Fn(args, result) => {
                args.iter().any(Self::has_named_lifetime) || result.has_named_lifetime()
            }
            _ => false,
        }
    }
}

// ===========================================================================
// Operators
// ===========================================================================

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    // Bitwise (the tokenizer's SYMBOL_OPERATORS `& | ^`).
    BitAnd,
    BitOr,
    BitXor,
    /// `<<`. The amount must be from 0 to 63.
    Shl,
    /// `>>`, which keeps the sign.
    Shr,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    /// `-x`
    Neg,
    /// `!x`
    Not,
    /// `&x` — shared reference.
    Ref,
    /// `&mut x` — mutable reference.
    RefMut,
    /// `*x` — dereference.
    Deref,
}

/// Compound-assignment flavour. `Plain` is `=`. Mirrors the tokenizer's
/// `COMPOUND_SIGNS` (minus `::`).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignOp {
    Plain,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
}

// ===========================================================================
// Literals & string templates
// ===========================================================================

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum Literal {
    Int(i64),
    Float(f64),
    Bool(bool),
    /// A string with interpolation: `"a ${x} b"` →
    /// `[Lit("a "), Expr(x), Lit(" b")]`.
    Str(StrTemplate),
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct StrTemplate {
    pub parts: Vec<StrPart>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum StrPart {
    Lit(String),
    Expr(Box<Expr>),
}

// ===========================================================================
// Expressions
// ===========================================================================

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
    /// Resolved type — `None` until an inference pass runs. The presence of
    /// this slot is what makes the tree a *typed* AST.
    pub ty: Option<Type>,
}

impl Expr {
    /// Construct an expression node with no inferred type yet. Public so
    /// front-ends that embed Mikasa (e.g. `mui-syntax`) can build fallback
    /// nodes without re-running the parser.
    pub fn new(kind: ExprKind, span: Span) -> Self {
        Self {
            kind,
            span,
            ty: None,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum ExprKind {
    Literal(Literal),
    /// A bare name: `count`, `FontStyle`.
    Ident(String),
    /// `obj.field` (member) — `optional` is true for `obj?.field`.
    Member {
        base: Box<Expr>,
        field: String,
        optional: bool,
    },
    /// `callee(args...)`. `turbofish` carries the raw `::<...>` type-arg source
    /// when present (e.g. `parse::<i32>()`), kept as text until type lowering.
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
        turbofish: Option<String>,
    },
    /// `a::b::c` path (module path, associated item, enum variant).
    Path {
        segments: Vec<String>,
    },
    /// `base[index]`.
    Index {
        base: Box<Expr>,
        index: Box<Expr>,
    },
    /// `expr as Type` cast.
    Cast {
        expr: Box<Expr>,
        ty: Type,
    },
    /// Postfix try: `expr?`.
    Try {
        expr: Box<Expr>,
    },
    Unary {
        op: UnOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    /// `cond ? then : els`.
    Ternary {
        cond: Box<Expr>,
        then: Box<Expr>,
        els: Box<Expr>,
    },
    /// `lhs ?? rhs` — returns inner value of `Some`/`Ok` or evaluates `rhs`.
    NullCoalesce {
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    /// `target op= value` (and plain `=`).
    Assign {
        target: Box<Expr>,
        op: AssignOp,
        value: Box<Expr>,
    },
    /// `start..end` (`inclusive` → `..=`).
    Range {
        start: Box<Expr>,
        end: Box<Expr>,
        inclusive: bool,
    },
    /// `[a, b, c]`.
    Array(Vec<Expr>),
    /// `(a, b, ...)` — tupla (2+ elementos, ou 1 com vírgula final).
    Tuple(Vec<Expr>),
    /// `|a, b| body` — body is a single expression (block expressions count).
    Closure {
        params: Vec<String>,
        body: Box<Expr>,
    },
    /// `Name { field: value, ..spread }`.
    StructLit {
        name: String,
        fields: Vec<(String, Expr)>,
        spread: Option<Box<Expr>>,
    },
    /// `if c { a } else { b }` used as a value.
    If {
        cond: Box<Expr>,
        then: Box<Expr>,
        els: Option<Box<Expr>>,
    },
    /// `match scrutinee { pat => expr, ... }`.
    Match {
        scrutinee: Box<Expr>,
        arms: Vec<MatchArm>,
    },
    /// `{ stmts; tail }` — a block used as an expression.
    Block(Block),
    /// Recovery node for input the subset parser couldn't handle.
    Raw(String),
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct MatchArm {
    pub pattern: Pattern,
    pub guard: Option<Expr>,
    pub body: Expr,
    pub span: Span,
}

// ===========================================================================
// Patterns (match / let)
// ===========================================================================

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum Pattern {
    /// `_`
    Wildcard,
    /// A binding or a nullary variant: `x`, `none`.
    Ident(String),
    Literal(Literal),
    /// `Some(p)`, `Todo { .. }` — a named variant with sub-patterns.
    TupleStruct {
        name: String,
        elems: Vec<Pattern>,
    },
    /// `a | b`
    Or(Vec<Pattern>),
    // Appended: the older discriminants stay where they were.
    /// `0..=9`, `1..5`, `10..`, `..=3`: whole numbers, both ends included.
    Range {
        first: Option<i64>,
        last: Option<i64>,
    },
    /// `(a, 2, _)`
    Tuple(Vec<Pattern>),
    /// `name @ pattern`
    Bind(String, Box<Pattern>),
    /// `Shape::Rect { w, h: 2, .. }`; `rust_forms` turns it into a `TupleStruct`.
    Fields {
        name: String,
        fields: Vec<(String, Pattern)>,
        rest: bool,
    },
}

// ===========================================================================
// Statements & blocks
// ===========================================================================

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum Stmt {
    /// Mikasa binding: `mut name = value` (mutable) or bare `name = value`
    /// (immutable). `ty` carries an optional `: Type` annotation. There is no
    /// `let` keyword in Mikasa.
    Let {
        name: String,
        mutable: bool,
        ty: Option<Type>,
        value: Option<Expr>,
        span: Span,
    },
    /// `return expr?`.
    Return { value: Option<Expr>, span: Span },
    /// `yield expr?`.
    Yield { value: Option<Expr>, span: Span },
    /// `break`.
    Break { span: Span },
    /// `continue`.
    Continue { span: Span },
    /// `x++` / `x--` (lowered by the transpiler to `x += 1` / `x -= 1`).
    IncDec {
        target: Expr,
        /// `true` for `++`, `false` for `--`.
        inc: bool,
        span: Span,
    },
    /// `if cond { .. } else if .. { .. } else { .. }` in statement position.
    /// Also models `if let PAT = expr { .. }` via `let_pattern`.
    If {
        cond: Expr,
        /// `Some(pat)` for `if let pat = cond`.
        let_pattern: Option<Pattern>,
        then: Block,
        els: Option<Box<Stmt>>,
        span: Span,
    },
    /// `while cond { .. }` and `while let PAT = expr { .. }`.
    While {
        cond: Expr,
        let_pattern: Option<Pattern>,
        body: Block,
        span: Span,
    },
    /// `loop { .. }`.
    Loop { body: Block, span: Span },
    /// `for pat in iter { .. }`.
    For {
        pattern: Pattern,
        iter: Expr,
        body: Block,
        span: Span,
    },
    /// `unsafe { .. }` block in statement position.
    Unsafe { body: Block, span: Span },
    /// `guard` early exit.
    ///
    /// `guard cond else { exit }` continues only when `cond` holds; the `else`
    /// block must leave the enclosing scope. `guard let PAT = expr else { .. }`
    /// binds `PAT` in the *enclosing* scope (not inside the guard) — the happy
    /// path falls through with the binding in scope.
    Guard {
        cond: Expr,
        /// `Some(pat)` for `guard let pat = cond else { .. }`.
        let_pattern: Option<Pattern>,
        /// The `else` body. Required; a missing one is a parse error.
        els: Block,
        span: Span,
    },
    /// `defer { .. }`: the body runs when the enclosing scope exits, whichever
    /// way it exits (`return`, `break`, `continue`, or falling off the end),
    /// in reverse order of registration. A `defer` only runs if control
    /// reached its line.
    Defer { body: Block, span: Span },
    /// A bare block `{ .. }`.
    BlockStmt(Block),
    /// An expression in statement position.
    Expr(Expr),
    /// Contract metadata emitted only at the start of a function body.
    /// Kept last to preserve the old bytecode discriminants.
    Contracts {
        clauses: Vec<crate::contracts::Clause>,
        span: Span,
    },
}

impl Stmt {
    /// The source span of this statement.
    pub fn span(&self) -> Span {
        match self {
            Stmt::Let { span, .. }
            | Stmt::Return { span, .. }
            | Stmt::Yield { span, .. }
            | Stmt::Break { span }
            | Stmt::Continue { span }
            | Stmt::IncDec { span, .. }
            | Stmt::If { span, .. }
            | Stmt::While { span, .. }
            | Stmt::Loop { span, .. }
            | Stmt::For { span, .. }
            | Stmt::Unsafe { span, .. }
            | Stmt::Guard { span, .. }
            | Stmt::Defer { span, .. }
            | Stmt::Contracts { span, .. } => *span,
            Stmt::BlockStmt(b) => b.span,
            Stmt::Expr(e) => e.span,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    /// Trailing value expression (block's value), if any.
    pub tail: Option<Box<Expr>>,
    pub span: Span,
}

// ===========================================================================
// Public entry points
// ===========================================================================

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct ParseError {
    pub span: Span,
    pub message: String,
}

/// Parse a single expression. Returns the expression (when one could be
/// formed) plus any errors. Never panics.
pub fn parse_expr(source: &str) -> (Option<Expr>, Vec<ParseError>) {
    let raw = Tokenizer::new(source.to_owned()).into_tokens();
    let mut p = Parser::from_tokens(&raw);
    let e = p.parse_expr_bp(0);
    (e, p.errors)
}

/// Parse a single expression from an already validated const-expression
/// token stream. Unlike the forgiving embedded parser, require full input
/// consumption, so malformed source cannot fold a valid prefix.
/// Validate a declarative macro expression fragment using the ordinary grammar.
/// Unlike comptime evaluation, this recognizes other language macro calls.
pub(crate) fn parse_macro_expr(tokens: &[Token]) -> Result<Expr, ParseError> {
    let mut p = Parser::from_tokens(tokens);
    let expression = p.parse_expr_bp(0);
    if !p.errors.is_empty() {
        return Err(p.errors.remove(0));
    }
    if p.pos != p.toks.len() {
        return Err(ParseError {
            span: p.cur_span(),
            message: "unexpected trailing token in macro expression".into(),
        });
    }
    expression.ok_or_else(|| ParseError {
        span: p.cur_span(),
        message: "expected a macro expression".into(),
    })
}
pub(crate) fn parse_complete_expr(tokens: &[Token]) -> Result<Expr, ParseError> {
    let mut p = Parser::from_tokens(tokens);
    p.allow_macros = false;
    let expression = p.parse_expr_bp(0);
    if !p.errors.is_empty() {
        return Err(p.errors.remove(0));
    }
    if p.pos != p.toks.len() {
        return Err(ParseError {
            span: p.cur_span(),
            message: "unexpected trailing token in comptime expression".into(),
        });
    }
    expression.ok_or_else(|| ParseError {
        span: p.cur_span(),
        message: "expected a single comptime expression".into(),
    })
}

/// Parse a statement block body (`stmt; stmt; tail`) without surrounding
/// braces. Useful for handler bodies and view-function bodies.
pub fn parse_stmts(source: &str) -> (Block, Vec<ParseError>) {
    let raw = Tokenizer::new(source.to_owned()).into_tokens();
    let mut p = Parser::from_tokens(&raw);
    let to = p.toks.len();
    let block = p.parse_block_inner(0, to);
    (block, p.errors)
}

/// Parse a statement block from an already-tokenized slice. Used by the
/// program-level parser ([`crate::program`]) so item bodies are parsed from the
/// real tokens — no source-text reconstruction, which would mangle adjacency
/// (e.g. `++` / string interpolation). The slice may include trivia; it is
/// filtered the same way [`parse_stmts`] filters lexer output.
pub fn parse_stmts_tokens(tokens: &[Token]) -> (Block, Vec<ParseError>) {
    let mut p = Parser::from_tokens(tokens);
    let to = p.toks.len();
    let block = p.parse_block_inner(0, to);
    (block, p.errors)
}

/// The editor's reading of a body: it also keeps the bindings of Rust
/// spellings (typed and destructuring closure parameters, local constants,
/// a `?` that ends a line) so scope checks see what the author wrote.
/// The resulting tree is meant for analysis, not for execution.
pub(crate) fn parse_editor_stmts(tokens: &[Token]) -> (Block, Vec<ParseError>) {
    let mut p = Parser::from_tokens(tokens);
    p.editor = true;
    let to = p.toks.len();
    let block = p.parse_block_inner(0, to);
    (block, p.errors)
}

pub(crate) fn parse_effect_stmts(tokens: &[Token]) -> (Block, Vec<ParseError>) {
    let mut p = Parser::from_tokens(tokens);
    p.check_effects = true;
    let to = p.toks.len();
    let block = p.parse_block_inner(0, to);
    (block, p.errors)
}

/// Resolve a type spelling (e.g. `int`, `Vec<i32>`, `string?`) into a [`Type`],
/// honouring the shared Mikasa alias table. Public so the program-level parser
/// ([`crate::program`]) resolves return types / field types the same way.
pub fn type_from_source(s: &str) -> Type {
    type_from_str(s)
}

// ===========================================================================
// Parser
// ===========================================================================

struct Parser<'a> {
    // A body only needs a trivia-free view; keep ownership of token text,
    // interpolation and origin metadata in the caller's single stream.
    toks: Vec<&'a Token>,
    /// Whether the token at this index opens a new statement line.
    line_starts: Vec<bool>,
    pos: usize,
    errors: Vec<ParseError>,
    /// While true, an `Ident {` is NOT a struct literal. Set when parsing a
    /// control-flow head (`if`/`match`/`for` condition/scrutinee), where the
    /// `{` opens the block body, not a struct. Mirrors Rust's restriction.
    no_struct: bool,
    check_effects: bool,
    allow_macros: bool,
    editor: bool,
}

impl<'a> Parser<'a> {
    fn from_tokens(raw: &'a [Token]) -> Self {
        let mut toks = Vec::with_capacity(raw.len());
        let mut line_starts = Vec::with_capacity(raw.len());
        let mut open: Vec<bool> = Vec::new();
        let mut ended = false;
        for t in raw {
            if t.kind == TokenKind::Newline {
                let in_group = open.last().copied().unwrap_or(false);
                let after_block = toks
                    .last()
                    .is_some_and(|p: &&Token| p.kind == TokenKind::BraceEnd);
                ended |= t.value.starts_with(';') || (after_block && !in_group);
                continue;
            }
            let trivia = matches!(
                t.kind,
                TokenKind::Whitespace | TokenKind::Comment | TokenKind::Eof
            );
            // Also drop any stray whitespace-only token regardless of kind.
            if trivia || t.value.trim().is_empty() {
                continue;
            }
            match t.value.as_str() {
                "(" | "[" => open.push(true),
                "{" => open.push(false),
                ")" | "]" | "}" => {
                    open.pop();
                }
                _ => {}
            }
            toks.push(t);
            line_starts.push(std::mem::take(&mut ended));
        }
        Self {
            toks,
            line_starts,
            pos: 0,
            errors: Vec::new(),
            no_struct: false,
            check_effects: false,
            allow_macros: true,
            editor: false,
        }
    }

    // --- cursor helpers ---------------------------------------------------
    fn peek(&self) -> Option<&'a Token> {
        self.toks.get(self.pos).copied()
    }
    fn peek_val(&self) -> Option<&'a str> {
        self.toks.get(self.pos).map(|t| t.value.as_str())
    }
    fn bump(&mut self) -> Option<&'a Token> {
        let t = self.peek();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }
    fn eat(&mut self, value: &str) -> bool {
        if self.peek_val() == Some(value) {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    /// Eat a `=>`, which the tokenizer may surface either as one token or as
    /// `=` followed by `>`.
    fn eat_fat_arrow(&mut self) -> bool {
        if self.eat("=>") {
            return true;
        }
        if self.peek_val() == Some("=")
            && self.toks.get(self.pos + 1).map(|t| t.value.as_str()) == Some(">")
        {
            self.pos += 2;
            return true;
        }
        false
    }
    fn span_at(&self, idx: usize) -> Span {
        self.toks.get(idx).copied().map(span_of).unwrap_or_default()
    }
    fn cur_span(&self) -> Span {
        self.peek()
            .or_else(|| self.toks.last().copied())
            .map(span_of)
            .unwrap_or_default()
    }
    fn err(&mut self, span: Span, message: impl Into<String>) {
        self.errors.push(ParseError {
            span,
            message: message.into(),
        });
    }

    // --- Pratt expression parser -----------------------------------------
    fn parse_expr_bp(&mut self, min_bp: u8) -> Option<Expr> {
        let mut lhs = self.parse_prefix()?;

        loop {
            let Some(op) = self.peek_val() else {
                break;
            };

            // A new line that opens with `(`, `[`, `-` or `*` starts another statement.
            if self.editor && matches!(op, "(" | "[" | "*" | "-") && self.starts_line(self.pos) {
                break;
            }
            if matches!(op, "(" | "[")
                && (self.line_starts.get(self.pos) == Some(&true)
                    || (line_statements() && self.starts_line(self.pos)))
            {
                break;
            }
            // Postfix: call, index, member, path/turbofish.
            match op {
                "(" => {
                    lhs = self.parse_call(lhs, None);
                    continue;
                }
                "[" => {
                    lhs = self.parse_index(lhs);
                    continue;
                }
                "." | "?." => {
                    let start = lhs.span;
                    // The rest of a chain short-circuits with its first `?.`.
                    let optional = op == "?." || short_circuits(&lhs);
                    self.bump();
                    // A postfix `.await` evaluates the task exactly once. Keep
                    // optional member access distinct; `?.await` is not supported.
                    if self.peek_val() == Some("await") {
                        let marker = self.cur_span();
                        self.bump();
                        if optional {
                            self.err(marker, "optional await is unsupported");
                        }
                        lhs = self.task_await(lhs, marker, Span::merge(start, marker));
                        continue;
                    }
                    // Acesso a tupla por índice: `.0`, `.1` (e encadeado `.0.0`,
                    // que o tokenizer pode emitir como o número `0.0`).
                    let field = if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::Number)) {
                        self.bump().map(|t| t.value.clone()).unwrap_or_default()
                    } else {
                        self.expect_ident("field name after `.`")
                    };
                    let end = self.span_at(self.pos.saturating_sub(1));
                    lhs = Expr::new(
                        ExprKind::Member {
                            base: Box::new(lhs),
                            field,
                            optional,
                        },
                        Span::merge(start, end),
                    );
                    continue;
                }
                "::" => {
                    lhs = self.parse_path_or_turbofish(lhs);
                    continue;
                }
                "!" => {
                    // Macro invocation: `name!(...)` / `name![...]` / `name!{...}`
                    // only when the `!` is immediately followed by a bracket.
                    let after = self.toks.get(self.pos + 1).map(|t| t.value.as_str());
                    if self.allow_macros && matches!(after, Some("(") | Some("[") | Some("{")) {
                        let opaque_macro = self.check_effects
                            && !matches!(&lhs.kind, ExprKind::Ident(n) if crate::capabilities::tracked_macro(n));
                        let start = lhs.span;
                        self.bump(); // !
                        let opener = self.peek_val().unwrap_or("(").to_string();
                        if self.editor {
                            lhs = self.parse_editor_macro(lhs);
                        } else if opener == "(" {
                            lhs = self.parse_call(lhs, None);
                        } else {
                            // `vec![...]` / `name!{...}`: keep args as one Array
                            // / Block-ish call; reuse the bracket/brace parsers.
                            let arg = if opener == "[" {
                                self.parse_array(self.cur_span())
                            } else {
                                self.parse_block_expr(self.cur_span())
                            };
                            let span = Span::merge(lhs.span, arg.span);
                            lhs = Expr::new(
                                ExprKind::Call {
                                    callee: Box::new(lhs),
                                    args: vec![arg],
                                    turbofish: None,
                                },
                                span,
                            );
                        }
                        if opaque_macro {
                            lhs = Expr::new(
                                ExprKind::Raw("unverified macro expansion".into()),
                                Span::merge(start, lhs.span),
                            );
                        }
                        continue;
                    }
                    break;
                }
                _ => {}
            }

            // `as` cast: `expr as Type`.
            if op == "as" {
                let start = lhs.span;
                self.bump();
                let ty = self.parse_type();
                if ty.has_named_lifetime() {
                    self.err(
                        start,
                        "named lifetimes are only supported on function parameters",
                    );
                }
                let end = self.span_at(self.pos.saturating_sub(1));
                lhs = Expr::new(
                    ExprKind::Cast {
                        expr: Box::new(lhs),
                        ty,
                    },
                    Span::merge(start, end),
                );
                continue;
            }

            // `?` is overloaded: postfix try (`expr?`) vs. ternary
            // (`cond ? a : b`). The real Mikasa distinguishes them by whether a
            // matching `:` follows; we use the cheaper, equivalent rule: if the
            // token after `?` can start an expression it's a ternary, otherwise
            // it's the try operator. (`?.` was already handled above.)
            if op == "?" {
                // `expr?` (try) vs `cond ? a : b` (ternary): it's a ternary iff a
                // matching `:` follows at the same paren level before the
                // statement ends — regardless of what token starts the then-branch
                // (e.g. `cond ? -x : y`, whose then-branch begins with `-`).
                if !self.ternary_colon_ahead() {
                    // Postfix try.
                    let start = lhs.span;
                    self.bump();
                    let span = Span::merge(start, self.span_at(self.pos.saturating_sub(1)));
                    lhs = Expr::new(
                        ExprKind::Try {
                            expr: Box::new(lhs),
                        },
                        span,
                    );
                    continue;
                }
                if bp_ternary() < min_bp {
                    break;
                }
                let start = lhs.span;
                self.bump();
                let then = self.parse_expr_bp(0)?;
                if !self.eat(":") {
                    let sp = self.cur_span();
                    self.err(sp, "expected `:` in ternary");
                }
                let els = self.parse_expr_bp(bp_ternary())?;
                let span = Span::merge(start, els.span);
                lhs = Expr::new(
                    ExprKind::Ternary {
                        cond: Box::new(lhs),
                        then: Box::new(then),
                        els: Box::new(els),
                    },
                    span,
                );
                continue;
            }

            // Null-coalescing: `lhs ?? rhs`.
            if op == "??" {
                if bp_null_coalesce() < min_bp {
                    break;
                }
                let start = lhs.span;
                self.bump();
                let rhs = self.parse_expr_bp(bp_null_coalesce() + 1)?;
                let span = Span::merge(start, rhs.span);
                lhs = Expr::new(
                    ExprKind::NullCoalesce {
                        lhs: Box::new(lhs),
                        rhs: Box::new(rhs),
                    },
                    span,
                );
                continue;
            }

            // Leave postfix increment/decrement to the statement layer.
            // Separated signs (as in `x - -17`) are distinct tokens.
            if matches!(op, "++" | "--") {
                break;
            }

            // Range.
            if op == ".." || op == "..=" {
                if bp_range() < min_bp {
                    break;
                }
                let inclusive = op == "..=";
                let start = lhs.span;
                self.bump();
                let end = if self.editor && self.range_is_open() {
                    Expr::new(ExprKind::Tuple(Vec::new()), self.span_at(self.pos - 1))
                } else {
                    self.parse_expr_bp(bp_range() + 1)?
                };
                let span = Span::merge(start, end.span);
                lhs = Expr::new(
                    ExprKind::Range {
                        start: Box::new(lhs),
                        end: Box::new(end),
                        inclusive,
                    },
                    span,
                );
                continue;
            }

            // A shift arrives in pieces, since `>>` also closes two generics.
            let (op, width) = self.shift_ahead().unwrap_or((op, 1));

            // Assignment (right assoc). Guard against `=>`: the tokenizer emits
            // a fat arrow as `=` `>`, so a bare `=` followed by `>` is a match
            // arm separator, not an assignment — stop before it.
            if op == "=" && self.toks.get(self.pos + 1).map(|t| t.value.as_str()) == Some(">") {
                break;
            }
            if let Some(aop) = assign_op(op) {
                if bp_assign() < min_bp {
                    break;
                }
                let start = lhs.span;
                for _ in 0..width {
                    self.bump();
                }
                let value = self.parse_expr_bp(bp_assign())?;
                let span = Span::merge(start, value.span);
                lhs = Expr::new(
                    ExprKind::Assign {
                        target: Box::new(lhs),
                        op: aop,
                        value: Box::new(value),
                    },
                    span,
                );
                continue;
            }

            // `&&` / `||` can arrive as two single-char tokens; coalesce them.
            if op == "&" || op == "|" {
                let twin = self.toks.get(self.pos + 1).map(|t| t.value.as_str());
                if (op == "&" && twin == Some("&")) || (op == "|" && twin == Some("|")) {
                    let (bop, lbp, rbp) = if op == "&" {
                        (BinOp::And, 10u8, 11u8)
                    } else {
                        (BinOp::Or, 8u8, 9u8)
                    };
                    if lbp < min_bp {
                        break;
                    }
                    let start = lhs.span;
                    self.bump();
                    self.bump();
                    let rhs = self.parse_expr_bp(rbp)?;
                    let span = Span::merge(start, rhs.span);
                    lhs = Expr::new(
                        ExprKind::Binary {
                            op: bop,
                            lhs: Box::new(lhs),
                            rhs: Box::new(rhs),
                        },
                        span,
                    );
                    continue;
                }
            }

            // Binary operators.
            let Some((bop, lbp, rbp)) = bin_op(op) else {
                break;
            };
            if lbp < min_bp {
                break;
            }
            let start = lhs.span;
            for _ in 0..width {
                self.bump();
            }
            let rhs = self.parse_expr_bp(rbp)?;
            let span = Span::merge(start, rhs.span);
            lhs = Expr::new(
                ExprKind::Binary {
                    op: bop,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
                span,
            );
        }

        Some(lhs)
    }

    /// The shift written at the cursor and how many tokens spell it. The
    /// pieces must touch: `a < <T>::B` is a comparison.
    fn shift_ahead(&self) -> Option<(&'static str, usize)> {
        let first = *self.toks.get(self.pos)?;
        let second = *self.toks.get(self.pos + 1)?;
        // Spaces are tokens of the one slice that `toks` borrows from, so
        // pieces that touch are neighbours in it.
        if !std::ptr::eq(std::ptr::from_ref(first).wrapping_add(1), second) {
            return None;
        }
        match (first.value.as_str(), second.value.as_str()) {
            ("<", "<") => Some(("<<", 2)),
            (">", ">") => Some((">>", 2)),
            ("<", "<=") => Some(("<<=", 2)),
            (">", ">=") => Some((">>=", 2)),
            _ => None,
        }
    }

    /// The closing index of the bracket at `idx`.
    fn closing_bracket(&self, idx: usize) -> usize {
        let mut depth = 0i32;
        for (i, token) in self.toks.iter().enumerate().skip(idx) {
            match token.value.as_str() {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => {
                    depth -= 1;
                    if depth == 0 {
                        return i;
                    }
                }
                _ => {}
            }
        }
        self.toks.len()
    }

    /// Macro calls are delimited by their brackets whatever syntax sits inside.
    fn parse_editor_macro(&mut self, callee: Expr) -> Expr {
        let open = self.pos;
        let close = self.closing_bracket(open);
        let name = match &callee.kind {
            ExprKind::Ident(name) => name.clone(),
            ExprKind::Path { segments } => segments.last().cloned().unwrap_or_default(),
            _ => String::new(),
        };
        let errors = self.errors.len();
        self.bump();
        let mut args = Vec::new();
        match name.as_str() {
            "matches" => {
                if let Some(value) = self.parse_expr_bp(0) {
                    args.push(value);
                }
                if self.eat(",") {
                    let pattern = self.parse_pattern();
                    let guard = if self.eat("if") {
                        self.parse_expr_bp(0)
                    } else {
                        None
                    };
                    let at = self.cur_span();
                    args.push(Expr::new(
                        ExprKind::Match {
                            scrutinee: Box::new(Expr::new(ExprKind::Tuple(Vec::new()), at)),
                            arms: vec![MatchArm {
                                pattern,
                                guard,
                                body: Expr::new(ExprKind::Tuple(Vec::new()), at),
                                span: at,
                            }],
                        },
                        at,
                    ));
                }
            }
            "cfg" => {}
            _ => {
                while self.pos < close {
                    let before = self.pos;
                    if self.eat(",") || self.eat(";") {
                        continue;
                    }
                    // A run of tokens up to the next separator.
                    let mut stop = self.pos;
                    let mut depth = 0i32;
                    while stop < close {
                        match self.toks[stop].value.as_str() {
                            "(" | "[" | "{" => depth += 1,
                            ")" | "]" | "}" => depth -= 1,
                            "," | ";" if depth == 0 => break,
                            _ => {}
                        }
                        stop += 1;
                    }
                    let saved = self.parse_expr_bp(0);
                    if self.pos == stop {
                        args.extend(saved);
                    } else {
                        // Not a plain expression: keep the names it mentions.
                        self.pos = before;
                        args.push(self.mentioned_names(before, stop));
                        self.pos = stop;
                    }
                    if self.pos == before {
                        self.bump();
                    }
                }
            }
        }
        self.errors.truncate(errors);
        let end = self.span_at(close.min(self.toks.len().saturating_sub(1)));
        self.pos = (close + 1).min(self.toks.len());
        let span = Span::merge(callee.span, end);
        Expr::new(
            ExprKind::Call {
                callee: Box::new(callee),
                args,
                turbofish: None,
            },
            span,
        )
    }

    /// Bare names inside tokens that could not be read as an expression.
    fn mentioned_names(&self, from: usize, to: usize) -> Expr {
        let fields = (from..to)
            .filter_map(|i| {
                let t = self.toks[i];
                let prev = i.checked_sub(1).map_or("", |p| self.toks[p].value.as_str());
                let next = self.toks.get(i + 1).map_or("", |n| n.value.as_str());
                (is_word_token(t)
                    && !matches!(prev, "." | "::" | "?." | "'")
                    && !matches!(next, "::" | ":" | "!"))
                .then(|| {
                    (
                        t.value.clone(),
                        Expr::new(ExprKind::Ident(t.value.clone()), span_of(t)),
                    )
                })
            })
            .collect();
        let span = Span::merge(self.span_at(from), self.span_at(to.saturating_sub(1)));
        Expr::new(
            ExprKind::StructLit {
                name: MENTIONS.into(),
                fields,
                spread: None,
            },
            span,
        )
    }

    fn range_is_open(&self) -> bool {
        match self.peek_val() {
            None => true,
            Some("]" | ")" | "}" | "," | ";") => true,
            Some("{") => self.no_struct,
            Some(_) => self.starts_line(self.pos),
        }
    }

    /// Whether token `idx` touches the one before it in the source.
    fn touches_previous(&self, idx: usize) -> bool {
        let (Some(t), Some(prev)) = (self.toks.get(idx), idx.checked_sub(1).map(|i| self.toks[i]))
        else {
            return false;
        };
        match (&prev.location_data, &t.location_data) {
            (Some(a), Some(b)) => a.range.1 == b.range.0,
            _ => false,
        }
    }

    /// Tokens that only editor analysis reads as expressions.
    fn parse_editor_prefix(&mut self, t: &'a Token, span: Span) -> Option<Expr> {
        let next = self.toks.get(self.pos + 1).map(|n| n.value.as_str());
        match t.value.as_str() {
            "||" => {
                self.bump();
                Some(self.closure_body(span, Vec::new()))
            }
            "move" | "async" if matches!(next, Some("|" | "||" | "move" | "{")) => {
                self.bump();
                self.parse_expr_bp(bp_unary())
            }
            "..." | ".." | "..=" => {
                let inclusive = t.value == "..=";
                self.bump();
                let end = if self.range_is_open() {
                    Expr::new(ExprKind::Tuple(Vec::new()), span)
                } else {
                    self.parse_expr_bp(bp_range() + 1)?
                };
                let full = Span::merge(span, end.span);
                Some(Expr::new(
                    ExprKind::Range {
                        start: Box::new(Expr::new(ExprKind::Tuple(Vec::new()), span)),
                        end: Box::new(end),
                        inclusive,
                    },
                    full,
                ))
            }
            "return" | "break" | "continue" => self.parse_jump(),
            "loop" | "while" | "for" | "unsafe"
                if t.kind != TokenKind::Identifier || t.value != "unsafe" || next == Some("{") =>
            {
                let stmt = match t.value.as_str() {
                    "loop" if next == Some("{") => self.parse_loop_stmt(),
                    "while" => self.parse_while_stmt(),
                    "for" => self.parse_for_stmt(),
                    "unsafe" if next == Some("{") => {
                        self.bump();
                        let body = self.parse_block_braced();
                        Stmt::Unsafe {
                            span: Span::merge(span, body.span),
                            body,
                        }
                    }
                    _ => return None,
                };
                let full = Span::merge(span, stmt.span());
                Some(Expr::new(
                    ExprKind::Block(Block {
                        stmts: vec![stmt],
                        tail: None,
                        span: full,
                    }),
                    full,
                ))
            }
            "<" => {
                // `<T as Trait>::item`
                self.bump();
                self.skip_type_until(&[]);
                self.eat(">");
                if self.peek_val() == Some("::") {
                    let base = Expr::new(ExprKind::Ident("Self".into()), span);
                    Some(self.parse_path_or_turbofish(base))
                } else {
                    Some(Expr::new(ExprKind::Raw(String::new()), span))
                }
            }
            "b" | "c" | "r" | "br" | "cr"
                if self.toks.get(self.pos + 1).is_some_and(|n| {
                    matches!(n.kind, TokenKind::String | TokenKind::InterpolatedString)
                        || (n.value == "#" && matches!(t.value.as_str(), "r" | "br" | "cr"))
                }) && self.touches_previous(self.pos + 1) =>
            {
                self.bump();
                let mut hashes = 0;
                while self.eat("#") {
                    hashes += 1;
                }
                if hashes == 0 {
                    return self.parse_prefix();
                }
                self.bump();
                while hashes > 0 && self.eat("#") {
                    hashes -= 1;
                }
                Some(Expr::new(ExprKind::Literal(Literal::Int(0)), span))
            }
            _ if t.kind == TokenKind::Number
                && next == Some(".")
                && self.touches_previous(self.pos + 1)
                && !self.toks.get(self.pos + 2).is_some_and(|n| {
                    self.touches_previous(self.pos + 2)
                        && (is_word_token(n)
                            || n.kind == TokenKind::Number
                            || n.value.starts_with('.'))
                }) =>
            {
                self.bump();
                self.bump();
                let value = t.value.replace('_', "").parse::<f64>().unwrap_or(0.0);
                Some(Expr::new(
                    ExprKind::Literal(Literal::Float(value)),
                    Span::merge(span, self.span_at(self.pos - 1)),
                ))
            }
            _ if matches!(
                t.kind,
                TokenKind::ReturnType | TokenKind::ModuleVar | TokenKind::ModulePath
            ) && is_word_token(t) =>
            {
                self.bump();
                if self.peek_val() == Some("{") && !self.no_struct {
                    return Some(self.parse_struct_lit(t.value.clone(), span));
                }
                Some(Expr::new(ExprKind::Ident(t.value.clone()), span))
            }
            _ => None,
        }
    }

    fn closure_body(&mut self, open: Span, params: Vec<String>) -> Expr {
        if self.peek_val() == Some("->")
            || (self.peek_val() == Some("-")
                && self.toks.get(self.pos + 1).is_some_and(|t| t.value == ">"))
        {
            self.bump();
            self.eat(">");
            self.skip_type_until(&["{"]);
        }
        let body = self
            .parse_expr_bp(0)
            .unwrap_or_else(|| Expr::new(ExprKind::Raw(String::new()), self.cur_span()));
        let span = Span::merge(open, body.span);
        Expr::new(
            ExprKind::Closure {
                params,
                body: Box::new(body),
            },
            span,
        )
    }

    fn parse_prefix(&mut self) -> Option<Expr> {
        let t = self.peek()?;
        let span = span_of(t);
        if self.editor {
            let at = self.pos;
            if let Some(e) = self.parse_editor_prefix(t, span) {
                return Some(e);
            }
            if self.pos != at {
                return None;
            }
        }
        match t.kind {
            TokenKind::Number => {
                self.bump();
                let kind = match number_literal(&t.value) {
                    Some(literal) => ExprKind::Literal(literal),
                    None => {
                        // Never turn an invalid literal into a proof that the
                        // expression is zero. Keep recovery explicit even when
                        // an embedding discards diagnostics (e.g. templates).
                        self.err(span, format!("invalid or out-of-range number: {}", t.value));
                        ExprKind::Raw(t.value.clone())
                    }
                };
                Some(Expr::new(kind, span))
            }
            TokenKind::Json
                if !self.no_struct
                    && self.toks.get(self.pos + 1).is_some_and(|n| n.value == "{") =>
            {
                self.bump();
                Some(self.parse_json_object(span))
            }
            TokenKind::Json if self.toks.get(self.pos + 1).is_some_and(|n| n.value == "[") => {
                self.bump();
                self.parse_json_value()
            }
            TokenKind::String | TokenKind::InterpolatedString => {
                self.bump();
                Some(Expr::new(
                    ExprKind::Literal(Literal::Str(str_template(t, self.check_effects))),
                    span,
                ))
            }
            // `Param` / `ParamType`: the tokenizer tags identifiers that appear
            // inside a `|...|` param list or after a `:` this way. In
            // expression position they are ordinary names (e.g. the closure
            // body `x` in `|x| x * 2`).
            TokenKind::Identifier
            | TokenKind::Keyword
            | TokenKind::Type
            | TokenKind::Param
            | TokenKind::ParamType => {
                match t.value.as_str() {
                    "move" if self.toks.get(self.pos + 1).is_some_and(|t| t.value == "|") => {
                        self.bump();
                        Some(self.parse_closure(span))
                    }
                    "await" => {
                        self.bump();
                        let task = self.parse_expr_bp(bp_unary())?;
                        let full = Span::merge(span, task.span);
                        Some(self.task_await(task, span, full))
                    }
                    "true" => {
                        self.bump();
                        Some(Expr::new(ExprKind::Literal(Literal::Bool(true)), span))
                    }
                    "false" => {
                        self.bump();
                        Some(Expr::new(ExprKind::Literal(Literal::Bool(false)), span))
                    }
                    "if" => self.parse_if_expr(),
                    "match" => self.parse_match_expr(),
                    _ => {
                        // Single-param arrow lambda: `x => body`
                        let is_arrow = self.toks.get(self.pos + 1).map(|x| x.value.as_str())
                            == Some("=")
                            && self.toks.get(self.pos + 2).map(|x| x.value.as_str()) == Some(">");
                        if is_arrow {
                            self.bump(); // ident
                            self.bump(); // =
                            self.bump(); // >
                            let body = self.parse_expr_bp(0).unwrap_or_else(|| {
                                Expr::new(ExprKind::Raw(String::new()), self.cur_span())
                            });
                            let sp = Span::merge(span, body.span);
                            return Some(Expr::new(
                                ExprKind::Closure {
                                    params: vec![t.value.clone()],
                                    body: Box::new(body),
                                },
                                sp,
                            ));
                        }
                        self.bump();
                        let name = t.value.clone();
                        // Struct literal: `Name { field: val, ... }` — only when
                        // an identifier is immediately followed by `{` AND we are
                        // not in a control-flow head (where `{` opens a block).
                        if self.peek_val() == Some("{") && !self.no_struct {
                            return Some(self.parse_struct_lit(name, span));
                        }
                        Some(Expr::new(ExprKind::Ident(name), span))
                    }
                }
            }
            _ => match t.value.as_str() {
                "(" if self.no_struct => {
                    self.no_struct = false;
                    let inner = self.parse_prefix();
                    self.no_struct = true;
                    inner
                }
                "(" => {
                    if let Some(lambda) = self.try_parse_arrow_lambda(span) {
                        return Some(lambda);
                    }
                    self.bump();
                    if self.peek_val() == Some(")") {
                        self.bump();
                        return Some(Expr::new(ExprKind::Tuple(vec![]), span));
                    }
                    // `(mut p, q)` — destructuring com `mut` inline por binding.
                    self.eat("mut");
                    let first = self.parse_expr_bp(0)?;
                    if self.peek_val() == Some(",") {
                        let mut elems = vec![first];
                        while self.eat(",") {
                            if self.peek_val() == Some(")") {
                                break;
                            }
                            self.eat("mut");
                            if let Some(e) = self.parse_expr_bp(0) {
                                elems.push(e);
                            }
                        }
                        self.eat(")");
                        let sp = Span::merge(span, self.span_at(self.pos.saturating_sub(1)));
                        return Some(Expr::new(ExprKind::Tuple(elems), sp));
                    }
                    if !self.eat(")") {
                        let sp = self.cur_span();
                        self.err(sp, "expected `)`");
                    }
                    Some(first)
                }
                "[" => Some(self.parse_array(span)),
                "{" => Some(self.parse_block_expr(span)),
                "|" => Some(self.parse_closure(span)),
                "-" => {
                    self.bump();
                    // The magnitude of i64::MIN doesn't fit in a positive i64.
                    if let Some(token) = self.peek().filter(|t| {
                        t.kind == TokenKind::Number
                            && t.value.parse::<u64>().ok() == Some(i64::MIN.unsigned_abs())
                    }) {
                        let end = span_of(token);
                        self.bump();
                        return Some(Expr::new(
                            ExprKind::Literal(Literal::Int(i64::MIN)),
                            Span::merge(span, end),
                        ));
                    }
                    let e = self.parse_expr_bp(bp_unary())?;
                    let s = Span::merge(span, e.span);
                    Some(Expr::new(
                        ExprKind::Unary {
                            op: UnOp::Neg,
                            expr: Box::new(e),
                        },
                        s,
                    ))
                }
                "!" => {
                    // `name!(...)` in statement position is a macro call. The
                    // prefix parser only folds a postfix `!` onto a callee it
                    // already parsed; a bare statement (`println!("x")`) lands
                    // here with the name still unconsumed. Treat it as a call.
                    if self.allow_macros && self.pos > 0 {
                        let prev = self.toks[self.pos - 1];
                        if may_precede_macro_bang(prev)
                            && matches!(
                                self.toks.get(self.pos + 1).map(|t| t.value.as_str()),
                                Some("(") | Some("[") | Some("{")
                            )
                        {
                            let name = prev.value.clone();
                            let name_span = span_of(prev);
                            self.bump(); // !
                            let callee = Expr::new(ExprKind::Ident(name), name_span);
                            return Some(self.parse_call(callee, None));
                        }
                    }
                    self.bump();
                    let e = self.parse_expr_bp(bp_unary())?;
                    let s = Span::merge(span, e.span);
                    Some(Expr::new(
                        ExprKind::Unary {
                            op: UnOp::Not,
                            expr: Box::new(e),
                        },
                        s,
                    ))
                }
                "*" => {
                    self.bump();
                    let e = self.parse_expr_bp(bp_unary())?;
                    let s = Span::merge(span, e.span);
                    Some(Expr::new(
                        ExprKind::Unary {
                            op: UnOp::Deref,
                            expr: Box::new(e),
                        },
                        s,
                    ))
                }
                "&" => {
                    self.bump();
                    // `&mut x` vs `&x`.
                    let op = if self.peek_val() == Some("mut") {
                        self.bump();
                        UnOp::RefMut
                    } else {
                        UnOp::Ref
                    };
                    let e = self.parse_expr_bp(bp_unary())?;
                    let s = Span::merge(span, e.span);
                    Some(Expr::new(
                        ExprKind::Unary {
                            op,
                            expr: Box::new(e),
                        },
                        s,
                    ))
                }
                // A `}` closes the enclosing block, not the expression. Leave
                // it for the block parser; consuming it here swallows the
                // block end and misparses everything after it.
                "}" => None,
                other => {
                    self.err(span, format!("unexpected token `{other}` in expression"));
                    self.bump();
                    None
                }
            },
        }
    }

    // Ordinary AST call to the checked @async API. The capability checker
    // must not assume that Rust-side arbitrary await has the same effects.
    fn task_await(&self, task: Expr, marker: Span, span: Span) -> Expr {
        if self.check_effects {
            return Expr::new(
                ExprKind::Raw("await effects require explicit verification".into()),
                span,
            );
        }
        Expr::new(
            ExprKind::Call {
                callee: Box::new(Expr::new(ExprKind::Ident("await_task".into()), marker)),
                args: vec![task],
                turbofish: None,
            },
            span,
        )
    }
    fn parse_call(&mut self, callee: Expr, turbofish: Option<String>) -> Expr {
        // Inside parentheses a `{` cannot open the body of an `if` or a `match`.
        let head = std::mem::replace(&mut self.no_struct, false);
        let call = self.parse_call_args(callee, turbofish);
        self.no_struct = head;
        call
    }
    fn parse_call_args(&mut self, callee: Expr, turbofish: Option<String>) -> Expr {
        let start = callee.span;
        self.bump(); // (
        let mut args = Vec::new();
        while let Some(v) = self.peek_val() {
            if v == ")" {
                break;
            }
            if let Some(arg) = self.parse_expr_bp(0) {
                args.push(arg);
            } else {
                break;
            }
            if !self.eat(",") {
                break;
            }
        }
        let end = self.cur_span();
        if !self.eat(")") {
            self.err(end, "expected `)` to close the call arguments");
        }
        Expr::new(
            ExprKind::Call {
                callee: Box::new(callee),
                args,
                turbofish,
            },
            Span::merge(start, end),
        )
    }

    /// Handle `::` after a primary. Two cases:
    ///   * turbofish — `name::<T, U>(...)` → consume `<...>` and the call,
    ///     attaching the type-arg source to the [`ExprKind::Call`].
    ///   * path — `a::b::c` → collect segments into [`ExprKind::Path`].
    fn parse_path_or_turbofish(&mut self, lhs: Expr) -> Expr {
        let start = lhs.span;
        self.bump(); // ::
        if self.peek_val() == Some("<") {
            // Turbofish: collect `<...>` as raw text (balanced), then a call.
            let mut depth = 0i32;
            let mut buf = String::new();
            while let Some(t) = self.peek() {
                let v = t.value.clone();
                if v == "<" {
                    depth += 1;
                } else if v == ">" {
                    depth -= 1;
                }
                buf.push_str(&v);
                self.bump();
                if depth <= 0 {
                    break;
                }
            }
            if buf.contains('\'') {
                self.err(
                    start,
                    "lifetimes are inferred from call borrows, not supplied in type arguments",
                );
            }
            if self.peek_val() == Some("(") {
                return self.parse_call(lhs, Some(buf));
            }
            if !self.no_struct && self.peek_val() == Some("{") {
                if let ExprKind::Ident(name) = &lhs.kind {
                    return self.parse_struct_lit(format!("{name}::{buf}"), start);
                }
            }
            // `name::<T>` with no call — keep as a path-ish node carrying it.
            let end = self.span_at(self.pos.saturating_sub(1));
            return Expr::new(
                ExprKind::Call {
                    callee: Box::new(lhs),
                    args: Vec::new(),
                    turbofish: Some(buf),
                },
                Span::merge(start, end),
            );
        }
        // Plain path: seed segments from the lhs if it is a bare ident/path.
        let mut segments = match lhs.kind {
            ExprKind::Ident(name) => vec![name],
            ExprKind::Path { segments } => segments,
            _ => Vec::new(),
        };
        segments.push(self.expect_ident("path segment after `::`"));
        // Continue chaining further `::seg` segments.
        while self.peek_val() == Some("::")
            && self
                .toks
                .get(self.pos + 1)
                .map(|t| t.value.as_str() != "<")
                .unwrap_or(false)
        {
            self.bump();
            segments.push(self.expect_ident("path segment after `::`"));
        }
        // `Shape::Rect { w: 3, h: 4 }`: an enum variant with named fields.
        if !self.no_struct
            && self.peek_val() == Some("{")
            && segments
                .last()
                .is_some_and(|s| s.starts_with(|c: char| c.is_uppercase()))
        {
            return self.parse_struct_lit(segments.join("::"), start);
        }
        let end = self.span_at(self.pos.saturating_sub(1));
        Expr::new(ExprKind::Path { segments }, Span::merge(start, end))
    }

    /// Parse a type reference (used by `as` casts). Collects type tokens up to a
    /// natural boundary and resolves Mikasa aliases via the shared lexicon, so
    /// `as int` yields [`Type::Int`] exactly as the transpiler would.
    fn parse_type(&mut self) -> Type {
        let mut buf = String::new();
        let mut depth = 0i32;
        // Prefixos de ponteiro/referência: `*const T`, `*mut T`, `&T`, `&mut T`.
        while matches!(
            self.peek_val(),
            Some("*") | Some("&") | Some("&&") | Some("const") | Some("mut")
        ) || self
            .peek()
            .is_some_and(|token| token.kind == TokenKind::Lifetime)
        {
            buf.push_str(self.peek_val().unwrap());
            buf.push(' ');
            self.bump();
        }
        while let Some(t) = self.peek() {
            let v = t.value.as_str();
            if depth == 0 && matches!(v, ")" | "]" | "}" | "," | ";" | "=" | "{") {
                break;
            }
            match v {
                "<" | "(" | "[" => depth += 1,
                ">" | ")" | "]" => depth -= 1,
                _ => {}
            }
            buf.push_str(v);
            self.bump();
            // A bare identifier/primitive with nothing generic following ends
            // the type (so `x as i32 + 1` stops after `i32`).
            if depth == 0 {
                let nxt = self.peek_val();
                if !matches!(nxt, Some("<") | Some("::") | Some("?")) {
                    break;
                }
            }
        }
        type_from_str(buf.trim())
    }

    fn parse_index(&mut self, base: Expr) -> Expr {
        let start = base.span;
        self.bump(); // [
        let index = self
            .parse_expr_bp(0)
            .unwrap_or_else(|| Expr::new(ExprKind::Raw(String::new()), self.cur_span()));
        let end = self.cur_span();
        self.eat("]");
        Expr::new(
            ExprKind::Index {
                base: Box::new(base),
                index: Box::new(index),
            },
            Span::merge(start, end),
        )
    }

    fn parse_array(&mut self, open: Span) -> Expr {
        self.bump(); // [
        let mut elems = Vec::new();
        while let Some(v) = self.peek_val() {
            if v == "]" {
                break;
            }
            if let Some(e) = self.parse_expr_bp(0) {
                elems.push(e);
            } else {
                break;
            }
            if self.editor && self.eat(";") {
                continue;
            }
            if !self.eat(",") {
                break;
            }
        }
        let end = self.cur_span();
        self.eat("]");
        Expr::new(ExprKind::Array(elems), Span::merge(open, end))
    }

    /// A partir do `?` na posição atual, há um `:` de ternário no mesmo nível
    /// de parênteses antes do fim do statement? (Distingue `expr?` de
    /// `cond ? a : b`.) Pula `::` (paths/turbofish).
    fn ternary_colon_ahead(&self) -> bool {
        let mut depth = 0i32;
        let mut i = self.pos + 1;
        let lines = self.editor || line_statements();
        if lines && self.pos + 1 < self.toks.len() && self.starts_line(self.pos + 1) {
            return false;
        }
        while let Some(t) = self.toks.get(i) {
            if matches!(t.kind, TokenKind::Newline | TokenKind::Eof) {
                return false;
            }
            if lines && depth == 0 && i > self.pos + 1 && self.starts_line(i) {
                // A multiline ternary usually breaks before `:` or after `?`.
                if t.value != ":" {
                    return false;
                }
            }
            match t.value.as_str() {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => {
                    if depth == 0 {
                        return false;
                    }
                    depth -= 1;
                }
                ";" | "," if depth == 0 => return false,
                "::" => {}
                ":" if depth == 0 => {
                    // Evita confundir com `::` quebrado em dois tokens.
                    if self.toks.get(i + 1).map(|t| t.value.as_str()) == Some(":")
                        || self.toks.get(i - 1).map(|t| t.value.as_str()) == Some(":")
                    {
                        // parte de `::`
                    } else {
                        return true;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        false
    }

    /// Whether the token at `idx` sits on a later source line than the one before it.
    fn starts_line(&self, idx: usize) -> bool {
        let line = |i: usize| self.toks.get(i).and_then(|t| t.location_data.as_ref());
        match (idx.checked_sub(1).and_then(line), line(idx)) {
            (Some(before), Some(at)) => at.first_line > before.last_line,
            _ => false,
        }
    }

    /// Skip a type up to the next top-level token in `stops`.
    fn skip_type_until(&mut self, stops: &[&str]) {
        let mut depth = 0i32;
        while let Some(v) = self.peek_val() {
            if depth == 0 && stops.contains(&v) {
                break;
            }
            match v {
                "<" | "(" | "[" | "{" => depth += 1,
                ">" | ")" | "]" | "}" => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                }
                ">>" => depth = (depth - 2).max(0),
                ";" if depth == 0 => break,
                _ => {}
            }
            self.bump();
        }
    }

    /// Collect the names a closure parameter pattern binds, up to `,`, `:` or `|`.
    fn editor_closure_pattern(&mut self, params: &mut Vec<String>) {
        let mut depth = 0i32;
        while let Some(t) = self.peek() {
            let v = t.value.as_str();
            if depth == 0 && matches!(v, "," | ":" | "|") {
                break;
            }
            match v {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                }
                _ if is_word_token(t) && !matches!(v, "mut" | "ref" | "box") => {
                    let next = self.toks.get(self.pos + 1).map(|n| n.value.as_str());
                    let prev = self.pos.checked_sub(1).map(|i| self.toks[i].value.as_str());
                    let path = matches!(next, Some("::" | "(" | "{"))
                        || (depth > 0 && next == Some(":"))
                        || prev == Some("::");
                    if !path {
                        params.push(t.value.clone());
                    }
                }
                _ => {}
            }
            self.bump();
        }
    }

    fn parse_editor_closure(&mut self, open: Span) -> Expr {
        self.bump(); // |
        let mut params = Vec::new();
        while let Some(v) = self.peek_val() {
            if v == "|" {
                break;
            }
            let before = self.pos;
            self.editor_closure_pattern(&mut params);
            if self.eat(":") {
                self.skip_type_until(&[",", "|"]);
            }
            if self.pos == before || !self.eat(",") {
                break;
            }
        }
        self.eat("|");
        self.closure_body(open, params)
    }

    fn parse_closure(&mut self, open: Span) -> Expr {
        if self.editor {
            return self.parse_editor_closure(open);
        }
        self.bump(); // |
        let mut params = Vec::new();
        while let Some(v) = self.peek_val() {
            if v == "|" {
                break;
            }
            // Pula marcadores de referência/mut antes do nome do binding:
            // `|&&x|`, `|&x|`, `|mut x|`, `|*p|`. Eles não vêm seguidos de
            // vírgula, então precisam ser consumidos dentro do mesmo parâmetro.
            while matches!(
                self.peek_val(),
                Some("&") | Some("&&") | Some("mut") | Some("*")
            ) {
                self.bump();
            }
            if matches!(
                self.peek().map(|t| &t.kind),
                Some(TokenKind::Identifier) | Some(TokenKind::Param)
            ) {
                if let Some(tok) = self.bump() {
                    params.push(tok.value.clone());
                }
            } else if self.peek_val() == Some("|") {
                break;
            } else {
                self.bump();
            }
            if !self.eat(",") {
                break;
            }
        }
        self.eat("|");
        let body = self
            .parse_expr_bp(0)
            .unwrap_or_else(|| Expr::new(ExprKind::Raw(String::new()), self.cur_span()));
        let span = Span::merge(open, body.span);
        Expr::new(
            ExprKind::Closure {
                params,
                body: Box::new(body),
            },
            span,
        )
    }

    /// Try to parse `() => expr` or `(a, b) => expr` (optional `: Type` skipped).
    /// Leaves `self.pos` unchanged if the tokens don't match an arrow lambda.
    fn try_parse_arrow_lambda(&mut self, open: Span) -> Option<Expr> {
        let mut p = self.pos + 1; // skip `(`
        let mut params = Vec::new();
        if self.toks.get(p).map(|t| t.value.as_str()) == Some(")") {
            p += 1;
        } else {
            loop {
                let tok = self.toks.get(p)?;
                let is_name = matches!(
                    tok.kind,
                    TokenKind::Identifier
                        | TokenKind::Param
                        | TokenKind::ParamType
                        | TokenKind::Keyword
                        | TokenKind::Type
                );
                if !is_name {
                    return None;
                }
                params.push(tok.value.clone());
                p += 1;
                // Optional `: Type`
                if self.toks.get(p).map(|t| t.value.as_str()) == Some(":") {
                    p += 1;
                    let mut depth = 0usize;
                    while let Some(t) = self.toks.get(p) {
                        match t.value.as_str() {
                            "<" | "(" | "[" => depth += 1,
                            ">" | "]" => depth = depth.saturating_sub(1),
                            ")" if depth == 0 => break,
                            ")" => depth -= 1,
                            "," if depth == 0 => break,
                            _ => {}
                        }
                        p += 1;
                    }
                }
                match self.toks.get(p).map(|t| t.value.as_str()) {
                    Some(",") => {
                        p += 1;
                        if self.toks.get(p).map(|t| t.value.as_str()) == Some(")") {
                            p += 1;
                            break;
                        }
                    }
                    Some(")") => {
                        p += 1;
                        break;
                    }
                    _ => return None,
                }
            }
        }
        if self.toks.get(p).map(|t| t.value.as_str()) != Some("=")
            || self.toks.get(p + 1).map(|t| t.value.as_str()) != Some(">")
        {
            return None;
        }
        self.pos = p + 2; // consume `)` and `=>`
        let body = self
            .parse_expr_bp(0)
            .unwrap_or_else(|| Expr::new(ExprKind::Raw(String::new()), self.cur_span()));
        let span = Span::merge(open, body.span);
        Some(Expr::new(
            ExprKind::Closure {
                params,
                body: Box::new(body),
            },
            span,
        ))
    }

    /// `json { "key": value, "nested": { "a": 1 } }`.
    fn parse_json_object(&mut self, start: Span) -> Expr {
        self.bump(); // {
        let mut fields = Vec::new();
        while let Some(v) = self.peek_val() {
            if v == "}" {
                break;
            }
            let at = self.cur_span();
            let Some(token) = self.peek() else { break };
            let key = if matches!(
                token.kind,
                TokenKind::String | TokenKind::InterpolatedString
            ) {
                self.bump();
                match str_template(token, self.check_effects).parts.as_slice() {
                    [] => String::new(),
                    [StrPart::Lit(s)] => s.clone(),
                    _ => {
                        self.err(at, "a json key must be plain text");
                        String::new()
                    }
                }
            } else if is_word_token(token) {
                self.bump();
                token.value.clone()
            } else {
                self.err(at, "expected a json key");
                break;
            };
            if !self.eat(":") {
                self.err(self.cur_span(), "expected `:` after a json key");
                break;
            }
            let Some(value) = self.parse_json_value() else {
                break;
            };
            fields.push((key, value));
            if !self.eat(",") && !self.eat(";") {
                break;
            }
        }
        let end = self.cur_span();
        if !self.eat("}") {
            self.err(end, "expected `}` to close the json object");
        }
        Expr::new(
            ExprKind::StructLit {
                name: "json".into(),
                fields,
                spread: None,
            },
            Span::merge(start, end),
        )
    }

    fn parse_json_value(&mut self) -> Option<Expr> {
        let start = self.cur_span();
        let next = self.toks.get(self.pos + 1).map(|t| t.value.clone());
        match self.peek_val()? {
            "{" => Some(self.parse_json_object(start)),
            "[" => {
                self.bump();
                let mut elems = Vec::new();
                while self.peek_val().is_some_and(|v| v != "]") {
                    let Some(e) = self.parse_json_value() else {
                        break;
                    };
                    elems.push(e);
                    if !self.eat(",") && !self.eat(";") {
                        break;
                    }
                }
                let end = self.cur_span();
                self.eat("]");
                Some(Expr::new(ExprKind::Array(elems), Span::merge(start, end)))
            }
            "null" if matches!(next.as_deref(), Some("," | ";" | "}" | "]")) => {
                self.bump();
                Some(Expr::new(ExprKind::Ident("None".into()), start))
            }
            _ => self.parse_expr_bp(0),
        }
    }

    fn parse_struct_lit(&mut self, name: String, start: Span) -> Expr {
        if name == "json" {
            return self.parse_json_object(start);
        }
        self.bump(); // {
        let mut fields = Vec::new();
        let mut spread = None;
        while let Some(v) = self.peek_val() {
            if v == "}" {
                break;
            }
            if v == ".." {
                self.bump();
                spread = self.parse_expr_bp(0).map(Box::new);
                self.eat(",");
                continue;
            }
            let field = self.expect_ident("struct field name");
            let value = if self.eat(":") {
                self.parse_expr_bp(0)
                    .unwrap_or_else(|| Expr::new(ExprKind::Ident(field.clone()), start))
            } else {
                // Shorthand `Name { field }`.
                Expr::new(ExprKind::Ident(field.clone()), start)
            };
            fields.push((field, value));
            if !self.eat(",") {
                break;
            }
        }
        let end = self.cur_span();
        self.eat("}");
        Expr::new(
            ExprKind::StructLit {
                name,
                fields,
                spread,
            },
            Span::merge(start, end),
        )
    }

    fn parse_if_expr(&mut self) -> Option<Expr> {
        let start = self.cur_span();
        self.bump(); // if
        let binding = if self.editor {
            self.parse_opt_let_pattern()
        } else {
            None
        };
        let saved = self.no_struct;
        self.no_struct = true;
        let cond = self.parse_expr_bp(0);
        self.no_struct = saved;
        let cond = cond?;
        let then = self.parse_braced_block()?;
        let els = if self.eat("else") {
            if self.peek_val() == Some("if") {
                self.parse_if_expr().map(Box::new)
            } else {
                self.parse_braced_block().map(Box::new)
            }
        } else {
            None
        };
        let end = els.as_ref().map(|e| e.span).unwrap_or(then.span);
        if let Some(pattern) = binding {
            let mut arms = vec![MatchArm {
                span: then.span,
                pattern,
                guard: None,
                body: then,
            }];
            if let Some(els) = els {
                arms.push(MatchArm {
                    span: els.span,
                    pattern: Pattern::Wildcard,
                    guard: None,
                    body: *els,
                });
            }
            return Some(Expr::new(
                ExprKind::Match {
                    scrutinee: Box::new(cond),
                    arms,
                },
                Span::merge(start, end),
            ));
        }
        Some(Expr::new(
            ExprKind::If {
                cond: Box::new(cond),
                then: Box::new(then),
                els,
            },
            Span::merge(start, end),
        ))
    }

    fn parse_match_expr(&mut self) -> Option<Expr> {
        let start = self.cur_span();
        self.bump(); // match
        let saved = self.no_struct;
        self.no_struct = true;
        let scrutinee = self.parse_expr_bp(0);
        self.no_struct = saved;
        let scrutinee = scrutinee?;
        if !self.eat("{") {
            let sp = self.cur_span();
            self.err(sp, "expected `{` after match scrutinee");
        }
        let mut arms = Vec::new();
        while let Some(v) = self.peek_val() {
            if v == "}" {
                break;
            }
            let arm_start = self.cur_span();
            let pattern = self.parse_pattern();
            let guard = if self.eat("if") {
                self.parse_expr_bp(0)
            } else {
                None
            };
            if !self.eat_fat_arrow() {
                let sp = self.cur_span();
                self.err(sp, "expected `=>` in match arm");
            }
            let body = self
                .parse_jump()
                .or_else(|| self.parse_expr_bp(0))
                .unwrap_or_else(|| Expr::new(ExprKind::Raw(String::new()), self.cur_span()));
            let span = Span::merge(arm_start, body.span);
            arms.push(MatchArm {
                pattern,
                guard,
                body,
                span,
            });
            // Trailing comma optional.
            self.eat(",");
        }
        let end = self.cur_span();
        self.eat("}");
        Some(Expr::new(
            ExprKind::Match {
                scrutinee: Box::new(scrutinee),
                arms,
            },
            Span::merge(start, end),
        ))
    }

    /// `return x`, `break` or `continue` as the whole of an arm.
    fn parse_jump(&mut self) -> Option<Expr> {
        let span = self.cur_span();
        let stmt = match self.peek_val()? {
            "return" => {
                self.bump();
                let value = match self.peek_val() {
                    None | Some("," | "}" | ";") => None,
                    _ => self.parse_expr_bp(0),
                };
                Stmt::Return { value, span }
            }
            "break" => {
                self.bump();
                Stmt::Break { span }
            }
            "continue" => {
                self.bump();
                Stmt::Continue { span }
            }
            _ => return None,
        };
        Some(Expr::new(
            ExprKind::Block(Block {
                stmts: vec![stmt],
                tail: None,
                span,
            }),
            span,
        ))
    }

    fn parse_pattern(&mut self) -> Pattern {
        self.eat("|");
        let mut first = self.parse_pattern_atom();
        if self.peek_val() == Some("|") {
            let mut alts = vec![first];
            while self.eat("|") {
                alts.push(self.parse_pattern_atom());
            }
            first = Pattern::Or(alts);
        }
        first
    }

    fn parse_pattern_atom(&mut self) -> Pattern {
        let Some(t) = self.peek().cloned() else {
            return Pattern::Wildcard;
        };
        if self.editor {
            let next = self.toks.get(self.pos + 1).copied();
            match t.value.as_str() {
                "&&" | "box" | "*" => {
                    self.bump();
                    return self.parse_pattern_atom();
                }
                "[" => {
                    self.bump();
                    let mut elems = Vec::new();
                    while self.peek_val().is_some_and(|v| v != "]") {
                        let before = self.pos;
                        elems.push(self.parse_pattern());
                        if !self.eat(",") || self.pos == before {
                            break;
                        }
                    }
                    self.eat("]");
                    return Pattern::Tuple(elems);
                }
                ".." => {
                    self.bump();
                    if self
                        .peek_val()
                        .is_none_or(|v| matches!(v, ")" | "]" | "," | "=>" | "="))
                    {
                        return Pattern::Wildcard;
                    }
                    self.pos -= 1;
                }
                "b" | "c"
                    if next.is_some_and(|n| {
                        matches!(n.kind, TokenKind::String | TokenKind::InterpolatedString)
                    }) && self.touches_previous(self.pos + 1) =>
                {
                    self.bump();
                    let first = self.parse_pattern_atom();
                    if self.eat("..=") || self.eat("..") {
                        self.parse_pattern_atom();
                        return Pattern::Wildcard;
                    }
                    return first;
                }
                _ if matches!(t.kind, TokenKind::String | TokenKind::InterpolatedString)
                    && next.is_some_and(|n| matches!(n.value.as_str(), ".." | "..=")) =>
                {
                    self.bump();
                    self.bump();
                    self.parse_pattern_atom();
                    return Pattern::Wildcard;
                }
                _ => {}
            }
        }
        if matches!(t.value.as_str(), "true" | "false") {
            self.bump();
            return Pattern::Literal(Literal::Bool(t.value == "true"));
        }
        // A reference pattern sees through to the value, as every backend here does.
        if matches!(t.value.as_str(), "&" | "ref" | "mut") {
            self.bump();
            return self.parse_pattern_atom();
        }
        if t.value == "(" {
            self.bump();
            let mut elems = Vec::new();
            let mut comma = false;
            while self.peek_val().is_some_and(|v| v != ")") {
                elems.push(self.parse_pattern());
                comma = self.eat(",");
                if !comma {
                    break;
                }
            }
            if !self.eat(")") {
                self.err(self.cur_span(), "expected `)` in a tuple pattern");
            }
            if elems.len() == 1 && !comma {
                return elems.remove(0);
            }
            return Pattern::Tuple(elems);
        }
        if t.kind == TokenKind::Number || matches!(t.value.as_str(), "-" | ".." | "..=") {
            return self.parse_number_pattern();
        }
        match t.kind {
            TokenKind::String | TokenKind::InterpolatedString => {
                if let Some(e) = self.parse_prefix() {
                    if let ExprKind::Literal(l) = e.kind {
                        return Pattern::Literal(l);
                    }
                }
                Pattern::Wildcard
            }
            _ => {
                let mut name = t.value.clone();
                if name == "_" {
                    self.bump();
                    return Pattern::Wildcard;
                }
                self.bump();
                if self.eat("@") {
                    return Pattern::Bind(name, Box::new(self.parse_pattern_atom()));
                }
                while self.eat("::") {
                    name.push_str("::");
                    name.push_str(&self.expect_ident("variant name"));
                }
                if self.peek_val() == Some("(") {
                    self.bump();
                    let mut elems = Vec::new();
                    while let Some(v) = self.peek_val() {
                        if v == ")" {
                            break;
                        }
                        elems.push(self.parse_pattern());
                        if !self.eat(",") {
                            break;
                        }
                    }
                    self.eat(")");
                    Pattern::TupleStruct { name, elems }
                } else if self.peek_val() == Some("{") {
                    self.bump();
                    let (mut fields, mut rest) = (Vec::new(), false);
                    while self.peek_val().is_some_and(|v| v != "}") {
                        if self.eat("..") {
                            rest = true;
                            break;
                        }
                        while matches!(self.peek_val(), Some("ref" | "mut")) {
                            self.bump();
                        }
                        let field = self.expect_ident("field name in a pattern");
                        let pattern = if self.eat(":") {
                            self.parse_pattern()
                        } else {
                            Pattern::Ident(field.clone())
                        };
                        fields.push((field, pattern));
                        if !self.eat(",") {
                            break;
                        }
                    }
                    if !self.eat("}") {
                        self.err(self.cur_span(), "expected `}` in a pattern with fields");
                    }
                    if fields.is_empty() && !name.contains("::") {
                        Pattern::TupleStruct {
                            name,
                            elems: Vec::new(),
                        }
                    } else {
                        Pattern::Fields { name, fields, rest }
                    }
                } else if name.contains("::") {
                    Pattern::TupleStruct {
                        name,
                        elems: vec![],
                    }
                } else {
                    Pattern::Ident(name)
                }
            }
        }
    }

    /// `7`, `-1`, `0..=9`, `1..5`, `10..`, `..=3`, `2.5`.
    fn parse_number_pattern(&mut self) -> Pattern {
        let start = self.cur_span();
        let number = |p: &mut Self| {
            let negative = p.eat("-");
            if !p.peek().is_some_and(|t| t.kind == TokenKind::Number) {
                if negative {
                    p.err(start, "expected a number in this pattern");
                }
                return None;
            }
            match p.parse_prefix().map(|e| e.kind) {
                Some(ExprKind::Literal(Literal::Int(n))) => {
                    Some(Literal::Int(if negative { n.wrapping_neg() } else { n }))
                }
                Some(ExprKind::Literal(Literal::Float(n))) => {
                    Some(Literal::Float(if negative { -n } else { n }))
                }
                _ => {
                    p.err(start, "expected a number in this pattern");
                    None
                }
            }
        };
        let first = number(self);
        let inclusive = match self.peek_val() {
            Some("..=") => true,
            Some("..") => false,
            _ => return first.map_or(Pattern::Wildcard, Pattern::Literal),
        };
        self.bump();
        let last = number(self);
        let whole = |l: Option<Literal>| match l {
            None => Ok(None),
            Some(Literal::Int(n)) => Ok(Some(n)),
            Some(_) => Err(()),
        };
        match (whole(first), whole(last)) {
            (Ok(first), Ok(last)) if !inclusive || last.is_some() => Pattern::Range {
                first,
                last: if inclusive {
                    last
                } else {
                    last.map(|n| n.saturating_sub(1))
                },
            },
            _ => {
                self.err(start, "a range pattern takes whole numbers");
                Pattern::Wildcard
            }
        }
    }

    fn parse_braced_block(&mut self) -> Option<Expr> {
        let open = self.cur_span();
        if !self.eat("{") {
            self.err(open, "expected `{`");
            return None;
        }
        Some(self.parse_block_expr_from(open))
    }

    fn parse_block_expr(&mut self, open: Span) -> Expr {
        self.bump(); // {
        self.parse_block_expr_from(open)
    }

    /// Parse statements until the matching `}` (the `{` was already consumed).
    fn parse_block_expr_from(&mut self, open: Span) -> Expr {
        let end_idx = self.matching_brace(self.pos);
        let block = self.parse_block_inner(self.pos, end_idx);
        self.pos = end_idx;
        if !self.eat("}") && self.check_effects {
            self.err(open, "unterminated block in capability check");
        }
        let span = Span::merge(open, block.span);
        Expr::new(ExprKind::Block(block), span)
    }

    /// Parse the `[from, to)` token range as statements + an optional trailing
    /// value expression.
    fn parse_block_inner(&mut self, from: usize, to: usize) -> Block {
        self.pos = from;
        let start_span = self.span_at(from);
        let mut stmts = Vec::new();
        let mut tail = None;

        while self.pos < to {
            if matches!(self.peek_val(), Some(";") | Some(",")) {
                self.bump();
                continue;
            }
            let before = self.pos;
            if self.editor && self.parse_editor_stmt_prefix(to, &mut stmts) {
                continue;
            }
            if self.peek_val() == Some("let") && self.parse_let_stmt(to, &mut stmts) {
                continue;
            }
            // `mut (a, b) = expr` — mutable tuple destructuring. The `mut` is a
            // modifier on the bindings, not a `mut name =` declaration; consume it
            // and let the tuple-assignment be parsed as an expression statement.
            if self.peek_val() == Some("mut")
                && self.toks.get(self.pos + 1).map(|t| t.value.as_str()) == Some("(")
            {
                self.bump(); // `mut`
            }
            // A Mikasa binding is `mut name = expr` / `name = expr` /
            // `name: Type = expr` (NO `let`). A leading `mut`, or an identifier
            // whose next token is `=` or `:`, is a binding; anything else
            // (including `obj.field = x`) is an expression statement.
            let next_is = self.toks.get(self.pos + 1).map(|t| t.value.as_str());
            let is_binding = self.peek_val() == Some("mut")
                || (self.at_ident() && matches!(next_is, Some("=") | Some(":")))
                || (self.editor && self.at_editor_binding())
                || (self.peek_val() == Some("auto")
                    && self.toks.get(self.pos + 1).is_some_and(|t| {
                        matches!(
                            t.kind,
                            TokenKind::Identifier | TokenKind::Keyword | TokenKind::Type
                        )
                    }));
            match self.peek_val() {
                _ if is_binding => {
                    if let Some(s) = self.parse_bind_stmt() {
                        stmts.push(s);
                    }
                }
                Some("assert")
                    if !matches!(
                        self.toks.get(self.pos + 1).map(|t| t.value.as_str()),
                        Some("(")
                    ) =>
                {
                    let sp = self.cur_span();
                    self.bump();
                    let cond = self
                        .parse_expr_bp(0)
                        .unwrap_or_else(|| Expr::new(ExprKind::Literal(Literal::Bool(false)), sp));
                    let mut args = vec![cond];
                    if self.eat(",") {
                        if let Some(message) = self.parse_expr_bp(0) {
                            args.push(message);
                        }
                    }
                    let span = Span::merge(sp, self.span_at(self.pos.saturating_sub(1)));
                    stmts.push(Stmt::Expr(Expr::new(
                        ExprKind::Call {
                            callee: Box::new(Expr::new(ExprKind::Ident("assert".into()), sp)),
                            args,
                            turbofish: None,
                        },
                        span,
                    )));
                }
                Some("return") => {
                    let sp = self.cur_span();
                    self.bump();
                    // A following `defer` is the next statement, not the
                    // returned value — `return` then `defer` skips that
                    // deferred block because control never reached it.
                    let value = if self.at_stmt_end(to) || self.peek_val() == Some("defer") {
                        None
                    } else {
                        self.parse_expr_bp(0)
                    };
                    stmts.push(Stmt::Return { value, span: sp });
                }
                Some("yield") => {
                    let sp = self.cur_span();
                    self.bump();
                    let value = if self.at_stmt_end(to) {
                        None
                    } else {
                        self.parse_expr_bp(0)
                    };
                    stmts.push(Stmt::Yield { value, span: sp });
                }
                Some("break") => {
                    let sp = self.cur_span();
                    self.bump();
                    stmts.push(Stmt::Break { span: sp });
                }
                Some("continue") => {
                    let sp = self.cur_span();
                    self.bump();
                    stmts.push(Stmt::Continue { span: sp });
                }
                // `name!(...)` at the start of a statement. The expression
                // parser reads a leading `!` as negation, so `println!("x")`
                // has to be recognised here, before it falls through.
                Some("!")
                    if self.allow_macros
                        && self.pos > 0
                        && may_precede_macro_bang(self.toks[self.pos - 1])
                        && matches!(next_is, Some("(") | Some("[") | Some("{")) =>
                {
                    let prev = self.toks[self.pos - 1];
                    let callee = Expr::new(ExprKind::Ident(prev.value.clone()), span_of(prev));
                    self.bump(); // !
                    stmts.push(Stmt::Expr(self.parse_call(callee, None)));
                }
                Some("if") => stmts.push(self.parse_if_stmt()),
                Some("guard") => stmts.push(self.parse_guard_stmt()),
                Some("defer") => stmts.push(self.parse_defer_stmt()),
                Some("while") => stmts.push(self.parse_while_stmt()),
                Some("loop") => stmts.push(self.parse_loop_stmt()),
                Some("for") => stmts.push(self.parse_for_stmt()),
                Some("repeat") if self.peek().is_some_and(|t| t.kind == TokenKind::For) => {
                    stmts.push(self.parse_for_stmt())
                }
                Some("unsafe") if next_is == Some("{") => {
                    let sp = self.cur_span();
                    self.bump(); // unsafe
                    let body = self.parse_block_braced();
                    let span = Span::merge(sp, body.span);
                    stmts.push(Stmt::Unsafe { body, span });
                }
                Some("{") => {
                    let body = self.parse_block_braced();
                    stmts.push(Stmt::BlockStmt(body));
                }
                _ => {
                    let Some(e) = self.parse_expr_bp(0) else {
                        if self.check_effects {
                            self.err(self.cur_span(), "unsupported statement in capability check");
                        }
                        break;
                    };
                    // Postfix `++` / `--` (tokenized as two `+`/`-`).
                    if let Some(stmt) = self.try_incdec(&e) {
                        stmts.push(stmt);
                    } else {
                        let is_sep = matches!(self.peek_val(), Some(";") | Some(","));
                        if !is_sep && self.pos >= to {
                            tail = Some(Box::new(e));
                        } else {
                            stmts.push(Stmt::Expr(e));
                        }
                    }
                }
            }
            if self.pos == before {
                // No progress — avoid an infinite loop on malformed input.
                self.bump();
            }
        }

        let end_span = self.span_at(to.saturating_sub(1));
        Block {
            stmts,
            tail,
            span: Span::merge(start_span, end_span),
        }
    }

    /// The Rust spelling of a binding. `let x = e` is `x = e`; `let P = e else { .. }` is a
    /// `guard let`; a tuple of names takes its elements one by one. True when it is complete;
    /// false after dropping the `let` in front of a plain binding.
    fn parse_let_stmt(&mut self, _to: usize, stmts: &mut Vec<Stmt>) -> bool {
        let start = self.cur_span();
        self.bump(); // let
        let at = |p: &Self, n: usize| p.toks.get(p.pos + n).map(|t| t.value.as_str());
        let name = usize::from(at(self, 0) == Some("mut"));
        if matches!(at(self, name + 1), Some("=" | ":" | ";"))
            && !matches!(at(self, name), Some("(" | "_"))
        {
            return false;
        }
        let pattern = self.parse_pattern();
        if self.eat(":") {
            if self.editor {
                self.skip_type_until(&["="]);
            } else {
                self.parse_type();
            }
        }
        if !self.eat("=") {
            self.err(self.cur_span(), "expected `=` after a `let` pattern");
            return true;
        }
        let Some(value) = self.parse_expr_bp(0) else {
            return true;
        };
        let span = Span::merge(start, value.span);
        if self.eat("else") {
            let els = self.parse_block_braced();
            stmts.push(Stmt::Guard {
                cond: value,
                let_pattern: Some(pattern),
                els,
                span,
            });
            return true;
        }
        match pattern {
            Pattern::Wildcard => stmts.push(Stmt::Expr(value)),
            Pattern::Tuple(elems) => {
                let whole = format!("__let{}", span.start);
                let from = Expr::new(ExprKind::Ident(whole.clone()), span);
                stmts.push(Stmt::Let {
                    name: whole,
                    mutable: false,
                    ty: None,
                    value: Some(value),
                    span,
                });
                self.take_elements(&elems, &from, span, stmts);
            }
            other if self.editor => {
                let whole = format!("__let{}", span.start);
                let from = Expr::new(ExprKind::Ident(whole.clone()), span);
                stmts.push(Stmt::Let {
                    name: whole,
                    mutable: false,
                    ty: None,
                    value: Some(value),
                    span,
                });
                let mut names = Vec::new();
                pattern_names(&other, &mut names);
                for name in names {
                    stmts.push(Stmt::Let {
                        name,
                        mutable: true,
                        ty: None,
                        value: Some(from.clone()),
                        span,
                    });
                }
            }
            _ => self.err(
                span,
                "this pattern may not match; add `else { .. }` or use `match`",
            ),
        }
        true
    }

    /// Names the lexer tagged as types or keywords can still be bindings.
    fn at_editor_binding(&self) -> bool {
        let Some(t) = self.peek() else {
            return false;
        };
        let next = self.toks.get(self.pos + 1).map(|n| n.value.as_str());
        let after = self.toks.get(self.pos + 2).map(|n| n.value.as_str());
        matches!(
            t.kind,
            TokenKind::Type | TokenKind::ParamType | TokenKind::Keyword
        ) && is_word_token(t)
            && !matches!(
                t.value.as_str(),
                "return" | "break" | "continue" | "if" | "for" | "while" | "loop" | "match"
            )
            && matches!(next, Some("=") | Some(":"))
            && !(next == Some("=") && matches!(after, Some(">") | Some("=")))
            && !(next == Some(":") && after == Some(":"))
    }

    /// Editor-only statements: attributes, local constants and items declared
    /// inside a block. Returns true when a whole statement was consumed.
    fn parse_editor_stmt_prefix(&mut self, to: usize, stmts: &mut Vec<Stmt>) -> bool {
        let Some(t) = self.peek() else {
            return false;
        };
        if t.kind == TokenKind::Attribute {
            self.bump();
            return true;
        }
        let at = |p: &Self, n: usize| p.toks.get(p.pos + n).copied();
        let word_at = |p: &Self, n: usize| at(p, n).is_some_and(is_word_token);
        let val_at = |p: &Self, n: usize| at(p, n).map(|t| t.value.clone()).unwrap_or_default();
        match t.value.as_str() {
            "const" | "static" if word_at(self, 1) && val_at(self, 1) != "func" => {
                self.bump();
                self.eat("mut");
                false
            }
            "use" | "import" if self.pos + 1 < to && val_at(self, 1) != "=" => {
                self.bump();
                let mut depth = 0i32;
                let mut from = false;
                while self.pos < to && (depth > 0 || !self.starts_line(self.pos)) {
                    let tok = self.toks[self.pos];
                    match tok.value.as_str() {
                        ";" => {
                            self.bump();
                            break;
                        }
                        "{" => depth += 1,
                        "}" => depth -= 1,
                        "from" => from = true,
                        _ if !from && is_word_token(tok) && tok.value != "as" => {
                            let next = val_at(self, 1);
                            if next != "::" && next != "as" {
                                stmts.push(Stmt::Let {
                                    name: tok.value.clone(),
                                    mutable: false,
                                    ty: None,
                                    value: None,
                                    span: span_of(tok),
                                });
                            }
                        }
                        _ => {}
                    }
                    self.bump();
                }
                true
            }
            _ => false,
        }
    }

    fn take_elements(&mut self, elems: &[Pattern], from: &Expr, span: Span, stmts: &mut Vec<Stmt>) {
        for (i, p) in elems.iter().enumerate() {
            let value = Expr::new(
                ExprKind::Member {
                    base: Box::new(from.clone()),
                    field: i.to_string(),
                    optional: false,
                },
                span,
            );
            match p {
                Pattern::Wildcard => {}
                Pattern::Ident(name) => stmts.push(Stmt::Let {
                    name: name.clone(),
                    // Whether `mut` was written is checked where a binding is assigned again.
                    mutable: true,
                    ty: None,
                    value: Some(value),
                    span,
                }),
                Pattern::Tuple(inner) => self.take_elements(inner, &value, span, stmts),
                _ => self.err(span, "a `let` of a tuple takes names, `_` and tuples"),
            }
        }
    }

    /// Parse a Mikasa binding statement: `mut name = expr` (mutable) or a bare
    /// `name = expr` (immutable). Mikasa has no `let` keyword, so we only
    /// consume a leading `mut`, never the name blindly.
    fn parse_bind_stmt(&mut self) -> Option<Stmt> {
        let start = self.cur_span();
        let mutable = self.peek_val() == Some("mut");
        if mutable {
            self.bump(); // `mut`
        }
        // `auto name = value` infers the type, as in C++.
        let inferred = self.peek_val() == Some("auto");
        if inferred {
            self.bump();
        }
        let name = self.expect_ident("binding name");
        // Optional `: Type` annotation (`mut doubled: Vec<i32> = ...`).
        let ty = if self.eat(":") {
            let errors = self.errors.len();
            let ty = self.parse_type();
            if self.editor
                && !matches!(self.peek_val(), Some("=") | Some(";") | None)
                && !self.starts_line(self.pos)
            {
                self.errors.truncate(errors);
                self.skip_type_until(&["="]);
            }
            if ty.has_named_lifetime() {
                self.err(
                    start,
                    "named lifetimes are only supported on function parameters",
                );
            }
            Some(ty)
        } else if inferred {
            Some(Type::Unknown)
        } else {
            None
        };
        let value = if self.eat("=") {
            self.parse_expr_bp(0)
        } else {
            None
        };
        let end = value.as_ref().map(|v| v.span).unwrap_or(start);
        Some(Stmt::Let {
            name,
            mutable,
            ty,
            value,
            span: Span::merge(start, end),
        })
    }

    fn at_ident(&self) -> bool {
        matches!(
            self.peek().map(|t| t.kind),
            Some(TokenKind::Identifier) | Some(TokenKind::Param)
        )
    }

    /// True at a statement boundary: a `;`, end of the current block range, or
    /// out of tokens. Used by `return` / `yield` to detect a bare keyword.
    fn at_stmt_end(&self, to: usize) -> bool {
        self.pos >= to || matches!(self.peek_val(), Some(";") | None)
    }

    /// Parse a `{ ... }` block (the next token must be `{`) into a [`Block`].
    fn parse_block_braced(&mut self) -> Block {
        let open = self.cur_span();
        if self.peek_val() != Some("{") {
            return Block {
                stmts: Vec::new(),
                tail: None,
                span: open,
            };
        }
        // Reuse the block-expression machinery, then unwrap to the Block.
        self.bump(); // {
        let expr = self.parse_block_expr_from(open);
        if let ExprKind::Block(b) = expr.kind {
            b
        } else {
            Block {
                stmts: Vec::new(),
                tail: None,
                span: open,
            }
        }
    }

    /// Consume a postfix operator and return the [`Stmt::IncDec`].
    fn try_incdec(&mut self, e: &Expr) -> Option<Stmt> {
        let inc = match self.peek_val()? {
            "++" => true,
            "--" => false,
            _ => return None,
        };
        let start = e.span;
        self.bump();
        let span = Span::merge(start, self.span_at(self.pos.saturating_sub(1)));
        Some(Stmt::IncDec {
            target: e.clone(),
            inc,
            span,
        })
    }

    /// `if cond { .. }` / `if let PAT = cond { .. }` with `else` / `else if`.
    fn parse_if_stmt(&mut self) -> Stmt {
        let start = self.cur_span();
        self.bump(); // if
        let let_pattern = self.parse_opt_let_pattern();
        let saved = self.no_struct;
        self.no_struct = true;
        let cond = self
            .parse_expr_bp(0)
            .unwrap_or_else(|| Expr::new(ExprKind::Raw(String::new()), self.cur_span()));
        self.no_struct = saved;
        let then = self.parse_block_braced();
        let els = if self.eat("else") {
            if self.peek_val() == Some("if") {
                Some(Box::new(self.parse_if_stmt()))
            } else {
                let b = self.parse_block_braced();
                Some(Box::new(Stmt::BlockStmt(b)))
            }
        } else {
            None
        };
        let end = self.span_at(self.pos.saturating_sub(1));
        Stmt::If {
            cond,
            let_pattern,
            then,
            els,
            span: Span::merge(start, end),
        }
    }

    /// `guard cond else { exit }` / `guard let PAT = expr else { exit }`.
    ///
    /// Unlike `if`, the `else` is mandatory and its body must transfer control
    /// out of the enclosing scope (`return` / `break` / `continue` /
    /// `throw`-style). The happy path falls through, so a `guard let` binding
    /// lives in the enclosing scope — that is enforced by the interpreter, not
    /// by nesting the binding in a block here.
    fn parse_guard_stmt(&mut self) -> Stmt {
        let start = self.cur_span();
        self.bump(); // guard
        let let_pattern = self.parse_opt_let_pattern();
        let saved = self.no_struct;
        self.no_struct = true;
        let cond = self
            .parse_expr_bp(0)
            .unwrap_or_else(|| Expr::new(ExprKind::Raw(String::new()), self.cur_span()));
        self.no_struct = saved;
        if !self.eat("else") {
            let sp = self.cur_span();
            self.err(sp, "`guard` requires an `else` block");
        }
        let els = self.parse_block_braced();
        let end = self.span_at(self.pos.saturating_sub(1));
        Stmt::Guard {
            cond,
            let_pattern,
            els,
            span: Span::merge(start, end),
        }
    }

    /// `defer { body }` — registered now, executed when the enclosing scope
    /// exits. The body is a block, so it can hold several statements.
    fn parse_defer_stmt(&mut self) -> Stmt {
        let start = self.cur_span();
        self.bump(); // defer
        let body = self.parse_block_braced();
        let end = self.span_at(self.pos.saturating_sub(1));
        Stmt::Defer {
            body,
            span: Span::merge(start, end),
        }
    }

    fn parse_while_stmt(&mut self) -> Stmt {
        let start = self.cur_span();
        self.bump(); // while
        let let_pattern = self.parse_opt_let_pattern();
        let saved = self.no_struct;
        self.no_struct = true;
        let cond = self
            .parse_expr_bp(0)
            .unwrap_or_else(|| Expr::new(ExprKind::Raw(String::new()), self.cur_span()));
        self.no_struct = saved;
        let body = self.parse_block_braced();
        let end = self.span_at(self.pos.saturating_sub(1));
        Stmt::While {
            cond,
            let_pattern,
            body,
            span: Span::merge(start, end),
        }
    }

    fn parse_loop_stmt(&mut self) -> Stmt {
        let start = self.cur_span();
        self.bump(); // loop
        let body = self.parse_block_braced();
        let end = self.span_at(self.pos.saturating_sub(1));
        Stmt::Loop {
            body,
            span: Span::merge(start, end),
        }
    }

    fn parse_for_stmt(&mut self) -> Stmt {
        let start = self.cur_span();
        let repeat = self.peek_val() == Some("repeat");
        self.bump(); // for or repeat
        let pattern = if repeat {
            Pattern::Wildcard
        } else {
            let pattern = self.parse_pattern();
            self.eat("in");
            pattern
        };
        let saved = self.no_struct;
        self.no_struct = true;
        let iter = self
            .parse_expr_bp(0)
            .unwrap_or_else(|| Expr::new(ExprKind::Raw(String::new()), self.cur_span()));
        self.no_struct = saved;
        // Reuse the existing range AST, including its single evaluation of
        // the upper bound. No implicit counter is visible to user code.
        let iter = if repeat {
            let span = Span::merge(start, iter.span);
            Expr::new(
                ExprKind::Range {
                    start: Box::new(Expr::new(ExprKind::Literal(Literal::Int(0)), start)),
                    end: Box::new(iter),
                    inclusive: false,
                },
                span,
            )
        } else {
            iter
        };
        let body = self.parse_block_braced();
        let end = self.span_at(self.pos.saturating_sub(1));
        Stmt::For {
            pattern,
            iter,
            body,
            span: Span::merge(start, end),
        }
    }

    /// Consume a leading `let PAT =` if present (the `if let` / `while let`
    /// form), returning the pattern. Mikasa writes `let` only here, never for
    /// plain bindings.
    fn parse_opt_let_pattern(&mut self) -> Option<Pattern> {
        if self.peek_val() != Some("let") {
            return None;
        }
        self.bump(); // let
        let pat = self.parse_pattern();
        self.eat("=");
        Some(pat)
    }

    fn expect_ident(&mut self, what: &str) -> String {
        match self.peek().cloned() {
            Some(t)
                if matches!(
                    t.kind,
                    TokenKind::Identifier
                        | TokenKind::Keyword
                        | TokenKind::Type
                        // Dentro de `(...)` o tokenizer marca identificadores
                        // como `Param`/`ParamType`; um campo após `.` num
                        // argumento (`f(a.w)`) chega assim.
                        | TokenKind::Param
                        | TokenKind::ParamType
                ) =>
            {
                self.bump();
                t.value
            }
            _ => {
                let sp = self.cur_span();
                self.err(sp, format!("expected {what}"));
                String::new()
            }
        }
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
}

// ===========================================================================
// Operator tables (binding powers)
// ===========================================================================

fn bp_assign() -> u8 {
    2
}
fn bp_ternary() -> u8 {
    4
}
fn bp_null_coalesce() -> u8 {
    5
}
fn bp_range() -> u8 {
    6
}
fn bp_unary() -> u8 {
    21
}

/// The amount of a shift, when it is one that an `int` can take.
pub fn shift(amount: i64) -> Option<u32> {
    u32::try_from(amount).ok().filter(|by| *by < i64::BITS)
}

fn assign_op(op: &str) -> Option<AssignOp> {
    Some(match op {
        "=" => AssignOp::Plain,
        "+=" => AssignOp::Add,
        "-=" => AssignOp::Sub,
        "*=" => AssignOp::Mul,
        "/=" => AssignOp::Div,
        "%=" => AssignOp::Rem,
        "&=" => AssignOp::BitAnd,
        "|=" => AssignOp::BitOr,
        "^=" => AssignOp::BitXor,
        "<<=" => AssignOp::Shl,
        ">>=" => AssignOp::Shr,
        _ => return None,
    })
}

/// Returns `(op, left_bp, right_bp)`. Higher binds tighter; `left < right`
/// means left-associative. Precedence follows Rust's (which is what the
/// transpiled output is ultimately compiled against).
fn bin_op(op: &str) -> Option<(BinOp, u8, u8)> {
    Some(match op {
        "||" => (BinOp::Or, 8, 9),
        "&&" => (BinOp::And, 10, 11),
        "==" => (BinOp::Eq, 12, 13),
        "!=" => (BinOp::Ne, 12, 13),
        "<" => (BinOp::Lt, 14, 15),
        "<=" => (BinOp::Le, 14, 15),
        ">" => (BinOp::Gt, 14, 15),
        ">=" => (BinOp::Ge, 14, 15),
        // Bitwise: between comparison and arithmetic, matching Rust.
        "|" => (BinOp::BitOr, 15, 16),
        "^" => (BinOp::BitXor, 16, 17),
        "&" => (BinOp::BitAnd, 17, 18),
        "<<" => (BinOp::Shl, 18, 19),
        ">>" => (BinOp::Shr, 18, 19),
        "+" => (BinOp::Add, 19, 20),
        "-" => (BinOp::Sub, 19, 20),
        "*" => (BinOp::Mul, 21, 22),
        "/" => (BinOp::Div, 21, 22),
        "%" => (BinOp::Rem, 21, 22),
        _ => return None,
    })
}

/// True when `next` (the token immediately after a `?`) can begin an
/// expression — used to tell a ternary (`cond ? a : b`) from the postfix try
/// operator (`expr?`). Closers, separators, and infix operators cannot start
/// an expression, so `?` before them is a try.
/// Resolve a collected type string into a [`Type`], honouring the shared
/// Mikasa alias table (so `int`/`uint`/`string`/`void`/... map exactly as the
/// transpiler does) and a few structural forms.
fn type_from_str(s: &str) -> Type {
    let s = s.trim();
    if s.is_empty() || s == "auto" {
        return Type::Unknown;
    }
    if let Some(inner) = s.strip_suffix('?') {
        return Type::Option(Box::new(type_from_str(inner)));
    }
    // Resolve Mikasa aliases via the single source of truth, then classify the
    // resulting Rust spelling.
    let rust = crate::lexicon::convert_type(s);
    match rust.as_str() {
        "i64" | "i8" | "i16" | "i32" | "i128" | "u8" | "u16" | "u32" | "u64" | "u128" | "usize"
        | "isize" => Type::Int,
        "f32" => Type::Float32,
        "f64" => Type::Float,
        "bool" => Type::Bool,
        "String" | "str" => Type::Str,
        "()" => Type::Unit,
        other => {
            // Vec<T> / Option<T> structural recognition; otherwise Named.
            if let Some(rest) = other.strip_prefix("Vec<").and_then(|r| r.strip_suffix('>')) {
                Type::Vec(Box::new(type_from_str(rest)))
            } else if let Some(rest) = other
                .strip_prefix("Option<")
                .and_then(|r| r.strip_suffix('>'))
            {
                Type::Option(Box::new(type_from_str(rest)))
            } else {
                Type::Named(other.to_string(), Vec::new())
            }
        }
    }
}

// The Pratt prefix parser may look behind a bang for legacy macro calls.
// A keyword that introduces an expression has already been consumed: in
// `if !(cond)` the bang belongs to the condition, never to a macro named if.
/// Name of the struct literal that carries identifiers found in unreadable tokens.
pub(crate) const MENTIONS: &str = "#mentions";

fn pattern_names(pattern: &Pattern, out: &mut Vec<String>) {
    match pattern {
        Pattern::Ident(name) => out.push(name.clone()),
        Pattern::Bind(name, inner) => {
            out.push(name.clone());
            pattern_names(inner, out);
        }
        Pattern::Fields { fields, .. } => {
            for (_, inner) in fields {
                pattern_names(inner, out);
            }
        }
        Pattern::Or(all) | Pattern::Tuple(all) | Pattern::TupleStruct { elems: all, .. } => {
            for inner in all {
                pattern_names(inner, out);
            }
        }
        Pattern::Literal(_) | Pattern::Wildcard | Pattern::Range { .. } => {}
    }
}

fn is_word_token(t: &Token) -> bool {
    !matches!(
        t.kind,
        TokenKind::String | TokenKind::InterpolatedString | TokenKind::Number
    ) && t
        .value
        .chars()
        .next()
        .is_some_and(|c| c == '_' || c.is_alphabetic())
}

fn may_precede_macro_bang(t: &Token) -> bool {
    matches!(
        t.kind,
        TokenKind::Identifier | TokenKind::Keyword | TokenKind::Type
    ) && !matches!(
        t.value.as_str(),
        "if" | "while" | "guard" | "return" | "yield"
    )
}

thread_local! {
    static LINE_STATEMENTS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn line_statements() -> bool {
    LINE_STATEMENTS.with(|l| l.get())
}

/// Parses with line breaks ending calls and `?` expressions.
pub(crate) fn with_line_statements<T>(parse: impl FnOnce() -> T) -> T {
    let before = LINE_STATEMENTS.with(|l| l.replace(true));
    let out = parse();
    LINE_STATEMENTS.with(|l| l.set(before));
    out
}

fn span_of(t: &Token) -> Span {
    let (s, e) = t
        .location_data
        .as_ref()
        .map(|l| (l.range.0 as u32, l.range.1 as u32))
        .unwrap_or((0, t.length as u32));
    Span::new(s, e)
}

/// Decide int vs float from the literal text (Mikasa's tokenizer keeps the
/// numeric value as the token's string).
fn number_literal(s: &str) -> Option<Literal> {
    let plain = s.replace('_', "");
    let s = plain.as_str();
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(digits) = s.strip_prefix(prefix) {
            // from_str_radix would also take a sign; the tokenizer never gives one.
            return i64::from_str_radix(digits, radix).ok().map(Literal::Int);
        }
    }
    let is_float = s.contains('.') || s.contains('e') || s.contains('E');
    if is_float {
        s.parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .map(Literal::Float)
    } else {
        s.parse::<i64>().ok().map(Literal::Int)
    }
}

/// Build a [`StrTemplate`] from a string token. Interpolated strings carry a
/// `Data::Interpolation { placeholder, args }` (the tokenizer already split
/// out `$ident` / `${expr}`); we parse each arg with this same subset parser.
/// The shared lexer escapes literal braces for Rust's format strings. Consume
/// each escaped pair before looking for substitution slots; blindly splitting
/// on `{}` would consume the middle of an escaped literal `{{}}`. Plain
/// strings become a single literal part.
fn str_template(t: &Token, check_effects: bool) -> StrTemplate {
    if let Data::Interpolation { placeholder, args } = &t.data {
        let mut parts = Vec::new();
        let mut chars = placeholder.chars().peekable();
        let mut args = args.iter();
        let mut literal = String::new();
        while let Some(ch) = chars.next() {
            match (ch, chars.peek()) {
                ('{', Some('{')) | ('}', Some('}')) => {
                    chars.next();
                    literal.push(ch);
                }
                ('{', Some('}')) => {
                    chars.next();
                    if !literal.is_empty() {
                        parts.push(StrPart::Lit(unescape(&literal)));
                        literal.clear();
                    }
                    let Some(arg) = args.next() else { continue };
                    if check_effects {
                        let raw = Tokenizer::new(arg.to_owned()).into_tokens();
                        let mut nested = Parser::from_tokens(&raw);
                        nested.check_effects = true;
                        let expr = nested.parse_expr_bp(0);
                        if let Some(e) = expr
                            .filter(|_| nested.pos == nested.toks.len() && nested.errors.is_empty())
                        {
                            parts.push(StrPart::Expr(Box::new(e)));
                        } else {
                            parts.push(StrPart::Expr(Box::new(Expr::new(
                                ExprKind::Raw("unverified interpolation expression".into()),
                                span_of(t),
                            ))));
                        }
                    } else if let (Some(e), _) = parse_expr(arg) {
                        parts.push(StrPart::Expr(Box::new(e)));
                    }
                }
                _ => literal.push(ch),
            }
        }
        if !literal.is_empty() {
            parts.push(StrPart::Lit(unescape(&literal)));
        }
        return StrTemplate { parts };
    }
    StrTemplate {
        parts: vec![StrPart::Lit(unescape(unquote(&t.value)))],
    }
}

fn unquote(s: &str) -> &str {
    s.strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(s)
}

/// Process C-style backslash escapes in a string-literal body (after the
/// surrounding quotes were stripped by [`unquote`]). Produces the real
/// control characters so `Text("a\nb")` renders two lines on every OS
/// (`\n` → U+000A, identical bytes on Windows/macOS/Linux — the line
/// break is honoured by the text renderer, not by a platform newline).
///
/// Recognised: `\n \r \t \0 \\ \" \'`, plus `\xHH` (1–2 hex
/// digits) and `\u{...}` (Unicode scalar). An unknown escape keeps the
/// backslash verbatim so it round-trips instead of being silently eaten.
fn unescape(s: &str) -> String {
    if !s.contains('\\') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('0') => out.push('\0'),
            Some('\\') => out.push('\\'),
            Some('"') => out.push('"'),
            Some('\'') => out.push('\''),
            Some('x') => {
                // \xHH — up to 2 hex digits.
                let mut hex = String::new();
                while hex.len() < 2 {
                    match chars.peek() {
                        Some(h) if h.is_ascii_hexdigit() => {
                            hex.push(*h);
                            chars.next();
                        }
                        _ => break,
                    }
                }
                match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    Some(ch) => out.push(ch),
                    None => {
                        out.push('\\');
                        out.push('x');
                        out.push_str(&hex);
                    }
                }
            }
            Some('u') => {
                // \u{XXXX} — Unicode scalar in braces.
                if chars.peek() == Some(&'{') {
                    chars.next();
                    let mut hex = String::new();
                    while let Some(h) = chars.peek() {
                        if *h == '}' {
                            chars.next();
                            break;
                        }
                        if h.is_ascii_hexdigit() && hex.len() < 6 {
                            hex.push(*h);
                            chars.next();
                        } else {
                            break;
                        }
                    }
                    match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                        Some(ch) => out.push(ch),
                        None => {
                            out.push_str("\\u{");
                            out.push_str(&hex);
                            out.push('}');
                        }
                    }
                } else {
                    out.push('\\');
                    out.push('u');
                }
            }
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// Whether `expr` is a link of an optional chain.
fn short_circuits(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Member { optional, .. } => *optional,
        ExprKind::Call { callee, .. } => {
            matches!(&callee.kind, ExprKind::Member { optional: true, .. })
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expr(s: &str) -> Expr {
        let (e, errs) = parse_expr(s);
        assert!(errs.is_empty(), "errors for {s:?}: {errs:?}");
        e.unwrap_or_else(|| panic!("no expr for {s:?}"))
    }

    #[test]
    fn a_tuple_on_the_next_line_is_not_a_call() {
        let (block, errors) = parse_stmts("r = f(1)\n(r, 2)\n");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(block.stmts.len(), 1);
        let tail = block.tail.expect("tail");
        assert!(matches!(tail.kind, ExprKind::Tuple(_)));
        let call = expr("g(\nf\n(1))");
        assert!(matches!(call.kind, ExprKind::Call { .. }));
    }

    #[test]
    fn negated_guards_and_returns_are_not_macro_names() {
        let (block, errors) = parse_stmts("if !(x) { return !(y) }; println!(1);");
        assert!(errors.is_empty());
        let Stmt::If { cond, then, .. } = &block.stmts[0] else {
            panic!("expected guard")
        };
        assert!(matches!(cond.kind, ExprKind::Unary { op: UnOp::Not, .. }));
        let Stmt::Return {
            value: Some(value), ..
        } = &then.stmts[0]
        else {
            panic!("expected return")
        };
        assert!(matches!(value.kind, ExprKind::Unary { op: UnOp::Not, .. }));
        let Stmt::Expr(call) = &block.stmts[1] else {
            panic!("expected macro call")
        };
        assert!(
            matches!(&call.kind, ExprKind::Call { callee, .. } if matches!(&callee.kind, ExprKind::Ident(s) if s == "println"))
        );
    }

    #[test]
    fn literals_and_idents() {
        assert!(matches!(
            expr("42").kind,
            ExprKind::Literal(Literal::Int(42))
        ));
        assert!(matches!(
            expr("3.5").kind,
            ExprKind::Literal(Literal::Float(_))
        ));
        assert!(matches!(
            expr("true").kind,
            ExprKind::Literal(Literal::Bool(true))
        ));
        assert!(matches!(expr("count").kind, ExprKind::Ident(ref n) if n == "count"));
    }

    #[test]
    fn precedence() {
        // 1 + 2 * 3  ==  1 + (2 * 3)
        let e = expr("1 + 2 * 3");
        let ExprKind::Binary {
            op: BinOp::Add,
            rhs,
            ..
        } = e.kind
        else {
            panic!("expected top-level +, got {:?}", e.kind);
        };
        assert!(matches!(rhs.kind, ExprKind::Binary { op: BinOp::Mul, .. }));
    }

    #[test]
    fn comparison_and_logic() {
        let e = expr("count > 10 && ok");
        assert!(matches!(e.kind, ExprKind::Binary { op: BinOp::And, .. }));
    }

    #[test]
    fn call_member_index() {
        let e = expr("user.posts[0].title");
        assert!(matches!(e.kind, ExprKind::Member { ref field, .. } if field == "title"));
    }

    #[test]
    fn ternary() {
        let e = expr("done ? 1 : 0");
        assert!(matches!(e.kind, ExprKind::Ternary { .. }));
    }

    #[test]
    fn assignment_compound() {
        let e = expr("count += step");
        assert!(matches!(
            e.kind,
            ExprKind::Assign {
                op: AssignOp::Add,
                ..
            }
        ));
    }

    #[test]
    fn closure() {
        // Closures appear nested (call args, handler blocks), never at the
        // absolute start of input — Mikasa's tokenizer mangles a leading `|`.
        let e = expr("(|x, y| x + y)");
        let ExprKind::Closure { params, .. } = e.kind else {
            panic!("expected closure, got {:?}", e.kind)
        };
        assert_eq!(params, vec!["x".to_string(), "y".to_string()]);
    }

    #[test]
    fn struct_literal() {
        let e = expr("Todo { id: 1, title: t }");
        let ExprKind::StructLit { name, fields, .. } = e.kind else {
            panic!("expected struct lit")
        };
        assert_eq!(name, "Todo");
        assert_eq!(fields.len(), 2);
    }

    #[test]
    fn match_expr() {
        let e = expr("match x { some(v) => v, none => 0 }");
        let ExprKind::Match { arms, .. } = e.kind else {
            panic!("expected match")
        };
        assert_eq!(arms.len(), 2);
    }

    #[test]
    fn block_with_statements() {
        // Mikasa bindings: `mut a = 1` / bare `b = 2` (NO `let`), then a tail.
        let (b, errs) = parse_stmts("mut a = 1\nb = 2\na + b");
        assert!(errs.is_empty(), "errs: {errs:?}");
        assert_eq!(b.stmts.len(), 2);
        let Stmt::Let { name, mutable, .. } = &b.stmts[0] else {
            panic!("expected binding, got {:?}", b.stmts[0]);
        };
        assert_eq!(name, "a");
        assert!(mutable);
        let Stmt::Let { name, mutable, .. } = &b.stmts[1] else {
            panic!("expected binding, got {:?}", b.stmts[1]);
        };
        assert_eq!(name, "b");
        assert!(!mutable, "bare binding is immutable");
        assert!(b.tail.is_some());
    }

    // ---- forms added to match the real grammar (drift guard) ----

    #[test]
    fn bitwise_operators() {
        assert!(matches!(
            expr("a & b").kind,
            ExprKind::Binary {
                op: BinOp::BitAnd,
                ..
            }
        ));
        assert!(matches!(
            expr("a | b").kind,
            ExprKind::Binary {
                op: BinOp::BitOr,
                ..
            }
        ));
        assert!(matches!(
            expr("a ^ b").kind,
            ExprKind::Binary {
                op: BinOp::BitXor,
                ..
            }
        ));
    }

    #[test]
    fn all_compound_assigns() {
        for (src, want) in [
            ("x %= 2", AssignOp::Rem),
            ("x &= 2", AssignOp::BitAnd),
            ("x |= 2", AssignOp::BitOr),
            ("x ^= 2", AssignOp::BitXor),
            ("x <<= 2", AssignOp::Shl),
            ("x >>= 2", AssignOp::Shr),
        ] {
            let e = expr(src);
            let ExprKind::Assign { op, .. } = e.kind else {
                panic!("expected assign for {src:?}, got {:?}", e.kind);
            };
            assert_eq!(op, want, "for {src:?}");
        }
    }

    #[test]
    fn interpolation_keeps_escaped_braces_and_adjacent_slots() {
        let ExprKind::Literal(Literal::Str(template)) =
            expr(r#""\u{1f600} {{}}{ ${x} }{} ${y}${z}""#).kind
        else {
            panic!("interpolated literal should be a template");
        };
        let described = template
            .parts
            .iter()
            .map(|part| match part {
                StrPart::Lit(s) => s.clone(),
                StrPart::Expr(e) => match &e.kind {
                    ExprKind::Ident(n) => format!("<{n}>"),
                    other => panic!("unexpected interpolation expression: {other:?}"),
                },
            })
            .collect::<Vec<_>>();
        assert_eq!(described, ["😀 {{}}{ ", "<x>", " }{} ", "<y>", "<z>"]);
    }

    #[test]
    fn cast_uses_mikasa_aliases() {
        // `as int` must resolve through the shared lexicon to Type::Int, just
        // like the transpiler maps `int` -> `i64`.
        let e = expr("x as int");
        let ExprKind::Cast { ty, .. } = e.kind else {
            panic!("expected cast, got {:?}", e.kind);
        };
        assert_eq!(ty, Type::Int);
    }

    #[test]
    fn binary32_type_and_decimal_exponents_preserve_precision() {
        assert_eq!(type_from_source("f32"), Type::Float32);
        assert_eq!(type_from_source("float32"), Type::Float32);
        assert_eq!(type_from_source("f64"), Type::Float);
        assert!(matches!(expr("1.25E+3").kind, ExprKind::Literal(Literal::Float(n)) if n==1250.0));
        assert!(
            matches!(expr("5e-324").kind, ExprKind::Literal(Literal::Float(n)) if n.to_bits()==1)
        );
        assert!(matches!(
            expr("x as f32").kind,
            ExprKind::Cast {
                ty: Type::Float32,
                ..
            }
        ));
        for (source, value) in [
            ("0xFF18_2436", 0xFF18_2436_i64),
            ("0o17", 15),
            ("0b101", 5),
            ("1_000", 1000),
            ("0x1E", 30),
        ] {
            assert!(
                matches!(expr(source).kind, ExprKind::Literal(Literal::Int(n)) if n == value),
                "{source}"
            );
        }
        assert!(matches!(expr("0xF..0x1F").kind, ExprKind::Range { .. }));
        assert!(!parse_expr("0xFFFFFFFFFFFFFFFF").1.is_empty());
        // Member and range syntax must retain the old distinct tokens.
        assert!(matches!(expr("1..2").kind, ExprKind::Range { .. }));
        assert!(matches!(expr("2.0.sqrt()").kind, ExprKind::Call { .. }));
    }

    #[test]
    fn path_and_turbofish() {
        assert!(matches!(expr("std::io").kind, ExprKind::Path { .. }));
        // `s.parse::<i32>()` — turbofish call.
        let e = expr("s.parse::<i32>()");
        assert!(
            matches!(
                e.kind,
                ExprKind::Call {
                    turbofish: Some(_),
                    ..
                }
            ),
            "expected turbofish call, got {:?}",
            e.kind
        );
    }

    #[test]
    fn postfix_try_vs_ternary() {
        // `expr?` with nothing after the `?` is the try operator.
        let (e, _) = parse_expr("foo()?");
        assert!(matches!(e.unwrap().kind, ExprKind::Try { .. }));
        // `cond ? a : b` is still a ternary.
        assert!(matches!(expr("c ? 1 : 0").kind, ExprKind::Ternary { .. }));
    }

    #[test]
    fn integer_limits_never_silently_become_zero() {
        assert_eq!(
            expr("-9223372036854775808").kind,
            ExprKind::Literal(Literal::Int(i64::MIN))
        );
        assert_eq!(
            expr("9223372036854775807").kind,
            ExprKind::Literal(Literal::Int(i64::MAX))
        );
        for invalid in [
            "9223372036854775808",
            "-9223372036854775809",
            "18446744073709551616",
        ] {
            let (_, errors) = parse_expr(invalid);
            assert!(
                errors.iter().any(|e| e.message.contains("out-of-range")),
                "{invalid}"
            );
        }
    }

    #[test]
    fn prefix_ref_and_deref() {
        assert!(matches!(
            expr("&x").kind,
            ExprKind::Unary { op: UnOp::Ref, .. }
        ));
        assert!(matches!(
            expr("&mut x").kind,
            ExprKind::Unary {
                op: UnOp::RefMut,
                ..
            }
        ));
        assert!(matches!(
            expr("*p").kind,
            ExprKind::Unary {
                op: UnOp::Deref,
                ..
            }
        ));
    }
}
