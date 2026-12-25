//! Bounded, deterministic native property checks for trusted scalar Mikasa.
#![forbid(unsafe_code)]

use astra_vm::{native, terminal};
use clap::Args;
use mikasa_syntax::{
    capabilities,
    expr::Type,
    program::{parse_program, Item},
};
use std::{
    fmt, fs,
    io::{self, Write},
    path::PathBuf,
    process::{Command, ExitCode, Stdio},
    str::FromStr,
    thread,
    time::{Duration, Instant},
};

#[derive(Args)]
pub(super) struct Property {
    /// Trusted standalone .mika file containing functions and no main.
    file: PathBuf,
    /// Predicate taking one or two int parameters and returning bool.
    #[arg(long, default_value = "property")]
    function: String,
    /// Check every integer from -N to N, starting with the smallest magnitude.
    #[arg(long, default_value_t = 128, value_parser = clap::value_parser!(u32).range(0..=65535))]
    radius: u32,
    /// Replay a single input (e.g. --case -3 or --case=-3,2).
    #[arg(long, allow_hyphen_values = true, conflicts_with = "radius")]
    case: Option<Case>,
    /// Wall-clock limit for the complete native run, excluding compilation.
    #[arg(long, default_value_t = 5000, value_parser = clap::value_parser!(u64).range(1..=60000))]
    timeout_ms: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Case {
    One(i64),
    Two(i64, i64),
}
impl Case {
    fn size(self) -> u64 {
        match self {
            Self::One(x) => x.unsigned_abs(),
            Self::Two(x, y) => x.unsigned_abs().max(y.unsigned_abs()),
        }
    }
    fn arity(self) -> usize {
        if matches!(self, Self::One(_)) {
            1
        } else {
            2
        }
    }
}
impl FromStr for Case {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let integer = |s: &str| {
            s.parse::<i64>()
                .map_err(|_| "expected X or X,Y with integer coordinates".to_string())
        };
        let input = match s.split_once(',') {
            Some((x, y)) => Self::Two(integer(x)?, integer(y)?),
            None => Self::One(integer(s)?),
        };
        if input.size() > 65535 {
            return Err("coordinate exceeds 65535 in magnitude".into());
        }
        Ok(input)
    }
}
impl fmt::Display for Case {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::One(x) => write!(f, "{x}"),
            Self::Two(x, y) => write!(f, "{x},{y}"),
        }
    }
}

enum Verdict {
    Pass(u32),
    Fail(Case),
}

impl Property {
    pub(super) fn run(&self) -> ExitCode {
        match self.check() {
            Ok(Verdict::Pass(total)) => {
                println!("PASS {}: {total} native case(s)", self.function);
                ExitCode::SUCCESS
            }
            Ok(Verdict::Fail(input)) => {
                eprintln!(
                    "FAIL {}: counterexample {input}; replay with --case {input}",
                    self.function
                );
                ExitCode::from(1)
            }
            Err(e) => {
                terminal::error("astra property", e);
                ExitCode::from(2)
            }
        }
    }

