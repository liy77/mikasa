//! Shared plain-source admission and AWS-LC host state for the closed PQC
//! profiles. The plan is not serialized or accepted from a guest.
#![forbid(unsafe_code)]
use crate::stdlib_pqc::provider;
use mikasa_syntax::{
    expr::{Expr, ExprKind, Literal, Stmt, StrPart, UnOp},
    program::{self, ImportKind, Item},
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::Read,
    path::Path,
};
use zeroize::Zeroizing;

const MAX_SOURCE: u64 = 16 * 1024;
const MAX_TOKENS: usize = 512;
pub(crate) const MAX_STMTS: usize = 48;
const MAX_HANDLES: usize = MAX_STMTS * 3;
const MAX_LITERAL: usize = 128;
const SHAPE: &str = "unsupported hosted PQC source: expected one named pqc import and a plain main with typed operations";
pub(crate) const DISPATCH: &str = "invalid hosted PQC operation or opaque handle";
type Check<T> = Result<T, &'static str>;

#[repr(i32)]
#[derive(Clone, Copy)]
pub(crate) enum Op {
    Keygen,
    Public,
    Export,
    Import,
    Encapsulate,
    Ciphertext,
    SentSecret,
    Decapsulate,
    Derive,
    CheckEqual,
    Print,
}

impl Op {
    #[cfg(feature = "jit")]
    pub(crate) fn decode(id: i32) -> Option<Self> {
        [
            Self::Keygen,
            Self::Public,
            Self::Export,
            Self::Import,
            Self::Encapsulate,
            Self::Ciphertext,
            Self::SentSecret,
            Self::Decapsulate,
            Self::Derive,
            Self::CheckEqual,
            Self::Print,
        ]
        .get(usize::try_from(id).ok()?)
        .copied()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Private,
    Public,
    PublicWire,
    Encapsulated,
    Secret,
    Derived,
}

/// A private checked plan independent of machine-code format. Operand indices
/// and their static kinds have already been checked by the source admission
/// pass. They are not an externally readable/writable artifact or FFI table.
#[derive(Clone, Copy)]
pub(crate) enum Operand {
    Literal(i64),
    Local(u32),
}

pub(crate) struct Step {
    pub(crate) op: Op,
    pub(crate) a: Operand,
    pub(crate) b: Operand,
    pub(crate) destination: Option<u32>,
}

pub(crate) struct Plan {
    pub(crate) steps: Vec<Step>,
    pub(crate) strings: Vec<String>,
}

struct Lower {
    steps: Vec<Step>,
    locals: BTreeMap<String, (u32, Kind)>,
    strings: Vec<String>,
    texts: BTreeMap<String, i64>,
    imports: BTreeSet<String>,
    admitted: usize,
}

impl Lower {
    fn text(&mut self, expr: &Expr) -> Check<i64> {
        if let ExprKind::Ident(name) = &expr.kind {
            return self.texts.get(name).copied().ok_or(SHAPE);
        }
        let ExprKind::Literal(Literal::Str(template)) = &expr.kind else {
            return Err(SHAPE);
        };
        let [StrPart::Lit(text)] = template.parts.as_slice() else {
            return Err(SHAPE);
        };
        if text.is_empty() || text.len() > MAX_LITERAL || text.chars().any(char::is_control) {
            return Err("hosted PQC requires a nonempty plain text literal up to 128 bytes");
        }
        let id = self.strings.len() as i64;
        self.strings.push(text.clone());
        Ok(id)
    }

    fn local(&self, expr: &Expr, kind: Kind) -> Check<u32> {
        let ExprKind::Ident(name) = &expr.kind else {
            return Err(SHAPE);
        };
        self.locals
            .get(name)
            .filter(|(_, actual)| *actual == kind)
            .map(|(index, _)| *index)
            .ok_or("hosted PQC received a missing or incompatible typed binding")
    }

    fn borrowed(&self, expr: &Expr, kind: Kind) -> Check<u32> {
        let ExprKind::Unary {
            op: UnOp::Ref,
            expr,
        } = &expr.kind
        else {
            return Err("hosted PQC expected an explicit shared reference");
        };
        self.local(expr, kind)
    }

    fn emit(&mut self, op: Op, a: Operand, b: Operand, destination: Option<u32>) {
        self.steps.push(Step {
            op,
            a,
            b,
            destination,
        });
    }

