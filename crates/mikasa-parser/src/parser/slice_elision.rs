//! Add an explicit generated Rust lifetime for the bounded conditional
//! read-only slice projection. Other ambiguous signatures remain untouched.
use mikasa_syntax::{
    expr::{Block, ExprKind, Literal, Stmt, Type, UnOp},
    program::{parse_tokenized, Item, Param},
    tokenizer::{
        kind::TokenKind,
        tokens::{Data, Token},
    },
};

const REGION: &str = "'__mika_slice";

pub(super) fn rewrite(mut tokens: Vec<Token>) -> Vec<Token> {
    let mut depth = 0usize;
    let mut insertions = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        match token.kind {
            TokenKind::BraceStart => depth += 1,
            TokenKind::BraceEnd => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth != 0 || token.value != "func" || token.kind != TokenKind::Keyword {
            continue;
        }
        if tokens[..i]
            .iter()
            .rev()
            .take_while(|t| {
                !matches!(
                    t.kind,
                    TokenKind::Newline | TokenKind::Semicolon | TokenKind::BraceEnd
                )
            })
            .any(|t| t.value == "unsafe")
        {
            continue;
        }
        let Some(ret) = tokens
            .get(i + 1)
            .filter(|t| t.kind == TokenKind::ReturnType)
        else {
            continue;
        };
        let element = match ret.value.replace([' ', '\t'], "").as_str() {
            "&[int]" | "&[i64]" => "i64",
            "&[bool]" => "bool",
            _ => continue,
        };
        let Some(open) = (i + 2..tokens.len()).find(|&p| {
            matches!(
                tokens[p].kind,
                TokenKind::BraceStart | TokenKind::Newline | TokenKind::Semicolon
            )
        }) else {
            continue;
        };
        if tokens[open].kind != TokenKind::BraceStart {
            continue;
        }
        // Skip the AST parse unless exactly two reference tokens occur in the header.
        let refs: Vec<_> = (i + 2..open).filter(|&p| tokens[p].value == "&").collect();
        if refs.len() != 2 {
            continue;
        }
        let mut braces = 1usize;
        let Some(end) = (open + 1..tokens.len()).find(|&p| {
            match tokens[p].kind {
                TokenKind::BraceStart => braces += 1,
                TokenKind::BraceEnd => braces -= 1,
                _ => {}
            }
            braces == 0
        }) else {
            continue;
        };
        let program = parse_tokenized("", tokens[i..=end].to_vec());
        let [Item::Function {
            params,
            body,
            is_unsafe: false,
            ..
        }] = program.items.as_slice()
        else {
            continue;
        };
        if program.errors.is_empty() && is_projection(params, body, element) {
            insertions.push((i + 1, [refs[0], refs[1]], element));
        }
    }
    let synth = |kind, value: &str| Token::new(kind, value.into(), value.len(), Data::None, true);
    for (ret, refs, element) in insertions.into_iter().rev() {
        tokens[ret].value = format!("&{REGION} [{element}]");
        for idx in refs.into_iter().rev() {
            tokens.insert(idx + 1, synth(TokenKind::Lifetime, REGION));
        }
        tokens.splice(
            ret..ret,
            [
                synth(TokenKind::Operator, "<"),
                synth(TokenKind::Lifetime, REGION),
                synth(TokenKind::Operator, ">"),
            ],
        );
    }
    tokens
}

fn is_projection(params: &[Param], body: &Block, element: &str) -> bool {
    let [Stmt::If {
        cond,
        let_pattern: None,
        then,
        els: Some(els),
        ..
    }] = body.stmts.as_slice()
    else {
        return false;
    };
    let (None, ExprKind::Ident(flag), Stmt::BlockStmt(other)) =
        (body.tail.as_ref(), &cond.kind, els.as_ref())
    else {
        return false;
    };
    let (Some(a), Some(b)) = (range_source(then, params), range_source(other, params)) else {
        return false;
    };
    a != b && params.iter().enumerate().all(|(idx, p)| {
        if idx == a || idx == b {
            matches!((&p.ty, element), (Some(Type::Named(name, args)), "i64") if args.is_empty() && matches!(name.as_str(), "&Vec<i64>" | "&Vec<int>"))
                || matches!((&p.ty, element), (Some(Type::Named(name, args)), "bool") if args.is_empty() && name == "&Vec<bool>")
        } else if p.name == *flag {
            p.ty == Some(Type::Bool)
        } else {
            p.ty == Some(Type::Int)
        }
    }) && params.iter().any(|p| p.name == *flag && p.ty == Some(Type::Bool))
}

fn range_source(body: &Block, params: &[Param]) -> Option<usize> {
    let (
        [Stmt::Return {
            value: Some(value), ..
        }],
        None,
    ) = (body.stmts.as_slice(), body.tail.as_ref())
    else {
        return None;
    };
    let ExprKind::Unary {
        op: UnOp::Ref,
        expr,
    } = &value.kind
    else {
        return None;
    };
    let ExprKind::Index { base, index } = &expr.kind else {
        return None;
    };
    let ExprKind::Ident(owner) = &base.kind else {
        return None;
    };
    let ExprKind::Range {
        start,
        end,
        inclusive: false,
    } = &index.kind
    else {
        return None;
    };
    let valid_end = |kind: &ExprKind| match kind {
        ExprKind::Literal(Literal::Int(_)) => true,
        ExprKind::Ident(name) => params
            .iter()
            .any(|p| p.name == *name && p.ty == Some(Type::Int)),
        _ => false,
    };
    if !valid_end(&start.kind) || !valid_end(&end.kind) {
        return None;
    }
    params.iter().position(|p| p.name == *owner)
}
