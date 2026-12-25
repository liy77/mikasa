//! Rust -> precise Mikasa. The Rust source is parsed with `syn`, and only the spots where
//! Mikasa is spelled differently are edited in the original text, so comments, blank lines and
//! layout carry over. The rules mirror `desugar` exactly, which is what makes the round trip
//! (Rust -> Mikasa -> Rust) reproduce the original syntax tree.

use crate::lexer::{is_all_caps, lex, Kind};
use proc_macro2::{LineColumn, Span, TokenStream, TokenTree};
use quote::ToTokens;
use std::collections::HashSet;
use syn::visit::Visit;

#[derive(Debug)]
pub struct Error {
    pub message: String,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// Identifiers Mikasa reserves that a Rust file may use as names.
pub const RESERVED: &[&str] = &["func", "void"];

pub fn from_rust(src: &str) -> Result<String, Error> {
    let file = syn::parse_file(src).map_err(|e| {
        let at = e.span().start();
        Error {
            message: format!("{}:{}: {e}", at.line, at.column + 1),
        }
    })?;
    let tokens = lex(src).map_err(|e| Error {
        message: format!("line {}: {}", e.line, e.message),
    })?;
    if let Some(t) = tokens
        .iter()
        .find(|t| t.kind == Kind::Ident && RESERVED.contains(&t.text.as_str()))
    {
        return Err(Error {
            message: format!(
                "line {}: `{}` is a Mikasa keyword; rename it before porting",
                t.line, t.text
            ),
        });
    }
    let idents: Vec<(usize, String)> = tokens
        .iter()
        .enumerate()
        .filter(|(i, t)| t.kind == Kind::Ident && !crate::lexer::is_path_segment(&tokens, *i))
        .map(|(_, t)| (t.start, t.text.clone()))
        .collect();
    let mut p = Porter {
        src,
        lines: line_starts(src),
        idents,
        edits: Vec::new(),
        funcs: Vec::new(),
    };
    p.visit_file(&file);
    p.inner_docs();
    Ok(p.apply())
}

fn line_starts(src: &str) -> Vec<usize> {
    let mut v = vec![0];
    for (i, b) in src.bytes().enumerate() {
        if b == b'\n' {
            v.push(i + 1);
        }
    }
    v
}

struct Porter<'a> {
    src: &'a str,
    lines: Vec<usize>,
    idents: Vec<(usize, String)>,
    edits: Vec<(usize, usize, String)>,
    /// Byte offset of the `fn` keyword of each enclosing function.
    funcs: Vec<usize>,
}

impl<'a> Porter<'a> {
    fn offset(&self, lc: LineColumn) -> usize {
        let start = self.lines[lc.line - 1];
        let line_end = self.lines.get(lc.line).copied().unwrap_or(self.src.len());
        let text = &self.src[start..line_end];
        start
            + text
                .char_indices()
                .nth(lc.column)
                .map_or(text.len(), |(i, _)| i)
    }

    fn start(&self, span: Span) -> usize {
        self.offset(span.start())
    }

    fn end(&self, span: Span) -> usize {
        self.offset(span.end())
    }

    /// Byte range covered by every token of `node`.
    fn range(&self, node: &dyn ToTokens) -> Option<(usize, usize)> {
        let mut lo = usize::MAX;
        let mut hi = 0;
        self.walk(node.to_token_stream(), &mut lo, &mut hi);
        (lo != usize::MAX).then_some((lo, hi))
    }

    fn walk(&self, ts: TokenStream, lo: &mut usize, hi: &mut usize) {
        for tt in ts {
            match tt {
                TokenTree::Group(g) => {
                    *lo = (*lo).min(self.start(g.span_open()));
                    *hi = (*hi).max(self.end(g.span_close()));
                }
                other => {
                    *lo = (*lo).min(self.start(other.span()));
                    *hi = (*hi).max(self.end(other.span()));
                }
            }
        }
    }

    fn delete(&mut self, from: usize, to: usize) {
        self.edits.push((from, to - from, String::new()));
    }

    fn insert(&mut self, at: usize, text: &str) {
        self.edits.push((at, 0, text.to_string()));
    }

    fn apply(mut self) -> String {
        self.edits.sort_by_key(|e| (e.0, e.1));
        let mut out = String::with_capacity(self.src.len());
        let mut at = 0;
        for (pos, del, ins) in &self.edits {
            if *pos < at {
                continue;
            }
            out.push_str(&self.src[at..*pos]);
            out.push_str(ins);
            at = pos + del;
        }
        out.push_str(&self.src[at..]);
        out
    }