    fn value(&mut self, expr: &Expr, destination: u32) -> Check<Kind> {
        let (name, args) = call(unwrap(expr)?)?;
        if !self.imports.contains(name) {
            return Err("hosted PQC call requires its exact named import");
        }
        use Kind::*;
        let (op, a, b, out) = match (name, args) {
            ("keygen", []) => (
                Op::Keygen,
                Operand::Literal(0),
                Operand::Literal(0),
                Private,
            ),
            ("public_key", [a]) => (
                Op::Public,
                Operand::Local(self.borrowed(a, Private)?),
                Operand::Literal(0),
                Public,
            ),
            ("export_public_key", [a]) => (
                Op::Export,
                Operand::Local(self.borrowed(a, Public)?),
                Operand::Literal(0),
                PublicWire,
            ),
            ("import_public_key", [a]) => (
                Op::Import,
                Operand::Local(self.local(a, PublicWire)?),
                Operand::Literal(0),
                Public,
            ),
            ("encapsulate", [a]) => (
                Op::Encapsulate,
                Operand::Local(self.borrowed(a, Public)?),
                Operand::Literal(0),
                Encapsulated,
            ),
            ("decapsulate", [a, b]) => {
                let private = self.borrowed(a, Private)?;
                let ciphertext = self.part(b, "0", Op::Ciphertext)?;
                (
                    Op::Decapsulate,
                    Operand::Local(private),
                    Operand::Local(ciphertext),
                    Secret,
                )
            }
            ("derive_key_bytes", [a, b]) => {
                let ExprKind::Unary {
                    op: UnOp::Ref,
                    expr,
                } = &a.kind
                else {
                    return Err("hosted PQC expected a shared secret reference");
                };
                let secret = if matches!(expr.kind, ExprKind::Member { .. }) {
                    self.part(expr, "1", Op::SentSecret)?
                } else {
                    self.local(expr, Secret)?
                };
                (
                    Op::Derive,
                    Operand::Local(secret),
                    Operand::Literal(self.text(b)?),
                    Derived,
                )
            }
            _ => return Err(SHAPE),
        };
        self.emit(op, a, b, Some(destination));
        Ok(out)
    }

    fn part(&mut self, expr: &Expr, index: &str, op: Op) -> Check<u32> {
        let ExprKind::Member {
            base,
            field,
            optional: false,
        } = &expr.kind
        else {
            return Err(SHAPE);
        };
        if field != index {
            return Err(SHAPE);
        }
        let tuple = self.local(base, Kind::Encapsulated)?;
        let scratch = MAX_STMTS as u32;
        self.emit(
            op,
            Operand::Local(tuple),
            Operand::Literal(0),
            Some(scratch),
        );
        Ok(scratch)
    }

    fn statement(&mut self, stmt: &Stmt) -> Check<()> {
        match stmt {
            Stmt::Let {
                name,
                mutable: false,
                ty: None,
                value: Some(expr),
                ..
            } => {
                if self.locals.contains_key(name)
                    || self.texts.contains_key(name)
                    || self.imports.contains(name)
                    || matches!(name.as_str(), "println" | "assert_keys_equal")
                {
                    return Err("duplicate or reserved hosted PQC binding");
                }
                if matches!(expr.kind, ExprKind::Literal(Literal::Str(_))) {
                    let text = self.text(expr)?;
                    self.texts.insert(name.clone(), text);
                    return Ok(());
                }
                let index = self.locals.len() as u32;
                let kind = self.value(expr, index)?;
                self.locals.insert(name.clone(), (index, kind));
                self.admitted += 1;
                Ok(())
            }
            Stmt::Expr(expr) => self.effect(expr),
            _ => Err(SHAPE),
        }
    }

