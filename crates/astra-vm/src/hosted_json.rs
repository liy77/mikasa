//! Explicit hosted native compile-and-run for a closed JSON source profile.
//! Compiles a real PE or ELF; no VM, JIT, or Rust source generation for the program.
#![forbid(unsafe_code)]

use crate::{native, stdlib_data::json_checked as json};
use mikasa_syntax::{
    ast::Span,
    expr::{BinOp, Block, Expr, ExprKind, Literal, Pattern, Stmt, StrPart, Type, UnOp},
    program::{self, ImportKind, Item},
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const INPUT_LIMIT: u64 = 64 * 1024;
const OUTPUT_LIMIT: u64 = 64 * 1024;
const MAX_SLOTS: usize = 16;
const SLOT_BYTES: usize = 65_536;
const HEADER: usize = 9;
const PAYLOAD_LIMIT: usize = SLOT_BYTES - HEADER;
const POINTER_LIMIT: usize = 4096;
const TIME_LIMIT: Duration = Duration::from_secs(15);
const ADAPTER: &str = include_str!("hosted_json_adapter.mika");
const PROFILE: &str = "hosted data expects one non-generic main, one allowed named import and straight-line operations";
const PROTOCOL: &str = "hosted data child violated the broker protocol";

type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Op {
    Int,
    Bool,
    Kind,
    Decode,
    Lookup,
    AsInt,
    AsBool,
    DocumentKind,
    AsFloat,
    AsString,
    ObjectKeys,
    ArrayLen,
    Encode,
    CsvParse,
    CsvRows,
    CsvColumns,
    CsvCell,
    CsvSet,
    CsvAppend,
    CsvRemove,
    CsvStringify,
}

impl Op {
    fn named(name: &str) -> Option<Self> {
        match name {
            "int_at" => Some(Self::Int),
            "bool_at" => Some(Self::Bool),
            "kind_at" => Some(Self::Kind),
            "decode" => Some(Self::Decode),
            "lookup" => Some(Self::Lookup),
            "as_int" => Some(Self::AsInt),
            "as_bool" => Some(Self::AsBool),
            "kind" => Some(Self::DocumentKind),
            "as_float" => Some(Self::AsFloat),
            "as_string" => Some(Self::AsString),
            "object_keys" => Some(Self::ObjectKeys),
            "array_len" => Some(Self::ArrayLen),
            "encode" => Some(Self::Encode),
            "parse" => Some(Self::CsvParse),
            "row_count" => Some(Self::CsvRows),
            "row_len" => Some(Self::CsvColumns),
            "cell" => Some(Self::CsvCell),
            "set_cell" => Some(Self::CsvSet),
            "append_row" => Some(Self::CsvAppend),
            "remove_row" => Some(Self::CsvRemove),
            "stringify" => Some(Self::CsvStringify),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Handle {
    Document,
    Float,
    Text,
    Keys,
    Table,
}

impl Op {
    fn csv(self) -> bool {
        matches!(
            self,
            Self::CsvParse
                | Self::CsvRows
                | Self::CsvColumns
                | Self::CsvCell
                | Self::CsvSet
                | Self::CsvAppend
                | Self::CsvRemove
                | Self::CsvStringify
        )
    }

    fn indexed(self) -> bool {
        matches!(
            self,
            Self::CsvColumns | Self::CsvCell | Self::CsvSet | Self::CsvRemove
        )
    }

    fn handle(self) -> Option<Handle> {
        match self {
            Self::Decode | Self::Lookup => Some(Handle::Document),
            Self::AsFloat => Some(Handle::Float),
            Self::AsString | Self::Encode | Self::CsvCell | Self::CsvStringify => {
                Some(Handle::Text)
            }
            Self::CsvParse | Self::CsvSet | Self::CsvAppend | Self::CsvRemove => {
                Some(Handle::Table)
            }
            Self::ObjectKeys => Some(Handle::Keys),
            _ => None,
        }
    }
}

const ACCESSORS: &[(&str, Handle, usize)] = &[
    ("json_float_bits", Handle::Float, 0),
    ("json_text_len", Handle::Text, 0),
    ("json_text_byte_at", Handle::Text, 1),
    ("json_text_matches", Handle::Text, 1),
    ("write_text", Handle::Text, 0),
    ("text_len", Handle::Text, 0),
    ("text_byte_at", Handle::Text, 1),
    ("text_matches", Handle::Text, 1),
    ("json_key_count", Handle::Keys, 0),
    ("json_key_len", Handle::Keys, 1),
    ("json_key_byte_at", Handle::Keys, 2),
    ("json_key_matches", Handle::Keys, 2),
];

enum Input {
    Literal(String),
    Document(usize),
    RowsLiteral(Vec<Vec<String>>),
    Table {
        parent: usize,
        replacement: Vec<String>,
    },
}

struct Request {
    op: Op,
    input: Input,
    pointer: String,
}

struct Prepared {
    image: Vec<u8>,
    slots: Vec<Request>,
}

fn shape() -> String {
    PROFILE.into()
}

fn name_ok(name: &str) -> bool {
    !name.starts_with("native_")
        && !name.starts_with("__astra_hosted_")
        && !matches!(name, "int_at" | "bool_at" | "kind_at")
}

fn literal(expr: &Expr) -> Result<String> {
    let ExprKind::Literal(Literal::Str(value)) = &expr.kind else {
        return Err("hosted data arguments must be string literals".into());
    };
    let mut text = String::new();
    for part in &value.parts {
        match part {
            StrPart::Lit(fragment) => text.push_str(fragment),
            StrPart::Expr(_) => return Err("hosted data literals must not interpolate".into()),
        }
    }
    Ok(text)
}

struct Lower {
    allow: Vec<Op>,
    slots: Vec<Request>,
    bindings: Vec<(String, Handle, usize)>,
    accessors: Vec<String>,
}

impl Lower {
    fn handle(&self, expr: &Expr, expected: Handle) -> Result<usize> {
        let ExprKind::Ident(name) = &expr.kind else {
            return Err("hosted data expects an opaque binding from a successful match".into());
        };
        self.bindings
            .iter()
            .rev()
            .find(|(binding, ty, _)| name == binding && *ty == expected)
            .map(|(_, _, slot)| *slot)
            .ok_or_else(|| "hosted data expects an opaque binding of the required type".into())
    }

    fn scalar_name(&self, name: &str) -> bool {
        name_ok(name)
            && !Op::named(name).is_some_and(|op| self.allow.contains(&op))
            && !self.accessors.iter().any(|accessor| accessor == name)
            && !self.bindings.iter().any(|(handle, _, _)| handle == name)
    }

    fn block(&mut self, block: &mut Block) -> Result<()> {
        for stmt in &mut block.stmts {
            self.statement(stmt)?;
        }
        if let Some(tail) = &mut block.tail {
            self.expr(tail)?;
        }
        Ok(())
    }

    fn statement(&mut self, stmt: &mut Stmt) -> Result<()> {
        match stmt {
            Stmt::Let { name, value, .. } if self.scalar_name(name) => {
                self.expr(value.as_mut().ok_or_else(shape)?)
            }
            Stmt::Return { value: None, .. } => Ok(()),
            Stmt::If {
                cond,
                let_pattern: None,
                then,
                els,
                ..
            } => {
                self.expr(cond)?;
                self.block(then)?;
                if let Some(els) = els {
                    self.statement(els)?;
                }
                Ok(())
            }
            Stmt::BlockStmt(block) => self.block(block),
            Stmt::Expr(expr) => self.expr(expr),
            _ => Err(shape()),
        }
    }

    fn hosted_match(&mut self, expr: &mut Expr) -> Result<()> {
        let span = expr.span;
        let source = std::mem::replace(&mut expr.kind, ExprKind::Raw(String::new()));
        let ExprKind::Match { scrutinee, arms } = source else {
            return Err(shape());
        };
        let ExprKind::Call {
            callee,
            args,
            turbofish: None,
        } = scrutinee.kind
        else {
            return Err("hosted data match must directly call a named operation".into());
        };
        let ExprKind::Ident(name) = callee.kind else {
            return Err(shape());
        };
        let op = Op::named(&name).ok_or_else(shape)?;
        if !self.allow.contains(&op) {
            return Err("hosted data operation has no named import".into());
        }
        let expected_args = match op {
            Op::Int
            | Op::Bool
            | Op::Kind
            | Op::Lookup
            | Op::CsvColumns
            | Op::CsvAppend
            | Op::CsvRemove => 2,
            Op::CsvCell => 3,
            Op::CsvSet => 4,
            _ => 1,
        };
        let expected_arms = if op == Op::Lookup { 3 } else { 2 };
        if args.len() != expected_args
            || arms.len() != expected_arms
            || self.slots.len() == MAX_SLOTS
        {
            return Err(
                "hosted data requires exact arguments, exhaustive patterns, and at most 16 calls"
                    .into(),
            );
        }
        let input = match op {
            Op::Int | Op::Bool | Op::Kind | Op::Decode | Op::CsvParse => {
                Input::Literal(literal(&args[0])?)
            }
            Op::CsvStringify if matches!(args[0].kind, ExprKind::Array(_)) => {
                fn row(expr: &Expr) -> Result<Vec<String>> {
                    let ExprKind::Array(fields) = &expr.kind else {
                        return Err(shape());
                    };
                    fields.iter().map(literal).collect()
                }
                let ExprKind::Array(rows) = &args[0].kind else {
                    unreachable!()
                };
                Input::RowsLiteral(rows.iter().map(row).collect::<Result<_>>()?)
            }
            op if op.csv() => {
                let parent = self.handle(&args[0], Handle::Table)?;
                let replacement = match op {
                    Op::CsvSet => vec![literal(&args[3])?],
                    Op::CsvAppend => match &args[1].kind {
                        ExprKind::Array(fields) => {
                            fields.iter().map(literal).collect::<Result<_>>()?
                        }
                        _ => {
                            return Err("CSV append_row expects an array of string literals".into())
                        }
                    },
                    _ => Vec::new(),
                };
                Input::Table {
                    parent,
                    replacement,
                }
            }
            _ => Input::Document(self.handle(&args[0], Handle::Document)?),
        };
        let pointer = if !op.csv() && expected_args == 2 {
            literal(&args[1])?
        } else {
            String::new()
        };
        if pointer.len() > POINTER_LIMIT {
            return Err("hosted JSON pointer exceeds 4096 UTF-8 bytes".into());
        }
        let slot = self.slots.len();
        self.slots.push(Request { op, input, pointer });

        let status = format!("__astra_hosted_status_{slot}");
        let value = format!("__astra_hosted_value_{slot}");
        let mut branches = [None, None, None];
        for mut arm in arms {
            if arm.guard.is_some() {
                return Err(shape());
            }
            let Pattern::TupleStruct { name, elems } = arm.pattern else {
                return Err(shape());
            };
            let (index, pattern) = match (name.as_str(), elems.as_slice()) {
                ("Ok", [Pattern::TupleStruct { name, elems }])
                    if op == Op::Lookup && name == "Some" && elems.len() == 1 =>
                {
                    (0, &elems[0])
                }
                ("Ok", [Pattern::Ident(name)]) if op == Op::Lookup && name == "None" => {
                    (2, &Pattern::Wildcard)
                }
                ("Ok", [pattern]) if op != Op::Lookup => (0, pattern),
                ("Err", [pattern]) => (1, pattern),
                _ => return Err(shape()),
            };
            if branches[index].is_some() {
                return Err(shape());
            }
            let mut stmts = Vec::new();
            let bound_count = self.bindings.len();
            match pattern {
                Pattern::Wildcard => {}
                Pattern::Ident(binding) if self.scalar_name(binding) => {
                    let typed = if index == 0 { op.handle() } else { None };
                    if let Some(handle) = typed {
                        self.bindings.push((binding.clone(), handle, slot));
                    } else {
                        let mut payload = identifier(&value, span);
                        let ty = if index == 0 && matches!(op, Op::Bool | Op::AsBool) {
                            payload = comparison(BinOp::Ne, payload, integer(0, span), span);
                            Type::Bool
                        } else {
                            Type::Int
                        };
                        stmts.push(binding_stmt(binding.clone(), ty, payload, span));
                    }
                }
                _ => return Err(shape()),
            }
            self.expr(&mut arm.body)?;
            self.bindings.truncate(bound_count);
            stmts.push(Stmt::Expr(arm.body));
            branches[index] = Some(Box::new(Expr::new(
                ExprKind::Block(Block {
                    stmts,
                    tail: None,
                    span,
                }),
                span,
            )));
        }
        let [Some(ok), Some(mut error), absent] = branches else {
            return Err(shape());
        };
        if let Some(absent) = absent {
            error = Box::new(Expr::new(
                ExprKind::If {
                    cond: Box::new(comparison(
                        BinOp::Eq,
                        identifier(&status, span),
                        integer(2, span),
                        span,
                    )),
                    then: absent,
                    els: Some(error),
                },
                span,
            ));
        }
        let mut request_args = vec![
            integer(slot as i64, span),
            Expr::new(
                ExprKind::Literal(Literal::Bool(matches!(
                    op.handle(),
                    Some(Handle::Text | Handle::Keys)
                ))),
                span,
            ),
        ];
        let request = if op.indexed() {
            let mut row = args[1].clone();
            self.expr(&mut row)?;
            let mut column = if matches!(op, Op::CsvCell | Op::CsvSet) {
                args[2].clone()
            } else {
                integer(0, span)
            };
            self.expr(&mut column)?;
            request_args.extend([row, column]);
            helper("__astra_hosted_indexed_request", request_args, span)
        } else {
            helper("__astra_hosted_request", request_args, span)
        };
        let payload = helper(
            "__astra_hosted_payload",
            vec![integer(slot as i64, span)],
            span,
        );
        let cond = comparison(BinOp::Eq, identifier(&status, span), integer(0, span), span);
        expr.kind = ExprKind::Block(Block {
            stmts: vec![
                binding_stmt(status, Type::Int, request, span),
                binding_stmt(value, Type::Int, payload, span),
            ],
            tail: Some(Box::new(Expr::new(
                ExprKind::If {
                    cond: Box::new(cond),
                    then: ok,
                    els: Some(error),
                },
                span,
            ))),
            span,
        });
        Ok(())
    }

    fn expr(&mut self, expr: &mut Expr) -> Result<()> {
        match &mut expr.kind {
            ExprKind::Literal(Literal::Int(_) | Literal::Bool(_)) => Ok(()),
            ExprKind::Literal(Literal::Str(text)) => {
                for part in &mut text.parts {
                    if let StrPart::Expr(expr) = part {
                        self.expr(expr)?;
                    }
                }
                Ok(())
            }
            ExprKind::Ident(name) if self.scalar_name(name) => Ok(()),
            ExprKind::Unary {
                op: UnOp::Neg | UnOp::Not,
                expr,
            } => self.expr(expr),
            ExprKind::Binary { lhs, rhs, .. } => {
                self.expr(lhs)?;
                self.expr(rhs)
            }
            ExprKind::Assign { target, value, .. } => {
                if !matches!(&target.kind, ExprKind::Ident(name) if self.scalar_name(name)) {
                    return Err(shape());
                }
                self.expr(value)
            }
            ExprKind::If { cond, then, els } => {
                self.expr(cond)?;
                self.expr(then)?;
                if let Some(els) = els {
                    self.expr(els)?;
                }
                Ok(())
            }
            ExprKind::Block(block) => self.block(block),
            ExprKind::Match { .. } => self.hosted_match(expr),
            ExprKind::Call {
                callee,
                args,
                turbofish: None,
            } => {
                let ExprKind::Ident(name) = &mut callee.kind else {
                    return Err(shape());
                };
                if Op::named(name).is_some() {
                    return Err(
                        "hosted data operations must be consumed by an exhaustive Ok/Err match"
                            .into(),
                    );
                }
                if let Some((_, kind, arity)) = ACCESSORS
                    .iter()
                    .find(|(accessor, _, _)| *accessor == name.as_str())
                {
                    if !self.accessors.contains(name) || args.len() != arity + 1 {
                        return Err(shape());
                    }
                    let slot = self.handle(&args[0], *kind)?;
                    if name.ends_with("_matches") {
                        literal(args.last().ok_or_else(shape)?)?;
                    }
                    args[0] = integer(slot as i64, expr.span);
                    *name = format!("__astra_hosted_{name}");
                    for arg in args.iter_mut().skip(1) {
                        self.expr(arg)?;
                    }
                    return Ok(());
                }
                // The generated image's stdout belongs only to the broker.
                // Normal output is emitted on its separate pipe.
                *name = match name.as_str() {
                    "print" => "eprint",
                    "println" => "eprintln",
                    _ => return Err(shape()),
                }
                .into();
                for arg in args {
                    self.expr(arg)?;
                }
                Ok(())
            }
            _ => Err(shape()),
        }
    }
}

fn identifier(name: &str, span: Span) -> Expr {
    Expr::new(ExprKind::Ident(name.into()), span)
}

fn integer(value: i64, span: Span) -> Expr {
    Expr::new(ExprKind::Literal(Literal::Int(value)), span)
}

fn comparison(op: BinOp, lhs: Expr, rhs: Expr, span: Span) -> Expr {
    Expr::new(
        ExprKind::Binary {
            op,
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
        },
        span,
    )
}

fn helper(name: &str, args: Vec<Expr>, span: Span) -> Expr {
    Expr::new(
        ExprKind::Call {
            callee: Box::new(identifier(name, span)),
            args,
            turbofish: None,
        },
        span,
    )
}

fn binding_stmt(name: String, ty: Type, value: Expr, span: Span) -> Stmt {
    Stmt::Let {
        name,
        ty: Some(ty),
        value: Some(value),
        mutable: false,
        span,
    }
}

fn prepare_for(text: &str, target: native::Target, csv: bool) -> Result<Prepared> {
    let (tokens, lexical_error) = Tokenizer::source_tokens_with_error(text);
    if lexical_error.is_some() || mikasa_syntax::ext::source_is_mui(text) {
        return Err(shape());
    }
    let visible = tokens.filter(|(token, _)| {
        !matches!(
            token.kind,
            TokenKind::Whitespace
                | TokenKind::DocComment
                | TokenKind::Comment
                | TokenKind::Newline
                | TokenKind::Eof
        )
    });
    let mut count = 0;
    let mut depth = 0_i32;
    for (token, _) in visible {
        count += 1;
        if matches!(token.kind, TokenKind::Attribute | TokenKind::Unknown)
            || count > 768
            || token.kind == TokenKind::Number && token.value.parse::<i64>().is_err()
        {
            return Err(shape());
        }
        match token.kind {
            TokenKind::ParenthesesStart
            | TokenKind::ParametersStart
            | TokenKind::BraceStart
            | TokenKind::BracketStart => depth += 1,
            TokenKind::ParenthesesEnd
            | TokenKind::ParametersEnd
            | TokenKind::BraceEnd
            | TokenKind::BracketEnd => depth -= 1,
            _ => {}
        }
        if !(0..=24).contains(&depth) {
            return Err(shape());
        }
    }
    if depth != 0 {
        return Err(shape());
    }
    let mut parsed = program::parse_program(text);
    if !parsed.errors.is_empty() {
        return Err(shape());
    }
    let [Item::Import {
        kind: ImportKind::Items(names),
        path,
        ..
    }, Item::Function {
        name,
        is_unsafe: false,
        params,
        return_type,
        body,
        ..
    }] = parsed.items.as_mut_slice()
    else {
        return Err(shape());
    };
    if path.trim_matches(['\'', '"']) != if csv { "csv_text" } else { "hosted_json" }
        || name != "main"
        || !params.is_empty()
        || !matches!(return_type, None | Some(Type::Unit))
        || names.is_empty()
    {
        return Err(shape());
    }
    let mut lower = Lower {
        allow: Vec::new(),
        slots: Vec::new(),
        bindings: Vec::new(),
        accessors: Vec::new(),
    };
    for name in names {
        if let Some(op) = Op::named(name) {
            if lower.allow.contains(&op) || op.csv() != csv {
                return Err(shape());
            }
            lower.allow.push(op);
        } else if ACCESSORS
            .iter()
            .any(|(accessor, _, _)| *accessor == name.as_str())
            && (if csv {
                matches!(
                    name.as_str(),
                    "write_text" | "text_len" | "text_byte_at" | "text_matches"
                )
            } else {
                name.starts_with("json_")
            })
            && !lower.accessors.contains(name)
        {
            lower.accessors.push(name.clone());
        } else {
            return Err(shape());
        }
    }
    lower.block(body)?;
    if lower.slots.is_empty() {
        return Err(shape());
    }
    let mut adapter = program::parse_program(ADAPTER);
    if !adapter.errors.is_empty() {
        return Err("invalid internal hosted native adapter".into());
    }
    parsed.items.remove(0);
    parsed.items.append(&mut adapter.items);
    let image = native::compile_hosted_stream(parsed, target)?;
    Ok(Prepared {
        image,
        slots: lower.slots,
    })
}

fn error_code(error: &str) -> i64 {
    match error {
        "json_invalid" => -1,
        "json_type" => -3,
        "json_index" => -4,
        "json_pointer" => -5,
        "json_limit" => -6,
        "json_integer_range" => -7,
        _ => -8,
    }
}

enum Reply {
    Scalar(i64),
    Document(json::JsonDocument),
    Table(Vec<Vec<String>>),
    Missing,
    Bytes(Vec<u8>),
}

fn read_json(
    request: &Request,
    documents: &[Option<json::JsonDocument>; MAX_SLOTS],
) -> std::result::Result<Reply, i64> {
    let checked = |error: String| error_code(&error);
    let scalar =
        |result: std::result::Result<i64, String>| result.map(Reply::Scalar).map_err(checked);
    let byte_payload = |bytes: Vec<u8>| {
        if bytes.len() > PAYLOAD_LIMIT {
            Err(-6)
        } else {
            Ok(Reply::Bytes(bytes))
        }
    };
    let doc = match &request.input {
        Input::Literal(text) => json::decode(text).map_err(checked)?,
        Input::Table { .. } | Input::RowsLiteral(_) => return Err(-8),
        Input::Document(slot) => documents
            .get(*slot)
            .and_then(Option::as_ref)
            .ok_or(-8)?
            .clone(),
    };
    let value = match request.op {
        Op::Int | Op::Bool | Op::Kind | Op::Lookup => {
            match json::lookup(&doc, &request.pointer).map_err(checked)? {
                Some(value) => value,
                None if request.op == Op::Lookup => return Ok(Reply::Missing),
                None => return Err(-2),
            }
        }
        _ => doc,
    };
    match request.op {
        Op::Decode | Op::Lookup => Ok(Reply::Document(value)),
        Op::Int | Op::AsInt => scalar(json::as_int(&value)),
        Op::Bool | Op::AsBool => scalar(json::as_bool(&value).map(i64::from)),
        Op::AsFloat => {
            scalar(json::as_float(&value).map(|number| i64::from_ne_bytes(number.to_ne_bytes())))
        }
        Op::ArrayLen => scalar(json::array_len(&value)),
        Op::AsString => byte_payload(json::as_string(&value).map_err(checked)?.into_bytes()),
        Op::Encode => byte_payload(json::encode(&value).into_bytes()),
        Op::ObjectKeys => {
            let keys = json::object_keys(&value).map_err(checked)?;
            let mut bytes = (keys.len() as u32).to_le_bytes().to_vec();
            for key in keys {
                if bytes.len() + key.len() + 4 > PAYLOAD_LIMIT {
                    return Err(-6);
                }
                bytes.extend((key.len() as u32).to_le_bytes());
                bytes.extend(key.as_bytes());
            }
            byte_payload(bytes)
        }
        op if op.csv() => Err(-8),
        Op::Kind | Op::DocumentKind => match json::kind(&value).as_str() {
            "null" => Ok(Reply::Scalar(0)),
            "bool" => Ok(Reply::Scalar(1)),
            "integer" => Ok(Reply::Scalar(2)),
            "float" => Ok(Reply::Scalar(3)),
            "string" => Ok(Reply::Scalar(4)),
            "array" => Ok(Reply::Scalar(5)),
            "object" => Ok(Reply::Scalar(6)),
            _ => Err(-8),
        },
        _ => Err(-8),
    }
}

fn read_csv(
    request: &Request,
    tables: &[Option<Vec<Vec<String>>>; MAX_SLOTS],
    row: i64,
    col: i64,
) -> std::result::Result<Reply, i64> {
    use crate::stdlib_data::csv_text;
    fn csv_error(error: &str) -> i64 {
        if let Some(offset) = error.strip_prefix("csv_syntax:") {
            return offset.parse::<i64>().map_or(-1, |offset| -100 - offset);
        }
        match error {
            "csv_limit" => -3,
            "csv_empty_row" => -4,
            _ => -1,
        }
    }
    fn payload(text: String) -> std::result::Result<Reply, i64> {
        if text.len() > PAYLOAD_LIMIT {
            return Err(-3);
        }
        Ok(Reply::Bytes(text.into_bytes()))
    }
    if request.op == Op::CsvParse {
        let Input::Literal(text) = &request.input else {
            return Err(-1);
        };
        return csv_text::parse(text)
            .map(Reply::Table)
            .map_err(|e| csv_error(&e));
    }
    if let (Op::CsvStringify, Input::RowsLiteral(rows)) = (request.op, &request.input) {
        return payload(csv_text::stringify(rows).map_err(|e| csv_error(&e))?);
    }
    let Input::Table {
        parent,
        replacement,
    } = &request.input
    else {
        return Err(-1);
    };
    let source = tables.get(*parent).and_then(Option::as_ref).ok_or(-1)?;
    let row = usize::try_from(row).ok();
    let col = usize::try_from(col).ok();
    let find = |row: Option<usize>| row.and_then(|row| source.get(row)).ok_or(-2);
    match request.op {
        Op::CsvRows => Ok(Reply::Scalar(source.len() as i64)),
        Op::CsvColumns => Ok(Reply::Scalar(find(row)?.len() as i64)),
        Op::CsvCell => payload(
            col.and_then(|col| find(row).ok()?.get(col))
                .ok_or(-2)?
                .clone(),
        ),
        Op::CsvStringify => payload(csv_text::stringify(source).map_err(|e| csv_error(&e))?),
        Op::CsvSet | Op::CsvAppend | Op::CsvRemove => {
            let mut table = source.clone();
            match request.op {
                Op::CsvSet => {
                    let cell = row
                        .and_then(|row| table.get_mut(row))
                        .and_then(|row| col.and_then(|col| row.get_mut(col)))
                        .ok_or(-2)?;
                    cell.clone_from(replacement.first().ok_or(-1)?);
                }
                Op::CsvAppend => table.push(replacement.clone()),
                Op::CsvRemove => {
                    let row = row.filter(|row| *row < table.len()).ok_or(-2)?;
                    table.remove(row);
                }
                _ => unreachable!(),
            }
            // The shared writer validates row/field/text limits before the
            // copy becomes a visible table handle. Original stays immutable.
            csv_text::stringify(&table).map_err(|e| csv_error(&e))?;
            Ok(Reply::Table(table))
        }
        _ => Err(-1),
    }
}

fn broker(slots: Vec<Request>, mut incoming: impl Read, mut outgoing: impl Write) -> Result<usize> {
    let mut used = [false; MAX_SLOTS];
    let mut documents = std::array::from_fn(|_| None);
    let mut tables = std::array::from_fn(|_| None);
    let mut requests = 0;
    let mut packet = [0; 1];
    loop {
        match incoming.read_exact(&mut packet) {
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(requests),
            Err(_) => return Err(PROTOCOL.into()),
            Ok(()) => {}
        }
        let slot = usize::from(packet[0]);
        let request = slots.get(slot).ok_or(PROTOCOL)?;
        if used[slot] {
            return Err(PROTOCOL.into());
        }
        used[slot] = true;
        requests += 1;
        // A follow-up cannot run until its immutable source document has
        // been created by an earlier successful request in this session.
        if let Input::Document(parent) = &request.input {
            if documents.get(*parent).and_then(Option::as_ref).is_none() {
                return Err(PROTOCOL.into());
            }
        }
        let answer = if request.op.csv() {
            let mut indexes = [0; 16];
            if request.op.indexed() {
                incoming.read_exact(&mut indexes).map_err(|_| PROTOCOL)?;
            }
            let row = i64::from_le_bytes(indexes[..8].try_into().unwrap());
            let col = i64::from_le_bytes(indexes[8..].try_into().unwrap());
            if let Input::Table { parent, .. } = &request.input {
                if tables.get(*parent).and_then(Option::as_ref).is_none() {
                    return Err(PROTOCOL.into());
                }
            }
            read_csv(request, &tables, row, col)
        } else {
            read_json(request, &documents)
        };
        let (status, value, bytes) = match answer {
            Ok(Reply::Table(table)) => {
                tables[slot] = Some(table);
                (0, 0, None)
            }
            Ok(Reply::Document(doc)) => {
                documents[slot] = Some(doc);
                (0, 0, None)
            }
            Ok(Reply::Missing) => (2, 0, None),
            Ok(Reply::Scalar(value)) => (0, value, None),
            Ok(Reply::Bytes(bytes)) => (0, bytes.len() as i64, Some(bytes)),
            Err(code) => (1, code, None),
        };
        let mut reply = [0; HEADER];
        reply[0] = status;
        reply[1..].copy_from_slice(&value.to_le_bytes());
        outgoing.write_all(&reply).map_err(|_| PROTOCOL)?;
        if let Some(bytes) = bytes {
            outgoing.write_all(&bytes).map_err(|_| PROTOCOL)?;
        }
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Self> {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        for _ in 0..64 {
            let path = std::env::temp_dir().join(format!(
                "astra-hosted-json-{}-{}",
                std::process::id(),
                SEQ.fetch_add(1, Ordering::Relaxed)
            ));
            #[cfg(unix)]
            let created = {
                use std::os::unix::fs::DirBuilderExt;
                fs::DirBuilder::new().mode(0o700).create(&path)
            };
            #[cfg(not(unix))]
            let created = fs::create_dir(&path);
            match created {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(_) => return Err("could not create hosted JSON scratch".into()),
            }
        }
        Err("could not create a unique hosted JSON scratch".into())
    }

    fn image(&self, bytes: &[u8], target: native::Target) -> Result<PathBuf> {
        let path = self.0.join(if target == native::Target::WindowsX64 {
            "guest.exe"
        } else {
            "guest.elf"
        });
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o700);
        }
        options
            .open(&path)
            .and_then(|mut file| file.write_all(bytes))
            .map_err(|_| "could not write the hosted JSON executable")?;
        Ok(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("guest.elf"));
        let _ = fs::remove_file(self.0.join("guest.exe"));
        let _ = fs::remove_dir(&self.0);
    }
}

fn child(image: &Path, wsl: bool) -> Result<Child> {
    let mut command;
    if !wsl {
        command = Command::new(image);
        command.current_dir(image.parent().ok_or(PROTOCOL)?);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) && wsl {
        // Explicit first-party Windows WSL launcher, never a path, command, or
        // distro chosen by the Mikasa source.
        let wsl_program = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .ok_or("Windows SystemRoot is not set")?
            .join("System32")
            .join("wsl.exe");
        command = Command::new(wsl_program);
        command
            .args(["-d", "Ubuntu", "--cd"])
            .arg(image.parent().ok_or(PROTOCOL)?)
            .args(["--exec", "./guest.elf"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
    } else {
        return Err("--wsl is only available for hosted JSON on Windows x64".into());
    }
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "could not launch the hosted JSON executable".into())
}

fn execute(prepared: Prepared, target: native::Target, wsl: bool, trace: bool) -> Result<()> {
    let scratch = Scratch::new()?;
    let image = scratch.image(&prepared.image, target)?;
    let mut child = child(&image, wsl)?;
    let stdin = child.stdin.take().ok_or(PROTOCOL)?;
    let stdout = child.stdout.take().ok_or(PROTOCOL)?;
    let stderr = child.stderr.take().ok_or(PROTOCOL)?;
    let csv = prepared.slots.iter().any(|slot| slot.op.csv());
    let typed = prepared
        .slots
        .iter()
        .any(|slot| !matches!(slot.op, Op::Int | Op::Bool | Op::Kind));
    let start = Instant::now();
    let (broker_send, broker_done) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let _ = broker_send.send(broker(prepared.slots, stdout, stdin));
    });
    let (output_send, output_done) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let capture = || -> std::result::Result<Vec<u8>, &'static str> {
            let mut bytes = Vec::new();
            stderr
                .take(OUTPUT_LIMIT + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| PROTOCOL)?;
            if bytes.len() as u64 > OUTPUT_LIMIT {
                return Err(PROTOCOL);
            }
            Ok(bytes)
        };
        let _ = output_send.send(capture());
    });
    let mut pause = Duration::from_micros(250);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < TIME_LIMIT => {
                thread::sleep(pause);
                pause = (pause * 2).min(Duration::from_millis(5));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                // A failed or timed-out proxy may release its pipes later.
                // No partial output is relayed in this case.
                return Err(
                    "hosted JSON executable stopped before completing its bounded run".into(),
                );
            }
        }
    };
    let requests = broker_done
        .recv_timeout(TIME_LIMIT.saturating_sub(start.elapsed()))
        .map_err(|_| PROTOCOL)??;
    let bytes = output_done
        .recv_timeout(TIME_LIMIT.saturating_sub(start.elapsed()))
        .map_err(|_| PROTOCOL)??;
    if !status.success() {
        return Err("hosted JSON executable failed without returning output".into());
    }
    if trace {
        let route = match target {
            native::Target::LinuxX64 => "target=linux-x86_64 execution=elf-child",
            native::Target::WindowsX64 => "target=windows-x86_64 execution=pe-child",
        };
        if csv {
            eprintln!("astra native-hosted-csv: {route} broker=csv-table requests={requests}");
        } else {
            let broker = if typed { "json-typed" } else { "json-scalar" };
            eprintln!("astra native-hosted-json: {route} broker={broker} requests={requests}");
        }
    }
    io::stdout()
        .write_all(&bytes)
        .map_err(|_| "could not deliver hosted JSON output".into())
}