    fn seen(&self, upto: usize) -> HashSet<&str> {
        let from = self.funcs.last().copied().unwrap_or(0);
        self.idents
            .iter()
            .filter(|(at, _)| *at >= from && *at < upto)
            .map(|(_, t)| t.as_str())
            .collect()
    }

    /// `//!` and `/*!` become plain comments: Mikasa tooling reads them as stray tokens.
    fn inner_docs(&mut self) {
        let src = self.src;
        let lines = self.lines.clone();
        for (n, &start) in lines.iter().enumerate() {
            let end = lines.get(n + 1).copied().unwrap_or(src.len());
            let line = &src[start..end];
            let trimmed = line.trim_start();
            if trimmed.starts_with("//!") || trimmed.starts_with("/*!") {
                let at = start + (line.len() - trimmed.len()) + 2;
                self.delete(at, at + 1);
            }
        }
    }

    /// Drops a `;` that ends its line; one followed by more code on the same line stays.
    fn semi(&mut self, span: Span) {
        let s = self.start(span);
        let rest = self.src[s + 1..].split('\n').next().unwrap_or("").trim();
        if rest.is_empty() || rest.starts_with("//") || rest.starts_with('}') {
            self.delete(s, s + 1);
        }
    }

    fn signature(&mut self, sig: &syn::Signature) {
        let fn_start = self.start(sig.fn_token.span);
        let ret = match &sig.output {
            syn::ReturnType::Default => "void".to_string(),
            syn::ReturnType::Type(_, ty) => {
                let (a, b) = self.range(ty).expect("return type has tokens");
                let close = self.end(sig.paren_token.span.close());
                self.delete(close, b);
                self.src[a..b].to_string()
            }
        };
        self.edits.push((fn_start, 2, format!("func {ret}")));
    }

    fn function(&mut self, sig: &syn::Signature, block: Option<&syn::Block>) {
        self.signature(sig);
        for input in &sig.inputs {
            self.visit_fn_arg(input);
        }
        if let Some(block) = block {
            self.funcs.push(self.start(sig.fn_token.span));
            self.block(block, true);
            self.funcs.pop();
        }
    }

    fn block(&mut self, block: &syn::Block, fn_body: bool) {
        let n = block.stmts.len();
        for (k, stmt) in block.stmts.iter().enumerate() {
            let last = k + 1 == n;
            match stmt {
                syn::Stmt::Local(local) => {
                    self.local(local);
                    if let Some(init) = &local.init {
                        self.visit_expr(&init.expr);
                        if let Some((_, diverge)) = &init.diverge {
                            self.visit_expr(diverge);
                        }
                    }
                }
                syn::Stmt::Item(item) => self.visit_item(item),
                syn::Stmt::Expr(e, semi) => {
                    match semi {
                        Some(s) => {
                            if !block_like(e) && (!last || assign_like(e)) {
                                self.semi(s.span);
                            }
                        }
                        None => {
                            if last
                                && fn_body
                                && !block_like(e)
                                && !matches!(e, syn::Expr::Return(_))
                                && attrs(e).is_empty()
                            {
                                if let Some((a, _)) = self.range(e) {
                                    self.insert(a, "return ");
                                }
                            }
                        }
                    }
                    self.visit_expr(e);
                }
                syn::Stmt::Macro(m) => match &m.semi_token {
                    Some(s) if !last => self.semi(s.span),
                    None if last
                        && fn_body
                        && m.attrs.is_empty()
                        && !matches!(m.mac.delimiter, syn::MacroDelimiter::Brace(_)) =>
                    {
                        if let Some((a, _)) = self.range(&m.mac.path) {
                            self.insert(a, "return ");
                        }
                    }
                    _ => {}
                },
            }
        }
    }

    fn local(&mut self, local: &syn::Local) {
        let let_start = self.start(local.let_token.span);
        let let_end = self.end(local.let_token.span);
        let pat_start = self.range(&local.pat).map_or(let_end, |r| r.0);
        let has_init = local.init.as_ref().is_some_and(|i| i.diverge.is_none());
        let bare = match &local.pat {
            syn::Pat::Ident(pi) if pi.by_ref.is_none() && pi.subpat.is_none() && has_init => {
                if pi.mutability.is_some() {
                    true
                } else {
                    let name = pi.ident.to_string();
                    !is_all_caps(&name) && !self.seen(let_start).contains(name.as_str())
                }
            }
            syn::Pat::Type(pt) if has_init => {
                matches!(&*pt.pat, syn::Pat::Ident(pi) if pi.by_ref.is_none() && pi.subpat.is_none())
            }
            _ => false,
        };
        if bare {
            self.delete(let_start, pat_start);
        }
        self.semi(local.semi_token.span);
    }
}

