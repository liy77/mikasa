//! Round-trip check: Rust -> Mikasa -> Rust must give back the same syntax tree.

use crate::port::block_like;
use quote::ToTokens;
use syn::visit_mut::VisitMut;

#[derive(Debug)]
pub struct Mismatch {
    pub message: String,
}

/// Ports `rust`, translates the result back and compares both syntax trees.
pub fn round_trip(rust: &str) -> Result<String, Mismatch> {
    let mika = crate::from_rust(rust).map_err(|e| Mismatch {
        message: format!("port: {e}"),
    })?;
    let back = crate::to_rust(&mika).map_err(|e| Mismatch {
        message: format!("desugar: {e}"),
    })?;
    same(rust, &back).map_err(|m| Mismatch { message: m.message })?;
    Ok(mika)
}

/// Compares two Rust sources up to the spellings Mikasa normalizes.
pub fn same(original: &str, translated: &str) -> Result<(), Mismatch> {
    let a = normalized(original).map_err(|e| Mismatch {
        message: format!("original does not parse: {e}"),
    })?;
    let b = normalized(translated).map_err(|e| {
        let at = e.span().start();
        let line = translated
            .lines()
            .nth(at.line.saturating_sub(1))
            .unwrap_or("");
        Mismatch {
            message: format!(
                "translation does not parse at {}:{}: {e}\n  | {line}",
                at.line,
                at.column + 1
            ),
        }
    })?;
    if a.len() != b.len() {
        return Err(Mismatch {
            message: format!("item count differs: {} vs {}", a.len(), b.len()),
        });
    }
    for (x, y) in a.iter().zip(&b) {
        if x != y {
            let at = first_diff(x, y);
            let lo = at.saturating_sub(120);
            return Err(Mismatch {
                message: format!(
                    "item differs\n  original:   ...{}\n  translated: ...{}",
                    &x[lo..(at + 120).min(x.len())],
                    &y[lo.min(y.len())..(at + 120).min(y.len())]
                ),
            });
        }
    }
    Ok(())
}

fn first_diff(a: &str, b: &str) -> usize {
    let mut at = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
    while !a.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn normalized(src: &str) -> syn::Result<Vec<String>> {
    let mut file = syn::parse_file(src)?;
    file.attrs.retain(|a| !is_doc(a));
    Normalize.visit_file_mut(&mut file);
    Ok(file
        .items
        .iter()
        .map(|i| i.to_token_stream().to_string())
        .collect())
}

fn is_doc(a: &syn::Attribute) -> bool {
    a.path().is_ident("doc") && matches!(a.style, syn::AttrStyle::Inner(_))
}

struct Normalize;

impl Normalize {
    fn body(&mut self, block: &mut syn::Block) {
        let tail = match block.stmts.last_mut() {
            Some(syn::Stmt::Expr(syn::Expr::Return(r), None)) if r.attrs.is_empty() => {
                r.expr.take()
            }
            _ => None,
        };
        if let Some(e) = tail {
            block.stmts.pop();
            block.stmts.push(syn::Stmt::Expr(*e, None));
        }
    }
}

impl VisitMut for Normalize {
    fn visit_item_mod_mut(&mut self, m: &mut syn::ItemMod) {
        m.attrs.retain(|a| !is_doc(a));
        syn::visit_mut::visit_item_mod_mut(self, m);
    }
    fn visit_item_fn_mut(&mut self, f: &mut syn::ItemFn) {
        self.body(&mut f.block);
        syn::visit_mut::visit_item_fn_mut(self, f);
    }

    fn visit_impl_item_fn_mut(&mut self, f: &mut syn::ImplItemFn) {
        self.body(&mut f.block);
        syn::visit_mut::visit_impl_item_fn_mut(self, f);
    }

    fn visit_trait_item_fn_mut(&mut self, f: &mut syn::TraitItemFn) {
        if let Some(b) = &mut f.default {
            self.body(b);
        }
        syn::visit_mut::visit_trait_item_fn_mut(self, f);
    }

    fn visit_block_mut(&mut self, block: &mut syn::Block) {
        // `x = 1;` and `x = 1` at the end of a block are the same `()` value.
        if let Some(syn::Stmt::Expr(e, semi)) = block.stmts.last_mut() {
            if semi.is_some() && !block_like(e) && unit_like(e) {
                *semi = None;
            }
        }
        for stmt in &mut block.stmts {
            if let syn::Stmt::Expr(e, semi) = stmt {
                if block_like(e) {
                    *semi = None;
                }
            }
        }
        syn::visit_mut::visit_block_mut(self, block);
    }
}

fn unit_like(e: &syn::Expr) -> bool {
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
