//! Prepare one explicitly selected UTF-8 value on the launcher host, then perform
//! bounded operations on its contents in a real native Windows PE or Linux ELF.
#![forbid(unsafe_code)]

use crate::{native, stdlib::fs_portable, stdlib_data::csv_text};
use mikasa_syntax::{
    ast::Span,
    expr::{BinOp, Block, Expr, ExprKind as E, Literal, Pattern, Stmt, StrPart, Type, UnOp},
    program::{self, ImportKind, Item},
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};
use std::{
    fs::{self, File, Metadata, OpenOptions},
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

#[cfg(feature = "jit")]
#[path = "hosted_file_jit.rs"]
pub mod jit;

#[path = "hosted_file_access.rs"]
mod access;
#[path = "hosted_file_compat.rs"]
mod compat;

const MAX_BYTES: i64 = 65_536;
const SOURCE_LIMIT: u64 = 65_536;
const OUTPUT_LIMIT: u64 = 65_536;
const TIME_LIMIT: Duration = Duration::from_secs(15);
const ADAPTER: &str = include_str!("hosted_file_adapter.mika");
const PROFILE: &str =
    "hosted data expects exact named imports and one exhaustive match of the literal operation in main";
const PROTOCOL: &str = "hosted data image did not complete its bounded execution";
type Result<T> = std::result::Result<T, String>;

enum ReadError {
    Missing = 1,
    NotRegular = 2,
    Limit = 3,
    Utf8 = 4,
    Io = 5,
}

impl From<io::Error> for ReadError {
    fn from(e: io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::NotFound => Self::Missing,
            _ => Self::Io,
        }
    }
}

fn regular(meta: &Metadata) -> bool {
    if !meta.is_file() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Reject reparse points as well as symlinks.
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    true
}

fn local_path(path: &Path) -> bool {
    #[cfg(windows)]
    if let Some(std::path::Component::Prefix(prefix)) = path.components().next() {
        use std::path::Prefix;
        if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) {
            return false;
        }
    }
    !path.as_os_str().is_empty()
}

fn open_regular(path: &Path) -> std::result::Result<File, ReadError> {
    if !local_path(path) || !regular(&fs::symlink_metadata(path)?) {
        return Err(ReadError::NotRegular);
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Linux x86-64 O_NOFOLLOW | O_NONBLOCK. The latter makes an open
        // nonblocking if an external rename replaces a regular file by a FIFO.
        options.custom_flags(0x2_0000 | 0x800);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_OPEN_REPARSE_POINT: inspect the opened handle itself,
        // without following a final reparse point in a concurrent replacement.
        options.custom_flags(0x0020_0000);
    }
    let file = options.open(path)?;
    if !regular(&file.metadata()?) {
        return Err(ReadError::NotRegular);
    }
    Ok(file)
}

fn bounded_payload(path: &Path, limit: i64) -> std::result::Result<Vec<u8>, ReadError> {
    let cap = fs_portable::text_limit(limit).map_err(|_| ReadError::Limit)?;
    let file = open_regular(path)?;
    if file.metadata()?.len() > cap as u64 {
        return Err(ReadError::Limit);
    }
    let mut bytes = Vec::new();
    file.take(cap as u64 + 1).read_to_end(&mut bytes)?;
    fs_portable::bounded_utf8(&bytes, cap).map_err(|error| {
        if error == "invalid_utf8" {
            ReadError::Utf8
        } else {
            ReadError::Limit
        }
    })?;
    Ok(bytes)
}

fn frame(result: std::result::Result<Vec<u8>, u8>) -> Vec<u8> {
    match result {
        Ok(bytes) => {
            let mut packet = vec![0];
            packet.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            packet.extend_from_slice(&bytes);
            packet
        }
        Err(error) => vec![error, 0, 0, 0, 0],
    }
}

fn shape() -> String {
    PROFILE.into()
}