fn attrs(e: &syn::Expr) -> &[syn::Attribute] {
    match e {
        syn::Expr::Block(b) => &b.attrs,
        syn::Expr::Call(c) => &c.attrs,
        syn::Expr::MethodCall(c) => &c.attrs,
        syn::Expr::Path(p) => &p.attrs,
        syn::Expr::Macro(m) => &m.attrs,
        syn::Expr::Lit(l) => &l.attrs,
        syn::Expr::Struct(s) => &s.attrs,
        syn::Expr::Paren(p) => &p.attrs,
        syn::Expr::Tuple(t) => &t.attrs,
        syn::Expr::Unary(u) => &u.attrs,
        syn::Expr::Binary(b) => &b.attrs,
        syn::Expr::Field(f) => &f.attrs,
        syn::Expr::Reference(r) => &r.attrs,
        _ => &[],
    }
}

/// Expressions Rust accepts as a statement without a semicolon.
pub fn block_like(e: &syn::Expr) -> bool {
    matches!(
        e,
        syn::Expr::If(_)
            | syn::Expr::Match(_)
            | syn::Expr::Loop(_)
            | syn::Expr::While(_)
            | syn::Expr::ForLoop(_)
            | syn::Expr::Block(_)
            | syn::Expr::Unsafe(_)
            | syn::Expr::Const(_)
            | syn::Expr::TryBlock(_)
    )
}

/// Statements whose value is `()` (or `!`), so dropping their semicolon keeps the block's type.
fn assign_like(e: &syn::Expr) -> bool {
    match e {
        syn::Expr::Assign(_)
        | syn::Expr::Return(_)
        | syn::Expr::Break(_)
        | syn::Expr::Continue(_) => true,
        syn::Expr::Binary(b) => matches!(
            b.op,
            syn::BinOp::AddAssign(_)
                | syn::BinOp::SubAssign(_)
                | syn::BinOp::MulAssign(_)
                | syn::BinOp::DivAssign(_)
                | syn::BinOp::RemAssign(_)
                | syn::BinOp::BitXorAssign(_)
                | syn::BinOp::BitAndAssign(_)
                | syn::BinOp::BitOrAssign(_)
                | syn::BinOp::ShlAssign(_)
                | syn::BinOp::ShrAssign(_)
        ),
        _ => false,
    }
}

impl<'a, 'ast> Visit<'ast> for Porter<'a> {
    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        self.function(&f.sig, Some(&f.block));
    }

    fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
        self.function(&f.sig, Some(&f.block));
    }

    fn visit_trait_item_fn(&mut self, f: &'ast syn::TraitItemFn) {
        self.function(&f.sig, f.default.as_ref());
    }

    fn visit_foreign_item_fn(&mut self, _: &'ast syn::ForeignItemFn) {}

    fn visit_item_use(&mut self, u: &'ast syn::ItemUse) {
        self.semi(u.semi_token.span);
    }

    fn visit_item_const(&mut self, c: &'ast syn::ItemConst) {
        self.semi(c.semi_token.span);
        self.visit_expr(&c.expr);
    }

    fn visit_item_static(&mut self, s: &'ast syn::ItemStatic) {
        self.semi(s.semi_token.span);
        self.visit_expr(&s.expr);
    }

    fn visit_item_type(&mut self, t: &'ast syn::ItemType) {
        self.semi(t.semi_token.span);
    }

    fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
        match (&m.content, &m.semi) {
            (Some((_, items)), _) => {
                for item in items {
                    self.visit_item(item);
                }
            }
            (None, Some(s)) => self.semi(s.span),
            _ => {}
        }
    }

    fn visit_item_extern_crate(&mut self, e: &'ast syn::ItemExternCrate) {
        self.semi(e.semi_token.span);
    }

    fn visit_item_macro(&mut self, m: &'ast syn::ItemMacro) {
        if let Some(s) = &m.semi_token {
            if m.ident.is_none() {
                self.semi(s.span);
            }
        }
    }

    fn visit_impl_item_const(&mut self, c: &'ast syn::ImplItemConst) {
        self.semi(c.semi_token.span);
        self.visit_expr(&c.expr);
    }

    fn visit_impl_item_type(&mut self, t: &'ast syn::ImplItemType) {
        self.semi(t.semi_token.span);
    }

    fn visit_trait_item_const(&mut self, c: &'ast syn::TraitItemConst) {
        self.semi(c.semi_token.span);
        if let Some((_, e)) = &c.default {
            self.visit_expr(e);
        }
    }

    fn visit_trait_item_type(&mut self, t: &'ast syn::TraitItemType) {
        self.semi(t.semi_token.span);
    }

    fn visit_block(&mut self, b: &'ast syn::Block) {
        self.block(b, false);
    }
}
