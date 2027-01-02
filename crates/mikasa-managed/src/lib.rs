pub mod abi;
pub mod cc;
pub mod rt;

use std::{fs, path::Path};

/// What a managed command does with its source.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Run,
    Test,
    Build,
    BuildGui,
    BuildTests,
}

pub fn supported() -> bool {
    cfg!(all(windows, target_arch = "x86_64"))
}

/// Whether `build-llvm` can build for this system.
pub fn llvm_supported() -> bool {
    cfg!(any(
        all(any(windows, target_os = "linux"), target_arch = "x86_64"),
        all(
            target_os = "macos",
            any(target_arch = "x86_64", target_arch = "aarch64")
        )
    ))
}

/// Runs the program packed into `image`, when there is one.
pub fn run_packed(image: &[u8]) -> Option<i32> {
    if !supported() {
        return None;
    }
    abi::unpack(image).map(|(code, meta)| rt::run(code, meta))
}

/// Runs the program packed into this executable, or the command line of the compiler.
pub fn cli() -> Result<i32, Box<dyn std::error::Error>> {
    use std::env;
    if !llvm_supported() {
        return Err("the LLVM backend supports Windows x64, Linux x64 and macOS".into());
    }
    let exe = env::current_exe()?;
    if let Some(status) = run_packed(&fs::read(&exe)?) {
        return Ok(status);
    }
    let args: Vec<_> = env::args_os().skip(1).collect();
    let usage = "usage: mikasa-managed (test|run) SOURCE or (build|build-gui|build-tests) SOURCE OUTPUT.exe";
    let (cmd, source, rest) = match args.as_slice() {
        [cmd, source, rest @ ..] => (cmd.to_string_lossy().into_owned(), source, rest),
        _ => return Err(usage.into()),
    };
    if let ("build-llvm", [out]) = (cmd.as_str(), rest) {
        let runtime = env::var_os("MIKASA_RT_LIB")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                exe.with_file_name(if cfg!(windows) {
                    "mikasa_managed.lib"
                } else {
                    "libmikasa_managed.a"
                })
            });
        build_llvm(Path::new(source), Path::new(out), &runtime)?;
        return Ok(0);
    }
    let (mode, output, program) = match (cmd.as_str(), rest) {
        ("test", []) => (Mode::Test, None, Vec::new()),
        ("run", rest) => (Mode::Run, None, granted(rest)?),
        ("build", [out]) => (Mode::Build, Some(Path::new(out)), Vec::new()),
        ("build-gui", [out]) => (Mode::BuildGui, Some(Path::new(out)), Vec::new()),
        ("build-tests", [out]) => (Mode::BuildTests, Some(Path::new(out)), Vec::new()),
        _ => return Err(usage.into()),
    };
    Ok(drive(mode, Path::new(source), output, &exe, program)?)
}

/// Takes the leading `--allow-http-origin ORIGIN [--http-connect-ip IP]`, which grants
/// `@http_guarded` its one origin, and returns the program's own arguments.
fn granted(rest: &[std::ffi::OsString]) -> Result<Vec<String>, String> {
    let mut args: Vec<String> = rest
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let flag = |args: &mut Vec<String>, name: &str| {
        (args.first().map(String::as_str) == Some(name) && args.len() > 1)
            .then(|| args.drain(..2).nth(1))
            .flatten()
    };
    if let Some(origin) = flag(&mut args, "--allow-http-origin") {
        let ip = flag(&mut args, "--http-connect-ip")
            .map(|ip| ip.parse().map_err(|_| format!("not an IP address: {ip}")))
            .transpose()?;
        rt::guarded::grant(&origin, ip)?;
    }
    Ok(args)
}

