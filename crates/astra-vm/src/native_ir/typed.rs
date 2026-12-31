//! Target-independent checked bodies. Local IDs are frame-relative and
//! cannot escape their lexical scope. Calls and print argument plans are
//! fully resolved before a backend sees the program.
#![forbid(unsafe_code)]

use super::vector::VecOp;
use super::{
    compound, fold_integers, takes_booleans, Definition, FunctionId, Layout, Output, Scalar,
};
use mikasa_syntax::expr::{self as ast, BinOp, ExprKind, Literal, Pattern, Stmt, StrPart, UnOp};
use std::borrow::Cow;

type Check<T> = Result<T, String>;

pub(crate) struct Program<'ast> {
    pub(crate) functions: Vec<Function<'ast>>,
    pub(crate) top: Function<'ast>,
    pub(crate) main: Option<FunctionId>,
    pub(crate) has_vectors: bool,
    pub(crate) has_text_data: bool,
    pub(crate) has_service: bool,
}

pub(crate) struct Function<'ast> {
    pub(crate) params: u32,
    /// Includes parameter slots. Each ID is distinct, including shadowing.
    pub(crate) locals: u32,
    pub(crate) body: Block<'ast>,
}

pub(crate) struct Block<'ast> {
    pub(crate) stmts: Vec<Statement<'ast>>,
    pub(crate) tail: Option<Box<Expr<'ast>>>,
}

