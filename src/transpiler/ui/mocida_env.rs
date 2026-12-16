//! Discover the SDK needed to build generated Mocida hosts.

use std::{fs, path, process::Command};

/// from that same source tree — otherwise bindgen binds a mismatched (e.g.
/// stale *installed*) copy and the wrapper fails with "cannot find function in
/// sys". So when the C source is found next to mocida-rs we **override**
/// `MOCIDA_INCLUDE_DIR` / `MOCIDA_LIB_DIR` (even if the user set them to an
/// install); only when the source isn't present do we leave the user's env.
///
/// Cross-platform: the lib dir is discovered by scanning `mocida/build/` for a
/// library file (`.dll`/`.lib`/`.so`/`.dylib`/`.a`), not a fixed `win32` path,
/// and libclang uses per-OS install dirs (or bindgen's own discovery on Linux).
pub(crate) fn apply_mocida_env(cmd: &mut Command, mocida_rs: &path::Path) {
    // mocida-rs and the C lib `mocida/` sit side by side under the repo root.
    if let Some(root) = mocida_rs.parent() {
        let mocida_c = root.join("mocida");
        // Prefer a staged SDK (`mocida/release/stage`): its `lib/` ships the
        // *dynamic* libmocida (+ SDL3) which self-resolves system frameworks,
        // so the final link is clean. The raw `build/` tree often holds only a
        // static `libmocida.a` that pulls in unresolved Cocoa/SDL symbols.
        let stage = mocida_c.join("release").join("stage");
        let staged_inc = stage.join("include");
        let staged_lib = stage.join("lib");
        let source_inc = mocida_c.join("src").join("headers");
        // Use the staged SDK ONLY when it's at least as fresh as the C source
        // headers. A stale staged SDK (older than the wrapper's source) is
        // missing functions the `mocida` wrapper references, so bindgen binds an
        // incomplete `sys` and the wrapper fails with "cannot find function in
        // sys". When the source headers are newer, bind against them + the
        // source `build/` lib instead.
        let staged_ok = staged_inc.join("uikit").is_dir()
            && dir_has_mocida_lib(&staged_lib)
            && !headers_newer(&source_inc, &staged_inc);
        let (inc, lib) = if staged_ok {
            (staged_inc, Some(staged_lib))
        } else {
            (source_inc, find_mocida_lib_dir(&mocida_c.join("build")))
        };
        if inc.is_dir() {
            cmd.env("MOCIDA_INCLUDE_DIR", inc);
        }
        if let Some(lib) = lib {
            // On macOS/Linux the dynamic libmocida is loaded via `@rpath`/soname
            // but cargo bakes no rpath into the binary, so it fails at startup
            // with "Library not loaded: @rpath/libmocida.dylib". Inject an rpath
            // pointing at the lib dir via RUSTFLAGS (applies to every crate in
            // the build, so mui-dev and the codegen binary both get it). Windows
            // stages the DLLs beside the exe instead, so it's not needed there.
            #[cfg(not(target_os = "windows"))]
            if let Some(lib_str) = lib.to_str() {
                let flag = format!("-C link-arg=-Wl,-rpath,{lib_str}");
                let combined = match std::env::var("RUSTFLAGS") {
                    Ok(existing) if !existing.is_empty() => format!("{existing} {flag}"),
                    _ => flag,
                };
                cmd.env("RUSTFLAGS", combined);
            }
            cmd.env("MOCIDA_LIB_DIR", lib);
        }
    }
    if std::env::var_os("LIBCLANG_PATH").is_none() {
        if let Some(p) = default_libclang_dir() {
            cmd.env("LIBCLANG_PATH", p);
        }
    }
}

/// True if the `uikit/` headers under `a` are newer than those under `b`,
/// compared via a stable representative header (`uikit/app.h`). Used to avoid
/// binding against a stale staged SDK when the C source headers have moved on.
fn headers_newer(a: &path::Path, b: &path::Path) -> bool {
    let mtime = |p: &path::Path| {
        fs::metadata(p.join("uikit").join("app.h"))
            .and_then(|m| m.modified())
            .ok()
    };
    match (mtime(a), mtime(b)) {
        (Some(ta), Some(tb)) => ta > tb,
        // Can't compare → don't override the staged choice.
        _ => false,
    }
}