/// Read one bounded, explicitly selected Mikasa source. No project config,
/// packages, external source imports, or precompiled binaries are consulted.
pub fn run(path: &Path, wsl: bool, trace: bool) -> Result<()> {
    let target = if cfg!(all(target_os = "windows", target_arch = "x86_64")) && !wsl {
        native::Target::WindowsX64
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) && !wsl
        || cfg!(all(target_os = "windows", target_arch = "x86_64")) && wsl
    {
        native::Target::LinuxX64
    } else {
        return Err(
            "hosted native JSON requires Windows or Linux x86-64; --wsl selects Linux ELF on Windows".into(),
        );
    };
    if path.extension().and_then(|ext| ext.to_str()) != Some("mika")
        || !fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file())
    {
        return Err("expected an explicit regular .mika source".into());
    }
    let mut source = String::new();
    File::open(path)
        .map_err(|_| "could not open hosted JSON source")?
        .take(INPUT_LIMIT + 1)
        .read_to_string(&mut source)
        .map_err(|_| "could not read hosted JSON UTF-8 source")?;
    if source.len() as u64 > INPUT_LIMIT {
        return Err("hosted JSON source exceeds 64 KiB".into());
    }
    execute(prepare_for(&source, target, false)?, target, wsl, trace)
}

pub(crate) fn run_csv_source(
    source: &str,
    target: native::Target,
    wsl: bool,
    trace: bool,
) -> Result<()> {
    execute(prepare_for(source, target, true)?, target, wsl, trace)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prepare(text: &str) -> Result<Prepared> {
        prepare_for(text, native::Target::LinuxX64, false)
    }

    fn project(body: &str) -> String {
        format!("import {{ int_at }} from hosted_json\nfunc main() {{ {body} }}\n")
    }

    #[test]
    fn hosted_plan_compiles_real_elf_not_a_vm_artifact() {
        let fixture = include_str!("../../../tests/fixtures/hosted_json_main.mika");
        let prepared = prepare(fixture).unwrap();
        assert!(prepared.image.starts_with(b"\x7fELF\x02\x01"));
        assert_eq!(prepared.slots.len(), 11);
        assert!(!prepared.image.windows(3).any(|chunk| chunk == b"a/b"));
        let ordinary = program::parse_program(fixture);
        assert!(native::compile_owned(ordinary, native::Target::LinuxX64).is_err());
    }

    #[test]
    fn typed_objects_compile_only_through_the_hosted_profile() {
        let source = include_str!("../../../tests/fixtures/hosted_json_objects.mika");
        for (target, magic) in [
            (native::Target::LinuxX64, b"\x7fELF".as_slice()),
            (native::Target::WindowsX64, b"MZ".as_slice()),
        ] {
            let built = prepare_for(source, target, false).unwrap();
            assert!(built.image.starts_with(magic));
            assert_eq!(built.slots.len(), 14);
            assert!(native::compile_owned(program::parse_program(source), target).is_err());
        }
    }

    #[test]
    fn blocks_ambient_operations_before_build() {
        for body in [
            "native_open_arg(0)",
            "println(native_read(0, 1))",
            "main()",
            "loop { println(1) }",
            "while false { println(1) }",
            "text = \"{}\"; int_at(text, \"\")",
            "kind_at(\"{}\", \"\")",
        ] {
            assert!(prepare(&project(body)).is_err(), "{body}");
        }
        assert!(prepare(&project("doc = \"{}\"; int_at(\"${doc}\", \"\")")).is_err());
        assert!(prepare("import(\"./provider.mika\")\nfunc main() {}").is_err());
    }

    #[test]
    fn broker_distinguishes_missing_type_and_range_without_widening_the_wire() {
        let request = |text: &str, pointer: &str| Request {
            op: Op::Int,
            input: Input::Literal(text.into()),
            pointer: pointer.into(),
        };
        let mut output = Vec::new();
        let count = broker(
            vec![
                request("-9223372036854775808", ""),
                request("{\"null\":null}", "/null"),
                request("{}", "/absent"),
            ],
            &[0, 1, 2][..],
            &mut output,
        )
        .unwrap();
        assert_eq!(count, 3);
        assert_eq!(output.len(), 27);
        let unpack = |packet: usize| {
            let start = packet * 9;
            (
                output[start],
                i64::from_le_bytes(output[start + 1..start + 9].try_into().unwrap()),
            )
        };
        assert_eq!(unpack(0), (0, i64::MIN));
        assert_eq!(unpack(1), (1, -3));
        assert_eq!(unpack(2), (1, -2));
        assert!(broker(vec![request("1", "")], &[1][..], Vec::new()).is_err());
        assert!(broker(vec![request("1", "")], &[0, 0][..], Vec::new()).is_err());
    }

    #[test]
    fn rejects_invalid_opaque_handle_uses_and_incomplete_lookup() {
        for body in [
            r#"match decode("{}") { Ok(doc) => { println("{}", doc) }, Err(_) => {} }"#,
            r#"match decode("{}") { Ok(doc) => { doc = 0 }, Err(_) => {} }"#,
            r#"match decode("{}") { Ok(doc) => { println("{}", json_key_count(doc)) }, Err(_) => {} }"#,
            r#"match decode("{}") { Ok(doc) => { match lookup(doc, "/") { Ok(Some(_)) => {}, Err(_) => {} } }, Err(_) => {} }"#,
            r#"match decode("{}") { Ok(doc) => {}, Err(_) => {} }; match encode(doc) { Ok(_) => {}, Err(_) => {} }"#,
        ] {
            let project = format!("import {{ decode, lookup, encode, json_key_count }} from hosted_json\nfunc main() {{ {body} }}\n");
            assert!(prepare(&project).is_err(), "{body}");
        }
    }

    #[test]
    fn broker_checks_handle_order_and_preserves_payload_limit_without_truncation() {
        for (size, expected_status) in [(PAYLOAD_LIMIT, 0), (PAYLOAD_LIMIT + 1, 1)] {
            let slots = || {
                vec![
                    Request {
                        op: Op::Decode,
                        input: Input::Literal(format!(r#""{}""#, "a".repeat(size))),
                        pointer: String::new(),
                    },
                    Request {
                        op: Op::AsString,
                        input: Input::Document(0),
                        pointer: String::new(),
                    },
                ]
            };
            assert!(broker(slots(), &[1][..], Vec::new()).is_err());
            let mut wire = Vec::new();
            assert_eq!(broker(slots(), &[0, 1][..], &mut wire), Ok(2));
            assert_eq!(wire[HEADER], expected_status);
            let value = i64::from_le_bytes(wire[HEADER + 1..HEADER * 2].try_into().unwrap());
            if expected_status == 0 {
                assert_eq!(value, size as i64);
                assert_eq!(wire.len(), HEADER * 2 + size);
                assert!(wire[HEADER * 2..].iter().all(|byte| *byte == b'a'));
            } else {
                assert_eq!(value, -6);
                assert_eq!(wire.len(), HEADER * 2);
            }
        }
    }

    #[test]
    fn csv_table_provider_preserves_originals_and_input_errors() {
        let mut tables = std::array::from_fn(|_| None);
        let request = |op, input| Request {
            op,
            input,
            pointer: String::new(),
        };
        let parse = request(Op::CsvParse, Input::Literal(r#"a,"x"z"#.into()));
        assert!(matches!(read_csv(&parse, &tables, 0, 0), Err(-105)));
        let parse = request(Op::CsvParse, Input::Literal("a,b".into()));
        let Ok(Reply::Table(original)) = read_csv(&parse, &tables, 0, 0) else {
            panic!("expected table");
        };
        tables[0] = Some(original);
        let edit = request(
            Op::CsvSet,
            Input::Table {
                parent: 0,
                replacement: vec!["x".into()],
            },
        );
        let Ok(Reply::Table(changed)) = read_csv(&edit, &tables, 0, 1) else {
            panic!("expected edit");
        };
        assert_eq!(changed[0], ["a", "x"]);
        assert_eq!(tables[0].as_ref().unwrap()[0], ["a", "b"]);
        assert!(matches!(read_csv(&edit, &tables, 0, i64::MAX), Err(-2)));
        assert!(matches!(read_csv(&edit, &tables, i64::MIN, 0), Err(-2)));
        let empty = request(Op::CsvStringify, Input::RowsLiteral(vec![vec![]]));
        assert!(matches!(read_csv(&empty, &tables, 0, 0), Err(-4)));
        let empty = request(Op::CsvStringify, Input::RowsLiteral(vec![]));
        assert!(
            matches!(read_csv(&empty, &tables, 0, 0), Ok(Reply::Bytes(bytes)) if bytes.is_empty())
        );
    }

    #[test]
    fn csv_profile_refuses_forged_handles_and_native_output_calls() {
        let target = native::Target::LinuxX64;
        let fixture = include_str!("../../../tests/fixtures/hosted_csv_table.mika");
        for (target, header) in [
            (target, b"\x7fELF".as_slice()),
            (native::Target::WindowsX64, b"MZ".as_slice()),
        ] {
            let prepared = prepare_for(fixture, target, true).unwrap();
            assert!(prepared.image.starts_with(header));
            assert_eq!(prepared.slots.len(), 8);
        }
        assert!(prepare_for(fixture, target, false).is_err());
        for source in [
            r#"import { stringify } from @csv_text
func main() { match stringify(0) { Ok(_) => {}, Err(_) => {} } }"#,
            r#"import { parse, write_text } from @csv_text
func main() { match parse("x") { Ok(table) => { write_text(table) }, Err(_) => {} } }"#,
            r#"import { parse } from @csv_text
func main() { native_hosted_write_output(0, 0) }"#,
        ] {
            assert!(prepare_for(source, target, true).is_err(), "{source}");
        }
        let source = program::parse_program("func main() { native_hosted_write_output(0, 0) }");
        assert!(native::compile_owned(source, target).is_err());
    }
}
