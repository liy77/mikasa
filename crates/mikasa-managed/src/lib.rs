pub mod abi;
pub mod cc;
pub mod rt;

use std::{fs, path::Path};

/// Whether `build_llvm` can build for this system.
pub fn llvm_supported() -> bool {
    cfg!(any(
        all(any(windows, target_os = "linux"), target_arch = "x86_64"),
        all(
            target_os = "macos",
            any(target_arch = "x86_64", target_arch = "aarch64")
        )
    ))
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
/// With `tests`, the program runs the source's `test` blocks instead of `main`.
pub fn build_llvm(source: &Path, out: &Path, runtime: &Path, tests: bool) -> Result<(), String> {
    use std::fmt::Write;
    let (mut ir, meta, lean) = cc::compile_llvm(source, tests).map_err(|e| e.to_string())?;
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
    cc::ship_libraries(out)?;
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
    if std::env::var_os("MIKASA_KEEP_IR").is_none() {
        let _ = fs::remove_file(module);
    }
    Ok(())
}
