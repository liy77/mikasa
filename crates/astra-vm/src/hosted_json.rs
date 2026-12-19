//! Explicit hosted native compile-and-run for a closed JSON source profile.
//! Compiles a real ELF; no VM, JIT, or Rust source generation for the program.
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
const POINTER_LIMIT: usize = 4096;
const TIME_LIMIT: Duration = Duration::from_secs(15);
const ADAPTER: &str = include_str!("hosted_json_adapter.mika");
const PROFILE: &str = "hosted JSON expects one non-generic main, a hosted_json named import and straight-line scalar operations";
const PROTOCOL: &str = "hosted JSON child violated the broker protocol";

type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Op {
    Int,
    Bool,
    Kind,
}

impl Op {
    fn named(name: &str) -> Option<Self> {
        match name {
            "int_at" => Some(Self::Int),
            "bool_at" => Some(Self::Bool),
            "kind_at" => Some(Self::Kind),
            _ => None,
        }
    }
}

struct Request {
    op: Op,
    text: String,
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
        && Op::named(name).is_none()
}

fn literal(expr: &Expr) -> Result<String> {
    let ExprKind::Literal(Literal::Str(value)) = &expr.kind else {
        return Err("hosted JSON arguments must be string literals".into());
    };
    let mut text = String::new();
    for part in &value.parts {
        match part {
            StrPart::Lit(fragment) => text.push_str(fragment),
            StrPart::Expr(_) => return Err("hosted JSON literals must not interpolate".into()),
        }
    }
    Ok(text)
}

struct Lower {
    allow: Vec<Op>,
    slots: Vec<Request>,
}

impl Lower {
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
            Stmt::Let { name, value, .. } if name_ok(name) => {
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
            return Err("hosted JSON match must directly call a named operation".into());
        };
        let ExprKind::Ident(name) = callee.kind else {
            return Err(shape());
        };
        let op = Op::named(&name).ok_or_else(shape)?;
        if !self.allow.contains(&op) {
            return Err("hosted JSON operation has no named import".into());
        }
        if args.len() != 2 || arms.len() != 2 || self.slots.len() == MAX_SLOTS {
            return Err(
                "hosted JSON needs two literal arguments, exhaustive Ok/Err, and at most 16 calls"
                    .into(),
            );
        }
        let text = literal(&args[0])?;
        let pointer = literal(&args[1])?;
        if pointer.len() > POINTER_LIMIT {
            return Err("hosted JSON pointer exceeds 4096 UTF-8 bytes".into());
        }
        let slot = self.slots.len();
        self.slots.push(Request { op, text, pointer });

        let status = format!("__astra_hosted_status_{slot}");
        let value = format!("__astra_hosted_value_{slot}");
        let mut branches = [None, None];
        for mut arm in arms {
            if arm.guard.is_some() {
                return Err(shape());
            }
            let Pattern::TupleStruct { name, elems } = arm.pattern else {
                return Err(shape());
            };
            let index = match name.as_str() {
                "Ok" => 0,
                "Err" => 1,
                _ => return Err(shape()),
            };
            if branches[index].is_some() {
                return Err(shape());
            }
            let mut stmts = Vec::new();
            match elems.as_slice() {
                [Pattern::Wildcard] => {}
                [Pattern::Ident(binding)] if name_ok(binding) => {
                    let mut payload = identifier(&value, span);
                    let ty = if index == 0 && op == Op::Bool {
                        payload = comparison(BinOp::Ne, payload, integer(0, span), span);
                        Type::Bool
                    } else {
                        Type::Int
                    };
                    stmts.push(binding_stmt(binding.clone(), ty, payload, span));
                }
                _ => return Err(shape()),
            }
            self.expr(&mut arm.body)?;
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
        let [Some(ok), Some(error)] = branches else {
            return Err(shape());
        };
        let request = helper(
            "__astra_hosted_request",
            vec![integer(slot as i64, span)],
            span,
        );
        let payload = helper("__astra_hosted_payload", Vec::new(), span);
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
            ExprKind::Ident(name) if name_ok(name) => Ok(()),
            ExprKind::Unary {
                op: UnOp::Neg | UnOp::Not,
                expr,
            } => self.expr(expr),
            ExprKind::Binary { lhs, rhs, .. } => {
                self.expr(lhs)?;
                self.expr(rhs)
            }
            ExprKind::Assign { target, value, .. } => {
                if !matches!(&target.kind, ExprKind::Ident(name) if name_ok(name)) {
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
                        "hosted JSON operations must be consumed by an exhaustive Ok/Err match"
                            .into(),
                    );
                }
                // In the generated ELF stdout belongs only to the broker.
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

fn prepare_for(text: &str, target: native::Target) -> Result<Prepared> {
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
    if path.trim_matches(['\'', '"']) != "hosted_json"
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
    };
    for name in names {
        let op = Op::named(name).ok_or_else(shape)?;
        if lower.allow.contains(&op) {
            return Err(shape());
        }
        lower.allow.push(op);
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

fn read_json(request: &Request) -> std::result::Result<i64, i64> {
    let doc = json::decode(&request.text).map_err(|error| error_code(&error))?;
    let value = json::lookup(&doc, &request.pointer)
        .map_err(|error| error_code(&error))?
        .ok_or(-2)?;
    match request.op {
        Op::Int => json::as_int(&value).map_err(|error| error_code(&error)),
        Op::Bool => json::as_bool(&value)
            .map(i64::from)
            .map_err(|error| error_code(&error)),
        Op::Kind => match json::kind(&value).as_str() {
            "null" => Ok(0),
            "bool" => Ok(1),
            "integer" => Ok(2),
            "float" => Ok(3),
            "string" => Ok(4),
            "array" => Ok(5),
            "object" => Ok(6),
            _ => Err(-8),
        },
    }
}

fn broker(slots: Vec<Request>, mut incoming: impl Read, mut outgoing: impl Write) -> Result<usize> {
    let mut used = [false; MAX_SLOTS];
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
        let (status, value) = match read_json(request) {
            Ok(value) => (0, value),
            Err(code) => (1, code),
        };
        let mut reply = [0; 9];
        reply[0] = status;
        reply[1..].copy_from_slice(&value.to_le_bytes());
        outgoing.write_all(&reply).map_err(|_| PROTOCOL)?;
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
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < TIME_LIMIT => thread::sleep(Duration::from_millis(5)),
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
        eprintln!("astra native-hosted-json: {route} broker=json-scalar requests={requests}");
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
    execute(prepare_for(&source, target)?, target, wsl, trace)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prepare(text: &str) -> Result<Prepared> {
        prepare_for(text, native::Target::LinuxX64)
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
            text: text.into(),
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
}
