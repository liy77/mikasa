//! Closed, AST-only Rust codegen for a single guarded HTTP call.
use astra_vm::guarded_http::{HttpGrant, PrintPart};
use mikasa_syntax::{
    expr::{Block, Expr, ExprKind, Literal, MatchArm, Pattern, Stmt, StrPart, Type},
    program::{self, ImportKind, Item},
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};
use std::{
    fmt::Write as _,
    fs::{self, File},
    io::{Read, Write},
    net::IpAddr,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_SOURCE: u64 = 16 * 1024;
const MAX_WIRE: usize = 1_048_576;
const READY: &[u8; 8] = b"MIKAHTTP";
#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
#[path = "mikasa_guarded_aot.rs"]
mod aot;
#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
pub(crate) use aot::run as run_aot;

const SHAPE: &str = "expected one main matching get_text(literal_url, literal_timeout, literal_bytes) with one println in each Ok/Err arm";
type Error = &'static str;
type Result<T> = std::result::Result<T, Error>;

struct Plan {
    url: String,
    timeout_ms: i64,
    max_bytes: i64,
    success: Vec<PrintPart>,
    failure: Vec<PrintPart>,
}

/// The closed worker image. It holds neither the request nor a grant.
pub(crate) fn build_aot(file: &Path, target: astra_vm::native::Target) -> Result<Vec<u8>> {
    let plan = plan(&read_source(file)?)?;
    astra_vm::guarded_http::aot::compile_guest(&plan.success, &plan.failure, target)
        .map_err(|_| "could not compile the bounded native worker")
}

pub fn run(file: PathBuf, origin: Option<String>, ip: Option<IpAddr>) -> i32 {
    // Main is Tokio-driven. The shared grant owns a synchronous request runtime.
    let result = std::thread::spawn(move || execute(&file, origin.as_deref(), ip))
        .join()
        .unwrap_or(Err("guarded Rust worker failed"));
    match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("mikasa run-guarded-rust: {error}");
            1
        }
    }
}

fn read_source(file: &Path) -> Result<String> {
    if file.extension().and_then(|ext| ext.to_str()) != Some("mika") {
        return Err("an explicit .mika source is required");
    }
    if !fs::symlink_metadata(file).is_ok_and(|metadata| metadata.is_file()) {
        return Err("expected a regular .mika source");
    }
    let mut text = String::new();
    File::open(file)
        .map_err(|_| "could not open the .mika source")?
        .take(MAX_SOURCE + 1)
        .read_to_string(&mut text)
        .map_err(|_| "could not read the .mika source as UTF-8")?;
    if text.len() as u64 > MAX_SOURCE {
        return Err("guarded Rust source exceeds 16 KiB");
    }
    Ok(text)
}

fn plan(source: &str) -> Result<Plan> {
    let (input, lexer_error) = Tokenizer::source_tokens_with_error(source);
    if lexer_error.is_some() || mikasa_syntax::ext::source_is_mui(source) {
        return Err("guarded Rust requires valid plain Mikasa source");
    }
    let mut visible = 0;
    let mut braces = 0_usize;
    let mut ended = false;
    let mut tokens = Vec::new();
    for (mut token, range) in input {
        let trivia = matches!(
            token.kind,
            TokenKind::Whitespace
                | TokenKind::Comment
                | TokenKind::DocComment
                | TokenKind::Newline
                | TokenKind::Eof
        );
        if !trivia && !token.value.trim().is_empty() {
            visible += 1;
            if ended
                || visible > 128
                || matches!(token.kind, TokenKind::Unknown | TokenKind::Attribute)
            {
                return Err(SHAPE);
            }
            match token.kind {
                TokenKind::BraceStart => braces += 1,
                TokenKind::BraceEnd => {
                    braces = braces.checked_sub(1).ok_or(SHAPE)?;
                    // The import braces close first; only the final main
                    // close may terminate the accepted program.
                    ended = braces == 0 && visible > 12;
                }
                _ => {}
            }
        }
        if token.kind != TokenKind::DocComment {
            if let Some(loc) = &mut token.location_data {
                loc.range = (range.start, range.end);
            }
            tokens.push(token);
        }
    }
    if braces != 0 || !ended {
        return Err(SHAPE);
    }
    let prog = program::parse_tokenized(source, tokens);
    if !prog.errors.is_empty() {
        return Err("guarded Rust source has parser errors");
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
    }] = prog.items.as_slice()
    else {
        return Err(SHAPE);
    };
    if path != "http_guarded"
        || names != &["get_text"]
        || name != "main"
        || !params.is_empty()
        || !matches!(return_type, None | Some(Type::Unit))
    {
        return Err(SHAPE);
    }
    let ExprKind::Match { scrutinee, arms } = &single_expr(body)?.kind else {
        return Err(SHAPE);
    };
    let [url, timeout, bytes] = call(scrutinee, "get_text")? else {
        return Err(SHAPE);
    };
    let (url, timeout_ms, max_bytes) = (plain_string(url)?, integer(timeout)?, integer(bytes)?);
    let [first, second] = arms.as_slice() else {
        return Err(SHAPE);
    };
    let (ok, err) = match (variant(first)?, variant(second)?) {
        ("Ok", "Err") => (first, second),
        ("Err", "Ok") => (second, first),
        _ => return Err(SHAPE),
    };
    Ok(Plan {
        url: url.to_owned(),
        timeout_ms,
        max_bytes,
        success: print_plan(ok, true)?,
        failure: print_plan(err, false)?,
    })
}