/// Compiles `source` and runs it, or writes it to `output` on top of the `stub` executable.
pub fn drive(
    mode: Mode,
    source: &Path,
    output: Option<&Path>,
    stub: &Path,
    args: Vec<String>,
) -> Result<i32, String> {
    if !supported() {
        return Err("managed code currently requires Windows x64".into());
    }
    let tests = matches!(mode, Mode::Test | Mode::BuildTests);
    if mode == Mode::Run {
        rt::set_args(args);
    }
    let (code, meta) = cc::compile(source, tests).map_err(|e| e.to_string())?;
    let Some(out) = output else {
        return Ok(rt::run(&code, meta));
    };
    if out
        .extension()
        .is_none_or(|ext| !ext.eq_ignore_ascii_case("exe"))
    {
        return Err("expected an .exe output".into());
    }
    let image = fs::read(stub).map_err(|e| format!("{}: {e}", stub.display()))?;
    let mut packed = abi::pack(&image, &code, &meta);
    if mode == Mode::BuildGui {
        // PE optional header Subsystem: 2 is the Windows GUI subsystem.
        let pe = u32::from_le_bytes(packed[0x3c..0x40].try_into().unwrap()) as usize;
        let at = pe + 24 + 68;
        packed[at..at + 2].copy_from_slice(&2u16.to_le_bytes());
    }
    fs::write(out, packed).map_err(|e| format!("{}: {e}", out.display()))?;
    cc::ship_libraries(out)?;
    Ok(0)
}

/// Where the running program keeps the address of the runtime context.
pub(crate) static CONTEXT_SLOT: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// Entry of a program compiled through LLVM: the generated `main` calls it.
///
/// # Safety
/// Every pointer comes from the generated module that is linked with this runtime: `meta`
/// holds `len` bytes, `funcs` holds `count` addresses relative to `base`, and `context`
/// is the variable the generated code reads.
#[export_name = concat!("mikasa_linked_main_", env!("MIKASA_BUILD_ID"))]
pub unsafe extern "C" fn mikasa_linked_main(
    meta: *const u8,
    len: usize,
    funcs: *const *const u8,
    count: usize,
    base: *const u8,
    context: *mut usize,
    builtins: *const *const rt::Builtin,
) -> i32 {
    let bytes = std::slice::from_raw_parts(meta, len);
    let table = std::slice::from_raw_parts(funcs, count);
    let Ok(mut meta) = serde_json::from_slice::<abi::Meta>(bytes) else {
        eprintln!("this program carries damaged metadata");
        return 101;
    };
    let at = |i: u32| (table[i as usize] as usize - base as usize) as u32;
    meta.entry = at(meta.entry);
    for f in &mut meta.funcs {
        f.0 = at(f.0);
    }
    for c in &mut meta.classes {
        for m in &mut c.methods {
            m.1 = at(m.1);
        }
    }
    for k in &mut meta.consts {
        if let abi::Const::Func(o) = k {
            *o = at(*o);
        }
    }
    CONTEXT_SLOT.store(context as usize, std::sync::atomic::Ordering::SeqCst);
    rt::set_args(std::env::args().skip(1).collect());
    // Programs for the bare runtime name the builtins they call; others pass null.
    let linked = (!builtins.is_null()).then(|| {
        std::slice::from_raw_parts(builtins, meta.builtins.len())
            .iter()
            .map(|one| **one)
            .collect()
    });
    rt::run_linked(base as usize, meta, linked)
}

/// Libraries of Windows and of the C runtime that the runtime library calls.
const SYSTEM_LIBS: &[&str] = &[
    "kernel32",
    "ntdll",
    "userenv",
    "ws2_32",
    "dbghelp",
    "advapi32",
    "bcrypt",
    "crypt32",
    "ncrypt",
    "secur32",
    "user32",
    "gdi32",
    "ole32",
    "oleaut32",
    "shell32",
    "psapi",
    "iphlpapi",
    "netapi32",
    "powrprof",
    "pdh",
    "synchronization",
    "runtimeobject",
    "propsys",
    "msvcrt",
    "opengl32",
    "d3dcompiler",
];

/// Frameworks of macOS that the runtime library calls.
const MAC_FRAMEWORKS: &[&str] = &[
    "Foundation",
    "CoreFoundation",
    "CoreServices",
    "Security",
    "SystemConfiguration",
    "IOKit",
    "Metal",
    "QuartzCore",
    "CoreGraphics",
    "AppKit",
];

/// `MIKASA_CLANG`, the usual Windows installation, or `clang` on the path.
pub fn clang() -> std::path::PathBuf {
    std::env::var_os("MIKASA_CLANG")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            let installed = Path::new(r"C:\Program Files\LLVM\bin\clang.exe");
            if installed.is_file() {
                installed.to_owned()
            } else {
                "clang".into()
            }
        })
}