fn name_ok(name: &str) -> bool {
    !name.starts_with("native_")
        && !name.starts_with("__astra_file_")
        && !matches!(
            name,
            "read_text_limit"
                | "file_byte_at"
                | "file_scalar_count"
                | "file_matches"
                | "csv_cell"
                | "cell_byte_at"
                | "cell_scalar_count"
                | "cell_matches"
                | "list_names_limit"
                | "list_json"
                | "write_text_atomic"
        )
}

fn ident(name: &str, span: Span) -> Expr {
    Expr::new(E::Ident(name.into()), span)
}

fn int(value: i64, span: Span) -> Expr {
    Expr::new(E::Literal(Literal::Int(value)), span)
}

fn call(name: &str, args: Vec<Expr>, span: Span) -> Expr {
    Expr::new(
        E::Call {
            callee: Box::new(ident(name, span)),
            args,
            turbofish: None,
        },
        span,
    )
}

fn bind(name: String, value: Expr, span: Span) -> Stmt {
    Stmt::Let {
        name,
        ty: Some(Type::Int),
        value: Some(value),
        mutable: false,
        span,
    }
}

fn block(stmts: Vec<Stmt>, span: Span) -> Block {
    Block {
        stmts,
        tail: None,
        span,
    }
}

fn literal(expr: &Expr) -> bool {
    matches!(&expr.kind, E::Literal(Literal::Str(text)) if text.parts.iter().all(|part| matches!(part, StrPart::Lit(_))))
}

fn literal_text(expr: &Expr) -> Result<String> {
    let E::Literal(Literal::Str(text)) = &expr.kind else {
        return Err(shape());
    };
    let mut result = String::new();
    for part in &text.parts {
        match part {
            StrPart::Lit(fragment) => result.push_str(fragment),
            StrPart::Expr(_) => return Err(shape()),
        }
    }
    Ok(result)
}

fn unsigned_literal(expr: &Expr) -> Result<usize> {
    match expr.kind {
        E::Literal(Literal::Int(value)) => usize::try_from(value).map_err(|_| shape()),
        _ => Err(shape()),
    }
}

fn safe_block(body: &mut Block, granted: &[String], success: bool) -> Result<()> {
    for stmt in &mut body.stmts {
        safe_stmt(stmt, granted, success)?;
    }
    if let Some(tail) = &mut body.tail {
        safe_expr(tail, granted, success)?;
    }
    Ok(())
}

fn safe_stmt(stmt: &mut Stmt, granted: &[String], success: bool) -> Result<()> {
    match stmt {
        Stmt::Let {
            name,
            value: Some(value),
            ..
        } if name_ok(name) => safe_expr(value, granted, success),
        Stmt::Expr(expr) => safe_expr(expr, granted, success),
        Stmt::BlockStmt(body) => safe_block(body, granted, success),
        Stmt::If {
            cond,
            let_pattern: None,
            then,
            els,
            ..
        } => {
            safe_expr(cond, granted, success)?;
            safe_block(then, granted, success)?;
            if let Some(els) = els {
                safe_stmt(els, granted, success)?;
            }
            Ok(())
        }
        _ => Err(shape()),
    }
}