fn single_expr(block: &Block) -> Result<&Expr> {
    match (block.stmts.as_slice(), block.tail.as_deref()) {
        ([], Some(tail)) => Ok(tail),
        ([Stmt::Expr(expr)], None) => Ok(expr),
        _ => Err(SHAPE),
    }
}

fn call<'a>(expr: &'a Expr, name: &str) -> Result<&'a [Expr]> {
    if let ExprKind::Call {
        callee,
        args,
        turbofish: None,
    } = &expr.kind
    {
        if matches!(&callee.kind, ExprKind::Ident(id) if id == name) {
            return Ok(args);
        }
    }
    Err(SHAPE)
}

fn plain_string(expr: &Expr) -> Result<&str> {
    if let ExprKind::Literal(Literal::Str(template)) = &expr.kind {
        return match template.parts.as_slice() {
            [] => Ok(""),
            [StrPart::Lit(text)] => Ok(text),
            _ => Err(SHAPE),
        };
    }
    Err(SHAPE)
}

fn integer(expr: &Expr) -> Result<i64> {
    match expr.kind {
        ExprKind::Literal(Literal::Int(value)) => Ok(value),
        _ => Err(SHAPE),
    }
}

fn variant(arm: &MatchArm) -> Result<&str> {
    match (&arm.pattern, &arm.guard) {
        (Pattern::TupleStruct { name, elems }, None)
            if matches!(elems.as_slice(), [Pattern::Ident(_) | Pattern::Wildcard]) =>
        {
            Ok(name)
        }
        _ => Err(SHAPE),
    }
}