/// True if `dir` holds a mocida library for any platform.
fn dir_has_mocida_lib(dir: &path::Path) -> bool {
    [
        "mocida.dll",
        "mocida.lib",
        "libmocida.so",
        "libmocida.dylib",
        "libmocida.a",
    ]
    .iter()
    .any(|f| dir.join(f).exists())
}

/// Find a built mocida lib dir under `build/` on any OS: checks `build/` itself,
/// then `build/<platform>/<profile>` (two levels), preferring the newest lib.
fn find_mocida_lib_dir(build_root: &path::Path) -> Option<path::PathBuf> {
    // Track (path, mtime, is_dylib) so we can prefer a .dylib build over a
    // .a (static) build, even if the .a is more recent. The static
    // `libmocida.a` pulls in unresolved SDL3 / AVFoundation / curl / WebKit /
    // mimalloc symbols at the host link step (those dylibs aren't
    // transitively linked when mocida is consumed as a `.a`); the
    // `libmocida.dylib` self-resolves system frameworks.
    //
    // Note: we ALWAYS descend into subdirs (no early-return on a root
    // .a). The mocida build drops a `libmocida.a` in the build root
    // (via the standalone `setup.py` / `c:static` target) and a
    // `libmocida.dylib` under `darwin/debug-shared/` (via
    // `cmake --build build`). If we returned early on the root .a, the
    // linker would consume the .a and the host would fail to link
    // SDL3 / AVFoundation / etc.
    let mut best: Option<(path::PathBuf, std::time::SystemTime, bool)> = None;
    let mut consider = |dir: path::PathBuf| {
        if dir_has_mocida_lib(&dir) {
            let mtime = fs::metadata(&dir)
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            let is_dylib = dir.join("libmocida.dylib").exists();
            let is_better = match best.as_ref() {
                Some((_, prev_t, prev_dylib)) => {
                    // Always prefer dylib over .a (even if older); within
                    // the same lib kind, the most recent build wins.
                    is_dylib && !*prev_dylib || (is_dylib == *prev_dylib && mtime > *prev_t)
                }
                None => true,
            };
            if is_better {
                best = Some((dir, mtime, is_dylib));
            }
        }
    };
    // Scan the root AND every subdir (1-2 levels deep, matching the
    // standard mocida build layout: <root>/libmocida.{a,dylib},
    // <root>/<plat>/<prof>/libmocida.{a,dylib}, etc.).
    if build_root.is_dir() {
        consider(build_root.to_path_buf());
    }
    if let Ok(plats) = fs::read_dir(build_root) {
        for plat in plats.flatten() {
            let pdir = plat.path();
            if !pdir.is_dir() {
                continue;
            }
            consider(pdir.clone());
            if let Ok(profs) = fs::read_dir(&pdir) {
                for prof in profs.flatten() {
                    let d = prof.path();
                    if d.is_dir() {
                        consider(d);
                    }
                }
            }
        }
    }
    best.map(|(p, _, _)| p)
}

/// A directory likely holding libclang, by OS. Windows/macOS use the well-known
/// LLVM install dirs; on Linux bindgen's own discovery is reliable, so we return
/// `None` and let it find libclang on the system.
fn default_libclang_dir() -> Option<path::PathBuf> {
    #[cfg(target_os = "windows")]
    let candidates: &[&str] = &[
        r"C:\Program Files\LLVM\bin",
        r"C:\Program Files (x86)\LLVM\bin",
    ];
    #[cfg(target_os = "macos")]
    let candidates: &[&str] = &["/opt/homebrew/opt/llvm/lib", "/usr/local/opt/llvm/lib"];
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let candidates: &[&str] = &[];

    candidates
        .iter()
        .map(path::PathBuf::from)
        .find(|p| p.is_dir())
}