fn safe_expr(expr: &mut Expr, granted: &[String], success: bool) -> Result<()> {
    match &mut expr.kind {
        E::Literal(Literal::Int(_) | Literal::Bool(_)) => Ok(()),
        E::Literal(Literal::Str(text)) => {
            for part in &mut text.parts {
                if let StrPart::Expr(inner) = part {
                    safe_expr(inner, granted, success)?;
                }
            }
            Ok(())
        }
        E::Ident(name) if name_ok(name) => Ok(()),
        E::Unary {
            op: UnOp::Neg | UnOp::Not,
            expr,
        } => safe_expr(expr, granted, success),
        E::Binary { lhs, rhs, .. } => {
            safe_expr(lhs, granted, success)?;
            safe_expr(rhs, granted, success)
        }
        E::Block(body) => safe_block(body, granted, success),
        E::If { cond, then, els } => {
            safe_expr(cond, granted, success)?;
            safe_expr(then, granted, success)?;
            if let Some(els) = els {
                safe_expr(els, granted, success)?;
            }
            Ok(())
        }
        E::Call {
            callee,
            args,
            turbofish: None,
        } => {
            let E::Ident(name) = &mut callee.kind else {
                return Err(shape());
            };
            let can_read = success && granted.iter().any(|import| import == name);
            let dest = match name.as_str() {
                "print" | "println" => None,
                "list_json" if can_read && args.is_empty() => Some("__astra_file_print"),
                "file_scalar_count" | "cell_scalar_count" if can_read && args.is_empty() => {
                    Some("__astra_file_scalar_count")
                }
                "file_byte_at" | "cell_byte_at" if can_read && args.len() == 1 => {
                    Some("__astra_file_byte_at")
                }
                "file_matches" | "cell_matches"
                    if can_read && args.len() == 1 && literal(&args[0]) =>
                {
                    Some("__astra_file_matches")
                }
                _ => return Err(shape()),
            };
            if let Some(dest) = dest {
                *name = dest.into();
            }
            for arg in args {
                safe_expr(arg, granted, success)?;
            }
            Ok(())
        }
        _ => Err(shape()),
    }
}

#[derive(Clone, Copy)]
enum Profile {
    File,
    Csv,
    List,
    Write,
}

impl Profile {
    fn module(self) -> &'static str {
        match self {
            Self::File => "hosted_file",
            Self::Csv => "hosted_csv",
            Self::List | Self::Write => "hosted_file",
        }
    }

    fn op(self) -> &'static str {
        match self {
            Self::File => "read_text_limit",
            Self::Csv => "csv_cell",
            Self::List => "list_names_limit",
            Self::Write => "write_text_atomic",
        }
    }

    fn imports(self) -> &'static [&'static str] {
        match self {
            Self::File => &[
                "read_text_limit",
                "file_byte_at",
                "file_scalar_count",
                "file_matches",
            ],
            Self::Csv => &[
                "csv_cell",
                "cell_byte_at",
                "cell_scalar_count",
                "cell_matches",
            ],
            Self::List => &["list_names_limit", "list_json"],
            Self::Write => &["write_text_atomic"],
        }
    }

    fn prepare_query(self, args: &[Expr]) -> Result<Query> {
        match (self, args) {
            (Self::File, [limit]) => {
                let limit = unsigned_literal(limit)?;
                if limit > MAX_BYTES as usize {
                    return Err(shape());
                }
                Ok(Query::File {
                    limit: limit as i64,
                })
            }
            (Self::Csv, [text, row, column]) => Ok(Query::Csv {
                text: literal_text(text)?,
                row: unsigned_literal(row)?,
                column: unsigned_literal(column)?,
            }),
            (Self::List, [entries]) => {
                let entries = unsigned_literal(entries)?;
                if entries > 4096 {
                    return Err(shape());
                }
                Ok(Query::List { entries })
            }
            (Self::Write, [text]) => Ok(Query::Write {
                text: literal_text(text)?,
            }),
            _ => Err(shape()),
        }
    }
}

enum Query {
    File {
        limit: i64,
    },
    Csv {
        text: String,
        row: usize,
        column: usize,
    },
    List {
        entries: usize,
    },
    Write {
        text: String,
    },
}

impl Query {
    fn limit(&self) -> i64 {
        match self {
            Self::File { limit } => *limit,
            Self::Csv { .. } | Self::List { .. } | Self::Write { .. } => MAX_BYTES,
        }
    }
}

struct Prepared {
    image: Vec<u8>,
    query: Query,
    logical: Option<String>,
}