fn print_plan(arm: &MatchArm, ok: bool) -> Result<Vec<PrintPart>> {
    let Pattern::TupleStruct { elems, .. } = &arm.pattern else {
        return Err(SHAPE);
    };
    let binding = match &elems[0] {
        Pattern::Ident(name) => Some(name.as_str()),
        Pattern::Wildcard => None,
        _ => return Err(SHAPE),
    };
    let body = match &arm.body.kind {
        ExprKind::Block(block) => single_expr(block)?,
        _ => &arm.body,
    };
    let args = call(body, "println")?;
    if args.len() > 4 {
        return Err(SHAPE);
    }
    let mut values = Vec::new();
    let mut format_template = None;
    let mut body_seen = false;
    for (i, arg) in args.iter().enumerate() {
        let code = match &arg.kind {
            ExprKind::Ident(id) if !ok && binding == Some(id) => PrintPart::Error,
            ExprKind::Member {
                base,
                field,
                optional: false,
            } if ok && matches!(&base.kind, ExprKind::Ident(id) if binding == Some(id)) => {
                match field.as_str() {
                    "status" => PrintPart::Status,
                    "ok" => PrintPart::Success,
                    "body" if !body_seen => {
                        body_seen = true;
                        PrintPart::Body
                    }
                    _ => return Err(SHAPE),
                }
            }
            ExprKind::Literal(Literal::Str(_)) => {
                let text = plain_string(arg)?;
                if text.len() > 256 {
                    return Err(SHAPE);
                }
                if i == 0 && args.len() > 1 && text.contains('{') {
                    format_template = Some(text);
                    continue;
                }
                PrintPart::Literal(text.into())
            }
            ExprKind::Literal(Literal::Int(n)) => PrintPart::Literal(n.to_string()),
            _ => return Err(SHAPE),
        };
        values.push(code);
    }
    let mut parts = Vec::new();
    if let Some(template) = format_template {
        let mut chars = template.chars().peekable();
        let mut remaining = values.into_iter();
        let mut literal = String::new();
        while let Some(ch) = chars.next() {
            match (ch, chars.peek()) {
                ('{', Some('}')) => {
                    chars.next();
                    if !literal.is_empty() {
                        parts.push(PrintPart::Literal(std::mem::take(&mut literal)));
                    }
                    parts.push(remaining.next().ok_or(SHAPE)?);
                }
                ('{', Some('{')) | ('}', Some('}')) => {
                    chars.next();
                    literal.push(ch);
                }
                ('{' | '}', _) => return Err(SHAPE),
                _ => literal.push(ch),
            }
        }
        if remaining.next().is_some() {
            return Err(SHAPE);
        }
        if !literal.is_empty() {
            parts.push(PrintPart::Literal(literal));
        }
    } else {
        for (i, part) in values.into_iter().enumerate() {
            if i > 0 {
                parts.push(PrintPart::Literal(" ".into()));
            }
            parts.push(part);
        }
    }
    Ok(parts)
}

fn rust_display(parts: &[PrintPart]) -> String {
    let mut generated = String::new();
    for part in parts {
        match part {
            PrintPart::Literal(value) => {
                // Debug-quoted string literals are data, never Rust syntax from Mikasa.
                let _ = write!(generated, "print!(\"{{}}\", {value:?}); ");
            }
            PrintPart::Status => generated.push_str("print!(\"{}\", status); "),
            PrintPart::Success => {
                generated.push_str("print!(\"{}\", (200..300).contains(&status)); ")
            }
            PrintPart::Body => generated.push_str("print!(\"{}\", body); "),
            PrintPart::Error => generated.push_str("print!(\"{}\", reason); "),
        }
    }
    generated.push_str("println!();");
    generated
}

fn rust_code(plan: &Plan) -> String {
    let success = rust_display(&plan.success);
    let failure = rust_display(&plan.failure);
    format!("{CHILD_PRELUDE}\nfn main() -> std::io::Result<()> {{\n    match broker()? {{\n        Ok((status, body)) => {{ {success} }},\n        Err(reason) => {{ {failure} }},\n    }}\n    Ok(())\n}}\n")
}

#[cfg(feature = "jit")]
pub fn run_jit(file: PathBuf, origin: Option<String>, ip: Option<IpAddr>) -> i32 {
    let result = std::thread::spawn(move || -> Result<()> {
        let plan = plan(&read_source(&file)?)?;
        let grant = origin
            .as_deref()
            .map(|value| HttpGrant::new(value, ip))
            .transpose()?;
        let request = astra_vm::guarded_http::jit::Request {
            url: plan.url,
            timeout_ms: plan.timeout_ms,
            max_bytes: plan.max_bytes,
        };
        let output = astra_vm::guarded_http::jit::run(grant, request, plan.success, plan.failure)?;
        std::io::stdout()
            .write_all(output.as_bytes())
            .map_err(|_| "guarded JIT output could not be written")
    })
    .join()
    .unwrap_or(Err("guarded JIT worker failed"));
    match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("mikasa jit-guarded: {error}");
            1
        }
    }
}

const CHILD_PRELUDE: &str = r#"use std::io::{self, Read, Write};

fn broker() -> io::Result<Result<(u16, String), String>> {
    // Parent already validated the exact single call, including literals.
    // No URL, origin, credentials or program-controlled command crosses here.
    let mut stdout = io::stdout().lock();
    stdout.write_all(b"MIKAHTTP")?;
    stdout.flush()?;
    drop(stdout);
    let mut stdin = io::stdin().lock();
    let mut header = [0; 3];
    stdin.read_exact(&mut header)?;
    let mut text = String::new();
    stdin.take(1_048_577).read_to_string(&mut text)?;
    if text.len() > 1_048_576 {
        return Err(io::Error::other("guarded response exceeded wire limit"));
    }
    if header[0] == 0 {
        Ok(Ok((u16::from_le_bytes([header[1], header[2]]), text)))
    } else {
        Ok(Err(text))
    }
}
"#;