/// Compiles `source` to LLVM IR and links it with the runtime library into `out`.
pub fn build_llvm(source: &Path, out: &Path, runtime: &Path) -> Result<(), String> {
    use std::fmt::Write;
    let (mut ir, meta, lean) = cc::compile_llvm(source, false).map_err(|e| e.to_string())?;
    // A smaller library beside the runtime serves the programs that need no heavy service.
    let small = runtime.with_file_name(if cfg!(windows) {
        "mikasa_managed_lean.lib"
    } else {
        "libmikasa_managed_lean.a"
    });
    let runtime = if lean && small.is_file() {
        small.as_path()
    } else {
        runtime
    };
    let mut builtins = String::from("null");
    if runtime == small.as_path() {
        let mut refs = Vec::new();
        for name in &meta.builtins {
            let _ = writeln!(ir, "@\"mikasa_b_{name}\" = external constant ptr");
            refs.push(format!("ptr @\"mikasa_b_{name}\""));
        }
        if !refs.is_empty() {
            let _ = writeln!(
                ir,
                "@mikasa_builtins = constant [{} x ptr] [{}]",
                refs.len(),
                refs.join(", ")
            );
            builtins = "@mikasa_builtins".into();
        }
    }
    let meta = serde_json::to_vec(&meta).map_err(|e| e.to_string())?;
    let mut text = String::with_capacity(meta.len() * 3);
    for b in &meta {
        let _ = write!(text, "\\{b:02X}");
    }
    let count = ir
        .rsplit_once("@mikasa_funcs = constant [")
        .and_then(|(_, rest)| rest.split_once(' '))
        .map_or("0", |(n, _)| n)
        .to_owned();
    let _ = write!(
        ir,
        "@mikasa_meta = constant [{len} x i8] c\"{text}\"\n\
         declare i32 @{entry}(ptr, i64, ptr, i64, ptr, ptr, ptr)\n\
         define i32 @main() {{\n\
         \x20 %r = call i32 @{entry}(ptr @mikasa_meta, i64 {len}, ptr @mikasa_funcs, i64 {count}, ptr @{image}, ptr @mikasa_ctx, ptr {builtins})\n\
         \x20 ret i32 %r\n\
         }}\n",
        len = meta.len(),
        entry = concat!("mikasa_linked_main_", env!("MIKASA_BUILD_ID")),
        image = cc::llvm::image_symbol()
    );
    // A runtime with a host, such as MocidaUI, names the function that registers it.
    if let Ok(init) = std::env::var("MIKASA_RT_INIT") {
        let _ = writeln!(ir, "declare void @{init}()");
        ir = ir.replace(
            "define i32 @main() {\n",
            &format!("define i32 @main() {{\n  call void @{init}()\n"),
        );
    }
    let module = out.with_extension("ll");
    fs::write(&module, ir).map_err(|e| format!("{}: {e}", module.display()))?;
    let clang = clang();
    let mut command = std::process::Command::new(&clang);
    command
        .arg(&module)
        .arg(runtime)
        .arg("-o")
        .arg(out)
        .args(["-O2", "-Wno-override-module"]);
    if cfg!(windows) {
        command
            .args(["-fuse-ld=lld", "-Wl,/OPT:REF", "-Wl,/OPT:ICF"])
            .args(SYSTEM_LIBS.iter().map(|l| format!("-l{l}")));
    } else if cfg!(target_os = "macos") {
        command.args(["-Wl,-dead_strip", "-lc++", "-lobjc", "-liconv"]);
        for framework in MAC_FRAMEWORKS {
            command.args(["-framework", framework]);
        }
    } else {
        command.args(["-Wl,--gc-sections", "-Wl,-s", "-lpthread", "-ldl", "-lm"]);
    }
    // Further linker arguments of the runtime library, separated by `;`.
    if let Ok(more) = std::env::var("MIKASA_LINK_ARGS") {
        command.args(more.split(';').filter(|a| !a.is_empty()));
    }
    let status = command
        .status()
        .map_err(|e| format!("cannot run {}: {e}", clang.display()))?;
    if !status.success() {
        return Err(format!(
            "clang could not build the program. If `mikasa_linked_main_{}` is undefined, \
             {} was built from other sources: build it again",
            env!("MIKASA_BUILD_ID"),
            runtime.display()
        ));
    }
    cc::ship_libraries(out)?;
    if std::env::var_os("MIKASA_KEEP_IR").is_none() {
        let _ = fs::remove_file(module);
    }
    Ok(())
}
