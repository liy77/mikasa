use mikasa_syntax::tokenizer::{
    interpolation,
    kind::TokenKind,
    tokenizer::Tokenizer,
    tokens::{Data, Token},
};
use mikasa_syntax::{old_names, portable_data, portable_std};
use std::collections::HashSet;
use std::vec;
mod shared_services;

/// The Mikasa source for the embedded `cstd` standard library, baked into
/// the compiler at build time. Updates to `std/cstd.crs` ship with the
/// next `cargo build`.
const CSTD_SOURCE: &str = include_str!("../../../../std/cstd.mika");
const CSTD_NATIVE: &str = include_str!("../../../../std/path_lookup.rs");

// Native-Rust helpers for things Mikasa cannot yet express cleanly
// (a raw `&[T]` parameter). `cfg!(...)` lowers as a macro invocation.

// Additional native std modules, bundled on demand when imported
// (`import { ... } from @net_legacy` / `from http`). Each has a Mikasa-written
// `.crs` surface plus a native `.rs` of helpers.
const NET_SOURCE: &str = include_str!("../../../../std/net.mika");
const HTTP_SOURCE: &str = include_str!("../../../../std/http.mika");
const URL_SOURCE: &str = concat!(
    include_str!("../../../../std/url.mika"),
    "\n",
    include_str!("../../../../std/url_checked.mika")
);
const JSON_SOURCE: &str = include_str!("../../../../std/json.mika");
const CHECKED_JSON: &str = include_str!("../../../../std/json_checked.rs");
const CSV_TEXT: &str = include_str!("../../../../std/csv_text.rs");
const PQC_NATIVE: &str = include_str!("../../../../std/pqc.rs");
const KV_NATIVE: &str = include_str!("../../../../std/kv_store.rs");
const ATOMIC_NATIVE: &str = concat!(
    include_str!("../../../../std/atomic.rs"),
    "\nmod atomic_bank {\n",
    include_str!("../../../../std/atomic_bank.rs"),
    "\n}\n"
);
static SYNC_SOURCE: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    include_str!("../../../astra-vm/src/native_sync.mika")
        .split_once("// Typed Arc slots")
        .unwrap()
        .0
        .replace("mutex_guard(", "take_mutex_guard(")
        .replace("rwlock_read_guard(", "take_rwlock_read_guard(")
        .replace("rwlock_write_guard(", "take_rwlock_write_guard(")
});
const SYNC_NATIVE: &str = include_str!("../../../../std/sync.rs");
static TIME_SOURCE: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    let typed = include_str!("../../../../std/time_native.mika");
    let (records, rest) = typed
        .split_once("// Civil-from-days")
        .expect("typed time definitions");
    let (_, methods) = rest
        .split_once("// Associated constructors")
        .expect("time methods");
    format!(
        "{}\n{records}\n// Associated constructors{methods}",
        include_str!("../../../../std/time.mika")
    )
});
const TIME_HOST: &str = r#"
fn __astra_time_nonnegative(value:i64)->i64 {assert!(value>=0,"negative time interval");value}
pub fn mono_nanos()->i64 {
    static START:std::sync::OnceLock<std::time::Instant>=std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_nanos() as i64
}
pub fn sleep_nanos(n:i64) {std::thread::sleep(std::time::Duration::from_nanos(__astra_time_nonnegative(n) as u64));}
"#;
const FS_SOURCE: &str = include_str!("../../../../std/fs.mika");
const FS_PORTABLE: &str = concat!(
    include_str!("../../../../std/fs_portable.rs"),
    "\n",
    include_str!("../../../../std/fs_class.rs")
);
const WS_SOURCE: &str = include_str!("../../../../std/ws.mika");
const REFLECT_SOURCE: &str = include_str!("../../../../std/reflect.mika");
const TEXT_DATA_NATIVE: &str = include_str!("../../../../std/text_data.rs");
const ZLIB_BYTES_NATIVE: &str = include_str!("../../../../std/zlib_bytes.rs");
mod async_sugar;
mod autoborrow;
mod contracts;
mod invariants;
mod mika_sugar;
mod phantom;
pub mod result;
pub mod scope;
pub mod scope_manager;
mod slice_elision;
mod sugar;
mod ternary;
mod type_args;
pub mod utils;

use mikasa_syntax::utils::Consumed;
use mikasa_syntax::{ConsumeVar, ConsumedTrait};
use result::Result;
use utils::{convert_type, MIKASA_TYPES};

const MIKASA_OPERATORS: [(&str, &str); 2] = [("++", "+= 1"), ("--", "-= 1")];

/// True when a `guard`'s `else` body transfers control out of the enclosing
/// scope. Accepts `return`, `break`, `continue`, and the diverging calls
/// `panic!` / `exit` / `process::exit` / `unreachable!`.
fn guard_else_exits(body: &str) -> bool {
    let mut depth = 0i32;
    let mut prev_word = false;
    let mut word = String::new();
    for ch in body.chars() {
        match ch {
            '{' | '(' | '[' => depth += 1,
            '}' | ')' | ']' => depth -= 1,
            _ => {}
        }
        if ch.is_ascii_alphanumeric() || ch == '_' {
            word.push(ch);
            prev_word = true;
            continue;
        }
        if prev_word {
            if depth == 1 && is_guard_exit_word(&word) {
                return true;
            }
            word.clear();
            prev_word = false;
        }
    }
    false
}

fn is_guard_exit_word(word: &str) -> bool {
    matches!(
        word,
        "return" | "break" | "continue" | "panic" | "exit" | "unreachable" | "todo"
    )
}

/// Split `PAT = expr` on the `=` that sits at paren/bracket depth 0.
/// `Some(x)` / `(a, b)` patterns keep their inner `=` out of the way.
fn split_guard_binding(head: &str) -> (String, String) {
    let mut depth = 0i32;
    let bytes = head.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'(' | b'[' | b'{' | b'<' => depth += 1,
            b')' | b']' | b'}' | b'>' => depth -= 1,
            b'=' if depth == 0
                && bytes.get(i + 1) != Some(&b'=')
                && bytes.get(i.wrapping_sub(1)) != Some(&b'=') =>
            {
                let pat = head[..i].trim().to_string();
                let expr = head[i + 1..].trim().to_string();
                return (pat, expr);
            }
            _ => {}
        }
        i += 1;
    }
    (head.trim().to_string(), String::new())
}

const RUST_MACROS: [(&str, &str); 2] = [("println", "println!"), ("print", "print!")];

#[derive(Debug)]
pub enum AppendMode {
    Append,
    AppendToMainFunction,
    ForceAppend,
    FFAppend,
    AppendWithSpace,
    AppendToMainFunctionWithSpace,
    ForceAppendWithSpace,
    FFAppendWithSpace,
}

pub struct Parser {
    contracts: contracts::Plans,
    tokens: Vec<Token>,
    current: usize,
    result: Result,
    eof: bool,
    function_start: bool,
    seen_import: bool,
    current_import_vars: Vec<String>,
    is_import_list: bool,
    is_inside_class: bool,
    current_class: Option<String>,
    is_inside_struct: bool,
    /// One entry per currently-open `{` in the main token stream. `Some(d)`
    /// when that `{` opens a **struct/enum literal** (`Point { x: 1, y: 2 }`),
    /// where `d` is the `chain_delim_depth` just inside it; `None` for a code
    /// block. A string literal whose enclosing struct-literal entry is `Some(d)`
    /// AND whose current depth is exactly `d` (i.e. it's a direct field value,
    /// not buried in a nested call/array) is emitted as `"..".into()` so it
    /// coerces to a `String` field (Bug B). Mirrors the tokenizer's
    /// `brace_is_struct`.
    struct_lit_stack: Vec<Option<usize>>,
    is_inside_impl: bool,
    current_struct: Option<String>,
    current_impl_target: Option<String>,
    uses_data_types: bool,
    /// Brace nesting *inside the current function body*, counted from the
    /// `{` that opened it. Used so `parse_function_body` only treats the
    /// matching outer `}` as the end of the function — inner blocks
    /// (`match`, `if`, nested scopes) no longer trip an early exit.
    function_brace_depth: usize,
    /// Paren / bracket depth used to scope optional chaining (`?.`). The
    /// parser opens a chain at the depth where `?.` appears and closes it
    /// (emits the matching `)`) when the depth drops back below that or a
    /// chain-breaking token is hit at the same depth.
    chain_delim_depth: usize,
    /// One entry per currently-open optional chain, holding the
    /// `chain_delim_depth` at which it was opened. Pushed on `?.`, popped
    /// when the chain closes.
    optional_chain_depths: Vec<usize>,
    /// Counter feeding the synthetic closure variable name (`__copt0`,
    /// `__copt1`, ...) so nested chains don't collide.
    optional_chain_counter: usize,
    /// Set when the token stream contains a `defer`. Triggers emission of the
    /// `__MikasaDefer` guard type, whose `Drop` runs the deferred body.
    uses_defer: bool,
    /// Set when we see `unsafe func ...`: the `unsafe` is consumed
    /// silently and `parse_function` emits `unsafe fn` instead of `fn`.
    pending_unsafe_fn: bool,
    /// Set when we see `pub <item> ...` (or `public <item> ...`, normalized to
    /// `pub`) for a `func` or `struct`: the `pub` is consumed silently and the
    /// item's emitter prepends `pub `, so the visibility lands on the item
    /// instead of leaking onto the next statement (`pub let x = ...`).
    pending_pub: bool,
    /// Locals declared in the current function (`mut x = …` / first `x = …` /
    /// params). A later `x = …` is an assignment, not a shadowed `let x = …`.
    fn_locals: HashSet<String>,
    drop_targets: HashSet<String>,
    pending_async_fn: bool,
    /// `codable struct` / `codable class` — emit serde derives.
    pending_codable: bool,
    /// `\Type.field` was lowered — emit `__MikaKeyPath` helper at EOF.
    uses_keypath: bool,
    /// The function header currently being emitted is `async fn` — used when
    /// the name turns out to be `main` so the entry point `.await`s it.
    next_fn_async: bool,
    /// True from the moment a Mikasa `func` keyword is consumed until its name
    /// identifier is emitted. Used to detect a user-defined `main` and rename
    /// it to `__mikasa_main` (see `parse_any`), so it doesn't collide with the
    /// auto-generated entry point.
    expect_function_name: bool,
    /// Type parameters captured from `func<T, U> name(...)` — emitted *after*
    /// the function name so Rust sees `fn name<T, U>(...)`.
    pending_fn_generics: String,
    /// Absolute path of the `.crs` being compiled — used to resolve
    /// `from "./foo.crs"` / `from "../bar.crs"` into `crate::…` / `super::…`.
    source_path: Option<std::path::PathBuf>,
    /// Project root (input dir / crate root). Relative imports become
    /// `crate::<path::from::root>` when this is set.
    project_root: Option<std::path::PathBuf>,
    /// True for top-level file compilation; false for inner method-body sub-parsers
    /// so module-level preludes (e.g. `__MikasaVecExt`) are never emitted inside methods.
    emit_prelude: bool,
    /// Unused generic params that should be marked with `phantom T` — printed by mikasa on run/build.
    phantom_hints: Vec<String>,
    /// `phantom T` sugar was lowered — emit `use std::marker::PhantomData`.
    uses_phantom: bool,
    /// Interpolation used — emit `__mika_show` (Display, else Debug).
    uses_mika_show: bool,
}

/// Drop the `;` from a statement-terminating newline when the next
/// significant token is a `.` — i.e. a method-chain continuation written
/// across lines:
///
/// ```text
/// result = vec![1, 2, 3]
///     .iter()
///     .sum()
/// ```
///
/// The tokenizer already suppresses the separator when a line *ends* with a
/// continuation token (`.`, `&&`, `::`, …); this handles the common form
/// where the line ends with `)`/`]` and the *next* line opens with `.`.
fn join_chain_continuations(tokens: Vec<Token>) -> Vec<Token> {
    let next_significant_is_dot = |from: usize| -> bool {
        let mut j = from;
        while j < tokens.len() {
            match tokens[j].kind {
                TokenKind::Newline | TokenKind::Comment | TokenKind::DocComment => j += 1,
                TokenKind::Dot => return true,
                _ => return false,
            }
        }
        false
    };
    let mut out = tokens.clone();
    for (i, tok) in out.iter_mut().enumerate() {
        if tok.kind == TokenKind::Newline
            && tok.value.contains(';')
            && next_significant_is_dot(i + 1)
        {
            // Keep the newline (formatting) but strip the separator so the
            // expression continues onto the chained call.
            tok.value = tok.value.replace(';', "");
        }
    }
    out
}

/// Strip tokenizer-synthesized `;` from the final expression of value-producing
/// blocks (`if { ... } else { ... }`, closures `|...| { ... }`, `match` arms)
/// right before `}`, so Rust evaluates the block as its tail expression.
fn strip_expr_block_tail_semicolons(mut tokens: Vec<Token>) -> Vec<Token> {
    let mut block_is_expr: Vec<bool> = Vec::new();
    let mut last_closed_if_was_expr = false;

    let prev_sig = |toks: &[Token], mut idx: usize| -> Option<usize> {
        while idx > 0 {
            idx -= 1;
            if !matches!(
                toks[idx].kind,
                TokenKind::Whitespace
                    | TokenKind::Newline
                    | TokenKind::Comment
                    | TokenKind::DocComment
            ) {
                return Some(idx);
            }
        }
        None
    };

    let next_sig = |toks: &[Token], mut idx: usize| -> Option<usize> {
        while idx < toks.len() {
            if !matches!(
                toks[idx].kind,
                TokenKind::Whitespace
                    | TokenKind::Newline
                    | TokenKind::Comment
                    | TokenKind::DocComment
            ) {
                return Some(idx);
            }
            idx += 1;
        }
        None
    };

    let is_expr_opener_tok = |t: &Token| -> bool {
        matches!(
            t.value.as_str(),
            "=" | "return" | "(" | "[" | "," | ":" | "=>"
        )
    };

    let mut i = 0;
    while i < tokens.len() {
        let kind = tokens[i].kind;
        let val = tokens[i].value.clone();

        if kind == TokenKind::BraceStart {
            let mut is_expr = false;
            if let Some(p) = prev_sig(&tokens, i) {
                let pv = tokens[p].value.as_str();
                if is_expr_opener_tok(&tokens[p]) {
                    is_expr = true;
                } else if pv == "|" {
                    // Closure `|args| { ... }`
                    is_expr = true;
                } else if pv == "else" {
                    is_expr = last_closed_if_was_expr;
                } else {
                    // Scan backwards to see if this `{` closes an `if ... {`, `match ... {`, or closure `|...| {`
                    let mut pdepth = 0i32;
                    let mut bdepth = 0i32;
                    let mut j = i;
                    let mut found_kw: Option<usize> = None;
                    while j > 0 {
                        j -= 1;
                        match tokens[j].value.as_str() {
                            ")" => pdepth += 1,
                            "(" => {
                                if pdepth == 0 {
                                    break;
                                }
                                pdepth -= 1;
                            }
                            "]" => bdepth += 1,
                            "[" => {
                                if bdepth == 0 {
                                    break;
                                }
                                bdepth -= 1;
                            }
                            "}" | "{" | ";" if pdepth == 0 && bdepth == 0 => break,
                            "if" | "match" | "guard" if pdepth == 0 && bdepth == 0 => {
                                found_kw = Some(j);
                                break;
                            }
                            // A `defer` body is a statement block, never a
                            // value, so its trailing `;` must survive. Stop the
                            // scan here without recording a keyword, so the
                            // block is classified as a statement.
                            "defer" if pdepth == 0 && bdepth == 0 => break,
                            _ => {}
                        }
                    }
                    if let Some(kw_idx) = found_kw {
                        if let Some(before_kw) = prev_sig(&tokens, kw_idx) {
                            let bkw = tokens[before_kw].value.as_str();
                            if is_expr_opener_tok(&tokens[before_kw]) {
                                is_expr = true;
                            } else if bkw == "else" {
                                is_expr = last_closed_if_was_expr;
                            } else if bkw == "{" && block_is_expr.last() == Some(&true) {
                                // Last branch of an enclosing expr block (e.g. `else { if ... { ... } else { ... } }`)
                                is_expr = true;
                            }
                        }
                    } else if pv == ">" {
                        // Possible `|a| -> T { ... }` closure return type
                        let mut k = p;
                        while k > 0 {
                            k -= 1;
                            if tokens[k].value == "|" {
                                is_expr = true;
                                break;
                            }
                            if matches!(tokens[k].value.as_str(), "{" | "}" | ";") {
                                break;
                            }
                        }
                    }
                }
            }
            block_is_expr.push(is_expr);
            last_closed_if_was_expr = false;
        } else if kind == TokenKind::BraceEnd {
            let popped = block_is_expr.pop().unwrap_or(false);
            last_closed_if_was_expr = popped;
        } else if kind == TokenKind::Newline && tokens[i].value.contains(';') {
            if block_is_expr.last() == Some(&true) {
                if let Some(ns) = next_sig(&tokens, i + 1) {
                    if tokens[ns].kind == TokenKind::BraceEnd {
                        // Find start of this statement inside the current block.
                        let mut s_start = i;
                        let mut pd = 0i32;
                        let mut bd = 0i32;
                        let mut brd = 0i32;
                        while s_start > 0 {
                            let prev_i = s_start - 1;
                            let tv = tokens[prev_i].value.as_str();
                            let tk = tokens[prev_i].kind;
                            if tk == TokenKind::Newline && pd == 0 && bd == 0 && brd == 0 {
                                break;
                            }
                            match tv {
                                ")" => pd += 1,
                                "(" => {
                                    if pd == 0 {
                                        break;
                                    }
                                    pd -= 1;
                                }
                                "]" => bd += 1,
                                "[" => {
                                    if bd == 0 {
                                        break;
                                    }
                                    bd -= 1;
                                }
                                "}" => brd += 1,
                                "{" => {
                                    if brd == 0 {
                                        break;
                                    }
                                    brd -= 1;
                                }
                                ";" | "=>" if pd == 0 && bd == 0 && brd == 0 => break,
                                _ => {}
                            }
                            s_start = prev_i;
                        }
                        if let Some(first_tok) = next_sig(&tokens, s_start) {
                            let fv = tokens[first_tok].value.as_str();
                            let is_stmt_kw = matches!(
                                fv,
                                "let"
                                    | "mut"
                                    | "const"
                                    | "static"
                                    | "type"
                                    | "use"
                                    | "import"
                                    | "for"
                                    | "while"
                                    | "loop"
                                    | "defer"
                                    | "guard"
                                    | "return"
                                    | "break"
                                    | "continue"
                                    | "_"
                            );
                            // Also skip bare assignment `x = expr` at top of statement
                            let is_bare_assign = tokens[first_tok].kind == TokenKind::Identifier
                                && tokens
                                    .get(first_tok + 1)
                                    .map(|t| t.value == "=")
                                    .unwrap_or(false)
                                && tokens
                                    .get(first_tok + 2)
                                    .map(|t| t.value != "=" && t.value != ">")
                                    .unwrap_or(false);
                            if !is_stmt_kw && !is_bare_assign {
                                tokens[i].value = tokens[i].value.replace(';', "");
                            }
                        }
                    }
                }
            }
        } else if !matches!(
            kind,
            TokenKind::Whitespace | TokenKind::Newline | TokenKind::Comment | TokenKind::DocComment
        ) {
            if val != "else" {
                last_closed_if_was_expr = false;
            }
        }
        i += 1;
    }
    tokens
}

impl Parser {
    pub fn new(tokens: Vec<Token>) -> Self {
        let filtered: Vec<Token> = tokens
            .into_iter()
            .filter(|t| t.kind != TokenKind::Whitespace && t.kind != TokenKind::Comment)
            .collect();
        // Join multi-line method chains: a statement-terminating newline
        // whose next significant token is `.` is a chain continuation
        // (`x\n  .iter()\n  .sum()`), not a statement end — drop its `;`
        // so the chain lowers as one expression instead of three broken
        // statements. The tokenizer only suppresses the `;` when a line
        // *ends* with `.`/operator; this catches the leading-dot form.
        // Read contract types against the authored declarations, before
        // invariant wrappers translate struct literals and writes.
        let (filtered, mut contracts) = contracts::take(filtered);
        let (mut filtered, invariant_errors) = invariants::rewrite(filtered);
        contracts.errors.extend(invariant_errors);
        type_args::lower(&mut filtered);
        let joined = join_chain_continuations(filtered);
        let stripped = strip_expr_block_tail_semicolons(joined);
        // Lower high-level Mikasa sugar (`func -> Ret`, `=>` lambdas/bodies,
        // default/named args, `try/catch`, `??` null-coalescing).
        let sugared = sugar::rewrite(stripped);
        // Lower `cond ? then : else` ternaries into `if cond { then } else { else }`
        // before the main parser dispatch sees them.
        let ternaried = ternary::rewrite(sugared);
        // Unused-generic hints before `phantom T` is lowered away.
        let phantom_hints = phantom::collect_hints(&ternaried);
        let phantomed = phantom::rewrite(ternaried);
        // Apply call-site auto-borrow / auto-clone, `for` preservation, and
        // string `+` concatenation.
        let lowered = autoborrow::rewrite(phantomed);
        // Like Rust, a type with an explicit Drop impl must not be implicitly copied.
        let mut recent = ["", "", ""];
        let mut drop_targets = HashSet::new();
        for token in lowered.iter().filter(|t| {
            !matches!(
                t.kind,
                TokenKind::Newline | TokenKind::Comment | TokenKind::DocComment
            )
        }) {
            if recent == ["impl", "Drop", "for"] && token.kind == TokenKind::Identifier {
                drop_targets.insert(token.value.clone());
            }
            recent.rotate_left(1);
            recent[2] = token.value.as_str();
        }
        let uses_defer = lowered.iter().any(|t| t.value.contains("__MikasaDefer"));
        let uses_phantom = lowered
            .iter()
            .any(|t| t.value.starts_with("_phantom_") || t.value == "PhantomData");
        let uses_mika_show = lowered
            .iter()
            .any(|t| t.kind == TokenKind::InterpolatedString || t.value.contains("__mika_show"));
        let uses_keypath = lowered.iter().any(|t| t.value.contains("__MikaKeyPath"));
        let needs_async = lowered.iter().enumerate().any(|(i, t)| {
            if matches!(
                t.kind,
                TokenKind::String
                    | TokenKind::InterpolatedString
                    | TokenKind::Comment
                    | TokenKind::DocComment
            ) {
                return false;
            }
            t.value == "await"
                || t.value == "async"
                || t.value.contains(".await")
                || t.value.contains("tokio::")
                || t.value.contains("#[tokio::main]")
                || (matches!(t.value.as_str(), "join" | "select")
                    && lowered.get(i + 1).is_some_and(|next| next.value == "!"))
        });
        let mut result = Result::new();
        if needs_async {
            result.mark_async_usage();
        }
        Self {
            contracts,
            tokens: lowered,
            current: 0,
            result,
            eof: false,
            function_start: false,
            seen_import: false,
            current_import_vars: vec![],
            is_import_list: false,
            is_inside_class: false,
            current_class: None,
            is_inside_struct: false,
            struct_lit_stack: vec![],
            is_inside_impl: false,
            current_struct: None,
            current_impl_target: None,
            uses_data_types: false,
            function_brace_depth: 0,
            chain_delim_depth: 0,
            optional_chain_depths: vec![],
            optional_chain_counter: 0,
            uses_defer,
            pending_unsafe_fn: false,
            pending_pub: false,
            fn_locals: HashSet::new(),
            drop_targets,
            pending_async_fn: false,
            pending_codable: false,
            uses_keypath,
            next_fn_async: false,
            expect_function_name: false,
            pending_fn_generics: String::new(),
            source_path: None,
            project_root: None,
            emit_prelude: true,
            phantom_hints,
            uses_phantom,
            uses_mika_show,
        }
    }

    /// Hints recommending `phantom T` for unused generic parameters.
    pub fn phantom_hints(&self) -> &[String] {
        &self.phantom_hints
    }

    /// Buffer `func<T, U> name` generics so they emit after the name (`fn name<T, U>`).
    fn buffer_fn_generics(&mut self) {
        let mut generics = String::from("<");
        let mut depth = 1i32;
        self.next();
        while depth > 0 {
            let Some(tok) = self.current() else { break };
            let is_open = tok.kind == TokenKind::AngleStart || tok.value == "<";
            let is_close = tok.kind == TokenKind::AngleEnd || tok.value == ">";
            if is_open {
                depth += 1;
                generics.push('<');
            } else if is_close {
                depth -= 1;
                generics.push('>');
            } else if tok.kind == TokenKind::Eof {
                break;
            } else if tok.value == "," {
                generics.push_str(", ");
            } else if !matches!(tok.kind, TokenKind::Whitespace | TokenKind::Newline) {
                generics.push_str(&tok.value);
            }
            self.next();
        }
        self.pending_fn_generics = generics;
    }

    /// Attach filesystem context so relative `from "./x.crs"` imports can be
    /// rewritten to `crate::…` / `super::…` like Rust module paths.
    pub fn with_paths(
        mut self,
        source_path: Option<std::path::PathBuf>,
        project_root: Option<std::path::PathBuf>,
    ) -> Self {
        self.source_path = source_path;
        self.project_root = project_root;
        self
    }

    pub fn current(&self) -> Option<&Token> {
        self.tokens.get(self.current)
    }