fn execute(file: &Path, origin: Option<&str>, ip: Option<IpAddr>) -> Result<()> {
    let plan = plan(&read_source(file)?)?;
    let grant = origin.map(|value| HttpGrant::new(value, ip)).transpose()?;
    let temp = Scratch::new()?;
    let source = temp.0.join("guarded.rs");
    let binary = temp
        .0
        .join(format!("guarded{}", std::env::consts::EXE_SUFFIX));
    fs::write(&source, rust_code(&plan)).map_err(|_| "could not write generated Rust source")?;
    // Fixed rustc inputs: no Cargo manifests, build scripts, user flags, or
    // project-driven executable paths. The launching host's Rust toolchain
    // and linker (PATH/MSVC setup) must be trusted.
    let compile = Command::new("rustc")
        .args([
            "--edition=2021",
            "--crate-type=bin",
            "--crate-name=mikasa_guarded",
        ])
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .current_dir(&temp.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()
        .map_err(|_| "could not start rustc; install the trusted Rust toolchain")?;
    if !compile.success() {
        return Err("rustc could not compile the guarded Rust program");
    }
    let mut child = Command::new(&binary);
    child.current_dir(&temp.0).env_clear();
    run_broker(&mut child, &plan, grant.as_ref())
}

fn run_broker(command: &mut Command, plan: &Plan, grant: Option<&HttpGrant>) -> Result<()> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| "could not start the generated guarded program")?;
    let protocol = (|| -> Result<Vec<u8>> {
        let mut ready = [0; 8];
        let stdout = child.stdout.as_mut().ok_or("missing guarded output pipe")?;
        stdout
            .read_exact(&mut ready)
            .map_err(|_| "missing guarded request marker")?;
        if &ready != READY {
            return Err("unexpected guarded request marker");
        }
        let output = match grant {
            Some(grant) => grant.get_text(&plan.url, plan.timeout_ms, plan.max_bytes),
            None => Err("http_denied"),
        };
        let mut sink = child.stdin.take().ok_or("missing guarded response pipe")?;
        match output {
            Ok(response) => {
                let status = response.status.to_le_bytes();
                write_wire(&mut sink, [0, status[0], status[1]], &response.body)?;
            }
            Err(code) => write_wire(&mut sink, [1, 0, 0], code)?,
        }
        drop(sink);
        let mut text = Vec::new();
        stdout
            .take((MAX_WIRE + 2048) as u64)
            .read_to_end(&mut text)
            .map_err(|_| "guarded program output could not be read")?;
        if text.len() >= MAX_WIRE + 2048 {
            return Err("generated output exceeded guarded limit");
        }
        Ok(text)
    })();
    if protocol.is_err() {
        let _ = child.kill();
    }
    let status = child
        .wait()
        .map_err(|_| "could not wait for the generated guarded program")?;
    let output = protocol?;
    if !status.success() {
        return Err("generated guarded program failed");
    }
    std::io::stdout()
        .write_all(&output)
        .map_err(|_| "guarded program output could not be written")
}

fn write_wire(sink: &mut impl Write, header: [u8; 3], text: &str) -> Result<()> {
    sink.write_all(&header)
        .and_then(|_| sink.write_all(text.as_bytes()))
        .map_err(|_| "guarded response pipe failed")
}

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Result<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "host clock unavailable")?
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "mikasa-rust-guarded-{}-{now}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).map_err(|_| "could not create a guarded build directory")?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // Delete only the two known owned outputs; don't recursively clean.
        let _ = fs::remove_file(self.0.join("guarded.rs"));
        let _ = fs::remove_file(
            self.0
                .join(format!("guarded{}", std::env::consts::EXE_SUFFIX)),
        );
        let _ = fs::remove_file(self.0.join("guarded.pdb"));
        let _ = fs::remove_file(self.0.join("guarded-guest.elf"));
        let _ = fs::remove_file(self.0.join("guarded-guest.exe"));
        let _ = fs::remove_dir(&self.0);
    }
}