    fn check(&self) -> Result<Verdict, String> {
        let target = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            native::Target::LinuxX64
        } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            native::Target::WindowsX64
        } else {
            return Err("property execution requires native Linux or Windows x86-64".into());
        };
        let name = &self.function;
        let mut chars = name.bytes();
        if !chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == b'_')
            || !chars.all(|c| c.is_ascii_alphanumeric() || c == b'_')
            || matches!(name.as_str(), "main" | "__astra_property_case")
        {
            return Err("expected a non-reserved ASCII function name".into());
        }
        if self.file.extension().and_then(|s| s.to_str()) != Some("mika") {
            return Err("expected a standalone .mika source file".into());
        }
        let source = fs::read_to_string(&self.file).map_err(|e| e.to_string())?;
        let original = parse_program(&source);
        if let Some(e) = original.errors.first() {
            return Err(format!("syntax error at {}: {}", e.span.start, e.message));
        }
        let arity = original
            .items
            .iter()
            .find_map(|item| match item {
                Item::Function {
                    name: n,
                    params,
                    return_type: Some(Type::Bool),
                    ..
                } if n == name
                    && matches!(params.len(), 1 | 2)
                    && params.iter().all(|p| p.ty == Some(Type::Int)) =>
                {
                    Some(params.len())
                }
                _ => None,
            })
            .ok_or_else(|| {
                format!("expected bool predicate `{name}` taking one or two int parameters")
            })?;
        if self.case.is_some_and(|c| c.arity() != arity) {
            return Err(format!("--case needs {arity} integer coordinate(s)"));
        }
        if arity == 2 && self.case.is_none() && self.radius > 180 {
            return Err(
                "two-parameter enumeration supports --radius 0..=180 (130321 cases maximum)".into(),
            );
        }
        let one = |x: &str| format!("if !__astra_property_case({x}) {{ println({x}); return }}");
        let two = |x: &str, y: &str| {
            format!("if !__astra_property_case({x},{y}) {{ println({x}); println({y}); return }}")
        };
        let range = match self.case {
            Some(Case::One(x)) => one(&x.to_string()),
            Some(Case::Two(x,y)) => two(&x.to_string(), &y.to_string()),
            None if arity == 1 => format!(
                "{}\nmut i = 1\nwhile i <= {} {{ {}\n{}\ni += 1 }}",
                one("0"), self.radius, one("-i"), one("i")
            ),
            // Shell r is the perimeter of [-r,r]^2: 8*r distinct points.
            // Enumerating shells once gives the minimum max(abs(x),abs(y)).
            None => format!(
                "{}\nmut r = 1\nwhile r <= {} {{\nmut y = -r\nwhile y <= r {{\n{}\n{}\ny += 1\n}}\nmut x = 1-r\nwhile x < r {{\n{}\n{}\nx += 1\n}}\nr += 1\n}}",
                two("0","0"), self.radius, two("-r","y"), two("r","y"), two("x","-r"), two("x","r")
            ),
        };
        let (args, params) = if arity == 1 {
            ("x", "x: int")
        } else {
            ("x,y", "x: int,y: int")
        };
        // Use source capability checking on the same call graph we compile.
        // User predicates cannot print a result, exit early, or call opaque
        // services through this generated pure wrapper. This is not a sandbox.
        let source = format!("{source}\n#[needs()]\nfunc bool __astra_property_case({params}) {{ return {name}({args}) }}\nfunc main() {{\n{range}\nprintln(\"PASS\")\n}}");
        let checked = capabilities::prepare_source(&source).map_err(|e| e.to_string())?;
        let program = parse_program(&checked);
        if let Some(e) = program.errors.first() {
            return Err(format!("syntax error at {}: {}", e.span.start, e.message));
        }
        if !program
            .items
            .iter()
            .all(|item| matches!(item, Item::Function { .. }))
        {
            return Err("expected only standalone functions; imports and top-level statements are unsupported".into());
        }
        for reserved in ["main", "__astra_property_case"] {
            if program
                .items
                .iter()
                .filter(|item| matches!(item, Item::Function { name, .. } if name == reserved))
                .count()
                != 1
            {
                return Err(format!(
                    "source must not define reserved function `{reserved}`"
                ));
            }
        }
        let image = native::compile_owned(program, target)?;
        let scratch =
            Scratch::new().map_err(|e| format!("cannot create property scratch directory: {e}"))?;
        let path = scratch.0.join("property.exe");
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o700);
        }
        opts.open(&path)
            .and_then(|mut f| f.write_all(&image))
            .map_err(|e| e.to_string())?;
        let mut child = Command::new(path)
            .current_dir(&scratch.0)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot execute native property image: {e}"))?;
        let started = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if started.elapsed() < Duration::from_millis(self.timeout_ms) => {
                    thread::sleep(Duration::from_millis(2));
                }
                result => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(match result {
                        Err(e) => format!("could not observe native execution: {e}"),
                        _ => format!(
                            "native property exceeded {} ms; no verdict",
                            self.timeout_ms
                        ),
                    });
                }
            }
        }
        let output = child.wait_with_output().map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(format!(
                "native property stopped with {}; no verdict",
                output.status
            ));
        }
        let text =
            std::str::from_utf8(&output.stdout).map_err(|_| "invalid native property output")?;
        let text = text
            .strip_suffix("\n")
            .ok_or("missing native property verdict")?;
        if text == "PASS" {
            let side = self.radius * 2 + 1;
            return Ok(Verdict::Pass(if self.case.is_some() {
                1
            } else if arity == 1 {
                side
            } else {
                side * side
            }));
        }
        let output_coordinate = |s: &str| {
            s.parse::<i64>()
                .map_err(|_| "invalid native property verdict")
        };
        let input = if arity == 1 {
            Case::One(output_coordinate(text)?)
        } else {
            let (x, y) = text
                .split_once('\n')
                .ok_or("missing native property coordinate")?;
            Case::Two(output_coordinate(x)?, output_coordinate(y)?)
        };
        if self.case.map_or_else(
            || input.size() > u64::from(self.radius),
            |expected| expected != input,
        ) {
            return Err("out-of-range native property verdict".into());
        }
        Ok(Verdict::Fail(input))
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> io::Result<Self> {
        let base = std::path::absolute(std::env::temp_dir())?;
        for index in 0..64 {
            let path = base.join(format!("astra-property-{}-{index}", std::process::id()));
            #[allow(unused_mut)]
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            match builder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "property scratch names exhausted",
        ))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("property.exe"));
        let _ = fs::remove_dir(&self.0);
    }
}