#[cfg(feature = "jit")]
fn prepare_ast(text: &str, profile: Profile) -> Result<(program::Program, Query)> {
    let (program, query, _) = prepare_profile_ast(text, profile, false)?;
    Ok((program, query))
}

fn prepare_profile_ast(
    text: &str,
    profile: Profile,
    allow_ordinary: bool,
) -> Result<(program::Program, Query, Option<String>)> {
    let text = text.trim_start();
    // This profile uses ordinary format arguments, not source string
    // interpolation. Keep nested interpolation out before the AST parser.
    if text.contains('$') {
        return Err(shape());
    }
    let (tokens, lex_error) = Tokenizer::source_tokens_with_error(text);
    if lex_error.is_some() || mikasa_syntax::ext::source_is_mui(text) {
        return Err(shape());
    }
    let mut visible = 0;
    let mut depth = 0_i32;
    for (token, _) in tokens {
        match token.kind {
            TokenKind::Whitespace
            | TokenKind::Newline
            | TokenKind::Comment
            | TokenKind::DocComment
            | TokenKind::Eof => continue,
            TokenKind::Attribute | TokenKind::Unknown => return Err(shape()),
            TokenKind::Number if token.value.parse::<i64>().is_err() => return Err(shape()),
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
        visible += 1;
        if visible > 768 || !(0..=24).contains(&depth) {
            return Err(shape());
        }
    }
    if depth != 0 {
        return Err(shape());
    }
    let mut program = program::parse_program(text);
    if !program.errors.is_empty() {
        return Err(shape());
    }
    let [Item::Import {
        kind: ImportKind::Items(names),
        path,
        ..
    }, Item::Function {
        name,
        params,
        return_type,
        is_unsafe: false,
        body,
        ..
    }] = program.items.as_mut_slice()
    else {
        return Err(shape());
    };
    let module = path.trim_matches(['\'', '"']);
    let ordinary = allow_ordinary && module == "fs";
    let op = if ordinary {
        compat::op(profile)?
    } else {
        profile.op()
    };
    if (!ordinary && module != profile.module())
        || name != "main"
        || !params.is_empty()
        || !matches!(return_type, None | Some(Type::Unit))
        || if ordinary {
            !matches!(names.as_slice(), [name] if name == op)
        } else {
            !names.iter().any(|name| name == op)
                || names.iter().enumerate().any(|(i, name)| {
                    !profile.imports().contains(&name.as_str()) || names[..i].contains(name)
                })
        }
    {
        return Err(shape());
    }
    let expression = match (body.stmts.as_mut_slice(), body.tail.as_deref_mut()) {
        ([], Some(expr)) | ([Stmt::Expr(expr)], None) => expr,
        _ => return Err(shape()),
    };
    let span = expression.span;
    let E::Match { scrutinee, arms } = &mut expression.kind else {
        return Err(shape());
    };
    let E::Call {
        callee,
        args,
        turbofish: None,
    } = &scrutinee.kind
    else {
        return Err(shape());
    };
    if !matches!(&callee.kind, E::Ident(name) if name == op) || arms.len() != 2 {
        return Err(shape());
    }
    let (logical, args) = if ordinary {
        let (path, args) = args.split_first().ok_or_else(shape)?;
        let path = literal_text(path)?;
        if !compat::logical_leaf(&path) {
            return Err(shape());
        }
        (Some(path), args)
    } else {
        (None, args.as_slice())
    };
    let query = profile.prepare_query(args)?;
    let limit = query.limit();
    let mut branches = [None, None];
    let status = "__astra_file_status";
    for arm in arms {
        let Pattern::TupleStruct { name, elems } = &arm.pattern else {
            return Err(shape());
        };
        let index = match name.as_str() {
            "Ok" => 0,
            "Err" => 1,
            _ => return Err(shape()),
        };
        if arm.guard.is_some() || branches[index].is_some() {
            return Err(shape());
        }
        let mut stmts = Vec::new();
        let binding = match elems.as_slice() {
            [Pattern::Wildcard] => None,
            [Pattern::Ident(binding)] if name_ok(binding) => Some(binding.as_str()),
            _ => return Err(shape()),
        };
        if ordinary {
            compat::arm(&mut arm.body, profile, index == 0, binding)?;
        } else {
            if let Some(binding) = binding {
                let value = if index == 0 {
                    call("__astra_file_size", vec![], span)
                } else {
                    Expr::new(
                        E::Unary {
                            op: UnOp::Neg,
                            expr: Box::new(ident(status, span)),
                        },
                        span,
                    )
                };
                stmts.push(bind(binding.into(), value, span));
            }
            safe_expr(&mut arm.body, names, index == 0)?;
        }
        stmts.push(Stmt::Expr(arm.body.clone()));
        branches[index] = Some(block(stmts, span));
    }
    let [Some(ok), Some(err)] = branches else {
        return Err(shape());
    };
    let condition = Expr::new(
        E::Binary {
            op: BinOp::Eq,
            lhs: Box::new(ident(status, span)),
            rhs: Box::new(int(0, span)),
        },
        span,
    );
    body.stmts = vec![
        bind(
            status.into(),
            call("__astra_file_receive", vec![int(limit, span)], span),
            span,
        ),
        Stmt::If {
            cond: condition,
            let_pattern: None,
            then: ok,
            els: Some(Box::new(Stmt::BlockStmt(err))),
            span,
        },
    ];
    body.tail = None;
    program.items.remove(0);
    Ok((program, query, logical))
}

fn prepare(text: &str, profile: Profile, target: native::Target) -> Result<Prepared> {
    let (mut program, query, logical) = prepare_profile_ast(text, profile, true)?;
    let mut adapter = program::parse_program(ADAPTER);
    if !adapter.errors.is_empty() {
        return Err("invalid internal hosted file adapter".into());
    }
    program.items.append(&mut adapter.items);
    if logical.is_some() {
        compat::append(&mut program, profile)?;
    } else if matches!(profile, Profile::List) {
        let mut print = program::parse_program(
            "func void __astra_file_print() { native_write(5, __astra_file_size()) }",
        );
        if !print.errors.is_empty() {
            return Err("invalid internal hosted list adapter".into());
        }
        program.items.append(&mut print.items);
    }
    let image = native::compile_hosted_stream(program, target)?;
    Ok(Prepared {
        image,
        query,
        logical,
    })
}

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Result<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        for _ in 0..64 {
            let path = std::env::temp_dir().join(format!(
                "astra-hosted-file-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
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
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(_) => return Err("could not create hosted-file scratch".into()),
            }
        }
        Err("could not create unique hosted-file scratch".into())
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
            .map_err(|_| "could not write hosted native image")?;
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

struct Guest(Child);
impl Drop for Guest {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn launch(image: &Path, wsl: bool) -> Result<Guest> {
    let directory = image.parent().ok_or(PROTOCOL)?;
    let mut command = if wsl {
        let wsl_path = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .ok_or("Windows SystemRoot is not available")?
            .join("System32")
            .join("wsl.exe");
        let mut command = Command::new(wsl_path);
        command
            .args(["-d", "Ubuntu", "--cd"])
            .arg(directory)
            .args(["--exec", "./guest.elf"]);
        command
    } else {
        let mut command = Command::new(image);
        command.current_dir(directory).env_clear();
        command
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map(Guest)
        .map_err(|_| "could not launch hosted native image".into())
}

fn execute(image: &[u8], packet: Vec<u8>, target: native::Target, wsl: bool) -> Result<Vec<u8>> {
    let scratch = Scratch::new()?;
    let image = scratch.image(image, target)?;
    let mut guest = launch(&image, wsl)?;
    let mut stdin = guest.0.stdin.take().ok_or(PROTOCOL)?;
    let stdout = guest.0.stdout.take().ok_or(PROTOCOL)?;
    let (write, wrote) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let done = stdin.write_all(&packet);
        drop(stdin);
        let _ = write.send(done);
    });
    let (capture, captured) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = stdout.take(OUTPUT_LIMIT + 1).read_to_end(&mut bytes);
        let _ = capture.send(result.map(|_| bytes));
    });
    let started = Instant::now();
    let mut pause = Duration::from_micros(250);
    let status = loop {
        match guest.0.try_wait().map_err(|_| PROTOCOL)? {
            Some(status) => break status,
            None if started.elapsed() < TIME_LIMIT => {
                thread::sleep(pause);
                pause = (pause * 2).min(Duration::from_millis(5));
            }
            None => return Err(PROTOCOL.into()),
        }
    };
    if !status.success() {
        return Err(PROTOCOL.into());
    }
    wrote
        .recv_timeout(TIME_LIMIT.saturating_sub(started.elapsed()))
        .map_err(|_| PROTOCOL)?
        .map_err(|_| PROTOCOL)?;
    let bytes = captured
        .recv_timeout(TIME_LIMIT.saturating_sub(started.elapsed()))
        .map_err(|_| PROTOCOL)?
        .map_err(|_| PROTOCOL)?;
    if bytes.len() as u64 > OUTPUT_LIMIT {
        return Err(PROTOCOL.into());
    }
    Ok(bytes)
}