    fn effect(&mut self, expr: &Expr) -> Check<()> {
        let (name, args) = call(expr)?;
        match (name, args) {
            ("println", [arg]) if matches!(arg.kind, ExprKind::Literal(Literal::Str(_))) => {
                let text = self.text(arg)?;
                self.emit(Op::Print, Operand::Literal(text), Operand::Literal(0), None);
            }
            ("assert_keys_equal", [a, b]) => {
                let a = self.borrowed(a, Kind::Derived)?;
                let b = self.borrowed(b, Kind::Derived)?;
                self.emit(Op::CheckEqual, Operand::Local(a), Operand::Local(b), None);
            }
            _ => return Err(SHAPE),
        }
        Ok(())
    }
}

fn call(expr: &Expr) -> Check<(&str, &[Expr])> {
    let ExprKind::Call {
        callee,
        args,
        turbofish: None,
    } = &expr.kind
    else {
        return Err(SHAPE);
    };
    let ExprKind::Ident(name) = &callee.kind else {
        return Err(SHAPE);
    };
    Ok((name, args))
}

fn unwrap(expr: &Expr) -> Check<&Expr> {
    let ExprKind::Call {
        callee,
        args,
        turbofish: None,
    } = &expr.kind
    else {
        return Err(SHAPE);
    };
    if !args.is_empty() {
        return Err(SHAPE);
    }
    match &callee.kind {
        ExprKind::Member {
            base,
            field,
            optional: false,
        } if field == "unwrap" => Ok(base),
        _ => Err("hosted PQC provider binding requires an explicit unwrap()"),
    }
}

pub(crate) fn lower(source: &str) -> Check<Plan> {
    if source.len() as u64 > MAX_SOURCE || mikasa_syntax::ext::source_is_mui(source) {
        return Err("hosted PQC requires bounded plain Mikasa source");
    }
    let (tokens, error) = Tokenizer::source_tokens_with_error(source);
    if error.is_some() {
        return Err(SHAPE);
    }
    let mut nesting: Vec<u8> = Vec::new();
    let mut blocks = 0;
    let mut count = 0;
    let mut plain = Vec::new();
    for (mut token, range) in tokens {
        use TokenKind::*;
        match token.kind {
            Whitespace | Comment | DocComment | Newline | Eof => {}
            _ if blocks == 2 || count >= MAX_TOKENS => return Err(SHAPE),
            Unknown | Attribute | InterpolatedString => return Err(SHAPE),
            BraceStart if nesting.is_empty() => {
                nesting.push(b'}');
                count += 1;
            }
            BraceStart => return Err(SHAPE),
            BraceEnd => {
                if nesting.pop().filter(|c| *c == b'}').is_none() || !nesting.is_empty() {
                    return Err(SHAPE);
                }
                blocks += 1;
                count += 1;
            }
            ParametersStart | ParenthesesStart => {
                nesting.push(b')');
                count += 1;
            }
            ParametersEnd | ParenthesesEnd => {
                if nesting.pop().filter(|c| *c == b')').is_none() {
                    return Err(SHAPE);
                }
                count += 1;
            }
            _ => count += 1,
        }
        if nesting.len() > 6 {
            return Err(SHAPE);
        }
        if token.kind != TokenKind::DocComment {
            if let Some(loc) = &mut token.location_data {
                loc.range = (range.start, range.end);
            }
            plain.push(token);
        }
    }
    if blocks != 2 || !nesting.is_empty() {
        return Err(SHAPE);
    }
    let ast = program::parse_tokenized(source, plain);
    if !ast.errors.is_empty() {
        return Err(SHAPE);
    }
    let [Item::Import {
        kind: ImportKind::Items(names),
        path,
        ..
    }, Item::Function {
        name,
        params,
        return_type: None,
        is_unsafe: false,
        body,
        ..
    }] = ast.items.as_slice()
    else {
        return Err(SHAPE);
    };
    if path != "pqc"
        || name != "main"
        || !params.is_empty()
        || body.stmts.len() > MAX_STMTS
        || !crate::stdlib_pqc::supported_import(&ImportKind::Items(names.clone()))
    {
        return Err(SHAPE);
    }
    let mut lower = Lower {
        steps: Vec::new(),
        locals: BTreeMap::new(),
        strings: Vec::new(),
        texts: BTreeMap::new(),
        imports: names.iter().cloned().collect(),
        admitted: 0,
    };
    if lower.imports.len() != names.len() {
        return Err(SHAPE);
    }
    for stmt in &body.stmts {
        lower.statement(stmt)?;
    }
    if lower.admitted == 0 {
        return Err("hosted PQC source contains no ML-KEM operations");
    }
    if let Some(tail) = &body.tail {
        lower.effect(tail)?;
    }
    Ok(Plan {
        steps: lower.steps,
        strings: lower.strings,
    })
}

enum Value {
    Private(provider::PrivateKey),
    Public(provider::PublicKey),
    PublicWire(Vec<i64>),
    Encapsulated { wire: i64, secret: i64 },
    Ciphertext(Vec<i64>),
    Secret(provider::SharedSecret),
    Derived(Zeroizing<[u8; provider::DERIVED_KEY_BYTES]>),
}

pub(crate) struct Host {
    values: Vec<Value>,
    literals: Vec<String>,
    output: Vec<usize>,
}

type HostResult<T> = Result<T, String>;

impl Host {
    pub(crate) fn new(literals: Vec<String>) -> Self {
        Self {
            values: Vec::new(),
            literals,
            output: Vec::new(),
        }
    }