    pub fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.current + 1)
    }

    pub fn peek_kind(&self) -> Option<TokenKind> {
        self.peek().map(|t| t.kind)
    }

    pub fn peek_value(&self) -> Option<String> {
        self.peek().map(|t| t.value.clone())
    }

    pub fn select(&self, index: usize) -> Option<&Token> {
        self.tokens.get(index)
    }

    pub fn next(&mut self) {
        self.current += 1;
        self.check_eof();
    }

    pub fn check_eof(&mut self) {
        if self.current >= self.tokens.len() {
            self.eof = true;
        }
    }

    pub fn append(&mut self, value: &str, mode: AppendMode) {
        match mode {
            AppendMode::Append => self.result.append(value, false),
            AppendMode::AppendToMainFunction => self.result.append_to_main_function(value, false),
            AppendMode::ForceAppend => self.result.force_append(value, false),
            AppendMode::FFAppend => self.result.ff_append(value, false),
            AppendMode::AppendWithSpace => self.result.append(value, true),
            AppendMode::AppendToMainFunctionWithSpace => {
                self.result.append_to_main_function(value, true)
            }
            AppendMode::ForceAppendWithSpace => self.result.force_append(value, true),
            AppendMode::FFAppendWithSpace => self.result.ff_append(value, true),
        }
    }

    pub fn value(&self) -> String {
        self.current().map_or(String::new(), |t| t.value.clone())
    }

    pub fn kind(&self) -> TokenKind {
        self.current().map_or(TokenKind::Eof, |t| t.kind)
    }

    pub fn parse_mut(&mut self) -> Consumed {
        if self.value() != "mut" {
            return Consumed::consume(0);
        }

        // `mut (a, b) = expr` → `let (mut a, mut b) = expr`
        if self.peek_kind() == Some(TokenKind::ParenthesesStart) {
            if let Some((pattern, total)) = self.scan_tuple_destructure(self.current + 1, true) {
                for part in pattern.split(',') {
                    let clean = part
                        .trim()
                        .trim_start_matches('(')
                        .trim_end_matches(')')
                        .trim();
                    if let Some(name) = clean.strip_prefix("mut ") {
                        let name = name.trim();
                        if !name.is_empty() && name != "_" {
                            self.fn_locals.insert(name.to_string());
                        }
                    }
                }
                // total includes `(` through `=`; add 1 for leading `mut`
                self.append(&format!("let ({pattern}) ="), AppendMode::AppendWithSpace);
                return Consumed::consume((total + 1) as isize);
            }
        }

        // `mut identifier [= expr]` → `let mut identifier [= expr]`
        if self.peek_value().as_deref() == Some("auto")
            && self
                .select(self.current + 1)
                .is_some_and(|t| t.kind == TokenKind::Identifier)
        {
            let name = self.select(self.current + 1).unwrap().value.clone();
            self.fn_locals.insert(name.clone());
            self.append(&format!("let mut {name}"), AppendMode::AppendWithSpace);
            return Consumed::consume(3);
        }
        if self.peek_kind() == Some(TokenKind::Identifier) {
            // `&mut name` / `&mut name as ...` is a borrow expression — skip.
            if self.current > 0 {
                let prev_value = &self.tokens[self.current - 1].value;
                if prev_value == "&" || prev_value == "&&" {
                    return Consumed::consume(0);
                }
            }
            let name = self.peek_value().unwrap_or_default();
            if !name.is_empty() {
                self.fn_locals.insert(name.clone());
            }
            if let Some((ty, end)) = self.initialized_binding_type(self.current + 1) {
                self.append(
                    &format!("let mut {name}: {ty}"),
                    AppendMode::AppendWithSpace,
                );
                return Consumed::consume((end - self.current) as isize);
            }
            // `mut name = …` — emit `let mut name` and leave `=` for the
            // normal operator path (so reassignment tracking sees the local).
            // Also covers `mut name: Type` / bare `mut name`.
            self.append(&format!("let mut {name}"), AppendMode::AppendWithSpace);
            return Consumed::consume(2);
        }

        Consumed::consume(0)
    }

    /// Scan the token stream starting at `start` (the `(` of a potential
    /// tuple pattern) and determine whether it is a valid destructuring
    /// pattern followed by `=`.
    ///
    /// Returns `Some((bindings, total_consumed))` where `total_consumed`
    /// counts from `start` through (and including) the `=` sign, or `None`
    /// if the pattern is not a simple flat tuple destructure.
    ///
    /// When `all_mut` is true every binding is prefixed with `mut`.
    fn scan_tuple_destructure(&self, start: usize, all_mut: bool) -> Option<(String, usize)> {
        let mut i = start + 1; // skip the outer `(`
        let mut depth = 1usize;
        let mut pending_mut = false;
        let mut saw_binding = false;
        // Build the inner pattern verbatim, preserving nested tuples
        // (`a, (b, c)`); the caller wraps it in `let (...) =`.
        let mut pattern = String::new();

        loop {
            let tok = self.select(i)?;
            i += 1;
            match tok.kind {
                TokenKind::ParenthesesStart | TokenKind::ParametersStart => {
                    // Nested tuple pattern — recurse by tracking depth and
                    // copying the parens into the output.
                    depth += 1;
                    pattern.push('(');
                }
                TokenKind::ParenthesesEnd | TokenKind::ParametersEnd if depth == 1 => {
                    break; // matched the outer `)`; i now points past it
                }
                TokenKind::ParenthesesEnd | TokenKind::ParametersEnd => {
                    depth -= 1;
                    pattern.push(')');
                }
                TokenKind::Identifier => {
                    if all_mut || pending_mut {
                        pattern.push_str("mut ");
                    }
                    pattern.push_str(&tok.value);
                    pending_mut = false;
                    saw_binding = true;
                }
                TokenKind::Keyword if tok.value == "mut" => {
                    pending_mut = true;
                }
                TokenKind::Comma => {
                    pattern.push_str(", ");
                }
                _ => return None,
            }
        }

        if !saw_binding {
            return None;
        }

        // After the outer `)` must come `=` (not `=>`).
        let eq = self.select(i)?;
        if eq.value != "=" {
            return None;
        }
        if matches!(self.select(i + 1), Some(t) if t.kind == TokenKind::Operator && t.value == ">")
        {
            return None;
        }

        // total = tokens from `(` through `=` (inclusive)
        let total = (i + 1) - start;
        Some((pattern, total))
    }

    /// `(a, b) = expr` → `let (a, b) = expr`
    pub fn parse_tuple_destructure(&mut self) -> Consumed {
        if self.kind() != TokenKind::ParenthesesStart {
            return Consumed::consume(0);
        }
        // `SomeName(x, y) = ...` is a constructor pattern, not a tuple destructure.
        // Guard: if the previous significant token is an identifier or keyword,
        // this `(` belongs to a call/constructor, not a tuple binding.
        if let Some(prev) = self.previous_significant() {
            if matches!(
                prev.kind,
                TokenKind::Identifier
                    | TokenKind::Keyword
                    | TokenKind::AngleEnd
                    | TokenKind::Impl
                    | TokenKind::Struct
                    | TokenKind::Trait
            ) {
                return Consumed::consume(0);
            }
        }
        let Some((pattern, total)) = self.scan_tuple_destructure(self.current, false) else {
            return Consumed::consume(0);
        };
        for part in pattern.split(',') {
            let clean = part
                .trim()
                .trim_start_matches('(')
                .trim_end_matches(')')
                .trim();
            if let Some(name) = clean.strip_prefix("mut ") {
                let name = name.trim();
                if !name.is_empty() && name != "_" {
                    self.fn_locals.insert(name.to_string());
                }
            }
        }
        self.append(&format!("let ({pattern}) ="), AppendMode::AppendWithSpace);
        Consumed::consume(total as isize)
    }

    /// True if the `{` or `[` at `idx` opens a JSON object/array literal
    /// (`{ "key": val }` or `[{ "key": val }]`) rather than a Rust block or
    /// typed Vec literal (`[1, 2, 3]`).
    fn is_json_literal_at(&self, idx: usize) -> bool {
        let Some(open) = self.select(idx) else {
            return false;
        };
        let mut k = idx + 1;
        while let Some(t) = self.select(k) {
            if matches!(
                t.kind,
                TokenKind::Newline | TokenKind::Comment | TokenKind::DocComment
            ) {
                k += 1;
                continue;
            }
            if open.kind == TokenKind::BraceStart {
                if t.kind == TokenKind::String {
                    let mut m = k + 1;
                    while let Some(nt) = self.select(m) {
                        if matches!(
                            nt.kind,
                            TokenKind::Newline | TokenKind::Comment | TokenKind::DocComment
                        ) {
                            m += 1;
                            continue;
                        }
                        return nt.kind == TokenKind::Colon || nt.value == ":";
                    }
                }
                return false;
            } else if open.kind == TokenKind::BracketStart {
                if t.kind == TokenKind::BraceStart {
                    return self.is_json_literal_at(k);
                }
                return false;
            }
            break;
        }
        false
    }

    pub fn parse_var(&mut self) -> Consumed {
        let mut consumed = 0;
        // Bail out for the wildcard pattern `_` (used in match arms,
        // destructuring, `let _ = ...` discards): the parser cannot tell that
        // `_ =>` is a match arm without seeing the `=>` ahead, so we just
        // refuse to treat `_ = anything` as a regular assignment. The
        // catch-all `_ = expr` discard is rare in practice and Mikasa users
        // would write `_ = expr` only inside Rust-shaped match contexts.
        if self.value() == "_" {
            return Consumed::consume(0);
        }
        // Bail out for `name =>` — that's a fat-arrow in a match arm, not
        // an assignment to `name`.
        if self.peek_value() == Some("=".to_string()) {
            if let Some(after_eq) = self.select(self.current + 2) {
                if after_eq.kind == TokenKind::Operator && after_eq.value == ">" {
                    return Consumed::consume(0);
                }
            }
        }
        // Don't inject `let` when the previous token is `const`, `static`, `type`,
        // `let`, or `fn` — the keyword is already the declaration opener.
        if self.current > 0 {
            let prev = &self.tokens[self.current - 1];
            if matches!(
                prev.value.as_str(),
                "const" | "static" | "type" | "let" | "fn"
            ) {
                return Consumed::consume(0);
            }
        }
        // Don't inject `let` when the previous significant token is `:` — we're
        // in a type-annotation position (e.g. the type name in `const X: int = 0`).
        if let Some(prev_sig) = self.previous_significant() {
            if prev_sig.kind == TokenKind::Colon {
                return Consumed::consume(0);
            }
        }
        // Don't inject `let` inside `(...)` or `[...]` (e.g. `cfg!(target_os = "macos")`,
        // `#[cfg(...)]`, named/macro arguments). Only inject `let` at block/file level.
        {
            let mut paren_depth: i32 = 0;
            let mut bracket_depth: i32 = 0;
            let mut brace_depth: i32 = 0;
            let mut idx = self.current;
            while idx > 0 {
                idx -= 1;
                match self.tokens[idx].kind {
                    TokenKind::ParametersEnd | TokenKind::ParenthesesEnd => paren_depth += 1,
                    TokenKind::ParametersStart | TokenKind::ParenthesesStart => {
                        if paren_depth == 0 {
                            return Consumed::consume(0);
                        }
                        paren_depth -= 1;
                    }
                    TokenKind::BracketEnd => bracket_depth += 1,
                    TokenKind::BracketStart => {
                        if bracket_depth == 0 {
                            return Consumed::consume(0);
                        }
                        bracket_depth -= 1;
                    }
                    TokenKind::BraceEnd => brace_depth += 1,
                    TokenKind::BraceStart => {
                        if brace_depth == 0 {
                            break;
                        }
                        brace_depth -= 1;
                    }
                    _ => {}
                }
            }
        }
        if self.value() == "auto"
            && self
                .select(self.current + 1)
                .is_some_and(|t| t.kind == TokenKind::Identifier)
        {
            let name = self.select(self.current + 1).unwrap().value.clone();
            self.fn_locals.insert(name.clone());
            self.append(&format!("let {name}"), AppendMode::AppendWithSpace);
            return Consumed::consume(2);
        }
        if self.value() == "assert"
            && self.peek_value().as_deref() != Some("(".to_string()).as_deref()
            && self.kind() == TokenKind::Identifier
        {
            self.append("assert!", AppendMode::Append);
            self.append("(", AppendMode::Append);
            self.next();
            let mut depth = 0i32;
            while let Some(token) = self.current() {
                if depth == 0
                    && matches!(token.value.as_str(), ";" | "}")
                    && token.kind != TokenKind::String
                {
                    break;
                }
                if matches!(token.value.as_str(), "(" | "[" | "{") {
                    depth += 1;
                } else if matches!(token.value.as_str(), ")" | "]" | "}") {
                    depth -= 1;
                }
                self.parse_any().consume_var(&mut self.current);
            }
            self.append(")", AppendMode::Append);
            return Consumed::Consumed(0);
        }
        if self.value() == "test"
            && self
                .select(self.current + 1)
                .is_some_and(|t| t.kind == TokenKind::String)
        {
            self.next();
            self.next();
            if self.value() == "(" {
                let mut depth = 0i32;
                while let Some(token) = self.current() {
                    if token.value == "(" {
                        depth += 1;
                    } else if token.value == ")" {
                        depth -= 1;
                        self.next();
                        if depth == 0 {
                            break;
                        }
                        continue;
                    }
                    self.next();
                }
            }
            if self.value() == "{" {
                let mut depth = 0i32;
                while let Some(token) = self.current() {
                    if token.value == "{" {
                        depth += 1;
                    } else if token.value == "}" {
                        depth -= 1;
                        self.next();
                        if depth == 0 {
                            break;
                        }
                        continue;
                    }
                    self.next();
                }
            }
            return Consumed::Consumed(0);
        }
        if self.kind() == TokenKind::Identifier && self.peek_value() == Some("=".to_string()) {
            // `cfg!(...)` is a macro invocation, not an assignment. Injecting
            // `let` turns `cfg!(target_os = "macos")` into invalid Rust.
            if self.value() == "cfg" {
                if let Some(bang) = self.select(self.current + 1) {
                    if bang.value == "!" {
                        return Consumed::consume(0);
                    }
                }
            }
            // `*name = expr` is a deref-assignment, not a let-declaration.
            // Likewise `&name` / `&mut name` followed by `=` is a borrow
            // used in an expression context. Don't inject `let`.
            if self.current > 0 {
                let prev = &self.tokens[self.current - 1];
                // `*name =` / `&name` borrow, or `self.name =` field write —
                // never a fresh `let` binding.
                if prev.value == "*"
                    || prev.value == "&"
                    || prev.value == "&&"
                    || prev.value == "."
                    || prev.kind == TokenKind::Dot
                {
                    return Consumed::consume(0);
                }
            }
            if let Some(var_value) = self.select(self.current + 2) {
                if var_value.value != "=" {
                    let var_name = self.value();

                    // Check if next token (after =) is a JSON object `{ "k": v }` or JSON array `[{ "k": v }]`
                    if (var_value.kind == TokenKind::BraceStart
                        || var_value.kind == TokenKind::BracketStart)
                        && self.is_json_literal_at(self.current + 2)
                    {
                        // This is a JSON object or array!
                        consumed += 3; // identifier + = + { or [

                        let is_array = var_value.kind == TokenKind::BracketStart;

                        // Collect all tokens until matching } or ]
                        let mut json_tokens = Vec::new();
                        let mut brace_count = if is_array { 0 } else { 1 };
                        let mut bracket_count = if is_array { 1 } else { 0 };
                        let mut current_idx = self.current + 3;

                        while (brace_count > 0 || bracket_count > 0)
                            && current_idx < self.tokens.len()
                        {
                            if let Some(token) = self.select(current_idx) {
                                // Process JSON token
                                match token.kind {
                                    TokenKind::BraceStart => {
                                        brace_count += 1;
                                        json_tokens.push(token.clone());
                                    }
                                    TokenKind::BraceEnd => {
                                        json_tokens.push(token.clone());
                                        brace_count -= 1;
                                    }
                                    TokenKind::BracketStart => {
                                        bracket_count += 1;
                                        json_tokens.push(token.clone());
                                    }
                                    TokenKind::BracketEnd => {
                                        json_tokens.push(token.clone());
                                        bracket_count -= 1;
                                    }
                                    TokenKind::Symbol => {
                                        // Special case: split symbols containing brackets/braces
                                        if token.value.contains(']') || token.value.contains('}') {
                                            for ch in token.value.chars() {
                                                match ch {
                                                    ']' => {
                                                        let mut bracket_token = token.clone();
                                                        bracket_token.kind = TokenKind::BracketEnd;
                                                        bracket_token.value = "]".to_string();
                                                        json_tokens.push(bracket_token);
                                                        bracket_count -= 1;
                                                    }
                                                    '}' => {
                                                        let mut brace_token = token.clone();
                                                        brace_token.kind = TokenKind::BraceEnd;
                                                        brace_token.value = "}".to_string();
                                                        json_tokens.push(brace_token);
                                                        brace_count -= 1;
                                                    }
                                                    _ => {
                                                        let mut symbol_token = token.clone();
                                                        symbol_token.kind = TokenKind::Symbol;
                                                        symbol_token.value = ch.to_string();
                                                        json_tokens.push(symbol_token);
                                                    }
                                                }
                                            }
                                        } else if brace_count > 0 || bracket_count > 0 {
                                            json_tokens.push(token.clone());
                                        }
                                    }
                                    _ => {
                                        if brace_count > 0 || bracket_count > 0 {
                                            json_tokens.push(token.clone());
                                        }
                                    }
                                }

                                current_idx += 1;
                                consumed += 1;
                            } else {
                                break;
                            }
                        }

                        // Build JSON content
                        let mut json_content = String::new();

                        for (i, token) in json_tokens.iter().enumerate() {
                            // Skip newline tokens that were converted to ";\n"
                            if token.kind == TokenKind::Newline || token.value.contains(";\n") {
                                continue;
                            }

                            let token_value = &token.value;

                            // Add appropriate spacing
                            if i > 0 && !json_content.is_empty() {
                                let last_char = json_content.chars().last().unwrap_or(' ');
                                let first_char = token_value.chars().next().unwrap_or(' ');

                                // JSON spacing rules
                                let needs_space = match (last_char, first_char) {
                                    // After comma or colon, always space
                                    (',', _) | (':', _) => true,
                                    // Before closing delimiters, no space
                                    (_, ',') | (_, ':') | (_, '}') | (_, ']') => false,
                                    // After opening delimiters, no space
                                    ('{', _) | ('[', _) => false,
                                    // Between values, add space
                                    _ if !",:]{}[]".contains(first_char)
                                        && !",:]{}[]".contains(last_char) =>
                                    {
                                        true
                                    }
                                    _ => false,
                                };

                                if needs_space {
                                    json_content.push(' ');
                                }
                            }

                            json_content.push_str(token_value);
                        }

                        // Mark that we're using JSON
                        self.uses_data_types = true;
                        self.result.mark_json_usage();

                        // Complete JSON detection

                        // Generate Rust code with json! macro
                        if is_array {
                            // Remove brackets from content for arrays
                            let mut clean_content = json_content.trim();
                            if clean_content.starts_with('[') {
                                clean_content = &clean_content[1..];
                            }
                            if clean_content.ends_with(']') {
                                clean_content = &clean_content[..clean_content.len() - 1];
                            }
                            self.append(
                                &format!("let {} = json!([{}]);", var_name, clean_content.trim()),
                                AppendMode::AppendWithSpace,
                            );
                        } else {
                            // Remove braces from content for objects
                            let mut clean_content = json_content.trim();
                            if clean_content.starts_with('{') {
                                clean_content = &clean_content[1..];
                            }
                            if clean_content.ends_with('}') {
                                clean_content = &clean_content[..clean_content.len() - 1];
                            }
                            self.append(
                                &format!("let {} = json!({{{}}});", var_name, clean_content.trim()),
                                AppendMode::AppendWithSpace,
                            );
                        }
                        self.append("\n", AppendMode::Append);
                    } else {
                        // Normal variable / reassignment. Only `mut` locals (and
                        // function parameters) are registered in `fn_locals` so
                        // `mut x = 0` + `x = 1` reassigns without `let`, while
                        // immutable `x = ...` in separate `if`/`else` branches
                        // each get their own `let x = `.
                        // Also scan backwards in the current function for a visible
                        // `mut <var_name>` declaration in case `fn_locals` was
                        // cleared by an inner block / match arm.
                        let mut has_visible_mut = self.fn_locals.contains(var_name.as_str());
                        if !has_visible_mut {
                            let mut rel_depth: i32 = 0;
                            let mut idx = self.current;
                            while idx > 0 {
                                idx -= 1;
                                match self.tokens[idx].kind {
                                    TokenKind::BraceEnd => rel_depth += 1,
                                    TokenKind::BraceStart => {
                                        if rel_depth > 0 {
                                            rel_depth -= 1;
                                        }
                                    }
                                    _ => {}
                                }
                                if rel_depth == 0 {
                                    let tv = self.tokens[idx].value.as_str();
                                    if (tv == "func" || tv == "fn")
                                        && idx + 1 < self.tokens.len()
                                        && self.tokens[idx + 1].kind != TokenKind::Dot
                                    {
                                        break;
                                    }
                                    if tv == "mut"
                                        && self
                                            .tokens
                                            .get(idx + 1)
                                            .map(|t| t.value == var_name)
                                            .unwrap_or(false)
                                    {
                                        has_visible_mut = true;
                                        break;
                                    }
                                }
                            }
                        }
                        consumed += 2;
                        if has_visible_mut {
                            self.append(&format!("{} = ", var_name), AppendMode::AppendWithSpace);
                        } else {
                            self.append(
                                &format!("let {} = ", var_name),
                                AppendMode::AppendWithSpace,
                            );
                        }
                    }
                }
            }
        }
        Consumed::consume(consumed)
    }

    /// Preserve and normalize the complete named generic annotation of a
    /// binding, including aliases such as Buffer<int> and Table<int>.
    fn initialized_binding_type(&self, name_at: usize) -> Option<(String, usize)> {
        if (self.result.is_function && !self.result.is_inside_function)
            || self.select(name_at + 1)?.value != ":"
        {
            return None;
        }
        // Consume an initialized scalar just like a generic binding. In
        // particular, leave '=' to the expression parser instead of treating
        // it as a continuation of a struct field.
        let scalar = self.select(name_at + 2)?.value.as_str();
        if self.select(name_at + 3)?.value == "="
            && matches!(
                scalar,
                "f32"
                    | "f64"
                    | "float"
                    | "int"
                    | "bool"
                    | "i8"
                    | "i16"
                    | "i32"
                    | "i64"
                    | "u8"
                    | "u16"
                    | "u32"
                    | "u64"
                    | "isize"
                    | "usize"
            )
        {
            return Some((convert_type(scalar), name_at + 3));
        }
        let (ty, end) = self.generic_type_at(name_at + 2)?;
        (self.select(end)?.value == "=").then_some((ty, end))
    }

    fn generic_type_at(&self, type_at: usize) -> Option<(String, usize)> {
        if self.select(type_at + 1)?.value != "<" {
            return None;
        }
        let mut raw = self.select(type_at)?.value.clone();
        raw.push('<');
        let mut depth = 1usize;
        for i in (type_at + 2)..self.tokens.len() {
            let token = self.select(i)?;
            match token.value.as_str() {
                "<" => depth += 1,
                ">" => depth -= 1,
                "=" | ";" | "{" | "}" => return None,
                _ => {}
            }
            raw.push_str(&token.value);
            if depth == 0 {
                return Some((convert_type(&raw), i + 1));
            }
        }
        None
    }

    fn parse_alias_item(&mut self) -> Consumed {
        if self.value() != "type" || self.chain_delim_depth != 0 || self.result.is_function {
            return Consumed::consume(0);
        }
        let start = self.current;
        let Some(name) = self
            .select(start + 1)
            .filter(|t| {
                let mut chars = t.value.chars();
                chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
                    && chars.all(|c| c.is_alphanumeric() || c == '_')
            })
            .map(|t| t.value.clone())
        else {
            return Consumed::consume(0);
        };
        let mut eq = start + 2;
        let mut parameters = String::new();
        if self.select(eq).is_some_and(|t| t.value == "<") {
            let Some(close) = type_args::end(&self.tokens, eq + 1) else {
                return Consumed::consume(0);
            };
            parameters.extend(self.tokens[eq..=close].iter().map(|t| t.value.as_str()));
            eq = close + 1;
        }
        if self.select(eq).is_none_or(|t| t.value != "=") {
            return Consumed::consume(0);
        }
        let mut raw = String::new();
        let mut end = eq + 1;
        let mut depth = 0usize;
        while let Some(token) = self.select(end) {
            let value = token.value.as_str();
            if depth == 0
                && (matches!(value, ";" | "}")
                    || matches!(token.kind, TokenKind::Newline | TokenKind::Eof))
            {
                break;
            }
            match value {
                "<" | "(" | "[" | "{" => depth += 1,
                ">" | ")" | "]" | "}" => depth = depth.saturating_sub(1),
                ">>" => depth = depth.saturating_sub(2),
                _ => {}
            }
            raw.push_str(value);
            if matches!(value, "mut" | "dyn" | "impl") || token.kind == TokenKind::Lifetime {
                raw.push(' ');
            }
            end += 1;
        }
        if raw.is_empty() || depth != 0 {
            return Consumed::consume(0);
        }
        if self
            .select(end)
            .is_some_and(|t| t.value == ";" || t.kind == TokenKind::Newline)
        {
            end += 1;
        }
        let visibility = if std::mem::take(&mut self.pending_pub) {
            "pub "
        } else {
            ""
        };
        self.append(
            &format!(
                "{visibility}type {name}{parameters} = {};\n",
                convert_type(raw.trim())
            ),
            AppendMode::ForceAppend,
        );
        Consumed::consume((end - start) as isize)
    }

    pub fn parse_type_declaration(&mut self) -> Consumed {
        let mut consumed = 0;
        if self.kind() == TokenKind::Identifier && self.peek_value() == Some(":".to_string()) {
            // A top-level key in a record literal is not a local declaration,
            // even on a fresh line before a nested constructor.
            if matches!(self.struct_lit_stack.last(), Some(Some(depth)) if *depth == self.chain_delim_depth)
            {
                return Consumed::consume(0);
            }
            if let Some((ty, end)) = self.initialized_binding_type(self.current) {
                let name = self.value();
                self.fn_locals.insert(name.clone());
                let prefix = match self.previous_significant().map(|t| t.value.as_str()) {
                    Some("const" | "static" | "let") => "",
                    _ => "let ",
                };
                self.append(
                    &format!("{prefix}{name}: {ty}"),
                    AppendMode::AppendWithSpace,
                );
                return Consumed::consume((end - self.current) as isize);
            }
            if let Some(type_token) = self.select(self.current + 2) {
                // Check if it's a type declaration (identifier : type)
                if type_token.kind == TokenKind::Json
                    || type_token.kind == TokenKind::Xml
                    || type_token.kind == TokenKind::Toml
                    || type_token.kind == TokenKind::Identifier
                    || type_token.kind == TokenKind::ParamType
                    || type_token.kind == TokenKind::Keyword
                {
                    let var_name = self.value();
                    let (type_name, data_type) =
                        utils::convert_type_with_marking(&type_token.value);

                    // Mark data type usage when types are used
                    if let Some(dt) = data_type {
                        self.uses_data_types = true;
                        match dt.as_str() {
                            "json" => self.result.mark_json_usage(),
                            "xml" => self.result.mark_xml_usage(),
                            "toml" => self.result.mark_toml_usage(),
                            _ => {}
                        }
                    }

                    // Don't inject `let` when inside a const/static/let declaration.
                    let prev_is_decl = self.current > 0
                        && matches!(
                            self.tokens[self.current - 1].value.as_str(),
                            "const" | "static" | "let"
                        );

                    // Collect any generic type args following the base type (e.g. `Vec<T>`).
                    let mut full_type = type_name.clone();
                    let mut extra: isize = 0;
                    let base = self.current + 3;
                    if let Some(angle) = self.select(base + extra as usize) {
                        if angle.kind == TokenKind::AngleStart
                            || (angle.kind == TokenKind::Operator && angle.value == "<")
                        {
                            full_type.push('<');
                            extra += 1;
                            let mut depth = 1usize;
                            while let Some(t) = self.select(base + extra as usize) {
                                extra += 1;
                                let is_open = t.kind == TokenKind::AngleStart
                                    || (t.kind == TokenKind::Operator && t.value == "<");
                                let is_close = t.kind == TokenKind::AngleEnd
                                    || (t.kind == TokenKind::Operator && t.value == ">");
                                if is_open {
                                    depth += 1;
                                    full_type.push('<');
                                } else if is_close {
                                    depth -= 1;
                                    full_type.push('>');
                                    if depth == 0 {
                                        break;
                                    }
                                } else {
                                    full_type.push_str(&t.value);
                                }
                            }
                        }
                    }

                    full_type = convert_type(&full_type);

                    // Distinguish a real typed declaration (`count: i32`) from a
                    // struct-literal field (`Vec2 { x: self.x }`), which must
                    // pass through untouched — otherwise `x: self.x` becomes
                    // `let x: self; .x`. It's a struct field when the name
                    // follows a `,` (a later field), follows the literal's
                    // opening `{` (the first field, e.g. `V { n: x }`), or the
                    // value after the type continues as an expression
                    // (`.`/`(`/`[`/`,`/operator/`::`).
                    let name_follows_comma = self.current > 0
                        && matches!(
                            self.tokens[self.current - 1].kind,
                            TokenKind::Comma | TokenKind::BraceStart
                        );
                    let value_continues = match self.select(self.current + 3 + extra as usize) {
                        Some(t) => {
                            matches!(
                                t.kind,
                                TokenKind::Dot
                                    | TokenKind::OptionalChain
                                    | TokenKind::ParenthesesStart
                                    | TokenKind::BracketStart
                                    | TokenKind::Operator
                                    | TokenKind::Comma
                            ) || t.value == "::"
                            // A newline the tokenizer marked as a `,` separator
                            // (not `;`) sits between struct-literal fields
                            // (`Vec2 {\n x: a,\n y: b\n}`) — not a declaration.
                            || (t.kind == TokenKind::Newline
                                && t.value.trim_start().starts_with(','))
                        }
                        None => false,
                    };
                    if name_follows_comma || value_continues {
                        return Consumed::consume(0);
                    }

                    if prev_is_decl {
                        self.fn_locals.insert(var_name.to_string());
                        self.append(
                            &format!("{var_name}: {full_type}"),
                            AppendMode::AppendWithSpace,
                        );
                    } else if self.result.is_function && !self.result.is_inside_function {
                        // Function parameter `name: Type` — emit as-is and
                        // record so later `name = …` is a reassignment.
                        self.fn_locals.insert(var_name.to_string());
                        self.append(
                            &format!("{var_name}: {full_type}"),
                            AppendMode::AppendWithSpace,
                        );
                    } else {
                        self.fn_locals.insert(var_name.to_string());
                        self.append(
                            &format!("let {var_name}: {full_type};"),
                            AppendMode::AppendWithSpace,
                        );
                    }
                    consumed += 3 + extra; // identifier + : + type [+ generics]
                }
            }
        }
        Consumed::consume(consumed)
    }

    pub fn parse_json_object(&mut self) -> Consumed {
        let mut consumed = 0;
        if self.kind() == TokenKind::JsonObject {
            let value = self.value();

            // Extract variable name and JSON content
            if let Some(eq_pos) = value.find('=') {
                let var_name = value[..eq_pos].trim();
                let json_content = value[eq_pos + 1..].trim();

                // Mark that we're using JSON
                self.uses_data_types = true;
                self.result.mark_json_usage();

                // Generate Rust code with json! macro
                self.append(
                    &format!("let {} = json!({});", var_name, json_content),
                    AppendMode::AppendWithSpace,
                );
                consumed += 1;
            }
        }
        Consumed::consume(consumed)
    }

    /// After `:`, the tokenizer tags an ordinary type as ParamType.
    /// A leading `&` or `&mut` separates the referent from that colon,
    /// so in a function header it may arrive here as a value-like token.
    fn is_reference_parameter_type(&self) -> bool {
        if !self.result.is_function
            || !self.result.is_mikasa_function
            || !matches!(self.kind(), TokenKind::Param | TokenKind::Identifier)
        {
            return false;
        }
        let mut reference = false;
        for token in self.tokens[..self.current].iter().rev() {
            match token.kind {
                TokenKind::Whitespace
                | TokenKind::Newline
                | TokenKind::Comment
                | TokenKind::DocComment
                | TokenKind::Lifetime => {}
                _ => match token.value.as_str() {
                    "&" | "&&" => reference = true,
                    "mut" => {}
                    ":" if reference => return true,
                    _ => return false,
                },
            }
        }
        false
    }

    fn reference_parameter_alias(&self, name: &str) -> Option<&'static str> {
        let (_, rust) = MIKASA_TYPES.iter().find(|(alias, _)| *alias == name)?;
        self.is_reference_parameter_type().then_some(rust)
    }

    fn reference_vector_parameter_type(&self) -> Option<(String, usize)> {
        if self.value() != "Vec" || !self.is_reference_parameter_type() {
            return None;
        }
        self.generic_type_at(self.current)
            .filter(|(ty, _)| matches!(ty.as_str(), "Vec<i64>" | "Vec<bool>"))
    }

    pub fn parse_any(&mut self) -> Consumed {
        let token_value = self.value();

        // Skip invalid tokens or tokens that shouldn't be in output
        if token_value.is_empty()
            || token_value.contains("Como parâmetros de função")
            || token_value.contains("rocessaJSON")
            || token_value.starts_with("//")
            || self.kind() == TokenKind::Comment
            || self.kind() == TokenKind::Unknown
        {
            return Consumed::consume(1);
        }

        if let Some((ty, end)) = self.reference_vector_parameter_type() {
            self.append(&ty, AppendMode::Append);
            return Consumed::consume((end - self.current) as isize);
        }
        if let Some(rust) = self.reference_parameter_alias(&token_value) {
            self.append(rust, AppendMode::Append);
            return Consumed::consume(1);
        }

        // We're emitting a Mikasa function's name identifier (armed by
        // parse_function on `func`). If the user named it `main`, rename the
        // symbol to `__mikasa_main` and record its return kind so finalize can
        // synthesize the real `fn main` entry (and suppress the colliding
        // auto-wrapper). The return type was already captured by the time we
        // reach the name (`func int main` → return_type set on `int`).
        // Generics from `func<T> name` land *after* the name (`fn name<T>`).
        if self.expect_function_name && self.kind() == TokenKind::Identifier {
            self.expect_function_name = false;
            let was_async = self.next_fn_async;
            self.next_fn_async = false;
            let generics = std::mem::take(&mut self.pending_fn_generics);
            if token_value == "main" {
                let kind = if self.result.return_type.trim().is_empty()
                    || self.result.return_type.trim() == "()"
                {
                    result::ReturnKind::Unit
                } else {
                    result::ReturnKind::Int
                };
                self.result.set_user_main(kind);
                self.result.set_user_main_async(was_async);
                self.append(&format!("__mikasa_main{generics}"), AppendMode::Append);
                return Consumed::consume(1);
            }
            if !generics.is_empty() {
                self.append(&format!("{token_value}{generics}"), AppendMode::Append);
                return Consumed::consume(1);
            }
        }

        // `unsafe func ...` — swallow `unsafe` here and let parse_function
        // emit `unsafe fn` once `func` is dispatched. Without this the
        // `unsafe` would land in main_function_code and fuse with whatever
        // comes after the function definition (e.g. `unsafelet x = ...`).
        if token_value == "unsafe" {
            if let Some(next) = self.peek() {
                if next.value == "func" {
                    self.pending_unsafe_fn = true;
                    return Consumed::consume(1);
                }
            }
        }

        // `guard cond else { exit }` and `guard let PAT = expr else { exit }`.
        // The happy path falls through with any binding still in scope; the
        // `else` must leave the scope.
        if token_value == "guard" {
            if let Some(consumed) = self.parse_guard() {
                return consumed;
            }
        }

        // `async func ...` → set flag so parse_function emits `async fn`
        // `async { ... }` / `async move { ... }` → pass through (block).
        if token_value == "async" {
            if let Some(next) = self.peek() {
                if next.value == "func" {
                    self.pending_async_fn = true;
                    self.result.mark_async_usage();
                    return Consumed::consume(1);
                }
                if next.value == "move" || next.kind == TokenKind::BraceStart {
                    self.result.mark_async_usage();
                }
            }
        }

        // `codable struct` / `codable class` → serde Serialize/Deserialize
        if token_value == "codable" {
            if let Some(next) = self.peek() {
                if next.value == "struct" || next.value == "class" || next.value == "actor" {
                    self.pending_codable = true;
                    return Consumed::consume(1);
                }
            }
        }

        // `.await` — no leading space when directly after a dot
        if token_value == "await"
            && self.current > 0
            && self.tokens[self.current - 1].kind == TokenKind::Dot
        {
            self.result.mark_async_usage();
            self.append("await", AppendMode::Append);
            return Consumed::consume(1);
        }

        // `pub func ...` / `pub unsafe func ...` / `pub struct ...` (and
        // `public`, normalized to `pub`) — swallow the `pub` and let the item's
        // emitter prepend `pub `. Without this the visibility leaks onto the
        // next statement (`pub let x = ...`), because items emit to the module
        // stream while a stray `pub` lands in `main()`. Other items (class,
        // enum, const, …) fall through to the spaced-keyword emit below.
        if token_value == "pub" {
            let item_follows = match self.peek().map(|t| t.value.as_str()) {
                Some("func") | Some("struct") | Some("class") | Some("actor") | Some("codable")
                | Some("type") | Some("enum") => true,
                Some("unsafe") | Some("async") => self
                    .select(self.current + 2)
                    .map(|t| t.value == "func")
                    .unwrap_or(false),
                _ => false,
            };
            if item_follows {
                self.pending_pub = true;
                return Consumed::consume(1);
            }
        }

        if token_value == "serde_json"
            || (token_value == "json" && self.peek_value().as_deref() == Some("!"))
        {
            self.uses_data_types = true;
            self.result.mark_json_usage();
        }

        // dbg is a value-producing diagnostic macro, not a formatting
        // macro: forward its operands directly, without injecting a format
        // string. Preserve qualified/method calls named dbg.
        if token_value == "dbg"
            && !self
                .previous_significant()
                .is_some_and(|t| matches!(t.value.as_str(), "." | "::" | "?."))
        {
            if self.peek_kind() == Some(TokenKind::ParenthesesStart) {
                self.append("dbg!", AppendMode::Append);
                return Consumed::consume(1);
            }
        }

        // `return "text"` from a `string` function needs an owned value.
        if token_value == "return" && self.result.return_type == "String" {
            let literal = self.peek().map(|next| next.value.clone());
            let ends = self.select(self.current + 2).is_none_or(|after| {
                after.kind == TokenKind::Newline || matches!(after.value.as_str(), ";" | "}")
            });
            if let Some(literal) =
                literal.filter(|text| ends && text.starts_with('"') && !text.contains("${"))
            {
                self.append(&format!("return {literal}.to_string()"), AppendMode::Append);
                return Consumed::consume(2);
            }
        }

        for (mikasa, rust) in RUST_MACROS.iter() {
            if token_value == *mikasa {
                // Check if next token is already !, if so, don't add another one
                if let Some(next_token) = self.peek() {
                    if next_token.value == "!" {
                        // Next token is already !, just output the macro name without !
                        self.append(mikasa, AppendMode::Append);
                        return Consumed::consume(1);
                    }
                }
                // Bang-less call form: `println(...)`. Rust's print macros
                // need a format string as the first argument. If the call
                // already passes one (a string / interpolated literal first
                // arg) we leave it alone — the interpolated case renders as
                // macro args via `is_inside_macro_call`. Otherwise inject a
                // `"{} {} ...", ` format string (one `{}` per top-level
                // argument) so `println(x)` → `println!("{}", x)` and
                // `println(a, b)` → `println!("{} {}", a, b)`, both valid Rust.
                if self.peek_kind() == Some(TokenKind::ParenthesesStart) {
                    if let Some((first_is_fmt, argc)) = self.scan_macro_call_args(self.current + 1)
                    {
                        if !first_is_fmt && argc > 0 {
                            let mut fmt = String::with_capacity(argc * 3 + 4);
                            fmt.push_str(rust); // e.g. "println!"
                            fmt.push('(');
                            fmt.push('"');
                            for i in 0..argc {
                                if i > 0 {
                                    fmt.push(' ');
                                }
                                fmt.push_str("{}");
                            }
                            fmt.push_str("\", ");
                            self.append(&fmt, AppendMode::Append);
                            // Consumed the macro name + the '(' — the args and
                            // closing ')' emit through the normal token path.
                            return Consumed::consume(2);
                        }
                    }
                }
                // Next token is not !, so add the ! suffix
                self.append(rust, AppendMode::Append);
                return Consumed::consume(1);
            }
        }

        // Control-flow / item keywords need spaces on both sides so they don't
        // fuse with neighbours: without the trailing space `while n` becomes
        // `whilen`, and Rust-style `use mocida::Color` becomes `usemocida::Color`
        // (which then fails hoist / strip_use_only_main). Without the leading
        // space `n if x > 0 =>` becomes `nif x > 0 =>`. Pad with a leading
        // space too — at statement starts the extra space is harmless.
        if matches!(
            token_value.as_str(),
            "if" | "else"
                | "loop"
                | "defer"
                | "while"
                | "for"
                | "in"
                | "match"
                | "return"
                | "break"
                | "continue"
                | "as"
                | "let"
                | "mut"
                | "pub"
                | "ref"
                | "move"
                | "yield"
                | "trait"
                | "enum"
                | "type"
                | "mod"
                | "impl"
                | "unsafe"
                | "const"
                | "static"
                | "async"
                | "await"
                | "dyn"
                | "extern"
                | "where"
                | "use"
        ) {
            self.append(&format!(" {}", token_value), AppendMode::AppendWithSpace);
            return Consumed::consume(1);
        }

        self.append(&token_value, AppendMode::Append);
        Consumed::consume(1)
    }

    /// Lower a `guard` into Rust that keeps the same scoping.
    ///
    /// ```text
    /// guard cond else { exit }
    ///   → if !(cond) { exit }
    /// guard let PAT = expr else { exit }
    ///   → let PAT = match expr { Some(v) => v, _ => { exit; loop {} } };
    /// ```
    ///
    /// The `let` form binds in the enclosing scope — the `else` never returns,
    /// so the `match` diverges and the binding is always initialized on the
    /// happy path. `else` is mandatory and its body must transfer control
    /// (`return`, `break`, `continue`, `panic`/`exit`); that is checked here
    /// so a missing exit is a compile error instead of a binding that is
    /// silently never reached.
    fn parse_guard(&mut self) -> Option<Consumed> {
        let start = self.current;
        // `guard let` / `guard mut` — the pattern form. Anything else is a
        // plain boolean condition.
        let is_let = self
            .select(start + 1)
            .map(|t| t.value == "let" || t.value == "mut")
            .unwrap_or(false);

        let mut i = start + 1;
        let mut depth = 0i32;
        let mut else_at = None;
        while i < self.tokens.len() {
            let t = &self.tokens[i];
            match t.kind {
                TokenKind::ParenthesesStart
                | TokenKind::ParametersStart
                | TokenKind::BracketStart
                | TokenKind::BraceStart => depth += 1,
                TokenKind::ParenthesesEnd
                | TokenKind::ParametersEnd
                | TokenKind::BracketEnd
                | TokenKind::BraceEnd => depth -= 1,
                _ => {}
            }
            if depth == 0 && t.value == "else" {
                else_at = Some(i);
                break;
            }
            // A statement boundary before `else` means this `guard` is
            // malformed (or the word is a name). Bail and let the normal
            // keyword path emit it.
            if depth == 0
                && matches!(
                    t.kind,
                    TokenKind::Newline | TokenKind::Semicolon | TokenKind::Eof
                )
            {
                return None;
            }
            i += 1;
        }
        let else_at = else_at?;
        let brace_at = (else_at + 1..self.tokens.len())
            .find(|&k| self.tokens[k].kind == TokenKind::BraceStart)?;
        let brace_end = self.matching_brace_end(brace_at)?;

        let cond: String = self.tokens[start + 1..else_at]
            .iter()
            .map(|t| t.value.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let cond = cond.trim().to_string();
        let body: String = self.tokens[brace_at..=brace_end]
            .iter()
            .map(|t| t.value.as_str())
            .collect::<Vec<_>>()
            .join(" ");

        if !guard_else_exits(&body) {
            // The trailing `;` is ours: the statement newline that would have
            // supplied one sits inside the span we consume below.
            self.append(
                "compile_error!(\"guard's `else` block must exit the scope (`return`, `break`, `continue`, or `panic`/`exit`)\");",
                AppendMode::Append,
            );
            return Some(Consumed::consume((brace_end - start + 1) as isize));
        }

        if is_let {
            let let_head = cond
                .strip_prefix("let ")
                .or_else(|| cond.strip_prefix("mut "))
                .unwrap_or(&cond);
            let (pat, expr) = split_guard_binding(let_head);
            // Rust's `let`-`else` binds in the enclosing scope and requires the
            // `else` to diverge — the same two rules `guard let` needs.
            let lowered = format!("let {pat} = {expr} else {body};");
            self.append(&lowered, AppendMode::Append);
        } else {
            // Parenthesize so `guard a && b else` negates the whole condition.
            self.append(&format!("if !({cond}) {body}"), AppendMode::Append);
        }
        Some(Consumed::consume((brace_end - start + 1) as isize))
    }

    fn matching_brace_end(&self, open: usize) -> Option<usize> {
        let mut depth = 0i32;
        for (i, t) in self.tokens.iter().enumerate().skip(open) {
            match t.kind {
                TokenKind::BraceStart => depth += 1,
                TokenKind::BraceEnd => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// Emit a `TokenKind::InterpolatedString` with the right shape for its
    /// surrounding context.
    ///
    /// * Inside a `name!(...)` macro call (detected by walking back to the
    ///   enclosing `(` and checking for a preceding `!`), the literal becomes
    ///   the macro's format string and arguments — `"Hi {}", name` — so
    ///   things like `println!("Hi $name")` compile to
    ///   `println!("Hi {}", name)` directly.
    /// * Anywhere else (assignments, return values, function args, …) we
    ///   fall back to the `format!(...)` wrapper that the tokenizer baked
    ///   into the token's `value`, since that's a plain `String` expression
    ///   and works in every position.
    pub fn parse_interpolated_string(&mut self) -> Consumed {
        if self.kind() != TokenKind::InterpolatedString {
            return Consumed::consume(0);
        }

        let rendered = if self.is_inside_macro_call() {
            if let Some(token) = self.current() {
                if let Data::Interpolation { placeholder, args } = &token.data {
                    let interp = interpolation::Interpolated {
                        placeholder: placeholder.clone(),
                        args: args.clone(),
                    };
                    interpolation::render_macro_args(&interp)
                } else {
                    self.value()
                }
            } else {
                self.value()
            }
        } else {
            self.value()
        };

        self.append(&rendered, AppendMode::Append);
        Consumed::consume(1)
    }

    /// Emit the prefix that opens an optional-chaining expression. Pushes
    /// the current `chain_delim_depth` onto the stack so we know where the
    /// chain ends, and writes `.as_ref().map(|__copt<n>| __copt<n>.` — the
    /// trailing `.` consumes the dot of `?.` (which the tokenizer folded
    /// into the OptionalChain token), and the closing `)` is appended later
    /// by [`maybe_close_optional_chains_for`].
    pub fn parse_optional_chain(&mut self) -> Consumed {
        if self.kind() != TokenKind::OptionalChain {
            return Consumed::consume(0);
        }
        self.optional_chain_counter += 1;
        let var = format!("__copt{}", self.optional_chain_counter);
        self.optional_chain_depths.push(self.chain_delim_depth);
        self.append(
            &format!(".as_ref().map(|{var}| {var}.", var = var),
            AppendMode::Append,
        );
        Consumed::consume(1)
    }

    /// Close any optional chains whose start depth equals the current
    /// `chain_delim_depth` if the upcoming token would end the chain at
    /// that depth (binary operator, separator, block boundary, or a
    /// matching closing delimiter that's about to leave our scope).
    fn maybe_close_optional_chains_for(&mut self, kind: TokenKind, value: &str) {
        while let Some(&chain_depth) = self.optional_chain_depths.last() {
            if self.chain_delim_depth != chain_depth {
                // Chain is still inside a deeper sub-expression; leave it
                // open until we come back out.
                break;
            }
            if !is_chain_breaker(kind, value) {
                break;
            }
            self.append(")", AppendMode::Append);
            self.optional_chain_depths.pop();
        }
    }

    /// Decide whether a `[` opens a list literal (`[1, 2, 3]` → `vec![1, 2, 3]`)
    /// or an index/slice access (`arr[0]`, `arr[1..3]`). The discriminator is
    /// the previous significant token: an identifier, closing paren, closing
    /// bracket, or `self`/keyword that produces a value means we're indexing
    /// something. Anything else (operators, commas, statement starts, opening
    /// delimiters) is a literal.
    fn is_inside_json_macro(&self) -> bool {
        let mut pdepth = 0i32;
        let mut idx = self.current;
        while idx > 0 {
            idx -= 1;
            let t = &self.tokens[idx];
            match t.value.as_str() {
                ")" => pdepth += 1,
                "(" => {
                    if pdepth == 0 {
                        // Check for `json ! (`
                        let mut k = idx;
                        while k > 0
                            && matches!(
                                self.tokens[k - 1].kind,
                                TokenKind::Whitespace | TokenKind::Newline
                            )
                        {
                            k -= 1;
                        }
                        if k >= 2
                            && self.tokens[k - 1].value == "!"
                            && self.tokens[k - 2].value == "json"
                        {
                            return true;
                        }
                        return false;
                    }
                    pdepth -= 1;
                }
                _ => {}
            }
        }
        false
    }

    pub fn parse_bracket(&mut self) -> Consumed {
        if self.kind() != TokenKind::BracketStart {
            return Consumed::consume(0);
        }

        let is_indexing = matches!(
            self.previous_significant_kind(),
            Some(TokenKind::Identifier)
                | Some(TokenKind::ParametersEnd)
                | Some(TokenKind::ParenthesesEnd)
                | Some(TokenKind::BracketEnd)
                // An identifier in argument position is tokenized as `Param`
                // (`g(v[i])`); it still names a value, so a following `[` is an
                // index access, not a list literal.
                | Some(TokenKind::Param)
        );
        // A `[` immediately after `!` is the body of a macro invocation
        // (`vec![...]`, `assert![...]`, ...) — never a literal. Don't add a
        // second `vec!` prefix.
        let is_macro_body = matches!(
            self.previous_significant(),
            Some(t) if t.kind == TokenKind::Operator && t.value == "!"
        );
        // `&[T]` is a slice type reference, not a vec literal.
        let is_slice_type = matches!(
            self.previous_significant(),
            Some(t) if t.kind == TokenKind::Operator && t.value == "&"
        );

        if is_indexing || is_macro_body || is_slice_type || self.is_inside_json_macro() {
            self.append("[", AppendMode::Append);
        } else {
            self.append("vec![", AppendMode::Append);
        }
        // The dispatch loop advances `current` via `consume_var` based on
        // the returned count — calling `self.next()` here would double-step
        // and swallow the first element of the literal.
        Consumed::consume(1)
    }

    /// Return the kind of the most recently seen non-Newline / non-Comment
    /// token before the current position, or `None` at the start of input.
    fn previous_significant_kind(&self) -> Option<TokenKind> {
        self.previous_significant().map(|t| t.kind)
    }

    fn previous_significant(&self) -> Option<&Token> {
        if self.current == 0 {
            return None;
        }
        let mut i = self.current;
        while i > 0 {
            i -= 1;
            if !matches!(
                self.tokens[i].kind,
                TokenKind::Newline | TokenKind::Comment | TokenKind::DocComment
            ) {
                return Some(&self.tokens[i]);
            }
        }
        None
    }

    /// Walk back from the current position, balancing parentheses, to find
    /// the `(` that opens the call we're inside (if any). If that `(` is
    /// preceded by an `!` operator, we're inside a Rust macro call and
    /// interpolated strings should expand to raw `"fmt", args` form.
    /// Scan a parenthesised argument list for a bang-less macro call.
    /// `paren_idx` is the index of the opening `(` (a ParenthesesStart).
    /// Returns `(first_arg_is_format_string, top_level_arg_count)`:
    ///   * `first_arg_is_format_string` — the first argument's leading token
    ///     is a string / interpolated-string literal, i.e. the call already
    ///     supplies a format string and needs no injection.
    ///   * `top_level_arg_count` — number of comma-separated arguments at
    ///     paren depth 1 (0 for an empty `()`).
    /// Returns `None` if `paren_idx` isn't an open paren or the list is
    /// unterminated.
    fn scan_macro_call_args(&self, paren_idx: usize) -> Option<(bool, usize)> {
        let open = self.tokens.get(paren_idx)?;
        if !matches!(
            open.kind,
            TokenKind::ParenthesesStart | TokenKind::ParametersStart
        ) {
            return None;
        }
        let mut depth: usize = 1;
        let mut argc: usize = 0;
        let mut seen_arg_token = false;
        let mut first_is_fmt = false;
        let mut first_token_seen = false;
        let mut i = paren_idx + 1;
        while i < self.tokens.len() {
            let tok = &self.tokens[i];
            if tok.value == "::" && self.tokens.get(i + 1).is_some_and(|t| t.value == "<") {
                if let Some(end) = type_args::end(&self.tokens, i + 2) {
                    i = end + 1;
                    continue;
                }
            }
            match tok.kind {
                TokenKind::ParenthesesStart
                | TokenKind::ParametersStart
                | TokenKind::BracketStart
                | TokenKind::BraceStart => {
                    if depth == 1 {
                        // A grouped expression is itself an argument, even
                        // when everything inside it was folded at compile time.
                        first_token_seen = true;
                        seen_arg_token = true;
                    }
                    depth += 1;
                }
                TokenKind::ParenthesesEnd
                | TokenKind::ParametersEnd
                | TokenKind::BracketEnd
                | TokenKind::BraceEnd => {
                    depth -= 1;
                    if depth == 0 {
                        if seen_arg_token {
                            argc += 1;
                        }
                        return Some((first_is_fmt, argc));
                    }
                }
                TokenKind::Comma if depth == 1 => {
                    argc += 1;
                    seen_arg_token = false;
                }
                TokenKind::Newline | TokenKind::Comment => {}
                _ if depth == 1 => {
                    if !first_token_seen {
                        first_token_seen = true;
                        first_is_fmt =
                            matches!(tok.kind, TokenKind::String | TokenKind::InterpolatedString);
                    }
                    seen_arg_token = true;
                }
                _ => {}
            }
            i += 1;
        }
        None
    }

    fn is_inside_macro_call(&self) -> bool {
        let mut depth: usize = 0;
        let mut i = self.current;
        while i > 0 {
            i -= 1;
            let tok = &self.tokens[i];
            match tok.kind {
                TokenKind::ParametersEnd | TokenKind::ParenthesesEnd => {
                    depth += 1;
                }
                TokenKind::ParametersStart | TokenKind::ParenthesesStart => {
                    if depth == 0 {
                        // Found the enclosing open paren. Look at the token
                        // immediately before it for a `!` operator.
                        if i == 0 {
                            return false;
                        }
                        let prev = &self.tokens[i - 1];
                        // A `!` immediately before the paren is the explicit
                        // Rust-macro form (`println!(...)`). Mikasa also lets
                        // you call the known format macros without the bang
                        // (`println("Hi $name")`) — the bang is injected at
                        // emit time by RUST_MACROS, so it isn't in the token
                        // stream yet. Recognise those names here too, so the
                        // interpolated string renders as macro args
                        // (`"Hi {}", name`) instead of a nested
                        // `format!(...)`.
                        if prev.kind == TokenKind::Operator && prev.value == "!" {
                            return i < 2 || self.tokens[i - 2].value != "dbg";
                        }
                        return RUST_MACROS.iter().any(|(mikasa, _)| *mikasa == prev.value);
                    }
                    depth -= 1;
                }
                _ => {}
            }
        }
        false
    }

    pub fn parse_function(&mut self) -> Consumed {
        if self.value() == "func" {
            self.function_start = true;
            self.fn_locals.clear();
            // Clear leftover return type from the previous function so a
            // following void `main` doesn't inherit `-> i64` from `func int …`.
            self.result.return_type.clear();
            self.pending_fn_generics.clear();
            // The next identifier is this function's name; arm the `main`
            // rename detector in parse_any. Generics `func<T> name` are
            // buffered into `pending_fn_generics` first.
            self.expect_function_name = true;
            let is_pub = self.pending_pub;
            self.pending_pub = false;
            if self.pending_unsafe_fn {
                self.result.enter_unsafe_function_vis(is_pub);
                self.pending_unsafe_fn = false;
            } else if self.pending_async_fn {
                // emit `async fn ` instead of `fn `
                let prefix = if is_pub { "pub async fn " } else { "async fn " };
                self.result.force_append(prefix, false);
                self.result.is_function = true;
                self.result.is_mikasa_function = true;
                self.result.mark_async_usage();
                self.next_fn_async = true;
                self.pending_async_fn = false;
            } else {
                self.result.enter_function_vis(is_pub);
            }
            // Mark that we're using Mikasa syntax
            self.result.is_mikasa_function = true;
            return Consumed::consume(1);
        } else if self.value() == "fn" {
            // For pure Rust syntax, just mark as function but don't add "fn"
            // because it's already present
            self.function_start = true;
            self.fn_locals.clear();
            self.result.is_function = true;
            self.result.is_mikasa_function = false;
            self.append(&self.value(), AppendMode::AppendWithSpace);
            return Consumed::consume(1);
        }
        Consumed::consume(0)
    }

    /// Infer a Rust return type for `func auto`. Looks at `return` expressions
    /// in the upcoming body. Falls back to `i64` when every returned value is
    /// an integer expression, and to `String` for a string return.
    fn infer_auto_return(&self, name_at: usize) -> String {
        let mut index = name_at;
        while let Some(token) = self.select(index) {
            if token.value == "{" {
                break;
            }
            index += 1;
        }
        let mut returns = Vec::new();
        let mut depth = 0i32;
        while let Some(token) = self.select(index) {
            if token.value == "{" {
                depth += 1;
            } else if token.value == "}" {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            } else if depth == 1 && token.value == "return" {
                let mut expr = String::new();
                index += 1;
                while let Some(part) = self.select(index) {
                    if matches!(part.value.as_str(), ";" | "}" | "\n")
                        || part.kind == TokenKind::Newline
                    {
                        break;
                    }
                    expr.push_str(&part.value);
                    index += 1;
                }
                returns.push(expr);
                continue;
            }
            index += 1;
        }
        if returns.iter().any(|expr| expr.contains('"')) {
            return "String".into();
        }
        if returns.iter().any(|expr| expr == "true" || expr == "false") {
            return "bool".into();
        }
        if !returns.is_empty()
            && returns.iter().all(|expr| {
                expr.chars().all(|ch| {
                    ch.is_ascii_alphanumeric()
                        || matches!(ch, '_' | '+' | '-' | '*' | '/' | '%' | ' ')
                })
            })
        {
            return "i64".into();
        }
        "i64".into()
    }

    pub fn parse_function_params(&mut self) -> Consumed {
        let mut consumed = 0;
        if self.value() == "(" && self.kind() == TokenKind::ParametersStart {
            self.append(&self.value(), AppendMode::Append);
            consumed += 1;
        }
        if self.value() == ")" && self.kind() == TokenKind::ParametersEnd {
            if self.result.is_function {
                self.append(&self.value(), AppendMode::Append);
                // Only add return type for Mikasa syntax
                if self.result.is_mikasa_function {
                    if self.result.return_type != "__mikasa_auto" {
                        let return_type = if self.result.return_type.is_empty() {
                            "()"
                        } else {
                            &self.result.return_type
                        };
                        self.append(&format!(" -> {}", return_type), AppendMode::Append);
                    }
                }
                self.result.exit_function();
                self.result.is_inside_function = true;
            } else {
                self.append(&self.value(), AppendMode::Append);
            }
            consumed += 1;
        }
        Consumed::consume(consumed)
    }

    pub fn parse_function_body(&mut self) -> Consumed {
        let mut consumed = 0;
        if self.value() == "{" && self.kind() == TokenKind::BraceStart {
            // Inner blocks (match arms, if/else, nested scopes) just deepen
            // the count — only the matching outer `}` should exit the
            // function.
            if self.result.is_inside_function {
                self.function_brace_depth += 1;
            }
            self.append(&self.value(), AppendMode::Append);
            if let Some(at) = self.current().and_then(contracts::offset) {
                if let Some(contract) = self.contracts.start.remove(&at) {
                    self.append(&contract.prefix, AppendMode::Append);
                    if let Some(slot) = contract.return_slot {
                        let ty = if self.result.return_type.is_empty()
                            || self.result.return_type == "__mikasa_auto"
                        {
                            "_"
                        } else {
                            &self.result.return_type
                        };
                        self.append(
                            &format!("let {slot} = (|| -> {ty} {{\n"),
                            AppendMode::Append,
                        );
                    }
                }
            }
            consumed += 1;
        }
        if self.value() == "}"
            && self.kind() == TokenKind::BraceEnd
            && !self.seen_import
            && !self.is_inside_class
        {
            if let Some(at) = self.current().and_then(contracts::offset) {
                if let Some(finish) = self.contracts.finish.remove(&at) {
                    self.append(&finish, AppendMode::Append);
                }
            }
            self.append(&self.value(), AppendMode::Append);
            if self.result.is_inside_function {
                if self.function_brace_depth > 1 {
                    // Closing an inner block — stay inside the function.
                    self.function_brace_depth -= 1;
                } else {
                    // The matching outer `}` of the function body.
                    self.function_brace_depth = 0;
                    self.fn_locals.clear();
                    self.append("\n", AppendMode::AppendWithSpace);
                    self.result.is_inside_function = false;
                }
            } else {
                self.append("\n", AppendMode::AppendWithSpace);
            }
            consumed += 1;
        }
        Consumed::consume(consumed)
    }

    pub fn parse_operator(&mut self) -> Consumed {
        for (mikasa, rust) in MIKASA_OPERATORS.iter() {
            if self.value() == *mikasa {
                self.append(rust, AppendMode::Append);
                return Consumed::Consumed(1);
            }
        }
        Consumed::consume(0)
    }

    pub fn parse_import(&mut self) -> Consumed {
        let mut consumed = 0;
        if self.value() == "from" && self.kind() == TokenKind::From {
            consumed += 1;
        }
        if self.value() == "import" && self.kind() == TokenKind::Import {
            self.seen_import = true;
            // `use` belongs at module level, not inside `main()` — otherwise a
            // module-level `func` can't see a type pulled in by the import.
            self.append("use", AppendMode::ForceAppendWithSpace);
            consumed += 1;
        }
        if self.value() == "{" && self.kind() == TokenKind::BraceStart && self.seen_import {
            self.is_import_list = true;
            consumed += 1;
        }
        if self.value() == "}" && self.kind() == TokenKind::BraceEnd && self.seen_import {
            consumed += 1;
        }
        if self.kind() == TokenKind::ModuleVar
            || (self.value() == "as" && self.seen_import && self.is_import_list)
        {
            self.current_import_vars.push(self.value());
            consumed += 1;
        }
        // Swallow comma separators inside import lists so they don't leak
        // into the emitted `use` statement (otherwise we get `use ,,,X`).
        if self.kind() == TokenKind::Comma && self.seen_import && self.is_import_list {
            self.current_import_vars.push(",".into());
            consumed += 1;
        }
        if self.kind() == TokenKind::ModulePath {
            if self.seen_import {
                let bindings = if self.is_import_list {
                    match mikasa_syntax::named_imports::parse(&self.current_import_vars) {
                        Ok(bindings) => bindings,
                        Err(message) => {
                            self.result.prepend_value(&format!(
                                "\n::core::compile_error!({message:?});\n"
                            ));
                            Vec::new()
                        }
                    }
                } else {
                    self.current_import_vars
                        .iter()
                        .map(|name| mikasa_syntax::named_imports::NamedBinding {
                            name: name.clone(),
                            alias: None,
                        })
                        .collect()
                };
                let raw = self.value();
                let canonical = mikasa_syntax::builtin_imports::resolve(&raw);
                let invalid_builtin = raw.starts_with('@') && canonical.is_none();
                let module = Self::normalize_import_path(
                    canonical.unwrap_or(&raw),
                    self.source_path.as_deref(),
                    self.project_root.as_deref(),
                );
                let root = module.split("::").next().unwrap_or(module.as_str());
                let bare = if mikasa_syntax::builtin_imports::is_bare_utility(&raw) {
                    None
                } else {
                    mikasa_syntax::builtin_imports::bare_message(&raw)
                };
                if let Some(message) = bare {
                    self.result
                        .prepend_value(&format!("\n::core::compile_error!({message:?});\n"));
                } else if invalid_builtin
                    || (canonical.is_some()
                        && !mikasa_syntax::ext::is_stdlib(root)
                        && !Self::is_native_std_module(root))
                {
                    let message = if invalid_builtin {
                        mikasa_syntax::builtin_imports::unknown_message(&raw)
                    } else {
                        format!("{raw} requires Astra; select a supported backend from the library documentation")
                    };
                    self.result
                        .prepend_value(&format!("\n::core::compile_error!({message:?});\n"));
                } else if mikasa_syntax::ext::is_stdlib(root)
                    || mikasa_syntax::ext::is_stdlib(&module)
                {
                    // `cstd` is the deprecated name. Both spellings land on the
                    // one stdlib crate, which is aliased as `mika`.
                    if module == "cstd" {
                        let cut = self.result.value.len().saturating_sub(module.len());
                        self.result.value.truncate(cut);
                        self.result.append("mika", false);
                    }
                    for binding in &bindings {
                        self.result.mark_cstd_used(&binding.name);
                    }
                } else if Self::is_native_std_module(root) {
                    self.result.mark_std_module(root);
                    if root == portable_data::NAME
                        && (module != root
                            || !self.is_import_list
                            || bindings.is_empty()
                            || bindings.iter().any(|binding| {
                                !portable_data::EXPORTS.contains(&binding.name.as_str())
                            }))
                    {
                        self.result.prepend_value(
                            "\n::core::compile_error!(\"import named public functions from portable_data\");\n",
                        );
                    }
                    if let Some(library) = portable_std::module(root) {
                        if module != root
                            || !self.is_import_list
                            || bindings.is_empty()
                            || bindings
                                .iter()
                                .any(|binding| !library.exports.contains(&binding.name.as_str()))
                        {
                            self.result.prepend_value(&format!(
                                "\n::core::compile_error!(\"import named public functions from {root}\");\n"
                            ));
                        }
                    }
                    // `http`'s `Response::json()` returns a serde_json::Value;
                    // mark json usage so the main project gets the native
                    // `json`/`JsonValue` alias + serde_json dep and can use the
                    // returned value as Mikasa's native json type.
                    if root == "http" || root == "json" {
                        self.result.mark_json_usage();
                    }
                } else if !matches!(root, "std" | "core" | "alloc" | "crate" | "self" | "super")
                    && !module.contains("::")
                {
                    // A bare `from <crate>` that isn't std/cstd is a candidate
                    // external dependency. cforge drops it later if it turns out
                    // to be a sibling module (a copied `.rs`/`.crs`). Paths with
                    // `::` are local modules (`math::vec2`, `crate::ecs::world`).
                    self.result.mark_external_crate(root);
                }
                self.append(&module, AppendMode::ForceAppend);
                if !bindings.is_empty() {
                    if self.is_import_list {
                        self.append("::", AppendMode::ForceAppend);
                        self.append("{", AppendMode::ForceAppend);
                        self.append(
                            &bindings
                                .iter()
                                .map(|binding| binding.rust_spelling())
                                .collect::<Vec<_>>()
                                .join(", "),
                            AppendMode::ForceAppend,
                        );
                        self.append("}", AppendMode::ForceAppend);
                        self.is_import_list = false;
                    } else {
                        let var = bindings[0].name.clone();
                        self.append(" as", AppendMode::ForceAppendWithSpace);
                        self.append(&var, AppendMode::ForceAppend);
                    }
                }
                self.current_import_vars.clear();
                self.is_import_list = false;
                // Terminate the `use` at module level. The statement's own
                // newline terminator goes to `main()` (a harmless empty `;`
                // rustfmt drops); without this the `use` would fuse with the
                // next module item (`use foo::{Bar}pub fn …`).
                self.append(";", AppendMode::ForceAppend);
                self.seen_import = false;
                consumed += 1;
            } else {
                self.append(&self.value(), AppendMode::Append);
                consumed += 1;
            }
        }
        Consumed::consume(consumed)
    }

    /// Turn Mikasa import targets into Rust `use` paths.
    ///
    /// Supported forms:
    /// - `crate::math::vec2` / `super::foo` / `self::bar` (kept)
    /// - `math::vec2` (kept — crate-root module path)
    /// - `vec2` (bare sibling / external crate name)
    /// - `./math/vec2.crs` / `../ecs/world.crs` → `crate::…` or `super::…`
    fn normalize_import_path(
        raw: &str,
        source_path: Option<&std::path::Path>,
        project_root: Option<&std::path::Path>,
    ) -> String {
        let mut p = raw.trim().trim_matches('"').trim_matches('\'').to_string();
        if p.is_empty() {
            return p;
        }
        for ext in [".mika", ".crs", ".crm", ".rs", ".mui"] {
            if let Some(stripped) = p.strip_suffix(ext) {
                p = stripped.to_string();
                break;
            }
        }
        // Already a Rust-style path.
        if p.contains("::")
            || matches!(
                p.as_str(),
                "crate" | "super" | "self" | "std" | "core" | "alloc" | "cstd"
            )
            || (!p.contains('/') && !p.contains('\\') && !p.starts_with('.'))
        {
            return p.replace('\\', "/");
        }

        let norm = p.replace('\\', "/");

        // Resolve `./` / `../` file paths.
        if norm.starts_with("./") || norm.starts_with("../") {
            if let Some(src) = source_path {
                let base = src.parent().unwrap_or(src);
                if let Some(root) = project_root {
                    let joined = base.join(&norm);
                    // Prefer real filesystem resolution when paths exist.
                    if let (Ok(root_c), Ok(joined_c)) = (root.canonicalize(), joined.canonicalize())
                    {
                        if let Ok(rel) = joined_c.strip_prefix(&root_c) {
                            let segs: Vec<String> = rel
                                .iter()
                                .map(|s| s.to_string_lossy().into_owned())
                                .filter(|s| s != "." && s != ".." && !s.is_empty())
                                .collect();
                            if segs.is_empty() {
                                return "crate".to_string();
                            }
                            return format!("crate::{}", segs.join("::"));
                        }
                    }
                    // Logical resolve: walk from the source dir under root.
                    let mut stack: Vec<String> = base
                        .strip_prefix(root)
                        .unwrap_or(base)
                        .iter()
                        .map(|s| s.to_string_lossy().into_owned())
                        .filter(|s| !s.is_empty())
                        .collect();
                    for seg in norm.split('/') {
                        match seg {
                            "" | "." => {}
                            ".." => {
                                stack.pop();
                            }
                            other => stack.push(other.to_string()),
                        }
                    }
                    if stack.is_empty() {
                        return "crate".to_string();
                    }
                    return format!("crate::{}", stack.join("::"));
                }
            }
            // No source/root context — map `../` → `super::`, drop `./`.
            let mut parts: Vec<String> = Vec::new();
            for seg in norm.split('/') {
                match seg {
                    "" | "." => {}
                    ".." => parts.push("super".to_string()),
                    other => parts.push(other.to_string()),
                }
            }
            return parts.join("::");
        }

        // Project-absolute file path (`math/vec2`) → `crate::…`.
        let segs: Vec<&str> = norm
            .split('/')
            .filter(|s| !s.is_empty() && *s != ".")
            .collect();
        if segs.is_empty() {
            return "crate".to_string();
        }
        format!("crate::{}", segs.join("::"))
    }

    pub fn parse_regex(&mut self) -> Consumed {
        let mut consumed = 0;
        if self.kind() == TokenKind::Regex {
            if !self.result.has_required_import("regex") {
                self.result.add_required_import("regex");
            }
            let value = self.value();
            let var = "__regex__";
            let resolved_regex = value.trim_start_matches('/').trim_end_matches('/');
            self.append(
                &format!("{}::Regex::new(r\"{}\").unwrap()", var, resolved_regex),
                AppendMode::Append,
            );
            consumed += 1;
        }
        Consumed::consume(consumed)
    }

    pub fn parse_class_definition(&mut self) -> Consumed {
        // Detects "class Name ..."
        if self.value() == "class" && self.kind() == TokenKind::Keyword {
            let mut consumed = 1;

            let class_name = if let Some(tok) = self.select(self.current + consumed) {
                if tok.kind == TokenKind::Identifier {
                    consumed += 1;
                    tok.value.clone()
                } else {
                    return Consumed::consume(0);
                }
            } else {
                return Consumed::consume(0);
            };

            let mut generics = String::new();
            let mut unsupported_header = false;
            // Tuple/unit and field-only classes retain struct-style lowering.
            if let Some(next_tok) = self.select(self.current + consumed) {
                let is_generic = next_tok.kind == TokenKind::AngleStart
                    || (next_tok.kind == TokenKind::Operator && next_tok.value == "<");
                let is_tuple_or_unit = matches!(
                    next_tok.kind,
                    TokenKind::ParenthesesStart
                        | TokenKind::ParametersStart
                        | TokenKind::Semicolon
                        | TokenKind::Newline
                );
                if is_generic {
                    // Only route plain type parameters through the inline-member
                    // lowerer. Other declarations retain the struct parser.
                    let mut cursor = consumed + 1;
                    let mut names = Vec::new();
                    let mut depth = 1usize;
                    let mut expect_name = true;
                    while depth > 0 {
                        let Some(t) = self.select(self.current + cursor) else {
                            return self.parse_struct_or_class_fields(true);
                        };
                        cursor += 1;
                        if t.kind == TokenKind::Newline {
                            continue;
                        }
                        match t.value.as_str() {
                            "<" => {
                                depth += 1;
                                unsupported_header = true;
                            }
                            ">" => {
                                depth -= 1;
                            }
                            "," if !expect_name => expect_name = true,
                            _ if expect_name && t.kind == TokenKind::Identifier => {
                                names.push(t.value.clone());
                                expect_name = false;
                            }
                            _ => unsupported_header = true,
                        }
                    }
                    unsupported_header |= names.is_empty();
                    while self.select(self.current + cursor).map(|t| t.kind)
                        == Some(TokenKind::Newline)
                    {
                        cursor += 1;
                    }
                    if self.select(self.current + cursor).map(|t| t.kind)
                        != Some(TokenKind::BraceStart)
                    {
                        return self.parse_struct_or_class_fields(true);
                    }
                    generics = format!("<{}>", names.join(", "));
                    consumed = cursor;
                } else if is_tuple_or_unit {
                    return self.parse_struct_or_class_fields(true);
                }
            }

            let mut brace_count = 0;
            let mut class_tokens = Vec::new();
            // first, advances until it finds the first '{'
            while let Some(tok) = self.select(self.current + consumed) {
                consumed += 1;
                if tok.kind == TokenKind::BraceStart {
                    brace_count = 1;
                    class_tokens.push(tok.clone());
                    break;
                }
            }
            // Now collects until all braces are closed
            while brace_count > 0 {
                if let Some(tok) = self.select(self.current + consumed) {
                    consumed += 1;
                    match tok.kind {
                        TokenKind::BraceStart => brace_count += 1,
                        TokenKind::BraceEnd => brace_count -= 1,
                        _ => {}
                    }
                    class_tokens.push(tok.clone());
                } else {
                    break;
                }
            }

            // Check whether `class_tokens` contains an inline constructor `ClassName(...)`
            // or inline method `RetType method_name(...) { ... }`. If not (it is a
            // field-only class), delegate to `parse_struct_or_class_fields(true)` so
            // complex field types (`Vec<T>`, `Option<...>`, `pub`, etc.) and external
            // `#[derive(...)]` attributes work identically to `struct` (with `pub` by default).
            let has_inline_ctor_or_methods = {
                let inner = if class_tokens.len() >= 2 {
                    &class_tokens[1..class_tokens.len() - 1]
                } else {
                    &[][..]
                };
                inner.windows(2).any(|w| {
                    w[0].kind == TokenKind::Identifier && w[1].kind == TokenKind::ParenthesesStart
                })
            };
            let has_observers = class_tokens
                .iter()
                .any(|t| matches!(old_names::word(&t.value), "will_set" | "did_set"));
            if !has_inline_ctor_or_methods && !has_observers {
                return self.parse_struct_or_class_fields(true);
            }

            if unsupported_header {
                self.pending_pub = false;
                self.append("compile_error!(\"inline class members require plain type parameters, e.g. class Pair<A, B>\");", AppendMode::ForceAppendWithSpace);
                return Consumed::consume(consumed.try_into().unwrap());
            }

            self.current_class = Some(class_name.clone());
            self.is_inside_class = true;
            self.pending_pub = false;

            // Processes members and appends the generated Rust code at MODULE
            // level (like structs/functions) — not inside main() — so sibling
            // functions can reference the class type. ForceAppend routes to
            // the module stream.
            let parsed = self.process_class_members(&class_tokens, &class_name, &generics);
            self.append(&parsed, AppendMode::ForceAppendWithSpace);

            // reset
            self.is_inside_class = false;
            self.current_class = None;
            return Consumed::consume(consumed.try_into().unwrap());
        }

        Consumed::consume(0)
    }

    /// `actor Name { fields…; methods… }` → `Arc<Mutex<Inner>>` wrapper with
    /// `&self` methods that lock internally (no tokio).
    pub fn parse_actor_definition(&mut self) -> Consumed {
        if self.value() != "actor" || self.kind() != TokenKind::Keyword {
            return Consumed::consume(0);
        }
        let mut consumed = 1;
        let actor_name = if let Some(tok) = self.select(self.current + consumed) {
            if tok.kind == TokenKind::Identifier {
                consumed += 1;
                tok.value.clone()
            } else {
                return Consumed::consume(0);
            }
        } else {
            return Consumed::consume(0);
        };

        let mut brace_count = 0;
        let mut body_tokens = Vec::new();
        while let Some(tok) = self.select(self.current + consumed) {
            consumed += 1;
            if tok.kind == TokenKind::BraceStart {
                brace_count = 1;
                body_tokens.push(tok.clone());
                break;
            }
        }
        while brace_count > 0 {
            if let Some(tok) = self.select(self.current + consumed) {
                consumed += 1;
                match tok.kind {
                    TokenKind::BraceStart => brace_count += 1,
                    TokenKind::BraceEnd => brace_count -= 1,
                    _ => {}
                }
                body_tokens.push(tok.clone());
            } else {
                break;
            }
        }

        let rust = self.process_actor_members(&body_tokens, &actor_name);
        self.append(&rust, AppendMode::ForceAppendWithSpace);
        Consumed::consume(consumed.try_into().unwrap_or(0))
    }

    fn process_actor_members(&mut self, body: &[Token], actor_name: &str) -> String {
        let tokens: Vec<&Token> = body.iter().collect();
        if tokens.len() < 2 {
            return String::new();
        }
        let inner = &tokens[1..tokens.len() - 1];
        let inner_name = format!("{}Inner", actor_name);

        // Fields: same scan as class until first `func`.
        let mut fields: Vec<(String, String)> = Vec::new();
        let mut i = 0;
        while i < inner.len() {
            while i < inner.len()
                && matches!(
                    inner[i].kind,
                    TokenKind::Newline | TokenKind::Comment | TokenKind::DocComment
                )
            {
                i += 1;
            }
            if i >= inner.len() || inner[i].value == "func" {
                break;
            }
            let field_start = if inner[i].value == "pub" { i + 1 } else { i };
            if field_start + 2 >= inner.len() {
                break;
            }
            let a = &inner[field_start];
            let b = &inner[field_start + 1];
            let is_colon =
                (b.kind == TokenKind::Operator || b.kind == TokenKind::Colon) && b.value == ":";
            if a.kind == TokenKind::Identifier && is_colon {
                let mut j = field_start + 2;
                let mut angle_depth = 0usize;
                let mut paren_depth = 0usize;
                let mut bracket_depth = 0usize;
                let mut type_toks: Vec<&Token> = Vec::new();
                while j < inner.len() {
                    let tt = inner[j];
                    if angle_depth == 0 && paren_depth == 0 && bracket_depth == 0 {
                        if matches!(
                            tt.kind,
                            TokenKind::Newline
                                | TokenKind::Comment
                                | TokenKind::DocComment
                                | TokenKind::Comma
                                | TokenKind::Semicolon
                                | TokenKind::BraceEnd
                        ) || tt.value == ","
                            || tt.value == ";"
                            || tt.value == "func"
                        {
                            break;
                        }
                    }
                    match tt.value.as_str() {
                        "<" => angle_depth += 1,
                        ">" => angle_depth = angle_depth.saturating_sub(1),
                        "(" => paren_depth += 1,
                        ")" => paren_depth = paren_depth.saturating_sub(1),
                        "[" => bracket_depth += 1,
                        "]" => bracket_depth = bracket_depth.saturating_sub(1),
                        _ => {}
                    }
                    type_toks.push(tt);
                    j += 1;
                }
                if type_toks.is_empty() {
                    break;
                }
                let raw_type = Self::join_type_tokens(&type_toks);
                let (rtype, _) = utils::convert_type_with_marking(&raw_type);
                fields.push((a.value.clone(), rtype));
                i = j;
                if i < inner.len() && (inner[i].value == "," || inner[i].value == ";") {
                    i += 1;
                }
            } else {
                break;
            }
        }

        let mut output = String::new();
        let want_codable = self.pending_codable;
        if want_codable {
            self.pending_codable = false;
            self.result.mark_codable_usage();
            output.push_str("#[derive(Serialize, Deserialize, Clone, Debug)]\n");
        } else {
            output.push_str("#[derive(Clone, Debug)]\n");
        }
        output.push_str(&format!("struct {} {{\n", inner_name));
        for (n, t) in &fields {
            output.push_str(&format!("    {}: {},\n", n, t));
        }
        output.push_str("}\n\n");

        output.push_str("#[derive(Clone)]\n");
        output.push_str(&format!("pub struct {} {{\n", actor_name));
        output.push_str(&format!(
            "    inner: std::sync::Arc<std::sync::Mutex<{}>>,\n",
            inner_name
        ));
        output.push_str("}\n\n");

        output.push_str(&format!("impl {} {{\n", actor_name));
        // `new` from fields
        let params: Vec<String> = fields
            .iter()
            .map(|(n, t)| format!("{}: {}", n, t))
            .collect();
        let inits: Vec<String> = fields.iter().map(|(n, _)| n.clone()).collect();
        output.push_str(&format!(
            "    pub fn new({}) -> Self {{\n",
            params.join(", ")
        ));
        output.push_str(&format!(
            "        Self {{ inner: std::sync::Arc::new(std::sync::Mutex::new({} {{ {} }})) }}\n",
            inner_name,
            inits.join(", ")
        ));
        output.push_str("    }\n");

        // Methods: `func Ret name(self, ...) { body }`
        let mut k = i;
        while k < inner.len() {
            while k < inner.len()
                && matches!(
                    inner[k].kind,
                    TokenKind::Newline | TokenKind::Comment | TokenKind::DocComment
                )
            {
                k += 1;
            }
            if k >= inner.len() {
                break;
            }
            if inner[k].value != "func" {
                k += 1;
                continue;
            }
            k += 1; // skip func
                    // Return type tokens until name(
            let mut m = k;
            let mut a_depth = 0usize;
            let mut p_depth = 0usize;
            let mut ret_end = k;
            let mut name = String::new();
            let mut pstart = None;
            while m + 1 < inner.len() {
                if a_depth == 0
                    && p_depth == 0
                    && inner[m].kind == TokenKind::Identifier
                    && matches!(
                        inner[m + 1].kind,
                        TokenKind::ParenthesesStart | TokenKind::ParametersStart
                    )
                {
                    ret_end = m;
                    name = inner[m].value.clone();
                    pstart = Some(m + 1);
                    break;
                }
                match inner[m].value.as_str() {
                    "<" => a_depth += 1,
                    ">" => a_depth = a_depth.saturating_sub(1),
                    "(" => p_depth += 1,
                    ")" => p_depth = p_depth.saturating_sub(1),
                    _ => {}
                }
                m += 1;
            }
            let Some(ps) = pstart else {
                k += 1;
                continue;
            };
            let ret_raw = Self::join_type_tokens(&inner[k..ret_end]);
            let (rust_ret, _) = if ret_raw.is_empty() || ret_raw == "void" {
                ("()".to_string(), None)
            } else {
                utils::convert_type_with_marking(&ret_raw)
            };

            // Params (skip bare `self`)
            let mut params_out = Vec::new();
            let mut param_names = Vec::new();
            let mut idx = ps + 1;
            let mut depth = 1usize;
            let mut cur: Vec<&Token> = Vec::new();
            while idx < inner.len() && depth > 0 {
                let t = inner[idx];
                if matches!(
                    t.kind,
                    TokenKind::ParenthesesStart | TokenKind::ParametersStart
                ) {
                    depth += 1;
                    cur.push(t);
                } else if matches!(t.kind, TokenKind::ParenthesesEnd | TokenKind::ParametersEnd) {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    cur.push(t);
                } else if depth == 1 && t.value == "," {
                    Self::flush_actor_param(&cur, &mut params_out, &mut param_names);
                    cur.clear();
                } else if !matches!(
                    t.kind,
                    TokenKind::Newline | TokenKind::Comment | TokenKind::DocComment
                ) {
                    cur.push(t);
                }
                idx += 1;
            }
            if !cur.is_empty() {
                Self::flush_actor_param(&cur, &mut params_out, &mut param_names);
            }
            // find body
            while idx < inner.len() && inner[idx].kind != TokenKind::BraceStart {
                idx += 1;
            }
            if idx >= inner.len() {
                break;
            }
            let mut body_toks = Vec::new();
            let mut bdepth = 1;
            idx += 1;
            while idx < inner.len() && bdepth > 0 {
                let tt = &inner[idx];
                if tt.kind == TokenKind::BraceStart {
                    bdepth += 1;
                } else if tt.kind == TokenKind::BraceEnd {
                    bdepth -= 1;
                }
                if bdepth > 0 {
                    body_toks.push((*tt).clone());
                }
                idx += 1;
            }
            let mut body_str = Self::lower_method_body(body_toks, &param_names);
            // Route field access through the lock guard.
            body_str = body_str.replace("self.", "__g.");

            let sig = if params_out.is_empty() {
                String::new()
            } else {
                format!(", {}", params_out.join(", "))
            };
            output.push_str(&format!(
                "    pub fn {}(&self{}) -> {} {{\n",
                name, sig, rust_ret
            ));
            output.push_str("        let mut __g = self.inner.lock().unwrap();\n");
            output.push_str(&body_str);
            if !body_str.trim_end().ends_with('}') && rust_ret != "()" {
                // lower_method_body usually includes statements; ensure newline
            }
            output.push_str("\n    }\n");
            k = idx;
        }

        output.push_str("}\n\n");
        output
    }

    fn extract_will_did(body: &[&Token]) -> (Option<String>, Option<String>) {
        let mut will = None;
        let mut did = None;
        let mut i = 0usize;
        while i < body.len() {
            if matches!(
                body[i].kind,
                TokenKind::Newline
                    | TokenKind::Comment
                    | TokenKind::DocComment
                    | TokenKind::Whitespace
            ) {
                i += 1;
                continue;
            }
            let kind = old_names::word(&body[i].value);
            if matches!(kind, "will_set" | "did_set") {
                let mut j = i + 1;
                while j < body.len()
                    && matches!(
                        body[j].kind,
                        TokenKind::Newline
                            | TokenKind::Comment
                            | TokenKind::DocComment
                            | TokenKind::Whitespace
                    )
                {
                    j += 1;
                }
                if j < body.len() && body[j].kind == TokenKind::BraceStart {
                    let open = j;
                    let mut depth = 1usize;
                    j += 1;
                    let start = j;
                    while j < body.len() && depth > 0 {
                        match body[j].kind {
                            TokenKind::BraceStart => depth += 1,
                            TokenKind::BraceEnd => depth -= 1,
                            _ => {}
                        }
                        if depth > 0 {
                            j += 1;
                        }
                    }
                    let src: String = body[start..j]
                        .iter()
                        .filter(|t| {
                            !matches!(
                                t.kind,
                                TokenKind::Comment | TokenKind::DocComment | TokenKind::Whitespace
                            )
                        })
                        .map(|t| t.value.clone())
                        .collect::<Vec<_>>()
                        .join(" ");
                    if kind == "will_set" {
                        will = Some(src);
                    } else {
                        did = Some(src);
                    }
                    let _ = open;
                    i = if j < body.len() { j + 1 } else { j };
                    continue;
                }
            }
            i += 1;
        }
        (will, did)
    }

    fn flush_actor_param(arg: &[&Token], params: &mut Vec<String>, param_names: &mut Vec<String>) {
        if arg.is_empty() {
            return;
        }
        // Skip bare `self` / `&self` / `mut self`
        if arg.iter().any(|t| t.value == "self") && !arg.iter().any(|t| t.value == ":") {
            return;
        }
        if let Some(colon_pos) = arg.iter().position(|t| t.value == ":") {
            let lhs = arg[..colon_pos]
                .iter()
                .map(|t| t.value.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            let raw_ty = Self::join_type_tokens(&arg[colon_pos + 1..]);
            let (ptype, _) = utils::convert_type_with_marking(&raw_ty);
            for t in &arg[..colon_pos] {
                if t.kind == TokenKind::Identifier || t.kind == TokenKind::Param {
                    if t.value != "mut" {
                        param_names.push(t.value.clone());
                    }
                }
            }
            params.push(format!("{}: {}", lhs.trim(), ptype));
        }
    }

    fn join_type_tokens(toks: &[&Token]) -> String {
        let mut s = String::new();
        for (idx, t) in toks.iter().enumerate() {
            let v = t.value.as_str();
            if idx > 0 {
                let prev = toks[idx - 1].value.as_str();
                let need_space = matches!(prev, "mut" | "const" | "dyn" | "impl" | "pub" | ",")
                    || prev.starts_with('\'')
                    || (prev == "&" && v == "mut");
                if need_space && !s.ends_with(' ') {
                    s.push(' ');
                }
            }
            s.push_str(v);
        }
        s
    }

    /// Explicit adjacent derives replace automatic structural derives, even
    /// when visibility/codable modifiers separate the attribute from the item.
    fn preceding_derives(&self) -> Option<Vec<String>> {
        let mut found = false;
        let mut names = Vec::new();
        for token in self.tokens[..self.current].iter().rev() {
            match token.kind {
                TokenKind::Newline
                | TokenKind::Whitespace
                | TokenKind::Comment
                | TokenKind::DocComment => continue,
                TokenKind::Attribute => {
                    if let Some(parsed) = mikasa_syntax::derives::names(&token.value) {
                        found = true;
                        // Preserve malformed attributes in output so Rust emits its
                        // diagnostic; do not append a competing automatic derive.
                        if let Ok(parsed) = parsed {
                            names.extend(parsed);
                        }
                    }
                }
                _ if matches!(token.value.as_str(), "pub" | "public" | "codable") => continue,
                _ => break,
            }
        }
        found.then_some(names)
    }

    fn has_preceding_derive(&self) -> bool {
        self.preceding_derives().is_some()
    }

    /// Codable still guarantees both serde traits when explicit ordinary
    /// derives replace defaults. Avoid duplicate impls for explicitly
    /// requested serde derives (including qualified paths).
    fn missing_codable_derives(&self) -> String {
        let requested = self.preceding_derives().unwrap_or_default();
        let missing: Vec<_> = ["Serialize", "Deserialize"]
            .into_iter()
            .filter(|name| {
                !requested.iter().any(|path| {
                    path == name
                        || path.strip_prefix("serde::") == Some(*name)
                        || path.strip_prefix("::serde::") == Some(*name)
                })
            })
            .collect();
        if missing.is_empty() {
            String::new()
        } else {
            format!("#[derive({})]\n", missing.join(", "))
        }
    }

    fn process_class_members(
        &mut self,
        class_tokens: &[Token],
        class_name: &str,
        generics: &str,
    ) -> String {
        // Keep newlines so method bodies still get statement boundaries when
        // lowered through the sub-parser. Field/ctor/method-head scans skip
        // them explicitly.
        let tokens: Vec<&Token> = class_tokens.iter().collect();
        if tokens.len() < 2 {
            return String::new();
        }
        let inner = &tokens[1..tokens.len() - 1];

        let mut output = String::new();
        let mut fields: Vec<(String, String, Option<String>, Option<String>)> = Vec::new();

        // Collect the fields (supporting generic types like `Option<StaticStr>`,
        // `Vec<PropDef>`, `&'static str`, tuples, etc.) until the first method/ctor.
        let mut i = 0;
        while i < inner.len() {
            while i < inner.len()
                && matches!(
                    inner[i].kind,
                    TokenKind::Newline | TokenKind::Comment | TokenKind::DocComment
                )
            {
                i += 1;
            }
            if i >= inner.len() {
                break;
            }
            if matches!(inner[i].value.as_str(), "func" | "static" | "unsafe") {
                break;
            }
            if inner[i].value == "pub"
                && i + 1 < inner.len()
                && matches!(inner[i + 1].value.as_str(), "func" | "static" | "unsafe")
            {
                break;
            }
            let field_start = if inner[i].value == "pub" { i + 1 } else { i };
            if field_start + 2 >= inner.len() {
                break;
            }
            let a = &inner[field_start];
            let b = &inner[field_start + 1];
            let is_colon =
                (b.kind == TokenKind::Operator || b.kind == TokenKind::Colon) && b.value == ":";
            if a.kind == TokenKind::Identifier && is_colon {
                let mut j = field_start + 2;
                let mut angle_depth = 0usize;
                let mut paren_depth = 0usize;
                let mut bracket_depth = 0usize;
                let mut type_toks: Vec<&Token> = Vec::new();
                while j < inner.len() {
                    let tt = inner[j];
                    if angle_depth == 0 && paren_depth == 0 && bracket_depth == 0 {
                        // Observer block starts with `{` after the type.
                        if tt.kind == TokenKind::BraceStart {
                            break;
                        }
                        if matches!(
                            tt.kind,
                            TokenKind::Newline
                                | TokenKind::Comment
                                | TokenKind::DocComment
                                | TokenKind::Comma
                                | TokenKind::Semicolon
                                | TokenKind::BraceEnd
                        ) || tt.value == ","
                            || tt.value == ";"
                        {
                            break;
                        }
                    }
                    match tt.value.as_str() {
                        "<" => angle_depth += 1,
                        ">" => angle_depth = angle_depth.saturating_sub(1),
                        "(" => paren_depth += 1,
                        ")" => paren_depth = paren_depth.saturating_sub(1),
                        "[" => bracket_depth += 1,
                        "]" => bracket_depth = bracket_depth.saturating_sub(1),
                        _ => {}
                    }
                    type_toks.push(tt);
                    j += 1;
                }
                if type_toks.is_empty() {
                    break;
                }
                let raw_type = Self::join_type_tokens(&type_toks);
                // Optional `will_set` / `did_set` observer block.
                let mut will_set: Option<String> = None;
                let mut did_set: Option<String> = None;
                if j < inner.len() && inner[j].kind == TokenKind::BraceStart {
                    let open = j;
                    let mut depth = 1usize;
                    j += 1;
                    let body_start = j;
                    while j < inner.len() && depth > 0 {
                        match inner[j].kind {
                            TokenKind::BraceStart => depth += 1,
                            TokenKind::BraceEnd => depth -= 1,
                            _ => {}
                        }
                        if depth > 0 {
                            j += 1;
                        }
                    }
                    let body = &inner[body_start..j];
                    let (w, d) = Self::extract_will_did(body);
                    will_set = w;
                    did_set = d;
                    if j < inner.len() && inner[j].kind == TokenKind::BraceEnd {
                        j += 1;
                    }
                    let _ = open;
                }
                fields.push((a.value.clone(), raw_type, will_set, did_set));
                i = j;
                if i < inner.len() && (inner[i].value == "," || inner[i].value == ";") {
                    i += 1;
                }
            } else {
                break;
            }
        }

        // Build the struct (Mikasa `class` lowers to a Rust struct + impl).
        // Clone/Debug always unless the user already supplied `#[derive(...)]`.
        // Observed fields store as `__name` and expose getter/setter methods.
        let rust_fields: Vec<(String, String, Option<String>, Option<String>)> = fields
            .iter()
            .map(|(n, t, w, d)| {
                let (rtype, _) = utils::convert_type_with_marking(t);
                (n.clone(), rtype, w.clone(), d.clone())
            })
            .collect();
        let want_codable = self.pending_codable;
        if want_codable {
            self.pending_codable = false;
            self.result.mark_codable_usage();
            self.result.record_codable_type(class_name);
        }
        if !self.has_preceding_derive() {
            let all_copy = rust_fields
                .iter()
                .all(|(_, t, _, _)| Self::type_is_copyish(t));
            if want_codable {
                if all_copy {
                    output.push_str(
                        "#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]\n",
                    );
                } else {
                    output.push_str("#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]\n");
                }
            } else if all_copy {
                output.push_str("#[derive(Clone, Copy, Debug, PartialEq)]\n");
            } else if rust_fields
                .iter()
                .all(|(_, t, _, _)| Self::type_is_clone_debug_safe(t))
            {
                output.push_str("#[derive(Clone, Debug, PartialEq)]\n");
            }
        } else if want_codable {
            output.push_str(&self.missing_codable_derives());
        }
        output.push_str(&format!("pub struct {}{} {{\n", class_name, generics));
        for (n, t, w, d) in &rust_fields {
            let storage = if w.is_some() || d.is_some() {
                format!("__{}", n)
            } else {
                n.clone()
            };
            output.push_str(&format!("    pub {}: {},\n", storage, t));
        }
        output.push_str("}\n\n");

        // Build the constructor (only classic `ClassName(...)` at member level)
        output.push_str(&format!("impl{} {}{} {{\n", generics, class_name, generics));
        let mut had_ctor = false;
        if let Some(pos) = inner.iter().enumerate().position(|(idx, t)| {
            t.kind == TokenKind::Identifier
                && t.value == class_name
                && inner.get(idx + 1).map(|n| n.kind) == Some(TokenKind::ParenthesesStart)
                && (idx == 0
                    || matches!(
                        inner[idx - 1].kind,
                        TokenKind::Newline | TokenKind::Comment | TokenKind::DocComment
                    )
                    || inner[idx - 1].value == "pub")
        }) {
            had_ctor = true;
            if pos + 1 < inner.len() && inner[pos + 1].kind == TokenKind::ParenthesesStart {
                // coleta params
                let mut params = Vec::new();
                let mut j = pos + 2;
                while j + 2 < inner.len()
                    && (inner[j].kind == TokenKind::Param || inner[j].kind == TokenKind::Identifier)
                {
                    let pname = inner[j].value.clone();
                    let sep = &inner[j + 1];
                    let ptyp = &inner[j + 2];
                    let ok_sep = (sep.kind == TokenKind::Operator || sep.kind == TokenKind::Colon)
                        && sep.value == ":";
                    // A type can be a ParamType (`String`, `Vec<..>`), a
                    // primitive Keyword (`i32`, `f64`, `bool`), or a plain
                    // Identifier (a user type). Accept all and normalise via
                    // convert_type (e.g. `int` -> `i64`).
                    let is_type = matches!(
                        ptyp.kind,
                        TokenKind::ParamType | TokenKind::Keyword | TokenKind::Identifier
                    );
                    if ok_sep && is_type {
                        let (rtype, _) = utils::convert_type_with_marking(&ptyp.value);
                        params.push((pname.clone(), rtype));
                        j += 3;
                        if j < inner.len() && inner[j].value == "," {
                            j += 1;
                        }
                    } else {
                        break;
                    }
                }

                // Jump to the first '{'
                while j < inner.len() && inner[j].kind != TokenKind::BraceStart {
                    j += 1;
                }
                if j >= inner.len() {
                    return output;
                }

                // Extract the assignments
                let mut assigns = Vec::new();

                // Initialize for the class body analysis
                let mut bi: usize = j + 1;
                while bi < inner.len() {
                    let t0 = &inner[bi];
                    if t0.kind == TokenKind::BraceEnd {
                        break;
                    }
                    // detecta "self . campo ="
                    if t0.kind == TokenKind::Keyword
                        && t0.value == "self"
                        && bi + 3 < inner.len()
                        && inner[bi + 1].kind == TokenKind::Dot
                        && inner[bi + 2].kind == TokenKind::Identifier
                        && inner[bi + 3].value == "="
                    {
                        let field = inner[bi + 2].value.clone();
                        // Collect all tokens until the end of the statement or block
                        let mut expr_tokens = Vec::new();
                        let mut xi = bi + 4;

                        while xi < inner.len() {
                            let tt = &inner[xi];
                            // Statement / block end (newline tokens often carry `;`)
                            if tt.kind == TokenKind::Newline
                                || tt.kind == TokenKind::BraceEnd
                                || tt.value == ";"
                            {
                                break;
                            }
                            // Found new assignment
                            if tt.kind == TokenKind::Keyword
                                && tt.value == "self"
                                && xi + 3 < inner.len()
                                && inner[xi + 1].kind == TokenKind::Dot
                                && inner[xi + 2].kind == TokenKind::Identifier
                                && inner[xi + 3].value == "="
                            {
                                break;
                            }

                            expr_tokens.push(tt.value.clone());
                            xi += 1;
                        }

                        let expr = expr_tokens.join(" ").trim().to_string();
                        assigns.push((field, expr));
                        bi = xi;
                        continue;
                    }

                    bi += 1;
                }

                // Generate the constructor signature
                let sig = params
                    .iter()
                    .map(|(n, t)| format!("{}: {}", n, t))
                    .collect::<Vec<_>>()
                    .join(", ");

                // Initialize the fields (observed props store as `__name`)
                let init = rust_fields
                    .iter()
                    .map(|(field_name, _, w, d)| {
                        let storage = if w.is_some() || d.is_some() {
                            format!("__{}", field_name)
                        } else {
                            field_name.clone()
                        };
                        if let Some((_, expr)) = assigns.iter().find(|(f, _)| f == field_name) {
                            // Ctor assigns skip observers — write storage directly.
                            let expr = expr.replace(
                                &format!("self.{}", field_name),
                                &format!("self.{}", storage),
                            );
                            format!("{}: {}", storage, expr)
                        } else if let Some((param_name, _)) =
                            params.iter().find(|(n, _)| n == field_name)
                        {
                            format!("{}: {}", storage, param_name)
                        } else {
                            format!("{}: Default::default()", storage)
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(", ");

                output.push_str(&format!("    pub fn new({}) -> Self {{\n", sig));
                output.push_str(&format!("        Self {{ {} }}\n", init));
                output.push_str("    }\n\n");
            }
        }
        if !had_ctor
            && rust_fields
                .iter()
                .any(|(_, _, w, d)| w.is_some() || d.is_some())
        {
            let params: Vec<String> = rust_fields
                .iter()
                .map(|(n, t, _, _)| format!("{}: {}", n, t))
                .collect();
            let inits: Vec<String> = rust_fields
                .iter()
                .map(|(n, _, w, d)| {
                    let storage = if w.is_some() || d.is_some() {
                        format!("__{}", n)
                    } else {
                        n.clone()
                    };
                    format!("{}: {}", storage, n)
                })
                .collect();
            output.push_str(&format!(
                "    pub fn new({}) -> Self {{\n",
                params.join(", ")
            ));
            output.push_str(&format!("        Self {{ {} }}\n", inits.join(", ")));
            output.push_str("    }\n\n");
        }

        // Property observers → getter + setter
        for (name, ty, will, did) in &rust_fields {
            if will.is_none() && did.is_none() {
                continue;
            }
            let storage = format!("__{}", name);
            // Observers written before the names were snake_case keep the ones they read.
            let named = |old: &'static str, new: &'static str| {
                let used = will.iter().chain(did).any(|body| body.contains(old));
                if used {
                    old
                } else {
                    new
                }
            };
            let new_value = named("newValue", "new_value");
            let old_value = named("oldValue", "old_value");
            output.push_str(&format!(
                "    pub fn {}(&self) -> {} {{ self.{} }}\n",
                name, ty, storage
            ));
            output.push_str(&format!(
                "    pub fn set_{}(&mut self, {}: {}) {{\n",
                name, new_value, ty
            ));
            output.push_str(&format!("        let {} = self.{};\n", old_value, storage));
            if let Some(w) = will {
                output.push_str("        {\n");
                output.push_str(w);
                output.push_str("\n        }\n");
            }
            output.push_str(&format!("        self.{} = {};\n", storage, new_value));
            if let Some(d) = did {
                output.push_str("        {\n");
                output.push_str(d);
                output.push_str("\n        }\n");
            }
            output.push_str("    }\n\n");
        }

        // Methods:
        //   1) `func RetType name(params) { body }` (explicit `func`: associated unless `self` is in params)
        //   2) Classic `RetType name(params) { body }` or `static RetType name(...)`
        let mut k = 0;
        while k + 2 < inner.len() {
            while k < inner.len()
                && matches!(
                    inner[k].kind,
                    TokenKind::Newline | TokenKind::Comment | TokenKind::DocComment
                )
            {
                k += 1;
            }
            if k + 2 >= inner.len() {
                break;
            }
            let mut scan = k;
            let mut is_static = false;
            let mut is_explicit_func = false;
            while scan < inner.len() {
                let tv = inner[scan].value.as_str();
                if tv == "pub" || tv == "unsafe" {
                    scan += 1;
                } else if tv == "static" {
                    is_static = true;
                    scan += 1;
                } else if tv == "func" {
                    is_explicit_func = true;
                    scan += 1;
                    break;
                } else {
                    break;
                }
            }

            let mut ret_type_raw = String::new();
            let mut name_opt: Option<String> = None;
            let mut pstart_idx: Option<usize> = None;

            if is_explicit_func {
                let mut m = scan;
                let mut a_depth = 0usize;
                let mut p_depth = 0usize;
                let mut b_depth = 0usize;
                while m + 1 < inner.len() {
                    if a_depth == 0
                        && p_depth == 0
                        && b_depth == 0
                        && inner[m].kind == TokenKind::Identifier
                        && matches!(
                            inner[m + 1].kind,
                            TokenKind::ParenthesesStart | TokenKind::ParametersStart
                        )
                    {
                        ret_type_raw = Self::join_type_tokens(&inner[scan..m]);
                        name_opt = Some(inner[m].value.clone());
                        pstart_idx = Some(m + 1);
                        break;
                    }
                    match inner[m].value.as_str() {
                        "<" => a_depth += 1,
                        ">" => a_depth = a_depth.saturating_sub(1),
                        "(" => p_depth += 1,
                        ")" => p_depth = p_depth.saturating_sub(1),
                        "[" => b_depth += 1,
                        "]" => b_depth = b_depth.saturating_sub(1),
                        _ => {}
                    }
                    if inner[m].kind == TokenKind::BraceStart {
                        break;
                    }
                    m += 1;
                }
            } else if scan + 2 < inner.len() {
                let return_type = &inner[scan];
                let name_t = &inner[scan + 1];
                let pstart = &inner[scan + 2];
                let valid_return_type = return_type.kind == TokenKind::Identifier
                    || return_type.kind == TokenKind::ParamType
                    || return_type.kind == TokenKind::Keyword;
                if valid_return_type
                    && name_t.kind == TokenKind::Identifier
                    && name_t.value != class_name
                    && pstart.kind == TokenKind::ParenthesesStart
                {
                    ret_type_raw = return_type.value.clone();
                    name_opt = Some(name_t.value.clone());
                    pstart_idx = Some(scan + 2);
                }
            }

            let (Some(method_name), Some(pstart_i)) = (name_opt, pstart_idx) else {
                k += 1;
                continue;
            };

            // Collect declared params between `(` and the matching `)`.
            let mut params: Vec<String> = Vec::new();
            let mut param_names: Vec<String> = Vec::new();
            let mut receiver: Option<&'static str> = None;
            let mut idx = pstart_i + 1;
            let mut param_paren_depth = 1usize;
            let mut angle_depth = 0usize;
            let mut bracket_depth = 0usize;
            let mut cur_arg: Vec<&Token> = Vec::new();

            let flush_arg = |arg: &[&Token],
                             params: &mut Vec<String>,
                             param_names: &mut Vec<String>,
                             receiver: &mut Option<&'static str>| {
                if arg.is_empty() {
                    return;
                }
                if arg.iter().any(|t| t.value == "self") && !arg.iter().any(|t| t.value == ":") {
                    let has_ref = arg.iter().any(|t| t.value == "&");
                    let has_mut = arg.iter().any(|t| t.value == "mut");
                    *receiver = Some(if has_ref && has_mut {
                        "&mut self"
                    } else if has_mut {
                        if is_explicit_func {
                            "mut self"
                        } else {
                            "&mut self"
                        }
                    } else if has_ref {
                        "&self"
                    } else {
                        "self"
                    });
                    return;
                }
                if let Some(colon_pos) = arg.iter().position(|t| t.value == ":") {
                    let is_mut_param = arg[..colon_pos].iter().any(|t| t.value == "mut");
                    if is_mut_param {
                        for t in &arg[..colon_pos] {
                            if t.kind == TokenKind::Identifier
                                || (t.kind == TokenKind::Param && t.value != "mut")
                            {
                                param_names.push(t.value.clone());
                            }
                        }
                    }
                    let lhs = arg[..colon_pos]
                        .iter()
                        .map(|t| t.value.as_str())
                        .collect::<Vec<_>>()
                        .join(" ");
                    let raw_ty = Self::join_type_tokens(&arg[colon_pos + 1..]);
                    let (ptype, _) = utils::convert_type_with_marking(&raw_ty);
                    params.push(format!("{}: {}", lhs.trim(), ptype));
                }
            };

            while idx < inner.len() {
                let t = inner[idx];
                if matches!(
                    t.kind,
                    TokenKind::ParenthesesStart | TokenKind::ParametersStart
                ) || t.value == "("
                {
                    param_paren_depth += 1;
                    cur_arg.push(t);
                    idx += 1;
                    continue;
                }
                if matches!(t.kind, TokenKind::ParenthesesEnd | TokenKind::ParametersEnd)
                    || t.value == ")"
                {
                    param_paren_depth -= 1;
                    if param_paren_depth == 0 {
                        flush_arg(&cur_arg, &mut params, &mut param_names, &mut receiver);
                        cur_arg.clear();
                        idx += 1;
                        break;
                    }
                    cur_arg.push(t);
                    idx += 1;
                    continue;
                }
                if param_paren_depth == 1
                    && angle_depth == 0
                    && bracket_depth == 0
                    && t.value == ","
                {
                    flush_arg(&cur_arg, &mut params, &mut param_names, &mut receiver);
                    cur_arg.clear();
                    idx += 1;
                    continue;
                }
                match t.value.as_str() {
                    "<" => angle_depth += 1,
                    ">" => angle_depth = angle_depth.saturating_sub(1),
                    "[" => bracket_depth += 1,
                    "]" => bracket_depth = bracket_depth.saturating_sub(1),
                    _ => {}
                }
                if !matches!(
                    t.kind,
                    TokenKind::Newline | TokenKind::Comment | TokenKind::DocComment
                ) {
                    cur_arg.push(t);
                }
                idx += 1;
            }

            // Advance to the method body's opening brace.
            while idx < inner.len() && inner[idx].kind != TokenKind::BraceStart {
                idx += 1;
            }
            if idx >= inner.len() {
                k += 1;
                continue;
            }

            // Collect the balanced body tokens (keep kinds for Mikasa→Rust
            // lowering of `mut` / reassignment inside the method).
            let mut body_toks: Vec<Token> = Vec::new();
            let mut depth = 1;
            idx += 1;
            while idx < inner.len() && depth > 0 {
                let tt = &inner[idx];
                if tt.kind == TokenKind::BraceStart {
                    depth += 1;
                } else if tt.kind == TokenKind::BraceEnd {
                    depth -= 1;
                }
                if depth > 0 {
                    body_toks.push((*tt).clone());
                }
                idx += 1;
            }

            let body_str = Self::lower_method_body(body_toks, &param_names);
            let (rust_type, data_type) = if ret_type_raw.is_empty() || ret_type_raw == "void" {
                ("()".to_string(), None)
            } else {
                utils::convert_type_with_marking(&ret_type_raw)
            };
            if let Some(dt) = data_type {
                self.uses_data_types = true;
                match dt.as_str() {
                    "json" => self.result.mark_json_usage(),
                    "xml" => self.result.mark_xml_usage(),
                    "toml" => self.result.mark_toml_usage(),
                    _ => {}
                }
            }

            let receivers = if is_static || (is_explicit_func && receiver.is_none()) {
                params.join(", ")
            } else {
                let recv = receiver.unwrap_or("&self");
                if params.is_empty() {
                    recv.to_string()
                } else {
                    format!("{}, {}", recv, params.join(", "))
                }
            };
            if rust_type == "()" {
                output.push_str(&format!("    pub fn {}({}) {{\n", method_name, receivers));
            } else {
                output.push_str(&format!(
                    "    pub fn {}({}) -> {} {{\n",
                    method_name, receivers, rust_type
                ));
            }
            output.push_str(&format!("        {}\n", body_str));
            output.push_str("    }\n\n");
            k = idx;
        }
        output.push_str("}\n");
        output
    }

    fn type_is_clone_debug_safe(ty: &str) -> bool {
        let t = ty.trim();
        if Self::type_is_copyish(t) || matches!(t, "String" | "StaticStr" | "&'static str" | "&str")
        {
            return true;
        }
        if let Some(inner) = t.strip_prefix("Vec<").and_then(|s| s.strip_suffix('>')) {
            return Self::type_is_clone_debug_safe(inner);
        }
        if let Some(inner) = t.strip_prefix("Option<").and_then(|s| s.strip_suffix('>')) {
            return Self::type_is_clone_debug_safe(inner);
        }
        false
    }

    /// True when a Rust type name is safe to include in `#[derive(Copy)]`.
    /// Only scalars — nested user types are left to their own derives so a
    /// `class Engine { scene: Scene }` with heap fields never claims Copy.
    fn type_is_copyish(ty: &str) -> bool {
        matches!(
            ty.trim(),
            "i8" | "i16"
                | "i32"
                | "i64"
                | "i128"
                | "isize"
                | "u8"
                | "u16"
                | "u32"
                | "u64"
                | "u128"
                | "usize"
                | "f32"
                | "f64"
                | "bool"
                | "char"
                | "()"
        )
    }

    // Parses native struct definition
    pub fn parse_struct_definition(&mut self) -> Consumed {
        if self.value() == "struct" && self.kind() == TokenKind::Struct {
            match mikasa_syntax::invariants::read_at(&self.tokens, self.current) {
                Ok(Some((spec, end))) => {
                    let vis = std::mem::take(&mut self.pending_pub);
                    let supported =
                        !std::mem::take(&mut self.pending_codable) && !self.has_preceding_derive();
                    let rust = if supported {
                        invariants::emit(&spec, vis)
                    } else {
                        "\n::core::compile_error!(\"codable and derives are not supported on invariant structs\");\n".into()
                    };
                    self.append(&rust, AppendMode::ForceAppendWithSpace);
                    return Consumed::consume((end - self.current) as isize);
                }
                Err(err) => {
                    self.append(
                        &format!("\n::core::compile_error!({:?});\n", err.message),
                        AppendMode::ForceAppendWithSpace,
                    );
                    return Consumed::consume(1);
                }
                Ok(None) => {}
            }
            return self.parse_struct_or_class_fields(false);
        }
        Consumed::consume(0)
    }

    fn parse_struct_or_class_fields(&mut self, is_class: bool) -> Consumed {
        {
            let mut consumed = 1;

            let struct_name = if let Some(tok) = self.select(self.current + consumed) {
                if tok.kind == TokenKind::Identifier {
                    consumed += 1;
                    tok.value.clone()
                } else {
                    return Consumed::consume(0);
                }
            } else {
                return Consumed::consume(0);
            };

            self.current_struct = Some(struct_name.clone());
            self.is_inside_struct = true;

            // Generic parameter list `<T, U, ...>`.
            let mut generics = String::new();
            let opens_generics = matches!(
                self.select(self.current + consumed),
                Some(t) if t.kind == TokenKind::AngleStart
                    || (t.kind == TokenKind::Operator && t.value == "<")
            );
            if opens_generics {
                consumed += 1;
                generics.push('<');
                let mut depth = 1usize;
                while let Some(tok) = self.select(self.current + consumed) {
                    consumed += 1;
                    let is_open = tok.kind == TokenKind::AngleStart
                        || (tok.kind == TokenKind::Operator && tok.value == "<");
                    let is_close = tok.kind == TokenKind::AngleEnd
                        || (tok.kind == TokenKind::Operator && tok.value == ">");
                    if is_open {
                        depth += 1;
                        generics.push('<');
                    } else if is_close {
                        depth -= 1;
                        generics.push('>');
                        if depth == 0 {
                            break;
                        }
                    } else {
                        generics.push_str(&tok.value);
                        if tok.value == "," {
                            generics.push(' ');
                        }
                    }
                }
            }

            let vis = if self.pending_pub || is_class {
                self.pending_pub = false;
                "pub "
            } else {
                ""
            };
            let field_vis = if is_class { "pub " } else { "" };

            // Tuple struct/class (`class NodeId(pub u64);` or `struct Pair(i32, i32)`)
            // or unit struct/class (`class Empty;`).
            if let Some(next_tok) = self.select(self.current + consumed) {
                if matches!(
                    next_tok.kind,
                    TokenKind::ParenthesesStart | TokenKind::ParametersStart
                ) {
                    consumed += 1;
                    let mut pdepth = 1usize;
                    let mut inner_tuple = String::new();
                    while let Some(tok) = self.select(self.current + consumed) {
                        consumed += 1;
                        match tok.kind {
                            TokenKind::ParenthesesStart | TokenKind::ParametersStart => {
                                pdepth += 1;
                                inner_tuple.push('(');
                            }
                            TokenKind::ParenthesesEnd | TokenKind::ParametersEnd => {
                                pdepth -= 1;
                                if pdepth == 0 {
                                    break;
                                }
                                inner_tuple.push(')');
                            }
                            TokenKind::Newline | TokenKind::Comment | TokenKind::DocComment => {}
                            _ => {
                                if tok.value == "pub" || tok.value == "public" {
                                    inner_tuple.push_str("pub ");
                                } else {
                                    let (conv, _) = utils::convert_type_with_marking(&tok.value);
                                    inner_tuple.push_str(&conv);
                                    if tok.value == "," {
                                        inner_tuple.push(' ');
                                    }
                                }
                            }
                        }
                    }
                    if let Some(semi) = self.select(self.current + consumed) {
                        if semi.kind == TokenKind::Semicolon || semi.value == ";" {
                            consumed += 1;
                        }
                    }
                    self.append(
                        &format!(
                            "{}struct {}{}({});\n",
                            vis,
                            struct_name,
                            generics,
                            inner_tuple.trim()
                        ),
                        AppendMode::ForceAppendWithSpace,
                    );
                    self.is_inside_struct = false;
                    self.current_struct = None;
                    return Consumed::consume(consumed as isize);
                } else if next_tok.kind == TokenKind::Semicolon || next_tok.value == ";" {
                    consumed += 1;
                    self.append(
                        &format!("{}struct {}{};\n", vis, struct_name, generics),
                        AppendMode::ForceAppendWithSpace,
                    );
                    self.is_inside_struct = false;
                    self.current_struct = None;
                    return Consumed::consume(consumed as isize);
                }
            }

            let mut fields_out = String::new();
            let mut field_types: Vec<String> = Vec::new();

            // Processes struct fields
            while let Some(tok) = self.select(self.current + consumed) {
                consumed += 1;
                if tok.kind == TokenKind::BraceStart {
                    break;
                }
            }

            // Collect fields until the closing brace
            let mut brace_count = 1;
            let mut current_field = String::new();
            let mut in_field_name = true;
            let mut seen_type = false;

            let mut reflect_fields: Vec<String> = Vec::new();
            let has_generics = !generics.is_empty();
            let mut type_depth = 0usize;

            let fmt_field = |f: &str| -> String {
                let t = f.trim();
                if t.starts_with("pub ") || field_vis.is_empty() {
                    format!("    {},\n", t)
                } else {
                    format!("    {}{},\n", field_vis, t)
                }
            };

            let push_field = |f: &str,
                              fields_out: &mut String,
                              field_types: &mut Vec<String>,
                              reflect_fields: &mut Vec<String>| {
                if let Some(name) = Self::reflect_field_name(f) {
                    reflect_fields.push(name);
                }
                if let Some((_, ty_part)) = f.split_once(':') {
                    field_types.push(ty_part.trim().to_string());
                }
                fields_out.push_str(&fmt_field(f));
            };

            while brace_count > 0 && consumed < self.tokens.len() - self.current {
                if let Some(tok) = self.select(self.current + consumed) {
                    consumed += 1;
                    match tok.kind {
                        TokenKind::Comment | TokenKind::DocComment => {}
                        TokenKind::BraceStart => brace_count += 1,
                        TokenKind::BraceEnd => {
                            brace_count -= 1;
                            if brace_count == 0 {
                                if !current_field.trim().is_empty() {
                                    push_field(
                                        &current_field,
                                        &mut fields_out,
                                        &mut field_types,
                                        &mut reflect_fields,
                                    );
                                }
                                break;
                            }
                        }
                        TokenKind::Keyword if tok.value == "pub" && in_field_name => {
                            current_field.push_str("pub ");
                        }
                        TokenKind::Identifier => {
                            let ident_value = tok.value.clone();
                            if type_depth == 0
                                && !in_field_name
                                && seen_type
                                && !current_field.trim().is_empty()
                            {
                                push_field(
                                    &current_field,
                                    &mut fields_out,
                                    &mut field_types,
                                    &mut reflect_fields,
                                );
                                current_field.clear();
                                in_field_name = true;
                                seen_type = false;
                            }
                            if in_field_name {
                                current_field.push_str(&ident_value);
                                in_field_name = false;
                            } else {
                                seen_type = true;
                                let (converted_type, data_type) =
                                    utils::convert_type_with_marking(&ident_value);

                                if let Some(dt) = data_type {
                                    self.uses_data_types = true;
                                    match dt.as_str() {
                                        "json" => self.result.mark_json_usage(),
                                        "xml" => self.result.mark_xml_usage(),
                                        "toml" => self.result.mark_toml_usage(),
                                        _ => {}
                                    }
                                }

                                current_field.push_str(&converted_type);
                            }
                        }
                        TokenKind::Colon => {
                            current_field.push_str(": ");
                            seen_type = false;
                        }
                        TokenKind::Operator if tok.value == ":" => {
                            current_field.push_str(": ");
                            seen_type = false;
                        }
                        TokenKind::ParamType
                        | TokenKind::Type
                        | TokenKind::Json
                        | TokenKind::Xml
                        | TokenKind::Toml => {
                            seen_type = true;
                            let (converted_type, data_type) =
                                utils::convert_type_with_marking(&tok.value);

                            if let Some(dt) = data_type {
                                self.uses_data_types = true;
                                match dt.as_str() {
                                    "json" => self.result.mark_json_usage(),
                                    "xml" => self.result.mark_xml_usage(),
                                    "toml" => self.result.mark_toml_usage(),
                                    _ => {}
                                }
                            }

                            current_field.push_str(&converted_type);
                        }
                        TokenKind::Lifetime => {
                            current_field.push_str(&tok.value);
                            current_field.push(' ');
                        }
                        TokenKind::Operator if tok.value == "<" => {
                            type_depth += 1;
                            current_field.push('<');
                        }
                        TokenKind::Operator if tok.value == ">" => {
                            type_depth = type_depth.saturating_sub(1);
                            current_field.push('>');
                        }
                        TokenKind::ParenthesesStart | TokenKind::ParametersStart => {
                            type_depth += 1;
                            current_field.push('(');
                        }
                        TokenKind::ParenthesesEnd | TokenKind::ParametersEnd => {
                            type_depth = type_depth.saturating_sub(1);
                            current_field.push(')');
                        }
                        TokenKind::BracketStart => {
                            type_depth += 1;
                            current_field.push('[');
                        }
                        TokenKind::BracketEnd => {
                            type_depth = type_depth.saturating_sub(1);
                            current_field.push(']');
                        }
                        TokenKind::Comma | TokenKind::Semicolon => {
                            if type_depth > 0 {
                                // Semicolons are meaningful inside array types;
                                // at record depth one they delimit a field.
                                if tok.kind == TokenKind::Semicolon {
                                    current_field.push_str("; ");
                                } else {
                                    current_field.push_str(", ");
                                }
                            } else if !current_field.trim().is_empty() {
                                push_field(
                                    &current_field,
                                    &mut fields_out,
                                    &mut field_types,
                                    &mut reflect_fields,
                                );
                                current_field.clear();
                                in_field_name = true;
                                seen_type = false;
                            }
                        }
                        TokenKind::Newline => {
                            if type_depth == 0 && !in_field_name && !current_field.trim().is_empty()
                            {
                                push_field(
                                    &current_field,
                                    &mut fields_out,
                                    &mut field_types,
                                    &mut reflect_fields,
                                );
                                current_field.clear();
                                in_field_name = true;
                                seen_type = false;
                            }
                        }
                        _ => {
                            if !tok.value.trim().is_empty() && tok.value != " " {
                                if !in_field_name && current_field.contains(':') {
                                    seen_type = true;
                                }
                                if tok.value == "mut" || tok.value == "dyn" {
                                    current_field.push_str(&tok.value);
                                    current_field.push(' ');
                                } else {
                                    current_field.push_str(&tok.value);
                                }
                            }
                        }
                    }
                }
            }

            let want_codable = self.pending_codable;
            if want_codable {
                self.pending_codable = false;
                self.result.mark_codable_usage();
                if !has_generics {
                    self.result.record_codable_type(&struct_name);
                }
            }
            if !has_generics && !self.has_preceding_derive() {
                let all_copy =
                    !field_types.is_empty() && field_types.iter().all(|t| Self::type_is_copyish(t));
                let all_safe = !field_types.is_empty()
                    && field_types
                        .iter()
                        .all(|t| Self::type_is_clone_debug_safe(t));
                if self.drop_targets.contains(&struct_name) {
                    if want_codable {
                        self.append(
                            "#[derive(Serialize, Deserialize)]\n",
                            AppendMode::ForceAppendWithSpace,
                        );
                    }
                } else if want_codable {
                    if all_copy {
                        self.append(
                            "#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]\n",
                            AppendMode::ForceAppendWithSpace,
                        );
                    } else {
                        self.append(
                            "#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]\n",
                            AppendMode::ForceAppendWithSpace,
                        );
                    }
                } else if all_copy {
                    self.append(
                        "#[derive(Clone, Copy, Debug, PartialEq)]\n",
                        AppendMode::ForceAppendWithSpace,
                    );
                } else if all_safe {
                    self.append(
                        "#[derive(Clone, Debug, PartialEq)]\n",
                        AppendMode::ForceAppendWithSpace,
                    );
                }
            } else if want_codable {
                let missing = self.missing_codable_derives();
                if !missing.is_empty() {
                    self.append(&missing, AppendMode::ForceAppendWithSpace);
                }
            }
            self.append(
                &format!("{}struct {}{} {{\n", vis, struct_name, generics),
                AppendMode::ForceAppendWithSpace,
            );
            self.append(&fields_out, AppendMode::ForceAppend);
            self.append("}", AppendMode::ForceAppendWithSpace);
            self.append("\n", AppendMode::ForceAppend);
            self.is_inside_struct = false;
            self.current_struct = None;

            // Record this struct for reflect codegen (emitted at EOF iff the
            // `reflect` module is imported). Skip generic structs.
            if !has_generics {
                self.result
                    .record_reflect_struct(&struct_name, reflect_fields);
            }

            Consumed::consume(consumed.try_into().unwrap())
        }
    }

    /// Extract the bare field name from an accumulated `current_field`
    /// (`"name: Type"`), trimmed. Returns `None` if it has no name part.
    fn reflect_field_name(current_field: &str) -> Option<String> {
        let name = current_field
            .split(':')
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
        if name.is_empty() {
            None
        } else {
            Some(name)
        }
    }

    pub fn parse_impl_block(&mut self) -> Consumed {
        if self.value() == "impl" && self.kind() == TokenKind::Impl {
            // `impl Trait` used as a parameter type (after `:`), not an impl block.
            // Don't intercept it here — let parse_any add the space.
            if let Some(prev) = self.previous_significant() {
                if prev.kind == TokenKind::Colon || prev.value == "," {
                    return Consumed::consume(0);
                }
            }

            let mut consumed = 1; // count the 'impl'

            // Generics for impl (optional). The tokenizer emits `<`/`>` as
            // `Operator` (the comparison rule fires before AngleStart/End), so
            // accept both forms and track `<` depth for nested generics.
            let mut impl_generics = String::new();
            if let Some(tok) = self.select(self.current + consumed) {
                if tok.kind == TokenKind::AngleStart
                    || (tok.kind == TokenKind::Operator && tok.value == "<")
                {
                    consumed += 1;
                    impl_generics.push('<');
                    let mut depth = 1usize;
                    while let Some(tok) = self.select(self.current + consumed) {
                        consumed += 1;
                        let is_open = tok.kind == TokenKind::AngleStart
                            || (tok.kind == TokenKind::Operator && tok.value == "<");
                        let is_close = tok.kind == TokenKind::AngleEnd
                            || (tok.kind == TokenKind::Operator && tok.value == ">");
                        if is_open {
                            depth += 1;
                            impl_generics.push('<');
                        } else if is_close {
                            depth -= 1;
                            impl_generics.push('>');
                            if depth == 0 {
                                break;
                            }
                        } else {
                            impl_generics.push_str(&tok.value);
                            if tok.value == "," {
                                impl_generics.push(' ');
                            }
                        }
                    }
                }
            }

            // Name of the type (or qualified trait path like `fmt::Display`) being implemented
            let mut target_type = if let Some(tok) = self.select(self.current + consumed) {
                if tok.kind == TokenKind::Identifier {
                    consumed += 1;
                    tok.value.clone()
                } else {
                    return Consumed::consume(0);
                }
            } else {
                return Consumed::consume(0);
            };
            while self
                .select(self.current + consumed)
                .map(|t| t.value == "::")
                .unwrap_or(false)
            {
                consumed += 1;
                target_type.push_str("::");
                if let Some(seg) = self.select(self.current + consumed) {
                    consumed += 1;
                    target_type.push_str(&seg.value);
                } else {
                    break;
                }
            }

            // Type generics (optional). As with impl generics, `<`/`>` may
            // arrive as `Operator` tokens; accept both and track depth so
            // nested generics close correctly. Mikasa aliases inside the args
            // (`<int>` -> `<i64>`) are lowered via `convert_type`.
            let mut type_generics = String::new();
            if let Some(tok) = self.select(self.current + consumed) {
                if tok.kind == TokenKind::AngleStart
                    || (tok.kind == TokenKind::Operator && tok.value == "<")
                {
                    consumed += 1;
                    type_generics.push('<');
                    let mut depth = 1usize;
                    while let Some(tok) = self.select(self.current + consumed) {
                        consumed += 1;
                        let is_open = tok.kind == TokenKind::AngleStart
                            || (tok.kind == TokenKind::Operator && tok.value == "<");
                        let is_close = tok.kind == TokenKind::AngleEnd
                            || (tok.kind == TokenKind::Operator && tok.value == ">");
                        if is_open {
                            depth += 1;
                            type_generics.push('<');
                        } else if is_close {
                            depth -= 1;
                            type_generics.push('>');
                            if depth == 0 {
                                break;
                            }
                        } else {
                            type_generics.push_str(&tok.value);
                            if tok.value == "," {
                                type_generics.push(' ');
                            }
                        }
                    }
                    // Lower Mikasa type aliases inside the generic args without
                    // altering the (trait/type) head: wrap in a dummy head,
                    // convert, then strip it back off.
                    let lowered = convert_type(&format!("__MikasaGeneric{}", type_generics));
                    if let Some(stripped) = lowered.strip_prefix("__MikasaGeneric") {
                        type_generics = stripped.to_string();
                    }
                }
            }

            // Verifies if is impl or for
            if let Some(tok) = self.select(self.current + consumed) {
                if tok.value == "for" {
                    consumed += 1;

                    // The trait name must be before the "for"
                    let trait_name = target_type.clone();

                    if let Some(tok) = self.select(self.current + consumed) {
                        // The target after `for` may be a user type (Identifier)
                        // OR a primitive/std type spelled as a keyword (`i64`,
                        // `bool`, `f64`, ...) — e.g. `impl Reflect for i64`.
                        if tok.kind == TokenKind::Identifier || tok.kind == TokenKind::Keyword {
                            consumed += 1;
                            let mut actual_target = tok.value.clone();
                            while self
                                .select(self.current + consumed)
                                .map(|t| t.value == "::")
                                .unwrap_or(false)
                            {
                                consumed += 1;
                                actual_target.push_str("::");
                                if let Some(seg) = self.select(self.current + consumed) {
                                    consumed += 1;
                                    actual_target.push_str(&seg.value);
                                } else {
                                    break;
                                }
                            }
                            self.current_impl_target = Some(actual_target.clone());

                            // Optional generics on the target type itself
                            // (`impl Trait<X> for Foo<Y>`). The generics parsed
                            // above (`type_generics`) belong to the *trait*
                            // (the name before `for`); read a fresh set for the
                            // concrete target after it.
                            let mut target_generics = String::new();
                            if let Some(tok) = self.select(self.current + consumed) {
                                if tok.kind == TokenKind::AngleStart
                                    || (tok.kind == TokenKind::Operator && tok.value == "<")
                                {
                                    consumed += 1;
                                    target_generics.push('<');
                                    let mut depth = 1usize;
                                    while let Some(tok) = self.select(self.current + consumed) {
                                        consumed += 1;
                                        let is_open = tok.kind == TokenKind::AngleStart
                                            || (tok.kind == TokenKind::Operator
                                                && tok.value == "<");
                                        let is_close = tok.kind == TokenKind::AngleEnd
                                            || (tok.kind == TokenKind::Operator
                                                && tok.value == ">");
                                        if is_open {
                                            depth += 1;
                                            target_generics.push('<');
                                        } else if is_close {
                                            depth -= 1;
                                            target_generics.push('>');
                                            if depth == 0 {
                                                break;
                                            }
                                        } else {
                                            target_generics.push_str(&tok.value);
                                            if tok.value == "," {
                                                target_generics.push(' ');
                                            }
                                        }
                                    }
                                    let lowered = convert_type(&format!(
                                        "__MikasaGeneric{}",
                                        target_generics
                                    ));
                                    if let Some(stripped) = lowered.strip_prefix("__MikasaGeneric")
                                    {
                                        target_generics = stripped.to_string();
                                    }
                                }
                            }

                            // `type_generics` (parsed before `for`) belongs to
                            // the trait; `target_generics` to the concrete type.
                            self.append(
                                &format!(
                                    "impl{} {}{} for {}{} {{",
                                    impl_generics,
                                    trait_name,
                                    type_generics,
                                    actual_target,
                                    target_generics
                                ),
                                AppendMode::ForceAppendWithSpace,
                            );
                        }
                    }
                } else {
                    self.current_impl_target = Some(target_type.clone());
                    self.append(
                        &format!("impl{} {}{} {{", impl_generics, target_type, type_generics),
                        AppendMode::ForceAppendWithSpace,
                    );
                }
            } else {
                self.current_impl_target = Some(target_type.clone());
                self.append(
                    &format!("impl{} {}{} {{", impl_generics, target_type, type_generics),
                    AppendMode::ForceAppendWithSpace,
                );
            }

            self.is_inside_impl = true;

            // Process impl block
            while let Some(tok) = self.select(self.current + consumed) {
                consumed += 1;
                if tok.kind == TokenKind::BraceStart {
                    break;
                }
            }

            // Collects methods until the closing brace
            let mut brace_count = 1;
            let mut method_tokens = Vec::new();

            while brace_count > 0 && consumed < self.tokens.len() - self.current {
                if let Some(tok) = self.select(self.current + consumed) {
                    consumed += 1;
                    match tok.kind {
                        TokenKind::BraceStart => brace_count += 1,
                        TokenKind::BraceEnd => {
                            brace_count -= 1;
                            if brace_count == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    method_tokens.push(tok.clone());
                }
            }

            self.process_impl_methods(&method_tokens);

            self.append("}", AppendMode::ForceAppendWithSpace);
            self.append("\n", AppendMode::ForceAppend);
            self.is_inside_impl = false;
            self.current_impl_target = None;

            return Consumed::consume(consumed.try_into().unwrap());
        }

        Consumed::consume(0)
    }

    /// Lower an impl-method body (the tokens *between* its `{` and `}`) to Rust
    /// by running them through a fresh sub-parser — the same statement machinery
    /// that handles free-function and top-level bodies, so `let` injection, `;`
    /// terminators, struct literals, `if`/`for` blocks and `self.field` access
    /// all lower correctly. The sub-parser wraps top-level statements in
    /// `fn main() { … }`; we return the inside of that block, re-indented one
    /// level deeper so it nests under the method signature.
    fn lower_method_body(body_tokens: Vec<Token>, param_names: &[String]) -> String {
        if body_tokens.is_empty() {
            return String::new();
        }
        let mut sub = Parser::new(body_tokens);
        sub.emit_prelude = false;
        for p in param_names {
            sub.fn_locals.insert(p.clone());
        }
        let raw = sub.parse();

        // Pull out the inside of the sub-parser's `fn main() { … }` wrapper.
        let inner = match raw.find("fn main() {") {
            Some(start) => {
                let after = &raw[start + "fn main() {".len()..];
                match after.rfind('}') {
                    Some(end) => after[..end].trim_matches('\n'),
                    None => after.trim_matches('\n'),
                }
            }
            None => raw.trim_matches('\n'),
        };

        // Re-indent each non-empty line by 4 spaces so the body sits under the
        // `    fn …{` signature (the sub-parser already indents one level).
        inner
            .lines()
            .map(|line| {
                if line.trim().is_empty() {
                    String::new()
                } else {
                    format!("    {line}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn process_impl_methods(&mut self, tokens: &[Token]) {
        let mut i = 0;
        while i < tokens.len() {
            // Looks for function definitions: [pub] func type name(params) or [pub] fn name(params) -> type
            if (tokens[i].value == "pub"
                && i + 1 < tokens.len()
                && (tokens[i + 1].value == "func" || tokens[i + 1].value == "fn"))
                || tokens[i].value == "func"
                || tokens[i].value == "fn"
            {
                let start_idx = if tokens[i].value == "pub" { i } else { i };
                let is_mikasa_func = tokens[start_idx].value == "func"
                    || (tokens[start_idx].value == "pub"
                        && start_idx + 1 < tokens.len()
                        && tokens[start_idx + 1].value == "func");
                let fn_idx = if tokens[i].value == "pub" { i + 1 } else { i };

                let is_pub = tokens[start_idx].value == "pub";

                if is_mikasa_func {
                    // Mikasa Syntax: [pub] func type name(params)
                    if fn_idx + 2 >= tokens.len() {
                        i += 1;
                        continue;
                    }

                    let is_open = |t: &Token| {
                        t.kind == TokenKind::AngleStart
                            || (t.kind == TokenKind::Operator && t.value == "<")
                    };
                    let is_close = |t: &Token| {
                        t.kind == TokenKind::AngleEnd
                            || (t.kind == TokenKind::Operator && t.value == ">")
                    };

                    let mut name_idx = fn_idx + 1;
                    let mut return_type = String::new();
                    while name_idx < tokens.len()
                        && matches!(
                            tokens[name_idx].value.as_str(),
                            "&" | "&&" | "*" | "const" | "mut"
                        )
                    {
                        return_type.push_str(&tokens[name_idx].value);
                        if matches!(tokens[name_idx].value.as_str(), "const" | "mut") {
                            return_type.push(' ');
                        }
                        name_idx += 1;
                    }
                    if name_idx < tokens.len() && tokens[name_idx].value.starts_with('\'') {
                        return_type.push_str(&tokens[name_idx].value);
                        return_type.push(' ');
                        name_idx += 1;
                        if name_idx < tokens.len() && tokens[name_idx].value == "mut" {
                            return_type.push_str("mut ");
                            name_idx += 1;
                        }
                    }

                    if name_idx >= tokens.len() {
                        i += 1;
                        continue;
                    }

                    if matches!(
                        tokens[name_idx].kind,
                        TokenKind::ParenthesesStart | TokenKind::ParametersStart
                    ) {
                        let mut depth = 0usize;
                        while name_idx < tokens.len() {
                            let t = &tokens[name_idx];
                            if matches!(
                                t.kind,
                                TokenKind::ParenthesesStart | TokenKind::ParametersStart
                            ) {
                                depth += 1;
                                return_type.push('(');
                            } else if matches!(
                                t.kind,
                                TokenKind::ParenthesesEnd | TokenKind::ParametersEnd
                            ) {
                                depth -= 1;
                                return_type.push(')');
                                name_idx += 1;
                                if depth == 0 {
                                    break;
                                }
                                continue;
                            } else if t.kind == TokenKind::Comma {
                                return_type.push_str(", ");
                            } else {
                                return_type.push_str(&convert_type(&t.value));
                            }
                            name_idx += 1;
                        }
                    } else if tokens[name_idx].kind == TokenKind::BracketStart {
                        let mut depth = 0usize;
                        while name_idx < tokens.len() {
                            let t = &tokens[name_idx];
                            if t.kind == TokenKind::BracketStart {
                                depth += 1;
                                return_type.push('[');
                            } else if t.kind == TokenKind::BracketEnd {
                                depth -= 1;
                                return_type.push(']');
                                name_idx += 1;
                                if depth == 0 {
                                    break;
                                }
                                continue;
                            } else {
                                return_type.push_str(&convert_type(&t.value));
                            }
                            name_idx += 1;
                        }
                    } else {
                        let return_type_token = &tokens[name_idx];
                        name_idx += 1;

                        let mut path_suffix = String::new();
                        while name_idx + 1 < tokens.len() && tokens[name_idx].value == "::" {
                            path_suffix.push_str("::");
                            path_suffix.push_str(&tokens[name_idx + 1].value);
                            name_idx += 2;
                        }
                        let mut generic_suffix = String::new();
                        if name_idx < tokens.len() && is_open(&tokens[name_idx]) {
                            let mut depth = 0usize;
                            while name_idx < tokens.len() {
                                let t = &tokens[name_idx];
                                if is_open(t) {
                                    depth += 1;
                                    generic_suffix.push('<');
                                } else if is_close(t) {
                                    depth -= 1;
                                    generic_suffix.push('>');
                                    name_idx += 1;
                                    if depth == 0 {
                                        break;
                                    }
                                    continue;
                                } else {
                                    generic_suffix.push_str(&t.value);
                                }
                                name_idx += 1;
                            }
                        }

                        let (base_ret, data_type) =
                            utils::convert_type_with_marking(&return_type_token.value);
                        return_type.push_str(&base_ret);
                        return_type.push_str(&path_suffix);
                        return_type.push_str(&generic_suffix);

                        if let Some(dt) = data_type {
                            self.uses_data_types = true;
                            match dt.as_str() {
                                "json" => self.result.mark_json_usage(),
                                "xml" => self.result.mark_xml_usage(),
                                "toml" => self.result.mark_toml_usage(),
                                _ => {}
                            }
                        }
                    }

                    if name_idx >= tokens.len() || tokens[name_idx].kind != TokenKind::Identifier {
                        i += 1;
                        continue;
                    }
                    let method_name_token = &tokens[name_idx];

                    let method_name = &method_name_token.value;

                    // Find parameters
                    let mut param_start = name_idx + 1;
                    while param_start < tokens.len()
                        && !matches!(
                            tokens[param_start].kind,
                            TokenKind::ParenthesesStart | TokenKind::ParametersStart
                        )
                    {
                        param_start += 1;
                    }

                    if param_start >= tokens.len() {
                        i += 1;
                        continue;
                    }

                    let mut param_end = param_start + 1;
                    let mut paren_count = 1;
                    while param_end < tokens.len() && paren_count > 0 {
                        // Count BOTH paren flavours symmetrically. A tuple in a
                        // param type (`pairs: Vec<(String, Value)>`) lexes its
                        // inner `(`/`)` as `ParenthesesStart`/`ParenthesesEnd`,
                        // while the param list's closing `)` is `ParametersEnd`.
                        // Decrementing only on `ParametersEnd` left the tuple's
                        // open paren unbalanced, so `param_end` ran past the
                        // method body — the whole method was silently dropped.
                        match tokens[param_end].kind {
                            TokenKind::ParenthesesStart | TokenKind::ParametersStart => {
                                paren_count += 1
                            }
                            TokenKind::ParenthesesEnd | TokenKind::ParametersEnd => {
                                paren_count -= 1
                            }
                            _ => {}
                        }
                        param_end += 1;
                    }

                    // Finds body start
                    let mut body_start = param_end;
                    while body_start < tokens.len()
                        && tokens[body_start].kind != TokenKind::BraceStart
                    {
                        body_start += 1;
                    }

                    if body_start >= tokens.len() {
                        i += 1;
                        continue;
                    }

                    let mut body_end = body_start + 1;
                    let mut brace_count = 1;
                    while body_end < tokens.len() && brace_count > 0 {
                        match tokens[body_end].kind {
                            TokenKind::BraceStart => brace_count += 1,
                            TokenKind::BraceEnd => brace_count -= 1,
                            _ => {}
                        }
                        body_end += 1;
                    }

                    // Process parameters
                    let param_tokens: Vec<&Token> = tokens[param_start + 1..param_end - 1]
                        .iter()
                        .filter(|t| t.kind != TokenKind::Newline)
                        .collect();

                    let mut params = Vec::new();
                    let mut i_param = 0;

                    while i_param < param_tokens.len() {
                        // Detect `&` or `&mut` prefix for reference/borrow params
                        // (e.g. `&self`, `&mut self`, `&mut name: Type`).
                        let mut prefix = String::new();
                        if i_param < param_tokens.len()
                            && param_tokens[i_param].kind == TokenKind::Operator
                            && param_tokens[i_param].value == "&"
                        {
                            prefix.push('&');
                            i_param += 1;
                            if i_param < param_tokens.len() && param_tokens[i_param].value == "mut"
                            {
                                prefix.push_str("mut ");
                                i_param += 1;
                            }
                        }

                        if i_param < param_tokens.len()
                            && (param_tokens[i_param].kind == TokenKind::Param
                                || param_tokens[i_param].kind == TokenKind::Identifier
                                || param_tokens[i_param].value == "self"
                                || param_tokens[i_param].value == "mut")
                        {
                            // Handle `mut name` binding modifier
                            let mut binding_prefix = String::new();
                            if param_tokens[i_param].value == "mut" {
                                binding_prefix.push_str("mut ");
                                i_param += 1;
                            }

                            if i_param >= param_tokens.len() {
                                break;
                            }
                            let param_name = format!(
                                "{}{}{}",
                                prefix, binding_prefix, param_tokens[i_param].value
                            );

                            // Check if it has a type annotation (`name: Type`)
                            if i_param + 2 < param_tokens.len()
                                && param_tokens[i_param + 1].kind == TokenKind::Colon
                            {
                                // Reference prefix on the param type. `&str`,
                                // `&mut String`, `&[u8]` arrive as separate
                                // tokens (`&` is an Operator, `mut` a keyword,
                                // the referenced type the following token(s));
                                // reading only the single `&` token would drop
                                // the referenced type (`v: &str` -> `v: &`). The
                                // free-function param path keeps the whole
                                // reference by accumulating tokens — mirror that
                                // by consuming the leading `&`/`&mut` here, then
                                // letting the type read below pick up the
                                // referenced type token(s).
                                let mut k_type = i_param + 2;
                                let mut ref_prefix = String::new();
                                while k_type < param_tokens.len()
                                    && param_tokens[k_type].kind == TokenKind::Operator
                                    && (param_tokens[k_type].value == "&"
                                        || param_tokens[k_type].value == "&&")
                                {
                                    ref_prefix.push_str(&param_tokens[k_type].value);
                                    k_type += 1;
                                    if k_type < param_tokens.len()
                                        && param_tokens[k_type].value == "mut"
                                    {
                                        ref_prefix.push_str("mut ");
                                        k_type += 1;
                                    }
                                }

                                if k_type >= param_tokens.len() {
                                    break;
                                }

                                let (converted, data_type) =
                                    utils::convert_type_with_marking(&param_tokens[k_type].value);
                                let mut param_type = format!("{}{}", ref_prefix, converted);

                                // Gobble generic arguments on the param type too
                                // (`Vec<GameObject>`, `Option<i32>`), mirroring
                                // the return-type handling above. Without this
                                // the `<...>` tokens leak and the comma inside
                                // `HashMap<K, V>` is mistaken for a param break.
                                // Balance `(`/`)` and `[`/`]` alongside `<`/`>`
                                // so a tuple or slice nested in the generic args
                                // (`Vec<(String, Value)>`) keeps its internal
                                // commas — otherwise the tuple's `,` is taken as
                                // a parameter separator and the rest of the
                                // signature (and the whole method) is dropped.
                                // This mirrors the struct-field tuple fix in
                                // `parse_struct_definition`.
                                let mut k = k_type + 1;
                                while k + 1 < param_tokens.len() && param_tokens[k].value == "::" {
                                    param_type.push_str("::");
                                    param_type.push_str(&param_tokens[k + 1].value);
                                    k += 2;
                                }
                                if k < param_tokens.len() && is_open(param_tokens[k]) {
                                    let mut depth = 0usize;
                                    while k < param_tokens.len() {
                                        let t = param_tokens[k];
                                        if is_open(t) {
                                            depth += 1;
                                            param_type.push('<');
                                        } else if is_close(t) {
                                            depth -= 1;
                                            param_type.push('>');
                                            k += 1;
                                            if depth == 0 {
                                                break;
                                            }
                                            continue;
                                        } else if t.value == "(" || t.value == "[" {
                                            depth += 1;
                                            param_type.push_str(&t.value);
                                        } else if t.value == ")" || t.value == "]" {
                                            depth = depth.saturating_sub(1);
                                            param_type.push_str(&t.value);
                                        } else {
                                            param_type.push_str(&t.value);
                                        }
                                        k += 1;
                                    }
                                }

                                // Lower Mikasa type aliases that appear inside
                                // the assembled type (`Vec<(String, int)>` ->
                                // `Vec<(String, i64)>`); the per-token
                                // `convert_type_with_marking` above only saw the
                                // base head.
                                param_type = convert_type(&param_type);

                                if let Some(dt) = data_type {
                                    self.uses_data_types = true;
                                    match dt.as_str() {
                                        "json" => self.result.mark_json_usage(),
                                        "xml" => self.result.mark_xml_usage(),
                                        "toml" => self.result.mark_toml_usage(),
                                        _ => {}
                                    }
                                }

                                params.push(format!("{}: {}", param_name, param_type));
                                i_param = k;
                            } else {
                                // Receiver-only param: `self`, `&self`, `&mut self`.
                                // Bare `self` stays by-value so methods can move
                                // fields / rebuild `Self`. `&self` / `&mut self`
                                // already carry their prefix and pass through.
                                params.push(param_name);
                                i_param += 1;
                            }

                            // Skip trailing comma
                            if i_param < param_tokens.len()
                                && param_tokens[i_param].kind == TokenKind::Comma
                            {
                                i_param += 1;
                            }
                        } else {
                            i_param += 1;
                        }
                    }

                    // Lower the body through a fresh sub-parser — the same
                    // statement machinery free functions use — so multi-statement
                    // bodies get `let` injection, `;` terminators, struct
                    // literals and nested `if`/blocks right. Newlines are kept
                    // (they carry the statement boundaries); the old naive
                    // token-join dropped them and collapsed the body to one line.
                    let body_tokens: Vec<Token> = tokens[body_start + 1..body_end - 1].to_vec();
                    let body_str = Self::lower_method_body(body_tokens, &[]);

                    // Generate method using Rust syntax
                    let visibility = if is_pub { "pub " } else { "" };
                    let param_str = params.join(", ");
                    let sig = if return_type == "()" {
                        format!("    {}fn {}({}) {{\n", visibility, method_name, param_str)
                    } else {
                        format!(
                            "    {}fn {}({}) -> {} {{\n",
                            visibility, method_name, param_str, return_type
                        )
                    };
                    self.append(&sig, AppendMode::ForceAppendWithSpace);
                    if !body_str.is_empty() {
                        self.append(&body_str, AppendMode::ForceAppendWithSpace);
                    }
                    self.append("\n    }\n", AppendMode::ForceAppendWithSpace);

                    i = body_end;
                } else {
                    // Sintaxe Rust: [pub] fn nome(params) -> tipo
                    if fn_idx + 1 >= tokens.len()
                        || tokens[fn_idx + 1].kind != TokenKind::Identifier
                    {
                        i += 1;
                        continue;
                    }

                    let method_name = &tokens[fn_idx + 1].value;

                    // Find parameters
                    let mut param_start = fn_idx + 2;
                    while param_start < tokens.len()
                        && tokens[param_start].kind != TokenKind::ParenthesesStart
                    {
                        param_start += 1;
                    }

                    if param_start >= tokens.len() {
                        i += 1;
                        continue;
                    }

                    let mut param_end = param_start + 1;
                    let mut paren_count = 1;
                    while param_end < tokens.len() && paren_count > 0 {
                        match tokens[param_end].kind {
                            TokenKind::ParenthesesStart | TokenKind::ParametersStart => {
                                paren_count += 1
                            }
                            TokenKind::ParenthesesEnd | TokenKind::ParametersEnd => {
                                paren_count -= 1
                            }
                            _ => {}
                        }
                        param_end += 1;
                    }

                    // Find return type
                    let mut return_type = "()".to_string();
                    let mut body_start = param_end;

                    if body_start < tokens.len() && tokens[body_start].value == "->" {
                        body_start += 1;
                        if body_start < tokens.len() {
                            return_type = convert_type(&tokens[body_start].value);
                            body_start += 1;
                        }
                    }

                    // Find function body
                    while body_start < tokens.len()
                        && tokens[body_start].kind != TokenKind::BraceStart
                    {
                        body_start += 1;
                    }

                    if body_start >= tokens.len() {
                        i += 1;
                        continue;
                    }

                    let mut body_end = body_start + 1;
                    let mut brace_count = 1;
                    while body_end < tokens.len() && brace_count > 0 {
                        match tokens[body_end].kind {
                            TokenKind::BraceStart => brace_count += 1,
                            TokenKind::BraceEnd => brace_count -= 1,
                            _ => {}
                        }
                        body_end += 1;
                    }

                    // Extract parameters
                    let param_tokens: Vec<&Token> = tokens[param_start + 1..param_end - 1]
                        .iter()
                        .filter(|t| t.kind != TokenKind::Newline)
                        .collect();

                    let mut params = Vec::new();
                    let mut current_param = String::new();

                    for token in param_tokens {
                        match token.kind {
                            TokenKind::Comma => {
                                if !current_param.trim().is_empty() {
                                    params.push(current_param.trim().to_string());
                                    current_param.clear();
                                }
                            }
                            TokenKind::ParamType => {
                                current_param.push_str(&convert_type(&token.value));
                            }
                            _ => {
                                if !token.value.trim().is_empty() {
                                    if !current_param.is_empty()
                                        && !current_param.ends_with(' ')
                                        && !token.value.starts_with(':')
                                    {
                                        current_param.push(' ');
                                    }
                                    current_param.push_str(&token.value);
                                }
                            }
                        }
                    }

                    if !current_param.trim().is_empty() {
                        params.push(current_param.trim().to_string());
                    }

                    // Extract body
                    let body_tokens: Vec<&Token> = tokens[body_start + 1..body_end - 1]
                        .iter()
                        .filter(|t| t.kind != TokenKind::Newline || !t.value.trim().is_empty())
                        .collect();

                    let mut body_str = String::new();
                    for (idx, token) in body_tokens.iter().enumerate() {
                        if idx > 0 && !body_str.ends_with(' ') && !token.value.starts_with(';') {
                            body_str.push(' ');
                        }
                        body_str.push_str(&token.value);
                    }

                    // Generate method
                    let visibility = if is_pub { "pub " } else { "" };
                    let param_str = params.join(", ");

                    if return_type == "()" {
                        self.append(
                            &format!("    {}fn {}({}) {{", visibility, method_name, param_str),
                            AppendMode::ForceAppendWithSpace,
                        );
                        self.append(
                            &format!("        {}", body_str),
                            AppendMode::ForceAppendWithSpace,
                        );
                        self.append("    }", AppendMode::ForceAppendWithSpace);
                    } else {
                        self.append(
                            &format!(
                                "    {}fn {}({}) -> {} {{",
                                visibility, method_name, param_str, return_type
                            ),
                            AppendMode::ForceAppendWithSpace,
                        );
                        self.append(
                            &format!("        {}", body_str),
                            AppendMode::ForceAppendWithSpace,
                        );
                        self.append("    }", AppendMode::ForceAppendWithSpace);
                    }

                    i = body_end;
                }
            } else {
                i += 1;
            }
        }
    }

    /// `enum Name { Variant, Variant(T), ... }` — route to module level.
    pub fn parse_enum_definition(&mut self) -> Consumed {
        if self.value() != "enum" {
            return Consumed::consume(0);
        }
        let mut consumed = 1;

        // Preserve generic headers for Rust derive bounds.
        let name = match self.select(self.current + consumed) {
            Some(t) if t.kind == TokenKind::Identifier => {
                consumed += 1;
                t.value.clone()
            }
            _ => return Consumed::consume(0),
        };

        // Preserve the declaration header (generics and bounds) instead
        // of emitting a non-generic enum whose payload can still mention T.
        let start = consumed;
        while let Some(t) = self.select(self.current + consumed) {
            if t.kind == TokenKind::BraceStart {
                break;
            }
            consumed += 1;
        }
        let header = self.tokens[self.current + start..self.current + consumed]
            .iter()
            .filter(|token| {
                !matches!(
                    token.kind,
                    TokenKind::Whitespace
                        | TokenKind::Newline
                        | TokenKind::Comment
                        | TokenKind::DocComment
                )
            })
            .map(|token| token.value.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        if self.select(self.current + consumed).is_some() {
            consumed += 1;
        }
        let vis = if std::mem::take(&mut self.pending_pub) {
            "pub "
        } else {
            ""
        };

        // Collect body tokens until the matching closing brace.
        let mut depth = 1usize;
        let mut parens = 0usize;
        let mut attribute_brackets = 0usize;
        let mut discriminant = false;
        let mut prev = "";
        let mut data_types = Vec::new();
        let mut body = String::new();
        while let Some(t) = self.select(self.current + consumed) {
            consumed += 1;
            match t.kind {
                TokenKind::BraceStart => {
                    depth += 1;
                    body.push_str(" {");
                }
                TokenKind::BraceEnd => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    body.push('}');
                }
                TokenKind::Newline | TokenKind::Comment | TokenKind::DocComment => {}
                _ => {
                    let value = t.value.as_str();
                    match t.kind {
                        TokenKind::BracketStart if prev == "#" || attribute_brackets > 0 => {
                            attribute_brackets += 1;
                        }
                        TokenKind::BracketEnd if attribute_brackets > 0 => {
                            attribute_brackets -= 1;
                        }
                        _ if attribute_brackets > 0 => {}
                        TokenKind::ParenthesesStart | TokenKind::ParametersStart => parens += 1,
                        TokenKind::ParenthesesEnd | TokenKind::ParametersEnd => {
                            parens = parens.saturating_sub(1);
                        }
                        _ if depth == 1 && parens == 0 && value == "=" => discriminant = true,
                        TokenKind::Comma if depth == 1 && parens == 0 => discriminant = false,
                        _ => {}
                    }

                    // Payload types may use Mikasa aliases; variant names,
                    // field labels, qualified paths, attributes and
                    // discriminant expressions are not alias positions.
                    let lower = !discriminant
                        && attribute_brackets == 0
                        && (depth > 1 || parens > 0)
                        && matches!(
                            t.kind,
                            TokenKind::Identifier
                                | TokenKind::Type
                                | TokenKind::ParamType
                                | TokenKind::Param
                                | TokenKind::Keyword
                                | TokenKind::Json
                                | TokenKind::Xml
                                | TokenKind::Toml
                        )
                        && prev != "::"
                        && !self.tokens[self.current + consumed..]
                            .iter()
                            .find(|next| {
                                !matches!(
                                    next.kind,
                                    TokenKind::Whitespace
                                        | TokenKind::Newline
                                        | TokenKind::Comment
                                        | TokenKind::DocComment
                                )
                            })
                            .is_some_and(|next| matches!(next.value.as_str(), ":" | "::"));
                    if lower {
                        let (ty, data_type) = utils::convert_type_with_marking(value);
                        body.push_str(&ty);
                        data_types.extend(data_type);
                    } else {
                        body.push_str(value);
                    }
                    if t.kind != TokenKind::Whitespace {
                        prev = value;
                    }
                }
            }
        }

        for dt in data_types {
            self.uses_data_types = true;
            match dt.as_str() {
                "json" => self.result.mark_json_usage(),
                "xml" => self.result.mark_xml_usage(),
                "toml" => self.result.mark_toml_usage(),
                _ => {}
            }
        }

        self.result
            .force_append(&format!("{vis}enum {name} {header} {{{body}}}\n"), false);
        Consumed::consume(consumed as isize)
    }

    /// `trait Name { func ReturnType method(params) }` — route to module level.
    pub fn parse_trait_definition(&mut self) -> Consumed {
        if self.value() != "trait" && self.kind() != TokenKind::Trait {
            return Consumed::consume(0);
        }
        let mut consumed = 1;

        let name = match self.select(self.current + consumed) {
            Some(t) if t.kind == TokenKind::Identifier => {
                consumed += 1;
                t.value.clone()
            }
            _ => return Consumed::consume(0),
        };

        // Skip to opening `{`
        while let Some(t) = self.select(self.current + consumed) {
            consumed += 1;
            if t.kind == TokenKind::BraceStart {
                break;
            }
        }

        // Collect all tokens until matching `}`
        let mut depth = 1usize;
        let mut body_tokens: Vec<Token> = Vec::new();
        while let Some(t) = self.select(self.current + consumed) {
            consumed += 1;
            match t.kind {
                TokenKind::BraceStart => {
                    depth += 1;
                    body_tokens.push(t.clone());
                }
                TokenKind::BraceEnd => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    body_tokens.push(t.clone());
                }
                _ => body_tokens.push(t.clone()),
            }
        }

        // Convert `func ReturnType name(params)` → `fn name(params) -> ReturnType;`
        let mut methods = String::new();
        let mut j = 0;
        while j < body_tokens.len() {
            let tok = &body_tokens[j];
            if tok.value == "func" {
                // func ReturnType name(params)
                if j + 2 >= body_tokens.len() {
                    j += 1;
                    continue;
                }
                let ret_tok = &body_tokens[j + 1];
                let nm_tok = &body_tokens[j + 2];
                if nm_tok.kind != TokenKind::Identifier {
                    j += 1;
                    continue;
                }
                let (ret_type, _) = utils::convert_type_with_marking(&ret_tok.value);
                let method_name = &nm_tok.value;
                j += 3;
                // Collect params
                while j < body_tokens.len() && body_tokens[j].kind != TokenKind::ParenthesesStart {
                    j += 1;
                }
                let mut params_src = String::from("(");
                let mut pdepth = 1usize;
                j += 1;
                while j < body_tokens.len() && pdepth > 0 {
                    match body_tokens[j].kind {
                        TokenKind::ParenthesesStart => {
                            pdepth += 1;
                            params_src.push('(');
                        }
                        TokenKind::ParenthesesEnd | TokenKind::ParametersEnd => {
                            pdepth -= 1;
                            if pdepth == 0 {
                                params_src.push(')');
                                break;
                            }
                            params_src.push(')');
                        }
                        TokenKind::Newline | TokenKind::Comment | TokenKind::DocComment => {}
                        _ => params_src.push_str(&body_tokens[j].value),
                    }
                    j += 1;
                }
                j += 1;
                let ret_str = if ret_type == "()" {
                    String::new()
                } else {
                    format!(" -> {ret_type}")
                };
                methods.push_str(&format!("    fn {method_name}{params_src}{ret_str};\n"));
            } else {
                j += 1;
            }
        }

        self.result
            .force_append(&format!("trait {name} {{\n{methods}}}\n"), false);
        Consumed::consume(consumed as isize)
    }

    pub fn get_required_dependencies(&self) -> Vec<String> {
        self.result.get_required_dependencies()
    }

    /// `(module_name, lib_source)` for every used std module — cforge writes
    /// each as a separate local crate under `__mikasa__/std/<name>/`.
    pub fn std_lib_crates(&self) -> &[(String, String)] {
        self.result.std_lib_crates()
    }

    pub fn service_dependencies(name: &str) -> &'static [&'static str] {
        match name {
            "native_http" => &["native_buffer", "native_tls"],
            "native_ws" => &["native_buffer", "native_events"],
            "native_system" => &["native_buffer"],
            _ if shared_services::sources(name).is_some() => &["native_buffer"],
            _ => &[],
        }
    }

    /// External crate deps (pinned `name@version`) a std module's crate needs,
    /// for that crate's own `Cargo.toml`.
    pub fn std_module_crate_dependencies(name: &str) -> &'static [&'static str] {
        Self::std_module_crate_deps(name)
    }

    /// True for native std modules selectable via `import { ... } from <name>`
    /// (besides cstd, which keeps its own dedicated path).
    fn is_native_std_module(name: &str) -> bool {
        matches!(
            name,
            "net"
                | "http"
                | "url"
                | "json"
                | "crypto"
                | "pqc"
                | "time"
                | "fs"
                | "ws"
                | "reflect"
                | "kv"
                | "atomic"
                | "sync"
                | "text_data"
                | "portable_data"
                | "zlib_bytes"
                | "csv_text"
                | "native_tasks"
                | "native_image"
                | "native_buffer"
                | "native_system"
                | "native_math"
                | "native_pdf"
                | "native_uikit"
                | "native_path"
                | "native_process"
                | "native_terminal"
                | "native_container"
                | "native_schema"
                | "native_effect"
                | "native_c"
                | "native_js"
                | "native_ai"
                | "native_pubsub"
                | "native_events"
                | "native_browser"
                | "http_guarded"
        ) || portable_std::module(name).is_some()
            || shared_services::sources(name).is_some()
    }

    /// (crs surface, native helpers) for a native std module name.
    fn std_module_sources(name: &str) -> Option<(&'static str, &'static str)> {
        match name {
            "net" => Some((NET_SOURCE, "")),
            "http" => Some((HTTP_SOURCE, "")),
            "url" => Some((URL_SOURCE, "")),
            "json" => Some((JSON_SOURCE, CHECKED_JSON)),
            "csv_text" => Some(("", CSV_TEXT)),
            "kv" => Some(("", KV_NATIVE)),
            "atomic" => Some(("", ATOMIC_NATIVE)),
            "generic_collections" => {
                Some(("", include_str!("../../../../std/generic_collections.rs")))
            }
            "sync" => Some((&SYNC_SOURCE, SYNC_NATIVE)),
            "native_tasks" => Some(("", include_str!("../../../../std/native_tasks.rs"))),
            "native_buffer" => Some((
                concat!(
                    include_str!("../../../../std/native_buffer.mika"),
                    "\n",
                    include_str!("../../../../std/buffer.mika")
                ),
                concat!(
                    "\nmod buffer {\n",
                    include_str!("../../../../crates/astra-vm/src/native_services/buffer.rs"),
                    "\n}\n",
                    include_str!("../../../../std/native_buffer_host.rs")
                ),
            )),
            "native_system" => Some((
                concat!(
                    include_str!("../../../../std/native_system.mika"),
                    "\n",
                    include_str!("../../../../std/native_easy_system.mika")
                ),
                concat!(
                    "\nmod system_permissions {\n",
                    include_str!("../../../../crates/astra-vm/src/system_permissions.rs"),
                    "\n}\n",
                    "\nmod system_gallery {\n",
                    include_str!("../../../../crates/astra-vm/src/system_gallery.rs"),
                    "\n}\n",
                    "\nmod system_platform {\n",
                    include_str!("../../../../crates/astra-vm/src/system_platform.rs"),
                    "\n}\n",
                    "\nmod system_advanced {\n",
                    include_str!(
                        "../../../../crates/astra-vm/src/native_services/system_advanced.rs"
                    ),
                    "\n}\n",
                    "\nmod system {\n",
                    include_str!("../../../../crates/astra-vm/src/native_services/system.rs"),
                    "\n}\n",
                    include_str!("../../../../std/native_system_host.rs")
                ),
            )),
            "native_schema" => Some(("", include_str!("../../../../std/native_schema.rs"))),
            "native_effect" => Some((
                "",
                concat!(
                    include_str!("../../../../std/native_effect.rs"),
                    "\n",
                    include_str!("../../../../std/native_effect_host.rs"),
                    "\n",
                    include_str!("../../../../std/native_effect_collections.rs"),
                    "\nmod effect_runtime {\n",
                    include_str!("../../../../std/native_effect_runtime.rs"),
                    "\n}\n",
                    include_str!("../../../../std/native_effect_commands.rs"),
                    "\n",
                    include_str!("../../../../std/native_effect_fx.rs")
                ),
            )),
            "native_image" => Some(("", include_str!("../../../../std/native_image.rs"))),
            "native_ai" => Some(("", native_ai_source())),
            "native_pdf" => Some(("", include_str!("../../../../std/native_pdf.rs"))),
            "native_uikit" => Some(("", include_str!("../../../../std/native_uikit.rs"))),
            "native_path" => Some((
                "",
                concat!(
                    "mod shared_path {\n",
                    include_str!("../../../../std/path_lexical.rs"),
                    "\n}\n",
                    include_str!("../../../../std/native_path.rs")
                ),
            )),
            "native_process" => Some((
                "",
                concat!(
                    include_str!("../../../../std/host_process.rs"),
                    "\n",
                    include_str!("../../../../std/native_process.rs")
                ),
            )),
            "native_terminal" => Some(("", include_str!("../../../../std/native_terminal.rs"))),
            "native_container" => Some((
                "",
                concat!(
                    include_str!("../../../../std/host_process.rs"),
                    "\nmod shared_container_plan {\n",
                    include_str!("../../../../std/container_plan.rs"),
                    "\n}\n",
                    "\nmod shared_container_metrics {\n",
                    include_str!("../../../../std/container_metrics.rs"),
                    "\n}\n",
                    include_str!("../../../../std/native_container.rs")
                ),
            )),
            "native_c" => Some((
                "",
                concat!(
                    include_str!("../../../../std/native_c_runtime.rs"),
                    "\n",
                    include_str!("../../../../std/native_c.rs")
                ),
            )),
            "native_pubsub" => Some((
                "",
                concat!(
                    "mod shared_pubsub {\n",
                    include_str!("../../../../crates/astra-vm/src/native_services/pubsub.rs"),
                    "\n}\n",
                    include_str!("../../../../std/native_pubsub.rs")
                ),
            )),
            "native_events" => Some((
                "",
                concat!(
                    "mod shared_events {\n",
                    include_str!("../../../../crates/astra-vm/src/native_services/events.rs"),
                    "\n}\n",
                    include_str!("../../../../std/native_events.rs")
                ),
            )),
            "native_browser" => Some((
                "",
                concat!(
                    include_str!("../../../../std/host_process.rs"),
                    "\n",
                    include_str!("../../../../std/browser_host.rs"),
                    "\n",
                    include_str!("../../../../std/embedded_browser.rs"),
                    "\n",
                    include_str!("../../../../std/native_browser.rs")
                ),
            )),
            "native_js" => Some((
                "",
                concat!(
                    include_str!("../../../../std/host_process.rs"),
                    "\n",
                    include_str!("../../../../std/js_host.rs"),
                    "\n",
                    include_str!("../../../../std/native_js.rs")
                ),
            )),
            "text_data" => Some(("", TEXT_DATA_NATIVE)),
            portable_data::NAME => Some((portable_data::SOURCE, "")),
            "zlib_bytes" => Some(("", ZLIB_BYTES_NATIVE)),
            "pqc" => Some(("", PQC_NATIVE)),
            "http_guarded" => Some(("", include_str!("../../../../std/http_guarded.rs"))),
            "time" => Some((&TIME_SOURCE, TIME_HOST)),
            "fs" => Some((FS_SOURCE, FS_PORTABLE)),
            "ws" => Some((WS_SOURCE, "")),
            "reflect" => Some((REFLECT_SOURCE, "")),
            "asm" => Some((
                portable_std::ASM_ENCODERS,
                include_str!("../../../../std/asm_wat.rs"),
            )),
            "fmt" => portable_std::module(name).map(|library| {
                (
                    library.source,
                    "fn native_math_to_bits64(value: f64) -> i64 { value.to_bits() as i64 }",
                )
            }),
            _ => shared_services::sources(name)
                .or_else(|| portable_std::module(name).map(|library| (library.source, ""))),
        }
    }

    /// Transpile a Mikasa-written std module, promote its top-level `fn`s to
    /// `pub fn`, and wrap it with the native helper block in
    /// `pub mod <mod_name> { ... }`.
    /// Transpile a std module's `.crs` into the **crate-root** Rust source for
    /// a standalone library crate (no `pub mod` wrapper). cforge writes this as
    /// `__mikasa__/std/<name>/src/lib.rs`. Most std modules export their
    /// functions automatically, while portable_data uses the shared allowlist.
    fn transpile_std_module_lib(mod_name: &str, crs_source: &str, native: &str) -> String {
        // The Rust compatibility parser accepts an alias for a class method's
        // vector return type, while the direct-native path needs the explicit
        // type when combined with the sealed text_data library. Keep the
        // same implementation, adapt only these return type spellings.
        // The Rust compatibility parser distinguishes owned strings from
        // borrowed &str and uses usize for Vec indices and lengths.
        let source = if mod_name == "csv" {
            // Preserve the native range contract at the Rust boundary.
            crs_source.replace("IO<IntRange<0,2>>", "int")
                .replace("IO<int>", "int")
                .replace("IntRange<1,2>", "int")
                .replace("IntRange<4,786432>", "int")
                .replace("csv_rewrite(maximum: int, report: bool) {", "csv_rewrite(maximum: int, report: bool) {\n    if maximum < 4 || maximum > 786432 { csv_invalid_limit() }")
        } else if mod_name == "native_system" || shared_services::sources(mod_name).is_some() {
            crs_source
                .replace("func str ", "func String ")
                .replace("static str ", "static String ")
                .replace("    str ", "    String ")
                .replace("return \"\"", "return String::new()")
                .replace("size = ids.len()", "size = __mika_count(ids.len())")
        } else if mod_name == "native_buffer" {
            crs_source
                .replace("    str ", "    String ")
                .replace("size = values.len()", "size = __mika_count(values.len())")
                .replace("values[i]", "values[__mika_index(i)]")
                .replace("size = words.len()*8", "size = __mika_count(words.len())*8")
                .replace("at+i*8+j", "at+__mika_count(i)*8+j")
        } else if mod_name == "fmt" {
            crs_source
                .replace(
                    "class Fmt {",
                    "type FmtBytes = Vec<int>\ntype FmtCheckedBytes = Result<Vec<int>,int>\nclass Fmt {",
                )
                .replace("static Vec<int>", "static FmtBytes")
                .replace("static Result<Vec<int>,int>", "static FmtCheckedBytes")
        } else {
            crs_source.to_owned()
        };
        let mut tk = Tokenizer::new(source);
        let tokens = tk.tokenize();
        let mut sub = Parser::new(tokens);
        let raw = sub.parse();

        let body = raw.replace("fn main() {}", "").trim_end().to_string();
        let body = if mod_name == "csv" {
            body.replace("eprintln(", "eprintln!(\"{}\", ")
        } else {
            body
        };

        // Promote module functions to `pub fn` so `mod::{X}` resolves — but
        // ONLY where `pub` is legal. A `fn` inside a `trait` body or a trait
        // `impl ... for ...` block must NOT be `pub` (rustc E0449). A `fn` at
        // module top level, or inside an inherent `impl Type { }` (whose
        // methods are called externally, e.g. `r.keys()`), DOES need `pub`.
        // Track a stack of enclosing blocks; `no_promote` is true inside a
        // trait / trait-impl block. Brace bookkeeping is line-granular, which
        // suits the one-construct-per-line generated Rust.
        // Block-kind stack: 0 = ordinary block / inherent impl / fn body,
        // 1 = no-promote (trait body or `impl ... for ...`), 2 = a top-level
        // `struct` body (its fields must become `pub` for cross-module access).
        const OTHER: u8 = 0;
        const NO_PROMOTE: u8 = 1;
        const STRUCT: u8 = 2;
        let expose_fn = |line: &str| {
            if line.starts_with("fn __mika_kind(") {
                return false;
            }
            let exports = if mod_name == portable_data::NAME {
                Some(portable_data::EXPORTS)
            } else {
                portable_std::module(mod_name).map(|library| library.exports)
            };
            exports.is_none_or(|exports| {
                line.strip_prefix("fn ").is_some_and(|function| {
                    function
                        .split('(')
                        .next()
                        .is_some_and(|name| exports.contains(&name.trim()))
                })
            })
        };
        let mut stack: Vec<u8> = Vec::new();
        let promoted = body
            .lines()
            .map(|line| {
                let trimmed = line.trim_start();
                let depth = stack.len();
                let in_no_promote = stack.contains(&NO_PROMOTE);
                let innermost_is_struct = stack.last() == Some(&STRUCT);
                let indent = &line[..line.len() - trimmed.len()];
                // What needs `pub` to be reachable as `mod::X`:
                //  - `fn`: module top level OR inside an inherent `impl` (methods
                //    called externally) — never inside a trait/trait-impl.
                //  - type/const decls at module top level (depth 0).
                //  - struct FIELDS directly inside a top-level `struct` body
                //    (so `resp.status` works from another module).
                let promote = if trimmed.starts_with("pub ") {
                    false
                } else if trimmed.starts_with("fn ") {
                    !in_no_promote
                        && !(mod_name == "native_math"
                            && depth == 0
                            && trimmed.starts_with("fn __geo_"))
                        && expose_fn(trimmed)
                } else if innermost_is_struct {
                    // A field line (`name: Type,`); not the closing brace.
                    trimmed.contains(':') && !trimmed.starts_with('}')
                } else if depth == 0 {
                    trimmed.starts_with("struct ")
                        || trimmed.starts_with("enum ")
                        || trimmed.starts_with("trait ")
                        || trimmed.starts_with("type ")
                        || trimmed.starts_with("const ")
                        || trimmed.starts_with("static ")
                } else {
                    false
                };
                let out = if promote {
                    format!("{}pub {}", indent, trimmed)
                } else {
                    line.to_string()
                };
                // Classify a brace that OPENS a block. `impl ... for ...` and
                // `trait` are no-promote; a depth-0 `struct` is a field zone;
                // everything else is ordinary.
                let frame = if trimmed.starts_with("trait ")
                    || (trimmed.starts_with("impl") && trimmed.contains(" for "))
                {
                    NO_PROMOTE
                } else if depth == 0 && trimmed.starts_with("struct ") {
                    STRUCT
                } else {
                    OTHER
                };
                for ch in line.chars() {
                    if ch == '{' {
                        stack.push(frame);
                    } else if ch == '}' {
                        stack.pop();
                    }
                }
                out
            })
            .collect::<Vec<_>>()
            .join("\n");

        format!(
            "#![allow(dead_code, unused_imports, unused_mut, unused_variables, clippy::all)]\n{}\n\n{}\n",
            promoted, native
        )
    }

    /// External crate deps (pinned `name@version`) a std module's crate needs.
    fn std_module_crate_deps(name: &str) -> &'static [&'static str] {
        match name {
            "asm" => &[
                "asm-kit@=0.3.0+riscv_v+sve",
                "wat@=1.252.0",
                "wasmparser@!=0.252.0+std+validate+features+simd+component-model",
            ],
            "native_system" => &["sysinfo@!=0.37.2+system+disk+network+apple-app-store","serde_json@1","libc@0.2","windows-sys@0.61.2+Win32_Foundation+Win32_System_Threading+Win32_System_SystemInformation+Win32_System_Performance"],
            "http" => &["ureq@2", "serde_json@1"],
            "json" => &["serde_json@1"],
            "pqc" => &[
                "aws-lc-rs@!=1.17.0+non-fips+prebuilt-nasm",
                "zeroize@=1.9.0",
            ],
            "zlib_bytes" => &["miniz_oxide@=0.8.9", "zlib-rs@=0.6.10"],
            "native_tasks" => &["tokio@1+rt-multi-thread+time+sync"],
            "native_js" => &["serde_json@1"],
            "native_schema" => &["serde@1", "serde_json@1"],
            "native_browser" => &[
                "serde_json@1",
                "tungstenite@=0.30.0",
                "url@2",
                "base64@0.22",
            ],
            "native_image" => &[
                "image@!=0.25.10+jpeg+png+bmp+gif+webp+tiff+qoi",
                "jpeg-encoder@!=0.7.1+std",
                "resvg@!=0.51.0",
                "quick-xml@0.40.1",
            ],
            // Those of crates/mikasa-http and crates/mikasa-ai.
            "native_ai" | "native_tls" => &[
                "httparse@1.10",
                "reqwest@!0.13.4+rustls-no-provider+http2+gzip+system-proxy",
                "rustls@!0.23+ring+std+tls12",
                "rustls-native-certs@0.8",
                "webpki-roots@1",
                "tokio@1.52.3+rt+rt-multi-thread+net+time+sync+macros+io-util",
                "bytes@1",
                "http-body@1",
                "hyper@1+client+http1+http2+server",
                "hyper-util@0.1+client-legacy+http1+service+tokio",
                "http-body-util@0.1",
                "h3@0.0.8",
                "h3-quinn@0.0.10",
                "async-compression@0.4+tokio+gzip",
                "tokio-util@0.7+io",
                "futures-util@!0.3+std",
                "quinn@!=0.11.11+runtime-tokio+rustls-ring",
                "tokio-rustls@!0.26+ring+tls12",
                "serde_json@1",
            ],
            "native_pdf" => &["lopdf@!=0.38.0", "image@!=0.25.10+jpeg+png"],
            "native_uikit" => &["serde_json@1"],
            "native_container" => &["serde@1+derive", "serde_json@1"],
            "native_c" => &["libloading@=0.8.9", "sha2@0.10"],
            "native_terminal" => &[
                "anstream@1",
                "terminal_size@=0.4.4",
                "crossterm@!=0.29.0+events+windows",
                "unicode-width@=0.2.2",
            ],
            _ => shared_services::deps(name),
        }
    }

    /// Transpile + prepend every native std module the program imported.
    fn prepend_used_std_modules(&mut self) {
        // Each used std module becomes a SEPARATE local crate (cforge writes it
        // to `__mikasa__/std/<name>/`). Here we transpile its lib source, hand
        // it to the result for cforge to emit, and prepend a
        // `use mikasa_<name> as <name>;` alias so existing `<name>::fn` /
        // `use <name>::{X}` references resolve against the crate.
        let mut targets: Vec<(String, &'static str, &'static str)> = Vec::new();
        if self.result.cstd_is_used() {
            // The crate keeps the `cstd` name internally; the alias is `mika`,
            // which is what new code imports. `cstd` still resolves because the
            // import was rewritten to `mika` before it reached here.
            targets.push(("mika".to_string(), CSTD_SOURCE, CSTD_NATIVE));
        }
        let direct = self.result.used_std_modules();
        for name in direct.iter().cloned() {
            if let Some((crs, native)) = Self::std_module_sources(&name) {
                targets.push((name, crs, native));
            }
        }
        if targets.iter().any(|(name, _, _)| name == "native_effect")
            && !targets.iter().any(|(name, _, _)| name == "native_tasks")
        {
            if let Some((crs, native)) = Self::std_module_sources("native_tasks") {
                targets.push(("native_tasks".to_string(), crs, native));
            }
        }
        let mut dependencies = Vec::new();
        for (name, _, _) in &targets {
            dependencies.extend(Self::service_dependencies(name));
        }
        for name in dependencies {
            if !targets.iter().any(|(existing, _, _)| existing == name) {
                let (source, native) =
                    Self::std_module_sources(name).expect("bundled service dependency");
                targets.push((name.to_string(), source, native));
            }
        }
        let mut aliases = String::new();
        if let Some((stream, _, _)) = targets.iter().find(|(name, _, _)| {
            matches!(name.as_str(), "native_base64" | "csv" | "zlib") && direct.contains(name)
        }) {
            aliases.push_str(&format!(
                "use mikasa_{stream}::{{native_read,native_write}};\n"
            ));
        }
        for (name, crs, native) in &targets {
            if name == "sync" && direct.contains(name) {
                aliases.push_str("use mikasa_sync::{ArcValue as _, ArcElements as _};\n");
            }
            let lib = Self::transpile_std_module_lib(name, crs, native);
            self.result.add_std_lib_crate(name, &lib);
            if matches!(name.as_str(), "mika" | "native_tasks") || direct.contains(name) {
                aliases.push_str(&format!("use mikasa_{name} as {name};\n"));
            }
        }
        if !aliases.is_empty() {
            self.result.prepend_value(&aliases);
        }
        // When `reflect` is imported, auto-derive `impl reflect::Reflect` for
        // every recorded (non-generic) struct, appended after the struct defs.
        self.result.append_reflect_impls();
    }

    fn prepend_vec_ext_if_used(&mut self) {
        if !self.emit_prelude {
            return;
        }
        let haystack = format!("{}{}", self.result.value, self.result.main_function_code);
        if (haystack.contains(".byte_len(") || haystack.contains(".byte_at("))
            && !haystack.contains("trait __MikasaUtf8")
        {
            self.result.prepend_value(
                r#"#[allow(dead_code)]
trait __MikasaUtf8 {
    fn byte_len(&self) -> i64;
    fn byte_at(&self, index:i64) -> i64;
}
impl __MikasaUtf8 for str {
    fn byte_len(&self) -> i64 { self.len() as i64 }
    fn byte_at(&self,index:i64) -> i64 {
        usize::try_from(index).ok().and_then(|i|self.as_bytes().get(i)).map_or(-1,|b|i64::from(*b))
    }
}
"#,
            );
        }
        if [".map_put(", ".map_has(", ".map_get_or("]
            .iter()
            .any(|m| haystack.contains(m))
            && !haystack.contains("trait __MikasaMap")
        {
            self.result.prepend_value(
                r#"#[allow(dead_code)]
trait __MikasaMap<K,V> {
    fn map_put(&mut self,key:K,value:V) -> bool;
    fn map_get_or(&self,key:K,default:V) -> V;
    fn map_has(&self,key:K) -> bool;
}
impl<K: PartialEq,V: Copy> __MikasaMap<K,V> for Vec<(K,V)> {
    fn map_put(&mut self,key:K,value:V) -> bool {
        if let Some(row)=self.iter_mut().find(|r|r.0==key) {row.1=value; true}
        else if self.len()>=4096 {false} else {self.push((key,value));true}
    }
    fn map_get_or(&self,key:K,default:V) -> V {self.iter().find(|r|r.0==key).map_or(default,|r|r.1)}
    fn map_has(&self,key:K) -> bool { self.iter().any(|r|r.0==key) }
}
"#,
            );
        }
        let needed = [
            ".map(",
            ".filter(",
            ".find(",
            ".any(",
            ".all(",
            ".for_each(",
            ".reduce(",
            ".sorted(",
            ".reversed(",
            ".show(",
        ]
        .iter()
        .any(|pat| haystack.contains(pat));
        if !needed || haystack.contains("trait __MikasaVecExt") {
            return;
        }
        let ext = concat!(
            "#[allow(dead_code)]\n",
            "trait __MikasaVecExt<T: Clone> {\n",
            "    fn map<U, F: FnMut(T) -> U>(&self, f: F) -> Vec<U>;\n",
            "    fn filter<F: FnMut(T) -> bool>(&self, f: F) -> Vec<T>;\n",
            "    fn find<F: FnMut(T) -> bool>(&self, f: F) -> Option<T>;\n",
            "    fn any<F: FnMut(T) -> bool>(&self, f: F) -> bool;\n",
            "    fn all<F: FnMut(T) -> bool>(&self, f: F) -> bool;\n",
            "    fn for_each<F: FnMut(T)>(&self, f: F);\n",
            "    fn reduce<U, F: FnMut(U, T) -> U>(&self, init: U, f: F) -> U;\n",
            "    fn reversed(&self) -> Vec<T>;\n",
            "    fn sorted(&self) -> Vec<T> where T: PartialOrd;\n",
            "    /// Display-friendly list text for `$vec` / `${vec.show()}` interpolation.\n",
            "    fn show(&self) -> String where T: std::fmt::Display;\n",
            "}\n",
            "impl<T: Clone> __MikasaVecExt<T> for [T] {\n",
            "    fn map<U, F: FnMut(T) -> U>(&self, mut f: F) -> Vec<U> { self.iter().cloned().map(|x| f(x)).collect() }\n",
            "    fn filter<F: FnMut(T) -> bool>(&self, mut f: F) -> Vec<T> { self.iter().cloned().filter(|x| f(x.clone())).collect() }\n",
            "    fn find<F: FnMut(T) -> bool>(&self, mut f: F) -> Option<T> { self.iter().cloned().find(|x| f(x.clone())) }\n",
            "    fn any<F: FnMut(T) -> bool>(&self, mut f: F) -> bool { self.iter().cloned().any(|x| f(x)) }\n",
            "    fn all<F: FnMut(T) -> bool>(&self, mut f: F) -> bool { self.iter().cloned().all(|x| f(x)) }\n",
            "    fn for_each<F: FnMut(T)>(&self, mut f: F) { for x in self.iter().cloned() { f(x); } }\n",
            "    fn reduce<U, F: FnMut(U, T) -> U>(&self, mut init: U, mut f: F) -> U { for x in self.iter().cloned() { init = f(init, x); } init }\n",
            "    fn reversed(&self) -> Vec<T> { let mut v = self.to_vec(); v.reverse(); v }\n",
            "    fn sorted(&self) -> Vec<T> where T: PartialOrd { let mut v = self.to_vec(); v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)); v }\n",
            "    fn show(&self) -> String where T: std::fmt::Display {\n",
            "        let mut s = String::from(\"[\");\n",
            "        for (i, x) in self.iter().enumerate() {\n",
            "            if i > 0 { s.push_str(\", \"); }\n",
            "            s.push_str(&x.to_string());\n",
            "        }\n",
            "        s.push(']');\n",
            "        s\n",
            "    }\n",
            "}\n\n",
        );
        self.result.prepend_value(ext);
    }

    /// Emit the guard type that backs `defer`. Its `Drop` invokes the closure,
    /// and Rust drops locals in reverse declaration order, so two `defer`s in
    /// one scope run last-registered first. The closure is `FnMut` so the body
    /// may mutate captured bindings.
    fn prepend_phantom_use_if_used(&mut self) {
        if !self.uses_phantom || !self.emit_prelude {
            return;
        }
        let haystack = format!("{}{}", self.result.value, self.result.main_function_code);
        if haystack.contains("use std::marker::PhantomData")
            || haystack.contains("use core::marker::PhantomData")
        {
            return;
        }
        self.result
            .prepend_value("#[allow(unused_imports)]\nuse std::marker::PhantomData;\n\n");
    }

    /// Prefer `Display`, fall back to `Debug` for `$x` / `${expr}` args.
    /// Autoref specialization: `(&Wrap(x)).out()` picks Display when available.
    fn prepend_mika_show_if_used(&mut self) {
        if !self.uses_mika_show || !self.emit_prelude {
            return;
        }
        let haystack = format!("{}{}", self.result.value, self.result.main_function_code);
        if haystack.contains("macro_rules! __mika_show") {
            return;
        }
        // Macro + tag dispatch (anyhow-style autoref specialization):
        // Display wins when available; Debug is the fallback. Must be a macro
        // so method resolution sees the concrete type at each `$x` site.
        let helper = concat!(
            "#[allow(dead_code)]\n",
            "mod __mika_show_spec {\n",
            "    pub struct __MikaDisplayTag;\n",
            "    pub struct __MikaDebugTag;\n",
            "    pub trait __MikaDisplayKind {\n",
            "        #[inline]\n",
            "        fn __mika_kind(&self) -> __MikaDisplayTag { __MikaDisplayTag }\n",
            "    }\n",
            "    impl<T: std::fmt::Display> __MikaDisplayKind for T {}\n",
            "    pub trait __MikaDebugKind {\n",
            "        #[inline]\n",
            "        fn __mika_kind(&self) -> __MikaDebugTag { __MikaDebugTag }\n",
            "    }\n",
            "    impl<T: std::fmt::Debug> __MikaDebugKind for &T {}\n",
            "    impl __MikaDisplayTag {\n",
            "        #[inline]\n",
            "        pub fn show(self, v: &impl std::fmt::Display) -> String { v.to_string() }\n",
            "    }\n",
            "    impl __MikaDebugTag {\n",
            "        #[inline]\n",
            "        pub fn show(self, v: &impl std::fmt::Debug) -> String { format!(\"{:?}\", v) }\n",
            "    }\n",
            "}\n",
            "#[allow(unused_macros)]\n",
            "macro_rules! __mika_show {\n",
            "    ($e:expr) => {{\n",
            "        #[allow(unused_imports)]\n",
            "        use __mika_show_spec::{__MikaDisplayKind, __MikaDebugKind};\n",
            "        match $e {\n",
            "            v => (&v).__mika_kind().show(&v),\n",
            "        }\n",
            "    }};\n",
            "}\n\n",
        );
        self.result.prepend_value(helper);
    }

    fn prepend_defer_guard_if_used(&mut self) {
        if !self.uses_defer {
            return;
        }
        // A raw pointer, not a reference: the guard must not hold a borrow of
        // the closure, or every later use of a captured binding would conflict
        // with it. The closure itself is kept alive in a `ManuallyDrop<Option>`
        // declared just before the guard, so the pointer stays valid until the
        // guard's `Drop` runs — which is before that slot is dropped.
        let guard = concat!(
            "#[allow(dead_code)]\n",
            "fn identity<T>(x: T) -> T { x }\n",
            "struct __MikasaDefer(*mut dyn FnMut());\n",
            "impl Drop for __MikasaDefer {\n",
            "    fn drop(&mut self) { unsafe { (*self.0)(); } }\n",
            "}\n\n",
        );
        self.result.prepend_value(guard);
    }

    fn prepend_keypath_helper_if_used(&mut self) {
        if !self.uses_keypath {
            return;
        }
        self.result.mark_keypath_usage();
        let helper = concat!(
            "#[allow(dead_code)]\n",
            "struct __MikaKeyPath<Root, Value> {\n",
            "    get: fn(&Root) -> &Value,\n",
            "    get_mut: fn(&mut Root) -> &mut Value,\n",
            "}\n",
            "impl<Root, Value> __MikaKeyPath<Root, Value> {\n",
            "    fn get<'a>(&self, root: &'a Root) -> &'a Value { (self.get)(root) }\n",
            "    fn get_mut<'a>(&self, root: &'a mut Root) -> &'a mut Value { (self.get_mut)(root) }\n",
            "}\n\n",
        );
        self.result.prepend_value(helper);
    }

    pub fn parse(&mut self) -> String {
        self.parse_impl(true)
    }

    /// Emit a library's standalone functions directly for rustc, without
    /// formatting the final output. The caller must resolve or reject imports
    /// and non-function items before using this fast path.
    pub fn parse_unformatted(&mut self) -> String {
        self.parse_impl(false)
    }

    fn parse_impl(&mut self, format: bool) -> String {
        if !self.contracts.errors.is_empty() {
            return self
                .contracts
                .errors
                .iter()
                .map(|error| format!("::core::compile_error!({error:?});\n"))
                .collect();
        }
        loop {
            if self.eof {
                // Always emit the data-type aliases (`use serde_json::{json,
                // Value as JsonValue}`, etc.). The call is a no-op unless a
                // data type was actually marked used on the result — robust to
                // the paths that set `uses_json` without the parser's
                // `uses_data_types` flag.
                // Codable runtime first, then imports/aliases on top of it.
                self.result.prepend_codable_runtime();
                self.result.add_data_type_aliases();
                self.prepend_vec_ext_if_used();
                self.prepend_defer_guard_if_used();
                self.prepend_phantom_use_if_used();
                self.prepend_mika_show_if_used();
                self.prepend_keypath_helper_if_used();
                self.prepend_used_std_modules();
                self.result.append_codable_impls();
                self.result.write_main_function();
                if !self.contracts.start.is_empty() || !self.contracts.finish.is_empty() {
                    self.result.value.push_str("\n::core::compile_error!(\"could not apply all Mikasa function contracts\");\n");
                }
                break if format {
                    self.result.get().expect("Format Error")
                } else {
                    std::mem::take(&mut self.result.value)
                };
            }

            let token_info = self
                .current()
                .map(|t| (t.kind, t.value.clone(), t.struct_brace));
            if let Some((dispatched_kind, dispatched_value, dispatched_struct_brace)) = token_info {
                // Optional-chaining bookkeeping. Done before dispatch so the
                // closing `)` of any open chain is emitted *before* the token
                // that ends the chain (operator, separator, or a closing
                // delimiter that's about to leave our depth).
                self.maybe_close_optional_chains_for(dispatched_kind, &dispatched_value);

                match dispatched_kind {
                    TokenKind::Eof => {
                        self.eof = true;
                    }
                    TokenKind::DocComment => {
                        // `///` / `//!` doc comments are preserved verbatim so
                        // rustdoc sees them. Force them to the module stream so a
                        // top-level doc lands right before its item (a fn/struct
                        // also emits there), then swallow the trailing newline so
                        // no stray `;` separates the doc from the item.
                        self.append(&format!("{}\n", self.value()), AppendMode::ForceAppend);
                        self.next();
                        while self.kind() == TokenKind::Newline {
                            self.next();
                        }
                    }
                    TokenKind::In => {
                        // `in` sits between an identifier (e.g. the loop
                        // variable) and an expression, so it needs spaces on
                        // both sides regardless of what came before.
                        self.append(" in ", AppendMode::Append);
                        self.next();
                    }
                    TokenKind::OptionalChain => {
                        self.parse_optional_chain().consume_var(&mut self.current);
                    }
                    TokenKind::InterpolatedString => {
                        self.parse_interpolated_string()
                            .or(|| self.parse_any())
                            .consume_var(&mut self.current);
                    }
                    TokenKind::Keyword | TokenKind::As
                        if self.seen_import && self.is_import_list && dispatched_value == "as" =>
                    {
                        self.parse_import()
                            .or(|| self.parse_any())
                            .consume_var(&mut self.current);
                    }
                    TokenKind::Identifier
                    | TokenKind::Keyword
                    | TokenKind::For
                    | TokenKind::Loop
                    | TokenKind::While
                    | TokenKind::Break
                    | TokenKind::Continue => {
                        self.parse_mut()
                            .or(|| self.parse_var())
                            .or(|| self.parse_alias_item())
                            .or(|| self.parse_type_declaration())
                            .or(|| self.parse_actor_definition())
                            .or(|| self.parse_class_definition())
                            .or(|| self.parse_struct_definition())
                            .or(|| self.parse_impl_block())
                            .or(|| self.parse_enum_definition())
                            .or(|| self.parse_function())
                            .or(|| self.parse_any())
                            .consume_var(&mut self.current);
                    }
                    TokenKind::ParametersEnd | TokenKind::ParametersStart => {
                        self.parse_function_params().consume_var(&mut self.current);
                    }
                    TokenKind::BracketStart => {
                        self.parse_bracket().consume_var(&mut self.current);
                    }
                    TokenKind::ParamType => {
                        if self.result.is_function && self.result.is_mikasa_function {
                            if let Some((ty, end)) = self.generic_type_at(self.current) {
                                self.append(&ty, AppendMode::Append);
                                self.current = end;
                                self.check_eof();
                                continue;
                            }
                        }
                        let rendered = convert_type(&self.value());
                        if rendered == "_" {
                            self.append("impl Clone", AppendMode::Append);
                        } else {
                            self.append(&rendered, AppendMode::Append);
                        }
                        self.next();
                    }
                    TokenKind::Param => {
                        let name = self.value();
                        if let Some((ty, end)) = self.reference_vector_parameter_type() {
                            self.append(&ty, AppendMode::Append);
                            self.current = end;
                            self.check_eof();
                            continue;
                        }
                        self.append(
                            self.reference_parameter_alias(&name).unwrap_or(&name),
                            AppendMode::Append,
                        );
                        self.next();
                    }
                    TokenKind::Json | TokenKind::Xml | TokenKind::Toml => {
                        // Note: We only convert the type, but don't mark as used yet
                        // Will be marked when actually used in operations
                        self.append(&convert_type(&self.value()), AppendMode::Append);
                        self.next();
                    }
                    TokenKind::Lifetime => {
                        // The referent needs a space after a lifetime name.
                        self.append(&self.value(), AppendMode::Append);
                        self.append(" ", AppendMode::Append);
                        self.next();
                    }
                    TokenKind::ReturnType => {
                        // Capture the full return type, including any generic
                        // arguments that immediately follow (e.g.
                        // `Result<i32, ParseIntError>`). Without this the
                        // parser would only take the bare name and let the
                        // `<...>` leak into the function signature.
                        //
                        // Generic brackets are tokenized as `Operator("<")` /
                        // `Operator(">")` (the comparison-sign rule fires
                        // before the angle-bracket rule), not `AngleStart` /
                        // `AngleEnd`, so we discriminate by value here.
                        let mut full = convert_type(&self.value());
                        let mut consumed = 1;

                        // Collect `::segment` path parts so a QUALIFIED return
                        // type works (`std::collections::HashMap`,
                        // `serde_json::Value`). The tokenizer marks only the
                        // first segment as `ReturnType`; without this the rest
                        // of the path leaks into the function name and the bare
                        // first segment becomes the (wrong) return type.
                        loop {
                            let is_colons = self
                                .select(self.current + consumed)
                                .map(|t| t.value == "::")
                                .unwrap_or(false);
                            if !is_colons {
                                break;
                            }
                            full.push_str("::");
                            consumed += 1;
                            if let Some(seg) = self.select(self.current + consumed) {
                                full.push_str(&seg.value);
                                consumed += 1;
                            } else {
                                break;
                            }
                        }

                        let next_is_open_generic = matches!(
                            self.select(self.current + consumed),
                            Some(t)
                                if (t.kind == TokenKind::AngleStart)
                                    || (t.kind == TokenKind::Operator && t.value == "<")
                        );

                        if next_is_open_generic {
                            full.push('<');
                            consumed += 1;
                            let mut depth: usize = 1;
                            while let Some(t) = self.select(self.current + consumed) {
                                consumed += 1;
                                let is_open = (t.kind == TokenKind::AngleStart)
                                    || (t.kind == TokenKind::Operator && t.value == "<");
                                let is_close = (t.kind == TokenKind::AngleEnd)
                                    || (t.kind == TokenKind::Operator && t.value == ">");
                                if is_open {
                                    depth += 1;
                                    full.push('<');
                                } else if is_close {
                                    depth -= 1;
                                    full.push('>');
                                    if depth == 0 {
                                        break;
                                    }
                                } else {
                                    full.push_str(&t.value);
                                }
                            }
                        }

                        if matches!(
                            self.select(self.current + consumed)
                                .map(|t| t.value.as_str()),
                            Some("?" | "!")
                        ) {
                            full.push_str(&self.select(self.current + consumed).unwrap().value);
                            consumed += 1;
                        }

                        if self.value() == "auto" {
                            let inferred = self.infer_auto_return(self.current + consumed);
                            self.result.return_type(inferred);
                        } else {
                            self.result.return_type(convert_type(&full));
                        }
                        for _ in 0..consumed {
                            self.next();
                        }
                    }
                    TokenKind::BraceStart | TokenKind::BraceEnd => {
                        self.parse_import()
                            .or(|| self.parse_function_body())
                            .or(|| self.parse_any())
                            .consume_var(&mut self.current);
                    }
                    TokenKind::From
                    | TokenKind::ModuleVar
                    | TokenKind::ModulePath
                    | TokenKind::Import => {
                        self.parse_import()
                            .or(|| self.parse_any())
                            .consume_var(&mut self.current);
                    }
                    TokenKind::Comma if self.seen_import && self.is_import_list => {
                        self.parse_import()
                            .or(|| self.parse_any())
                            .consume_var(&mut self.current);
                    }
                    TokenKind::Operator => {
                        // `func<T> name` fallback if `<` stayed an Operator.
                        if self.expect_function_name && dispatched_value == "<" {
                            self.buffer_fn_generics();
                        } else {
                            self.parse_operator()
                                .or(|| self.parse_any())
                                .consume_var(&mut self.current);
                        }
                    }
                    TokenKind::Regex => {
                        self.parse_regex()
                            .or(|| self.parse_any())
                            .consume_var(&mut self.current);
                    }
                    TokenKind::Struct => {
                        self.parse_struct_definition()
                            .or(|| self.parse_any())
                            .consume_var(&mut self.current);
                    }
                    TokenKind::Impl => {
                        self.parse_impl_block()
                            .or(|| self.parse_any())
                            .consume_var(&mut self.current);
                    }
                    TokenKind::Trait => {
                        self.parse_trait_definition()
                            .or(|| self.parse_any())
                            .consume_var(&mut self.current);
                    }
                    TokenKind::Attribute => {
                        // Attributes always live at module level — force them
                        // there regardless of current function context, and
                        // swallow the trailing newline so no stray `;` lands
                        // between the attribute and its item.
                        self.append(&self.value(), AppendMode::ForceAppend);
                        self.result.force_append("\n", false);
                        self.next();
                        while self.kind() == TokenKind::Newline {
                            self.next();
                        }
                    }
                    // Leftover `@resultBuilder` / `@propertyWrapper` markers
                    // (field/func forms are lowered in sugar). Skip silently.
                    TokenKind::AtIdent => {
                        self.next();
                        while self.kind() == TokenKind::Newline {
                            self.next();
                        }
                    }
                    // Key paths are lowered in sugar to `__MikaKeyPath { … }`.
                    TokenKind::KeyPathStart => {
                        self.append("\\", AppendMode::Append);
                        self.next();
                    }
                    // `(a, b) = expr` — try tuple destructuring before
                    // falling back to a plain parenthesised expression.
                    TokenKind::ParenthesesStart => {
                        self.parse_tuple_destructure()
                            .or(|| {
                                self.append(&self.value(), AppendMode::Append);
                                Consumed::consume(1)
                            })
                            .consume_var(&mut self.current);
                    }
                    TokenKind::AngleStart if self.expect_function_name => {
                        self.buffer_fn_generics();
                    }
                    TokenKind::String => {
                        // A plain string literal as a DIRECT struct-literal
                        // field value is `&str`, but the field is typically
                        // `String`. Emit `"..".into()` so Rust coerces it to the
                        // field's type (works for `String` and `&str`). Only
                        // inside a struct literal at the field-value depth — a
                        // bare `mut name = "Brian"` (no struct) stays `&str`.
                        let in_field_value = matches!(
                            self.struct_lit_stack.last(),
                            Some(Some(d)) if *d == self.chain_delim_depth
                        );
                        // Don't coerce when the literal is followed by a method
                        // call / field access (`"Brian".to_string()`): the `.`
                        // chain already determines the type, and inserting
                        // `.into()` first (`"Brian".into().to_string()`) makes
                        // the `.into()` target ambiguous (E0282).
                        let next_is_chain = matches!(
                            self.select(self.current + 1)
                                .map(|t| (t.kind, t.value.clone())),
                            Some((TokenKind::Dot, _))
                        ) || matches!(
                            self.select(self.current + 1).map(|t| t.value.clone()),
                            Some(v) if v == "."
                        );
                        let next_is_colon = self
                            .select(self.current + 1)
                            .map(|t| t.value == ":")
                            .unwrap_or(false);
                        let coerce = in_field_value
                            && !next_is_chain
                            && !next_is_colon
                            && !self.is_inside_json_macro();
                        if coerce {
                            self.append(&format!("{}.into()", self.value()), AppendMode::Append);
                        } else {
                            self.append(&self.value(), AppendMode::Append);
                        }
                        self.next();
                    }
                    _ => {
                        self.append(&self.value(), AppendMode::Append);
                        self.next();
                    }
                }

                // After dispatch, update the chain-tracking depth based on
                // the kind we just processed. Opens go up, closes go down.
                match dispatched_kind {
                    TokenKind::ParenthesesStart
                    | TokenKind::ParametersStart
                    | TokenKind::BracketStart
                    | TokenKind::BraceStart => {
                        self.chain_delim_depth += 1;
                    }
                    TokenKind::ParenthesesEnd
                    | TokenKind::ParametersEnd
                    | TokenKind::BracketEnd
                    | TokenKind::BraceEnd
                        if self.chain_delim_depth > 0 =>
                    {
                        self.chain_delim_depth -= 1;
                    }
                    _ => {}
                }

                // Track struct-literal nesting so a string literal in a field
                // value can be coerced (`"Ana".into()`). The tokenizer flagged
                // the `{`/`}` of a struct literal with `struct_brace`. Record
                // the depth just inside the brace so we only coerce DIRECT field
                // values, not strings nested in a call/array argument.
                match dispatched_kind {
                    TokenKind::BraceStart => {
                        self.struct_lit_stack.push(if dispatched_struct_brace {
                            Some(self.chain_delim_depth)
                        } else {
                            None
                        });
                    }
                    TokenKind::BraceEnd => {
                        self.struct_lit_stack.pop();
                    }
                    _ => {}
                }
            } else {
                self.result.add_data_type_aliases();
                self.result.prepend_codable_runtime();
                self.prepend_used_std_modules();
                self.result.append_codable_impls();
                self.result.write_main_function();
                if !self.contracts.start.is_empty() || !self.contracts.finish.is_empty() {
                    self.result.value.push_str("\n::core::compile_error!(\"could not apply all Mikasa function contracts\");\n");
                }
                break self.result.get().expect("Format Error");
            }

            self.check_eof();
        }
    }
}

pub fn parse(tokens: Vec<Token>) -> String {
    let mut parser = Parser::new(tokens);
    parser.parse()
}

/// Like [`parse`], but resolves relative `from "./x.crs"` imports using the
/// source file path and project root (emits `crate::…` / `super::…`).
pub fn parse_with_paths(
    tokens: Vec<Token>,
    source_path: Option<std::path::PathBuf>,
    project_root: Option<std::path::PathBuf>,
) -> String {
    let mut parser = Parser::new(tokens).with_paths(source_path, project_root);
    parser.parse()
}

/// True when seeing this token (at the same depth as an open optional chain)
/// should close that chain. The chain is closed *before* the breaker is
/// emitted, so e.g. `obj?.foo + 1` becomes `obj.as_ref().map(|c| c.foo) + 1`.
///
/// Rules:
/// * `.` / `?.` / `(` / `[` keep the chain open — they're how method-call,
///   field-access, indexing, and nested optional-chaining continue.
/// * Closing delimiters at chain depth mean we're leaving the enclosing
///   scope, so the chain ends here.
/// * Statement separators and `{` (block start) end the chain.
/// * Any other operator ends the chain (it's the start of a binary op, the
///   try operator `?`, etc.).
fn is_chain_breaker(kind: TokenKind, value: &str) -> bool {
    match kind {
        TokenKind::Dot => false,
        TokenKind::OptionalChain => false,
        TokenKind::ParenthesesStart | TokenKind::ParametersStart | TokenKind::BracketStart => false,
        // Identifiers/literals can follow `.method`, so they continue.
        TokenKind::Identifier
        | TokenKind::Number
        | TokenKind::String
        | TokenKind::InterpolatedString
        | TokenKind::Keyword
        | TokenKind::Param
        | TokenKind::ParamType
        | TokenKind::AtIdent
        | TokenKind::KeyPathStart => false,
        // Closing delimiters at chain depth: chain ends before depth drops.
        TokenKind::ParenthesesEnd
        | TokenKind::ParametersEnd
        | TokenKind::BracketEnd
        | TokenKind::BraceEnd => true,
        // Block start, separators.
        TokenKind::BraceStart
        | TokenKind::Comma
        | TokenKind::Semicolon
        | TokenKind::Newline
        | TokenKind::Eof => true,
        // Comparison angles.
        TokenKind::AngleStart | TokenKind::AngleEnd | TokenKind::Range => true,
        // Operators: `.` is already filtered above; everything else (`+`,
        // `-`, `=`, `==`, `?` try, …) ends the chain.
        TokenKind::Operator => value != ".",
        _ => false,
    }
}

/// The engine of `@ai` as one file for a generated project: its crates become modules of it.
fn http_source() -> String {
    let mut http = include_str!("../../../../crates/mikasa-http/src/lib.rs").to_owned();
    for (name, source) in [
        (
            "direct",
            include_str!("../../../../crates/mikasa-http/src/direct.rs"),
        ),
        (
            "quic_client",
            include_str!("../../../../crates/mikasa-http/src/quic_client.rs"),
        ),
        (
            "secure",
            include_str!("../../../../crates/mikasa-http/src/secure.rs"),
        ),
    ] {
        let (declared, inline) = (
            format!("mod {name};"),
            format!("mod {name} {{\n{source}\n}}"),
        );
        assert!(http.contains(&declared), "@http has no module {name}");
        http = http.replacen(&declared, &inline, 1);
    }
    // Generated projects always carry the QUIC dependencies.
    http.replace("#[cfg(test)]\nmod tests;", "")
        .replace(r#"cfg(feature = "quic")"#, "cfg(all())")
        .replace(r#"cfg(not(feature = "quic"))"#, "cfg(any())")
}

fn native_ai_source() -> &'static str {
    static WHOLE: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        let http = http_source();
        let mut all = String::from(
            "mod engine {\n#![allow(dead_code, unused_imports, non_snake_case, deprecated)]\n",
        );
        for (name, source) in [
            ("http", http.as_str()),
            (
                "client",
                include_str!("../../../../crates/mikasa-ai/src/client.rs"),
            ),
            (
                "live",
                include_str!("../../../../crates/mikasa-ai/src/live.rs"),
            ),
            (
                "wire",
                include_str!("../../../../crates/mikasa-ai/src/wire.rs"),
            ),
            (
                "handles",
                include_str!("../../../../crates/mikasa-ai/src/handles.rs"),
            ),
        ] {
            all += &format!("mod {name} {{\n{source}\n}}\n");
        }
        all + "pub use handles::Handles;\n}\n" + include_str!("../../../../std/native_ai.rs")
    });
    &WHOLE
}

#[cfg(test)]
mod http_source_tests {
    #[test]
    fn generated_projects_keep_http3() {
        // A Windows checkout may carry CRLF.
        let source = super::http_source().replace("\r\n", "\n");
        assert!(!source.contains(r#"feature = "quic""#));
        assert!(source.contains("#[cfg(all())]\nmod quic_client {"));
        assert!(source.contains("#[cfg(any())]\nmod quic_client {"));
    }
}