fn select_target(wsl: bool) -> Result<native::Target> {
    if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Ok(if wsl {
            native::Target::LinuxX64
        } else {
            native::Target::WindowsX64
        })
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) && !wsl {
        Ok(native::Target::LinuxX64)
    } else {
        Err("native-hosted data requires Windows x64 or Linux x86-64 (--wsl is only for Windows x64)".into())
    }
}

fn trace_target(target: native::Target) -> &'static str {
    match target {
        native::Target::WindowsX64 => "target=windows-x86_64 execution=pe-child",
        native::Target::LinuxX64 => "target=linux-x86_64 execution=elf-child",
    }
}

fn read_source_text(source: &Path) -> Result<String> {
    if source.extension().and_then(|ext| ext.to_str()) != Some("mika") {
        return Err("expected explicit regular .mika source".into());
    }
    let mut text = String::new();
    open_regular(source)
        .map_err(|_| "could not open explicit regular .mika source")?
        .take(SOURCE_LIMIT + 1)
        .read_to_string(&mut text)
        .map_err(|_| "could not read hosted UTF-8 source")?;
    if text.len() as u64 > SOURCE_LIMIT {
        return Err("hosted data source exceeds 64 KiB".into());
    }
    Ok(text)
}

pub fn run(source: &Path, file: &Path, wsl: bool, trace: bool) -> Result<()> {
    let target = select_target(wsl)?;
    let prepared = prepare(&read_source_text(source)?, Profile::File, target)?;
    let Query::File { limit } = prepared.query else {
        return Err(shape());
    };
    let read = if let Some(logical) = prepared.logical.as_deref() {
        compat::grant(logical, file)?;
        access::read(file, limit)
    } else {
        bounded_payload(file, limit).map_err(|error| error as u8)
    };
    let packet = frame(read);
    let output = execute(&prepared.image, packet, target, wsl)?;
    if trace {
        let host = if cfg!(windows) { "windows" } else { "linux" };
        eprintln!(
            "astra native-hosted-file: {} access=single-read host-filesystem={host}",
            trace_target(target)
        );
    }
    io::stdout()
        .write_all(&output)
        .map_err(|_| "could not deliver hosted-file output".into())
}