    pub(crate) fn into_output(self) -> Vec<String> {
        self.output
            .iter()
            .map(|&id| self.literals[id].clone())
            .collect()
    }

    fn value(&self, id: i64) -> HostResult<&Value> {
        id.checked_sub(1)
            .and_then(|i| usize::try_from(i).ok())
            .and_then(|i| self.values.get(i))
            .ok_or_else(|| DISPATCH.to_owned())
    }

    fn put(&mut self, value: Value) -> HostResult<i64> {
        if self.values.len() >= MAX_HANDLES {
            return Err("PQC host handle capacity exceeded".into());
        }
        self.values.push(value);
        Ok(self.values.len() as i64)
    }

    fn text(&self, id: i64) -> HostResult<&str> {
        usize::try_from(id)
            .ok()
            .and_then(|i| self.literals.get(i))
            .map(String::as_str)
            .ok_or_else(|| DISPATCH.to_owned())
    }

    pub(crate) fn execute(&mut self, op: Op, a: i64, b: i64) -> HostResult<i64> {
        use Value::*;
        let value = match op {
            Op::Keygen => Private(provider::keygen()?),
            Op::Public => match self.value(a)? {
                Private(key) => Public(provider::public_key(key)?),
                _ => return Err(DISPATCH.into()),
            },
            Op::Export => match self.value(a)? {
                Public(key) => PublicWire(provider::export_public_key(key)?),
                _ => return Err(DISPATCH.into()),
            },
            Op::Import => match self.value(a)? {
                PublicWire(wire) => Public(provider::import_public_key(wire.clone())?),
                _ => return Err(DISPATCH.into()),
            },
            Op::Encapsulate => {
                let Public(key) = self.value(a)? else {
                    return Err(DISPATCH.into());
                };
                let (ciphertext, secret) = provider::encapsulate(key)?;
                let wire = self.put(Ciphertext(ciphertext))?;
                let secret = self.put(Secret(secret))?;
                Encapsulated { wire, secret }
            }
            Op::Ciphertext => match self.value(a)? {
                Encapsulated { wire, .. } => return Ok(*wire),
                _ => return Err(DISPATCH.into()),
            },
            Op::SentSecret => match self.value(a)? {
                Encapsulated { secret, .. } => return Ok(*secret),
                _ => return Err(DISPATCH.into()),
            },
            Op::Decapsulate => match (self.value(a)?, self.value(b)?) {
                (Private(key), Ciphertext(wire)) => {
                    Secret(provider::decapsulate(key, wire.clone())?)
                }
                _ => return Err(DISPATCH.into()),
            },
            Op::Derive => match self.value(a)? {
                Secret(secret) => Derived(provider::derive_key_material(secret, self.text(b)?)?),
                _ => return Err(DISPATCH.into()),
            },
            Op::CheckEqual => match (self.value(a)?, self.value(b)?) {
                (Derived(a), Derived(b)) => {
                    aws_lc_rs::constant_time::verify_slices_are_equal(a.as_ref(), b.as_ref())
                        .map_err(|_| "pqc_derived_keys_differ".to_owned())?;
                    return Ok(0);
                }
                _ => return Err(DISPATCH.into()),
            },
            Op::Print => {
                self.text(a)?;
                if self.output.len() >= MAX_STMTS + 1 {
                    return Err("PQC output capacity exceeded".into());
                }
                self.output.push(a as usize);
                return Ok(0);
            }
        };
        self.put(value)
    }
}

pub(crate) fn read_source(path: &Path) -> Result<String, String> {
    if path.extension().and_then(|name| name.to_str()) != Some("mika")
        || !fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file())
    {
        return Err("hosted PQC expects an explicit regular .mika file".into());
    }
    let mut source = String::new();
    File::open(path)
        .map_err(|_| "unable to open PQC source")?
        .take(MAX_SOURCE + 1)
        .read_to_string(&mut source)
        .map_err(|_| "unable to read UTF-8 PQC source")?;
    Ok(source)
}
