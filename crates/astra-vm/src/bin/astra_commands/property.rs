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
    fs,
    io::{self, Write},
    path::PathBuf,
    process::{Command, ExitCode, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Args)]
pub(super) struct Property {
    /// Trusted standalone .mika file containing functions and no main.
    file: PathBuf,
    /// Predicate with signature: func bool NAME(x: int).
    #[arg(long, default_value = "property")]
    function: String,
    /// Check every integer from -N to N, starting with the smallest magnitude.
    #[arg(long, default_value_t = 128, value_parser = clap::value_parser!(u32).range(0..=65535))]
    radius: u32,
    /// Replay one input instead of enumerating the range.
    #[arg(long, allow_hyphen_values = true, conflicts_with = "radius", value_parser = clap::value_parser!(i64).range(-65535..=65535))]
    case: Option<i64>,
    /// Wall-clock limit for the complete native run, excluding compilation.
    #[arg(long, default_value_t = 5000, value_parser = clap::value_parser!(u64).range(1..=60000))]
    timeout_ms: u64,
}

impl Property {
    pub(super) fn run(&self) -> ExitCode {
        match self.check() {
            Ok(None) => {
                let total = if self.case.is_some() {
                    1
                } else {
                    self.radius * 2 + 1
                };
                println!("PASS {}: {total} native case(s)", self.function);
                ExitCode::SUCCESS
            }
            Ok(Some(input)) => {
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

    fn check(&self) -> Result<Option<i64>, String> {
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
        let range = match self.case {
            Some(n) => format!("if !__astra_property_case({n}) {{ println({n}); return }}"),
            None => format!(
                "if !__astra_property_case(0) {{ println(0); return }}
                mut i = 1
                while i <= {} {{
                    if !__astra_property_case(-i) {{ println(-i); return }}
                    if !__astra_property_case(i) {{ println(i); return }}
                    i += 1
                }}",
                self.radius
            ),
        };
        // Use source capability checking on the same call graph we compile.
        // User predicates cannot print a result, exit early, or call opaque
        // services through this generated pure wrapper. This is not a sandbox.
        let source = format!("{source}\n#[needs()]\nfunc bool __astra_property_case(x: int) {{ return {name}(x) }}\nfunc main() {{\n{range}\nprintln(\"PASS\")\n}}");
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
        if !program.items.iter().any(|item| {
            matches!(item, Item::Function { name: n, params, return_type: Some(Type::Bool), .. }
            if n == name && params.len() == 1 && params[0].ty == Some(Type::Int))
        }) {
            return Err(format!("expected func bool {name}(x: int)"));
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
            return Ok(None);
        }
        let n: i64 = text
            .parse()
            .map_err(|_| "invalid native property verdict")?;
        if self
            .case
            .map_or_else(|| n.unsigned_abs() > u64::from(self.radius), |v| n != v)
        {
            return Err("out-of-range native property verdict".into());
        }
        Ok(Some(n))
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> io::Result<Self> {
        let base = std::path::absolute(std::env::temp_dir())?;
        for index in 0..64 {
            let path = base.join(format!("astra-property-{}-{index}", std::process::id()));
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