fn csv_cell(text: &str, row: usize, column: usize) -> std::result::Result<Vec<u8>, u8> {
    let rows =
        csv_text::parse(text).map_err(|error| if error == "csv_limit" { 3_u8 } else { 1_u8 })?;
    let cell = rows
        .into_iter()
        .nth(row)
        .and_then(|row| row.into_iter().nth(column))
        .ok_or(2_u8)?;
    if cell.len() as i64 > MAX_BYTES {
        return Err(3);
    }
    Ok(cell.into_bytes())
}

pub fn run_csv(source: &Path, wsl: bool, trace: bool) -> Result<()> {
    let target = select_target(wsl)?;
    let text = read_source_text(source)?;
    let mut tokens = Tokenizer::source_tokens_with_error(&text).0;
    let imported = tokens
        .find(|(token, _)| token.kind == TokenKind::From)
        .and_then(|_| tokens.find(|(token, _)| !matches!(token.kind, TokenKind::Whitespace)));
    // The token keeps the `@` of a built-in library import.
    let module = imported
        .as_ref()
        .map(|(token, _)| token.value.trim_matches(['\'', '"']));
    if module.is_some_and(|name| name.trim_start_matches('@') == "csv_text") {
        return crate::hosted_json::run_csv_source(&text, target, wsl, trace);
    }
    let prepared = prepare(&text, Profile::Csv, target)?;
    let Query::Csv { text, row, column } = prepared.query else {
        return Err(shape());
    };
    let packet = frame(csv_cell(&text, row, column));
    let output = execute(&prepared.image, packet, target, wsl)?;
    if trace {
        eprintln!(
            "astra native-hosted-csv: {} access=literal-csv-cell",
            trace_target(target)
        );
    }
    io::stdout()
        .write_all(&output)
        .map_err(|_| "could not deliver hosted CSV output".into())
}