pub(crate) enum Statement<'ast> {
    Store(LocalId, Expr<'ast>),
    Return(Option<Expr<'ast>>),
    Eval(Expr<'ast>),
    IncDec(LocalId, bool),
    Block(Block<'ast>),
    If {
        cond: Expr<'ast>,
        then: Block<'ast>,
        els: Option<Box<Statement<'ast>>>,
    },
    Loop {
        cond: Option<Expr<'ast>>,
        body: Block<'ast>,
    },
    Range {
        counter: LocalId,
        limit: LocalId,
        start: Expr<'ast>,
        end: Expr<'ast>,
        inclusive: bool,
        body: Block<'ast>,
    },
    Break,
    Continue,
}

#[derive(Clone, Copy)]
pub(crate) struct LocalId(pub(crate) u32);

pub(crate) struct Expr<'ast> {
    pub(crate) ty: Scalar,
    pub(crate) kind: ExprNode<'ast>,
}

pub(crate) enum ExprNode<'ast> {
    Int(i64),
    FloatBits(u64),
    Bool(bool),
    Str(Cow<'ast, str>),
    Utf8(Box<Expr<'ast>>, Option<Box<Expr<'ast>>>),
    Get(LocalId),
    Neg(Box<Expr<'ast>>),
    Not(Box<Expr<'ast>>),
    Binary(BinOp, Box<Expr<'ast>>, Box<Expr<'ast>>),
    Assign(LocalId, Option<BinOp>, Box<Expr<'ast>>),
    Call(FunctionId, Vec<Expr<'ast>>),
    Vector(VecOp, LocalId, Vec<Expr<'ast>>),
    TextData(TextOp, Vec<Expr<'ast>>),
    Service(super::service::Op, Vec<Expr<'ast>>),
    MathBits(super::math_bits::Op, Box<Expr<'ast>>),
    /// Direct-native private calls have typed arguments and cannot enter Wasm.
    NativeText(NativeOp<'ast>, Vec<Expr<'ast>>),
    /// The direct AOT compiler emits its existing checked OS exit syscall.
    NativeExit(Box<Expr<'ast>>),
    Output(Emission<'ast>),
    Choice(Box<Expr<'ast>>, Box<Expr<'ast>>, Option<Box<Expr<'ast>>>),
    Block(Block<'ast>),
}

/// What a direct-native private call does.
#[derive(Clone, Copy, Debug)]
pub(crate) enum NativeOp<'ast> {
    Concat,
    /// The result type of the node is the target of the conversion.
    Cast,
    FloatMethod(&'ast str),
    /// Text, file, clock and atomic operations sealed under a private name.
    Private(&'ast str),
    StaticCell(&'ast str),
    /// `symbol|result(arguments)` of a function the platform linker provides.
    StaticLink(&'ast str),
}

/// Sealed, JIT-only operations. These names cannot be produced by the source lexer.
#[repr(i32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TextOp {
    Count,
    Slice,
    Encode,
    Decode,
    StableUnique,
    IsOk,
    TakeCount,
    TakeText,
    TakeError,
    TakeVector,
    Discard,
    JsonDecode,
    JsonLookup,
    JsonKind,
    JsonInt,
    JsonString,
    JsonBool,
    JsonLen,
    JsonEncode,
    JsonSome,
    TakeJson,
    TakeJsonBool,
    CsvParse,
    CsvStringify,
    CsvRowsLen,
    CsvRowLen,
    CsvRowGet,
    CsvCellGet,
    TakeCsv,
    JsonFloat,
    TakeJsonFloat,
    JsonKeys,
    TakeJsonKeys,
    JsonKeysLen,
    JsonKeyGet,
    FsJoin,
    FsRead,
    FsList,
    FsWrite,
    TakeUnit,
    TakeFsList,
    FsListLen,
    FsListGet,
    Concat,
}

impl TextOp {
    pub(crate) const ALL: &[Self] = &[
        Self::Count,
        Self::Slice,
        Self::Encode,
        Self::Decode,
        Self::StableUnique,
        Self::IsOk,
        Self::TakeCount,
        Self::TakeText,
        Self::TakeError,
        Self::TakeVector,
        Self::Discard,
        Self::JsonDecode,
        Self::JsonLookup,
        Self::JsonKind,
        Self::JsonInt,
        Self::JsonString,
        Self::JsonBool,
        Self::JsonLen,
        Self::JsonEncode,
        Self::JsonSome,
        Self::TakeJson,
        Self::TakeJsonBool,
        Self::CsvParse,
        Self::CsvStringify,
        Self::CsvRowsLen,
        Self::CsvRowLen,
        Self::CsvRowGet,
        Self::CsvCellGet,
        Self::TakeCsv,
        Self::JsonFloat,
        Self::TakeJsonFloat,
        Self::JsonKeys,
        Self::TakeJsonKeys,
        Self::JsonKeysLen,
        Self::JsonKeyGet,
        Self::FsJoin,
        Self::FsRead,
        Self::FsList,
        Self::FsWrite,
        Self::TakeUnit,
        Self::TakeFsList,
        Self::FsListLen,
        Self::FsListGet,
        Self::Concat,
    ];

    pub(crate) fn symbol(self) -> &'static str {
        match self {
            Self::Concat => "<jit text concat>",
            Self::Count => "<jit text count>",
            Self::Slice => "<jit text slice>",
            Self::Encode => "<jit UTF-8 encode>",
            Self::Decode => "<jit UTF-8 decode>",
            Self::StableUnique => "<jit stable unique ints>",
            Self::IsOk => "<jit text is ok>",
            Self::TakeCount => "<jit text take count>",
            Self::TakeText => "<jit text take text>",
            Self::TakeError => "<jit text take error>",
            Self::TakeVector => "<jit text take vector>",
            Self::Discard => "<jit text discard>",
            Self::JsonDecode => "<jit json decode>",
            Self::JsonLookup => "<jit json lookup>",
            Self::JsonKind => "<jit json kind>",
            Self::JsonInt => "<jit json int>",
            Self::JsonString => "<jit json string>",
            Self::JsonBool => "<jit json bool>",
            Self::JsonLen => "<jit json len>",
            Self::JsonEncode => "<jit json encode>",
            Self::JsonSome => "<jit json some>",
            Self::TakeJson => "<jit json take document>",
            Self::TakeJsonBool => "<jit json take boolean>",
            Self::CsvParse => "<jit csv CsvParse >",
            Self::CsvStringify => "<jit csv CsvStringify >",
            Self::CsvRowsLen => "<jit csv CsvRowsLen >",
            Self::CsvRowLen => "<jit csv CsvRowLen >",
            Self::CsvRowGet => "<jit csv CsvRowGet >",
            Self::CsvCellGet => "<jit csv CsvCellGet >",
            Self::TakeCsv => "<jit csv TakeCsv >",
            Self::JsonFloat => "<jit json float>",
            Self::TakeJsonFloat => "<jit json take float>",
            Self::JsonKeys => "<jit json object keys>",
            Self::TakeJsonKeys => "<jit json take object keys>",
            Self::JsonKeysLen => "<jit json key list length>",
            Self::JsonKeyGet => "<jit json key at index>",
            Self::FsJoin => "<jit fs join path>",
            Self::FsRead => "<jit fs read text>",
            Self::FsList => "<jit fs list names>",
            Self::FsWrite => "<jit fs write text>",
            Self::TakeUnit => "<jit fs take unit>",
            Self::TakeFsList => "<jit fs take name list>",
            Self::FsListLen => "<jit fs name list length>",
            Self::FsListGet => "<jit fs name at index>",
        }
    }

    pub(super) fn named(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|op| op.symbol() == name)
    }
}

pub(crate) struct Emission<'ast> {
    pub(crate) output: Output,
    /// Evaluate all operands (even those an inactive format slot omits)
    /// in source order before rendering this print's bytes.
    pub(crate) values: Vec<Expr<'ast>>,
    pub(crate) pieces: Vec<Piece<'ast>>,
}

pub(crate) enum Piece<'ast> {
    Text(Cow<'ast, str>),
    Value(usize),
}

#[derive(Clone, Copy)]
struct Local {
    id: LocalId,
    ty: Scalar,
    mutable: bool,
}

struct Lower<'layout, 'ast> {
    layout: &'layout Layout<'ast>,
    names: Vec<(&'ast str, Local)>,
    next: u32,
    loops: usize,
    value_depth: usize,
    result: Option<Scalar>,
    has_vectors: bool,
    has_text_data: bool,
    has_service: bool,
    native_text: bool,
}

impl<'ast> Program<'ast> {
    #[cfg(feature = "jit")]
    pub(crate) fn check(layout: &Layout<'ast>) -> Check<Self> {
        Self::check_backend(layout, false)
    }

    pub(crate) fn check_backend(layout: &Layout<'ast>, native_text: bool) -> Check<Self> {
        let mut lower = Lower::new(layout, native_text);
        let top = layout
            .top
            .iter()
            .map(|s| lower.statement(s).map(|(s, _)| s))
            .collect::<Check<_>>()?;
        let top = Function {
            params: 0,
            locals: lower.next,
            body: Block {
                stmts: top,
                tail: None,
            },
        };
        let functions = layout
            .functions
            .iter()
            .map(|f| {
                lower
                    .function(f)
                    .map_err(|e| format!("in `{}`: {e}", f.name))
            })
            .collect::<Check<_>>()?;
        Ok(Self {
            functions,
            top,
            main: layout.main,
            has_vectors: lower.has_vectors,
            has_text_data: lower.has_text_data,
            has_service: lower.has_service,
        })
    }
}

impl<'layout, 'ast> Lower<'layout, 'ast> {
    fn new(layout: &'layout Layout<'ast>, native_text: bool) -> Self {
        Self {
            layout,
            names: Vec::new(),
            next: 0,
            loops: 0,
            value_depth: 0,
            result: None,
            has_vectors: false,
            has_text_data: false,
            has_service: false,
            native_text,
        }
    }

    fn function(&mut self, f: &Definition<'ast>) -> Check<Function<'ast>> {
        self.names.clear();
        self.next = 0;
        self.result = Some(f.result);
        for (i, param) in f.params.iter().enumerate() {
            if self.lookup(&param.name).is_some() {
                return Err(format!("duplicate parameter `{}`", param.name));
            }
            self.define(&param.name, self.layout.arg_types[f.arg_start + i], false)?;
        }
        let params = self.next;
        let (body, exits) = self.block_as(f.body, Some(f.result))?;
        if !exits {
            body.tail
                .as_ref()
                .map_or(Scalar::Unit, |e| e.ty)
                .expect(f.result, "function tail")?;
        }
        Ok(Function {
            params,
            locals: self.next,
            body,
        })
    }

    fn alloc(&mut self) -> Check<LocalId> {
        let id = LocalId(self.next);
        self.next = self.next.checked_add(1).ok_or("too many native locals")?;
        Ok(id)
    }

    fn define(&mut self, name: &'ast str, ty: Scalar, mutable: bool) -> Check<LocalId> {
        let id = self.alloc()?;
        self.names.push((name, Local { id, ty, mutable }));
        Ok(id)
    }

    fn lookup(&self, name: &str) -> Option<Local> {
        self.names
            .iter()
            .rev()
            .find(|(n, _)| *n == name)
            .map(|(_, local)| *local)
    }

    fn local(&self, name: &str) -> Check<Local> {
        self.lookup(name)
            .ok_or_else(|| format!("undefined local `{name}`"))
    }

    fn writable(name: &str, local: Local) -> Check<Local> {
        if !local.mutable {
            return Err(format!("assignment to immutable `{name}`"));
        }
        Ok(local)
    }

    fn place(&self, target: &ast::Expr) -> Check<Local> {
        let ExprKind::Ident(name) = &target.kind else {
            return Err("native assignment requires a local".into());
        };
        Self::writable(name, self.local(name)?)
    }

    /// Check every statement, even unreachable ones, and return whether
    /// the block transfers control on all paths.
    fn block(&mut self, block: &'ast ast::Block) -> Check<(Block<'ast>, bool)> {
        self.block_as(block, None)
    }

    fn block_as(
        &mut self,
        block: &'ast ast::Block,
        target: Option<Scalar>,
    ) -> Check<(Block<'ast>, bool)> {
        let mark = self.names.len();
        let mut stmts = Vec::with_capacity(block.stmts.len());
        let mut exits = false;
        for stmt in &block.stmts {
            let (stmt, transfers) = self.statement(stmt)?;
            exits |= transfers;
            stmts.push(stmt);
        }
        let tail = block
            .tail
            .as_deref()
            .map(|e| {
                if target == Some(Scalar::Float32) {
                    self.expect(e, Scalar::Float32, "function tail")
                        .map(Box::new)
                } else {
                    self.expr(e).map(Box::new)
                }
            })
            .transpose()?;
        self.names.truncate(mark);
        Ok((Block { stmts, tail }, exits))
    }

    fn then_loop(&mut self, body: &'ast ast::Block) -> Check<Block<'ast>> {
        self.loops += 1;
        let (body, _) = self.block(body)?;
        self.loops -= 1;
        Ok(body)
    }

    fn statement(&mut self, stmt: &'ast Stmt) -> Check<(Statement<'ast>, bool)> {
        use Statement as S;
        let stmt = match stmt {
            Stmt::Let {
                name,
                mutable,
                ty,
                value,
                ..
            } => {
                let value = value
                    .as_ref()
                    .ok_or_else(|| format!("`{name}` needs an initializer"))?;
                let expected = ty
                    .as_ref()
                    .map(|ty| self.layout.value_type(ty))
                    .transpose()?
                    .or_else(|| self.lookup(name).map(|local| local.ty));
                let e = if let Some(expected) = expected {
                    self.expect(value, expected, "binding annotation")?
                } else {
                    self.expr(value)?
                };
                let id = if let Some(local) = self.lookup(name) {
                    e.ty.expect(Self::writable(name, local)?.ty, "reassignment")?;
                    local.id
                } else {
                    self.define(name, e.ty, *mutable)?
                };
                S::Store(id, e)
            }
            Stmt::Return { value, .. } => {
                if self.value_depth != 0 {
                    return Err("return inside a native value block".into());
                }
                let value = value
                    .as_ref()
                    .map(|e| {
                        if let Some(ty) = self.result {
                            self.expect(e, ty, "return value")
                        } else {
                            self.expr(e)
                        }
                    })
                    .transpose()?;
                if let Some(result) = self.result {
                    value
                        .as_ref()
                        .map_or(Scalar::Unit, |e| e.ty)
                        .expect(result, "return value")?;
                }
                return Ok((S::Return(value), true));
            }
            Stmt::Expr(e) => S::Eval(self.expr(e)?),
            Stmt::IncDec { target, inc, .. } => {
                let local = self.place(target)?;
                local.ty.expect(Scalar::Int, "increment")?;
                S::IncDec(local.id, *inc)
            }
            Stmt::BlockStmt(block) => {
                let (block, exits) = self.block(block)?;
                return Ok((S::Block(block), exits));
            }
            Stmt::If {
                cond,
                let_pattern: None,
                then,
                els,
                ..
            } => {
                let cond = self.expect(cond, Scalar::Bool, "condition")?;
                let (then, then_exits) = self.block(then)?;
                let (els, else_exits) = if let Some(els) = els {
                    let (els, exits) = self.statement(els)?;
                    (Some(Box::new(els)), exits)
                } else {
                    (None, false)
                };
                return Ok((S::If { cond, then, els }, then_exits && else_exits));
            }
            Stmt::While {
                cond,
                let_pattern: None,
                body,
                ..
            } => S::Loop {
                cond: Some(self.expect(cond, Scalar::Bool, "condition")?),
                body: self.then_loop(body)?,
            },
            Stmt::Loop { body, .. } => S::Loop {
                cond: None,
                body: self.then_loop(body)?,
            },
            Stmt::For {
                pattern,
                iter,
                body,
                ..
            } => {
                let ExprKind::Range {
                    start,
                    end,
                    inclusive,
                } = &iter.kind
                else {
                    return Err("native for requires a range".into());
                };
                let start = self.expect(start, Scalar::Int, "range start")?;
                let end = self.expect(end, Scalar::Int, "range end")?;
                let mark = self.names.len();
                let counter = match pattern {
                    Pattern::Ident(name) => self.define(name, Scalar::Int, false)?,
                    Pattern::Wildcard => self.alloc()?,
                    _ => return Err("native for requires a simple binding".into()),
                };
                let limit = self.alloc()?;
                let body = self.then_loop(body)?;
                self.names.truncate(mark);
                S::Range {
                    counter,
                    limit,
                    start,
                    end,
                    inclusive: *inclusive,
                    body,
                }
            }
            Stmt::Break { .. } | Stmt::Continue { .. } => {
                if self.value_depth != 0 {
                    return Err("loop exit inside a native value block".into());
                }
                if self.loops == 0 {
                    return Err("break/continue outside a loop".into());
                }
                let jump = if matches!(stmt, Stmt::Break { .. }) {
                    S::Break
                } else {
                    S::Continue
                };
                return Ok((jump, true));
            }
            Stmt::Unsafe { .. } => return Err("unsafe blocks are forbidden".into()),
            _ => {
                return Err(format!(
                    "unsupported native statement at {}",
                    stmt.span().start
                ))
            }
        };
        Ok((stmt, false))
    }

    fn expect(&mut self, expr: &'ast ast::Expr, ty: Scalar, context: &str) -> Check<Expr<'ast>> {
        if ty == Scalar::Float32 {
            fn literal(expr: &ast::Expr) -> Option<f64> {
                match &expr.kind {
                    ExprKind::Literal(Literal::Float(n)) => Some(*n),
                    ExprKind::Unary {
                        op: UnOp::Neg,
                        expr,
                    } => literal(expr).map(|n| -n),
                    _ => None,
                }
            }
            if let Some(n) = literal(expr) {
                let n = n as f32;
                if !n.is_finite() {
                    return Err(
                        "float literal exceeds f32 range; use an explicit conversion".into(),
                    );
                }
                return Ok(Expr {
                    ty,
                    kind: ExprNode::FloatBits(u64::from(n.to_bits())),
                });
            }
        }
        let checked = self.expr(expr)?;
        checked.ty.expect(ty, context)?;
        Ok(checked)
    }

    fn expr(&mut self, expr: &'ast ast::Expr) -> Check<Expr<'ast>> {
        use ExprNode as N;
        use Scalar as T;
        let (ty, kind) = match &expr.kind {
            ExprKind::Literal(Literal::Int(n)) => (T::Int, N::Int(*n)),
            ExprKind::Literal(Literal::Float(n)) => (
                self.layout.value_type(&ast::Type::Float)?,
                N::FloatBits(n.to_bits()),
            ),
            ExprKind::Literal(Literal::Bool(b)) => (T::Bool, N::Bool(*b)),
            ExprKind::Literal(Literal::Str(s)) => {
                let text =
                    literal(&s.parts).ok_or("dynamic strings are supported only in print calls")?;
                (T::Str, N::Str(text))
            }
            ExprKind::Ident(name) => {
                let local = self.local(name)?;
                (local.ty, N::Get(local.id))
            }
            ExprKind::Unary {
                op: UnOp::Neg,
                expr,
            } => {
                let e = self.expr(expr)?;
                if e.ty.is_float() {
                    return Ok(Expr {
                        ty: e.ty,
                        kind: N::Neg(Box::new(e)),
                    });
                }
                e.ty.expect(T::Int, "unary minus")?;
                let kind = match e.kind {
                    N::Int(n) if n != i64::MIN => N::Int(-n),
                    _ => N::Neg(Box::new(e)),
                };
                (T::Int, kind)
            }

            ExprKind::Unary {
                op: UnOp::Not,
                expr,
            } => (
                T::Bool,
                N::Not(Box::new(self.expect(expr, T::Bool, "logical negation")?)),
            ),
            ExprKind::Binary { op, lhs, rhs } => {
                let lhs = self.expr(lhs)?;
                if self.layout.is_jit() && lhs.ty == T::Str && *op == BinOp::Add {
                    let rhs = self.expect(rhs, T::Str, "text concatenation")?;
                    self.has_text_data = true;
                    return Ok(Expr {
                        ty: T::Str,
                        kind: N::TextData(TextOp::Concat, vec![lhs, rhs]),
                    });
                }
                if self.native_text && lhs.ty == T::Str && *op == BinOp::Add {
                    let rhs = self.expect(rhs, T::Str, "native text concatenation")?;
                    return Ok(Expr {
                        ty: T::Str,
                        kind: N::NativeText(NativeOp::Concat, vec![lhs, rhs]),
                    });
                }
                if lhs.ty.is_float() {
                    let ty = match op {
                        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                            T::Bool
                        }
                        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => lhs.ty,
                        BinOp::Rem if !self.layout.is_jit() => lhs.ty,
                        _ => return Err("unsupported float operator in this backend".into()),
                    };
                    let rhs = self.expect(rhs, lhs.ty, "float operands")?;
                    return Ok(Expr {
                        ty,
                        kind: N::Binary(*op, Box::new(lhs), Box::new(rhs)),
                    });
                }
                let ty = match op {
                    BinOp::Eq | BinOp::Ne => {
                        if lhs.ty == T::Unit {
                            return Err("cannot compare unit values in native mode".into());
                        }
                        if matches!(lhs.ty, T::JitCsvRows | T::JitCsvRow) {
                            return Err(
                                "CSV storage handles are opaque; compare materialized fields"
                                    .into(),
                            );
                        }
                        if matches!(lhs.ty, T::JitJsonDocument | T::JitJsonKeys | T::JitNameList) {
                            return Err(
                                "JSON documents are opaque; compare typed projections".into()
                            );
                        }
                        if lhs.ty.is_vec() {
                            return Err("cannot compare vector storage handles".into());
                        }
                        T::Bool
                    }
                    BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                        lhs.ty.expect(T::Int, "ordered comparison")?;
                        T::Bool
                    }
                    BinOp::And | BinOp::Or => {
                        lhs.ty.expect(T::Bool, "logical operator")?;
                        T::Bool
                    }
                    op if lhs.ty == T::Bool && takes_booleans(*op) => T::Bool,
                    _ => {
                        lhs.ty.expect(T::Int, "integer operator")?;
                        T::Int
                    }
                };
                let rhs = self.expect(rhs, lhs.ty, "binary operands")?;
                // Fold only proven, effect-free values. If a literal
                // operation traps, keep it at the original evaluation point
                // (which could be an untaken branch).
                if let (N::Int(a), N::Int(b)) = (&lhs.kind, &rhs.kind) {
                    if let Some((t, Some(result))) = fold_integers(*op, *a, *b) {
                        return Ok(Expr {
                            ty: t,
                            kind: if t == T::Bool {
                                N::Bool(result != 0)
                            } else {
                                N::Int(result)
                            },
                        });
                    }
                }
                (ty, N::Binary(*op, Box::new(lhs), Box::new(rhs)))
            }
            ExprKind::Cast { expr, ty } => {
                let value = self.expr(expr)?;
                let target = self.layout.value_type(ty)?;
                if self.layout.is_jit() {
                    // The checked AST represents int/i64/usize (and the
                    // other integer spellings) by a single signed 64-bit
                    // lane. Match direct AOT for identity casts, including
                    // vector lengths and indexes. Retain rejection of other
                    // conversions until the JIT has exact numeric lowering.
                    if value.ty == T::Int && target == T::Int {
                        return Ok(value);
                    }
                    return Err("JIT numeric casts currently require the same int lane".into());
                }
                if !(value.ty.is_float() || value.ty == T::Int)
                    || !(target.is_float() || target == T::Int)
                {
                    return Err("native numeric cast requires int, f32 or f64".into());
                }
                (target, N::NativeText(NativeOp::Cast, vec![value]))
            }
            ExprKind::Index { base, index } => {
                let owner = self.expr(base)?;
                let (ty, op) = match owner.ty {
                    T::JitCsvRows => (T::JitCsvRow, TextOp::CsvRowGet),
                    T::JitCsvRow => (T::Str, TextOp::CsvCellGet),
                    T::JitJsonKeys => (T::Str, TextOp::JsonKeyGet),
                    T::JitNameList => (T::Str, TextOp::FsListGet),
                    _ => {
                        return Err(
                            "unsupported indexed read; expected checked vector, parsed CSV or JSON key list"
                                .into(),
                        )
                    }
                };
                let index = self.expect(index, T::Int, "collection index")?;
                self.has_text_data = true;
                (ty, N::TextData(op, vec![owner, index]))
            }
            ExprKind::Assign { target, value, op } => {
                let local = self.place(target)?;
                let bin = compound(*op);
                let value = self.expect(value, local.ty, "assignment")?;
                if let Some(op) = bin {
                    if local.ty.is_float() && !self.layout.is_jit() {
                        if !matches!(
                            op,
                            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem
                        ) {
                            return Err("unsupported float assignment".into());
                        }
                    } else if local.ty != T::Bool || !takes_booleans(op) {
                        local.ty.expect(T::Int, "compound assignment")?;
                    }
                }
                (T::Unit, N::Assign(local.id, bin, Box::new(value)))
            }
            ExprKind::Call {
                callee,
                args,
                turbofish: None,
            } => {
                if let ExprKind::Member {
                    base,
                    field,
                    optional: false,
                } = &callee.kind
                {
                    if field == "abs" && args.is_empty() && !self.layout.is_jit() {
                        let value = self.expr(base)?;
                        if value.ty == T::Int {
                            return Ok(Expr {
                                ty: T::Int,
                                kind: N::NativeText(NativeOp::FloatMethod("int_abs"), vec![value]),
                            });
                        }
                        if !value.ty.is_float() {
                            return Err("abs requires an int, f32 or f64 receiver".into());
                        }
                        return Ok(Expr {
                            ty: value.ty,
                            kind: N::NativeText(NativeOp::FloatMethod("abs"), vec![value]),
                        });
                    }
                    if field == "to_float" && args.is_empty() && !self.layout.is_jit() {
                        let value = self.expr(base)?;
                        if value.ty != T::Int {
                            return Err("to_float requires an int receiver".into());
                        }
                        return Ok(Expr {
                            ty: T::JitFloat,
                            kind: N::NativeText(NativeOp::Cast, vec![value]),
                        });
                    }
                    if super::is_float_method(field) && args.is_empty() && !self.layout.is_jit() {
                        let value = self.expr(base)?;
                        if !value.ty.is_float() {
                            return Err("float method requires f32 or f64 receiver".into());
                        }
                        let ty = if matches!(field.as_str(), "is_nan" | "is_infinite" | "is_finite")
                        {
                            T::Bool
                        } else {
                            value.ty
                        };
                        return Ok(Expr {
                            ty,
                            kind: N::NativeText(NativeOp::FloatMethod(field), vec![value]),
                        });
                    }
                    if field == "len" && args.is_empty() {
                        let value = self.expr(base)?;
                        let op = match value.ty {
                            T::JitCsvRows => TextOp::CsvRowsLen,
                            T::JitCsvRow => TextOp::CsvRowLen,
                            T::JitJsonKeys => TextOp::JsonKeysLen,
                            T::JitNameList => TextOp::FsListLen,
                            _ => return Err("unsupported length receiver; expected checked vector, parsed CSV or JSON key list".into()),
                        };
                        self.has_text_data = true;
                        return Ok(Expr {
                            ty: T::Int,
                            kind: N::TextData(op, vec![value]),
                        });
                    }
                    if self.native_text && field == "to_string" && args.is_empty() {
                        // Native text is already immutable and owned by the image.
                        let value = self.expr(base)?;
                        let helper = match value.ty {
                            T::Int => Some(crate::native_contract::NATIVE_INT_TEXT),
                            T::Bool => Some(crate::native_contract::NATIVE_BOOL_TEXT),
                            _ => None,
                        };
                        if let Some(id) = helper.and_then(|name| self.layout.get(name)) {
                            return Ok(Expr {
                                ty: T::Str,
                                kind: N::Call(id, vec![value]),
                            });
                        }
                        value.ty.expect(T::Str, "to_string receiver")?;
                        return Ok(value);
                    }
                    if matches!(field.as_str(), "byte_len" | "byte_at") {
                        let text = self.expect(base, T::Str, "UTF-8 receiver")?;
                        let index = match (field.as_str(), args.as_slice()) {
                            ("byte_len", []) => None,
                            ("byte_at", [i]) => {
                                Some(Box::new(self.expect(i, T::Int, "UTF-8 byte index")?))
                            }
                            _ => return Err(format!("invalid {field} arity")),
                        };
                        return Ok(Expr {
                            ty: T::Int,
                            kind: N::Utf8(Box::new(text), index),
                        });
                    }
                }
                let ExprKind::Ident(name) = &callee.kind else {
                    return Err("only static function calls are supported".into());
                };
                if name == "dbg" {
                    return self.debug_output(callee.span, args);
                }
                if name == mikasa_syntax::link::STATIC_LINK {
                    let [ast::Expr {
                        kind: ExprKind::Literal(Literal::Str(text)),
                        ..
                    }] = args.as_slice()
                    else {
                        return Err("invalid static link declaration".into());
                    };
                    let [StrPart::Lit(link)] = text.parts.as_slice() else {
                        return Err("invalid static link declaration".into());
                    };
                    return Ok(Expr {
                        ty: T::Unit,
                        kind: N::NativeText(NativeOp::StaticLink(link), vec![]),
                    });
                }
                use crate::native_contract::{
                    NATIVE_CSV_FROM_BYTES, NATIVE_FS_HOST_WINDOWS, NATIVE_FS_LIST,
                    NATIVE_FS_NAMES_GET, NATIVE_FS_NAMES_LEN, NATIVE_FS_READ, NATIVE_FS_STATUS,
                    NATIVE_FS_WRITE, NATIVE_TEXT_FROM_BYTES, NATIVE_TEXT_PACK, NATIVE_TEXT_SLICE,
                    NATIVE_TEXT_UNPACK,
                };
                if self.native_text {
                    let operation: Option<(&[Scalar], Scalar)> = match name.as_str() {
                        NATIVE_TEXT_PACK => Some((&[T::Str], T::Int)),
                        NATIVE_TEXT_UNPACK => Some((&[T::Int], T::Str)),
                        NATIVE_TEXT_SLICE | crate::native_contract::NATIVE_TEXT_CUT => {
                            Some((&[T::Str, T::Int, T::Int], T::Str))
                        }
                        NATIVE_TEXT_FROM_BYTES
                        | NATIVE_CSV_FROM_BYTES
                        | crate::native_contract::NATIVE_TEXT_JOIN_BYTES => {
                            Some((&[T::VecInt], T::Str))
                        }
                        NATIVE_FS_HOST_WINDOWS | NATIVE_FS_STATUS => Some((&[], T::Int)),
                        NATIVE_FS_READ => Some((&[T::Str, T::Int], T::Str)),
                        NATIVE_FS_LIST => Some((&[T::Str, T::Int], T::Int)),
                        NATIVE_FS_WRITE => Some((&[T::Str, T::Str], T::Int)),
                        NATIVE_FS_NAMES_LEN => Some((&[T::Int], T::Int)),
                        NATIVE_FS_NAMES_GET => Some((&[T::Int, T::Int], T::Str)),
                        crate::native_contract::NATIVE_HOST_OP => {
                            Some((&[T::Int, T::Int, T::Int, T::Str], T::Int))
                        }
                        crate::native_contract::NATIVE_HOST_TEXT => Some((&[], T::Str)),
                        crate::native_contract::NATIVE_FS_OP => {
                            Some((&[T::Int, T::Str, T::Str], T::Int))
                        }
                        _ => crate::native_time::signature(name)
                            .or_else(|| crate::native_sync::signature(name))
                            .or_else(|| {
                                crate::rust_only_concurrency::NativeAtomicOp::from_private(name)
                                    .map(|op| op.signature())
                            }),
                    };
                    if let Some((params, result)) = operation {
                        if args.len() != params.len() {
                            return Err("invalid private native text operation arity".into());
                        }
                        let args = args
                            .iter()
                            .zip(params)
                            .map(|(arg, ty)| self.expect(arg, *ty, "private native text argument"))
                            .collect::<Check<_>>()?;
                        return Ok(Expr {
                            ty: result,
                            kind: N::NativeText(NativeOp::Private(name), args),
                        });
                    }
                }
                if let Some(arity) = mikasa_syntax::rust_forms::statics::arity(name) {
                    if self.layout.is_jit() {
                        return Err("a static that changes needs the VM or AOT, not the JIT".into());
                    }
                    if args.len() != arity {
                        return Err("invalid private static cell arity".into());
                    }
                    let args = args
                        .iter()
                        .map(|arg| self.expect(arg, T::Int, "static value"))
                        .collect::<Check<_>>()?;
                    let store = name == mikasa_syntax::rust_forms::statics::STORE;
                    return Ok(Expr {
                        ty: if store { T::Unit } else { T::Int },
                        kind: N::NativeText(NativeOp::StaticCell(name), args),
                    });
                }
                if let Some(output) = Output::named(name) {
                    (T::Unit, N::Output(self.output(output, args)?))
                } else if let Some(op) = VecOp::named(name) {
                    return self.vector(op, args);
                } else if let Some(op) = super::math_bits::Op::named(name) {
                    let [arg] = args.as_slice() else {
                        return Err("math bit conversion expects one argument".into());
                    };
                    let (input, result) = op.signature(self.layout.is_jit());
                    let arg = self.expect(arg, input, "math bit conversion")?;
                    (result, N::MathBits(op, Box::new(arg)))
                } else if let Some(op) = super::service::Op::named(name) {
                    if args.len() != op.arity() {
                        return Err(format!(
                            "`{name}` expects {} arguments, got {}",
                            op.arity(),
                            args.len()
                        ));
                    }
                    let args = args
                        .iter()
                        .map(|arg| self.expect(arg, T::Int, "native gateway argument"))
                        .collect::<Check<_>>()?;
                    self.has_service = true;
                    (op.result(), N::Service(op, args))
                } else if name == "native_exit" && !self.layout.is_jit() {
                    let [status] = args.as_slice() else {
                        return Err("native_exit expects one status argument".into());
                    };
                    (
                        T::Unit,
                        N::NativeExit(Box::new(self.expect(
                            status,
                            T::Int,
                            "native_exit status",
                        )?)),
                    )
                } else {
                    if crate::native::StreamOp::named(name).is_some() {
                        return Err(format!(
                            "native byte-stream intrinsic `{name}` is not supported by the JIT or an arm64 object"
                        ));
                    }
                    let id = self
                        .layout
                        .get(name)
                        .ok_or_else(|| format!("unknown function `{name}`"))?;
                    let f = &self.layout.functions[id.0];
                    if f.params.len() != args.len() {
                        return Err(format!(
                            "`{name}` expects {} arguments, got {}",
                            f.params.len(),
                            args.len()
                        ));
                    }
                    let args = args
                        .iter()
                        .enumerate()
                        .map(|(i, arg)| {
                            self.expect(
                                arg,
                                self.layout.arg_types[f.arg_start + i],
                                "function argument",
                            )
                        })
                        .collect::<Check<_>>()?;
                    if let Some(op) = TextOp::named(name) {
                        self.has_text_data = true;
                        (f.result, N::TextData(op, args))
                    } else {
                        (f.result, N::Call(id, args))
                    }
                }
            }
            ExprKind::Ternary { cond, then, els } => return self.choice(cond, then, Some(els)),
            ExprKind::If { cond, then, els } => return self.choice(cond, then, els.as_deref()),
            ExprKind::Block(block) => {
                self.value_depth += 1;
                let (block, _) = self.block(block)?;
                self.value_depth -= 1;
                (
                    block.tail.as_ref().map_or(T::Unit, |e| e.ty),
                    N::Block(block),
                )
            }
            _ => {
                return Err(format!(
                    "unsupported native expression at {}",
                    expr.span.start
                ))
            }
        };
        Ok(Expr { ty, kind })
    }

    fn vector(&mut self, op: VecOp, args: &'ast [ast::Expr]) -> Check<Expr<'ast>> {
        if args.len() != op.arity() {
            return Err("invalid internal vector call arity".into());
        }
        let Some((receiver, operands)) = args.split_first() else {
            return Ok(Expr {
                ty: op.signature(None)?.0,
                kind: ExprNode::Int(0),
            });
        };
        let ExprKind::Ident(owner) = &receiver.kind else {
            return Err("vector receiver must have a local owner".into());
        };
        let owner = self.local(owner)?;
        let (ty, second, third) = op.signature(Some(owner.ty))?;
        let operands = operands
            .iter()
            .zip([second, third])
            .map(|(expr, ty)| self.expect(expr, ty.ok_or("invalid vector type")?, "vector operand"))
            .collect::<Check<_>>()?;
        self.has_vectors = true;
        Ok(Expr {
            ty,
            kind: ExprNode::Vector(op, owner.id, operands),
        })
    }

    fn choice(
        &mut self,
        cond: &'ast ast::Expr,
        then: &'ast ast::Expr,
        els: Option<&'ast ast::Expr>,
    ) -> Check<Expr<'ast>> {
        let cond = self.expect(cond, Scalar::Bool, "condition")?;
        let then = self.expr(then)?;
        let els = els.map(|e| self.expr(e).map(Box::new)).transpose()?;
        els.as_ref()
            .map_or(Scalar::Unit, |e| e.ty)
            .expect(then.ty, "conditional branches")?;
        Ok(Expr {
            ty: then.ty,
            kind: ExprNode::Choice(Box::new(cond), Box::new(then), els),
        })
    }

    fn pieces(
        &mut self,
        expr: &'ast ast::Expr,
        values: &mut Vec<Expr<'ast>>,
        out: &mut Vec<Piece<'ast>>,
    ) -> Check<()> {
        if let ExprKind::Literal(Literal::Str(template)) = &expr.kind {
            for part in &template.parts {
                match part {
                    StrPart::Lit(text) => out.push(Piece::Text(Cow::Borrowed(text))),
                    StrPart::Expr(inner) => self.pieces(inner, values, out)?,
                }
            }
        } else {
            let checked = self.expr(expr)?;
            if matches!(checked.ty, Scalar::JitCsvRows | Scalar::JitCsvRow) {
                return Err(
                    "CSV storage handles are opaque; print a materialized cell or stringify".into(),
                );
            }
            if checked.ty == Scalar::JitJsonKeys {
                return Err("JSON key lists are opaque; print a materialized name".into());
            }
            if checked.ty == Scalar::JitNameList {
                return Err("name lists are opaque; print a materialized name".into());
            }
            if checked.ty == Scalar::JitJsonDocument {
                return Err("JSON documents are opaque; encode them explicitly".into());
            }
            if checked.ty.is_vec() {
                return Err(
                    "printing a vector directly is not supported; print its elements".into(),
                );
            }
            out.push(Piece::Value(values.len()));
            values.push(checked);
        }
        Ok(())
    }

    /// Reuse the typed IR's ordinary local, output, and value-block nodes;
    /// the operand occurs once in Store, and all diagnostic reads are Gets.
    /// This also keeps the existing bounds/write-analysis honest.
    fn debug_output(
        &mut self,
        at: mikasa_syntax::ast::Span,
        args: &'ast [ast::Expr],
    ) -> Check<Expr<'ast>> {
        use ExprNode as N;
        use Scalar as T;
        let output = Output {
            stderr: true,
            newline: true,
        };
        let site = self.layout.debug_site(at);
        match args {
            [] => Ok(Expr {
                ty: T::Unit,
                kind: N::Output(Emission {
                    output,
                    values: vec![],
                    pieces: vec![Piece::Text(Cow::Owned(site))],
                }),
            }),
            [operand] => {
                let operand = self.expr(operand)?;
                let ty = operand.ty;
                let name = ty.debug_name()?;
                let local = self.alloc()?;
                let get = || Expr {
                    ty,
                    kind: N::Get(local),
                };
                let emission = Expr {
                    ty: T::Unit,
                    kind: N::Output(Emission {
                        output,
                        values: vec![get()],
                        pieces: vec![
                            Piece::Text(Cow::Owned(format!("{site} {name} = "))),
                            Piece::Value(0),
                        ],
                    }),
                };
                Ok(Expr {
                    ty,
                    kind: N::Block(Block {
                        stmts: vec![Statement::Store(local, operand), Statement::Eval(emission)],
                        tail: Some(Box::new(get())),
                    }),
                })
            }
            _ => Err(
                "native/JIT dbg accepts zero or one operand; tuple results are not supported"
                    .into(),
            ),
        }
    }

    fn output(&mut self, output: Output, args: &'ast [ast::Expr]) -> Check<Emission<'ast>> {
        let mut values = Vec::new();
        let mut groups = Vec::with_capacity(args.len());
        for arg in args {
            let mut group = Vec::new();
            self.pieces(arg, &mut values, &mut group)?;
            groups.push(group);
        }
        let format = if args.len() > 1 {
            match &args[0].kind {
                ExprKind::Literal(Literal::Str(s)) => {
                    Some(literal(&s.parts).ok_or("a native format string must be a literal")?)
                }
                _ if values.first().is_some_and(|e| e.ty == Scalar::Str)
                    && matches!(groups[0].first(), Some(Piece::Value(_))) =>
                {
                    return Err("a native format string must be a literal".into());
                }
                _ => None,
            }
        } else {
            None
        };
        let mut pieces = Vec::new();
        if let Some(format) = format.filter(|s| s.contains('{')) {
            let mut args = groups.into_iter().skip(1);
            each_format_piece(&format, |part| match part {
                FormatPart::Text(text) => pieces.push(Piece::Text(Cow::Owned(text.to_owned()))),
                FormatPart::Slot => {
                    if let Some(group) = args.next() {
                        pieces.extend(group);
                    }
                }
            });
        } else {
            for (i, group) in groups.into_iter().enumerate() {
                if i != 0 {
                    pieces.push(Piece::Text(Cow::Borrowed(" ")));
                }
                pieces.extend(group);
            }
        }
        Ok(Emission {
            output,
            values,
            pieces,
        })
    }
}

fn literal(parts: &[StrPart]) -> Option<Cow<'_, str>> {
    match parts {
        [] => Some(Cow::Borrowed("")),
        [StrPart::Lit(text)] => Some(Cow::Borrowed(text)),
        _ => {
            let mut value = String::new();
            for part in parts {
                let StrPart::Lit(text) = part else {
                    return None;
                };
                value.push_str(text);
            }
            Some(Cow::Owned(value))
        }
    }
}

use super::{each_format_piece, FormatPart};