pub fn run_list(source: &Path, dir: &Path, wsl: bool, trace: bool) -> Result<()> {
    let target = select_target(wsl)?;
    let prepared = prepare(&read_source_text(source)?, Profile::List, target)?;
    let Query::List { entries } = prepared.query else {
        return Err(shape());
    };
    let listed = if let Some(logical) = prepared.logical.as_deref() {
        compat::grant(logical, dir)?;
        access::list_table(dir, entries)
    } else {
        access::list(dir, entries)
    };
    let packet = frame(listed);
    let output = execute(&prepared.image, packet, target, wsl)?;
    deliver("list", target, "single-list", trace, &output)
}

pub fn run_write(source: &Path, file: &Path, wsl: bool, trace: bool) -> Result<()> {
    let target = select_target(wsl)?;
    let prepared = prepare(&read_source_text(source)?, Profile::Write, target)?;
    let Query::Write { text } = prepared.query else {
        return Err(shape());
    };
    if let Some(logical) = prepared.logical.as_deref() {
        compat::grant(logical, file)?;
    }
    let bytes = text.into_bytes();
    let stage = if bytes.len() as i64 > MAX_BYTES {
        Err(ReadError::Limit as u8)
    } else {
        access::Stage::new(file, &bytes)
    };
    let run_error = |code| execute(&prepared.image, frame(Err(code)), target, wsl);
    let output = match stage {
        Ok(stage) => {
            // Buffer the tentative success output; publish only after a real
            // native success. If rename fails, discard it and run Err instead.
            let proposed = execute(&prepared.image, frame(Ok(bytes)), target, wsl)?;
            match stage.publish() {
                Ok(()) => proposed,
                Err(code) => run_error(code)?,
            }
        }
        Err(code) => run_error(code)?,
    };
    deliver("write", target, "single-atomic-write", trace, &output)
}

fn deliver(
    kind: &str,
    target: native::Target,
    access: &str,
    trace: bool,
    output: &[u8],
) -> Result<()> {
    if trace {
        let host = if cfg!(windows) { "windows" } else { "linux" };
        eprintln!(
            "astra native-hosted-{kind}: {} access={access} host-filesystem={host}",
            trace_target(target)
        );
    }
    io::stdout()
        .write_all(output)
        .map_err(|_| "could not deliver hosted-file output".into())
}
