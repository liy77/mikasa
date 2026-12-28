//! `mikasa build --backend native APP.mika`: a MocidaUI app as a native Windows program.
//!
//! The program is the `mui-native` host carrying the interface, its icon and its version. The
//! background programs named in `<app>.sidecar` are compiled ahead of time into `runtime/`, next
//! to `mikasa-rt`, which runs them. Neither the compiler nor the sources are needed afterwards.
#[cfg(all(windows, target_arch = "x86_64"))]
use super::resources::{self, Entry};
#[cfg(all(windows, target_arch = "x86_64"))]
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
/// Where the runtime and the compiled programs go, beside the app.
const RUNTIME: &str = "runtime";

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
struct Command {
    services: bool,
    timeout: u64,
    source: String,
}

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
/// Reads `mikasa run [--services] [--timeout-seconds N] FILE.mika`; None for any other command.
fn mikasa_run(command: &str) -> Option<Command> {
    let mut words = command.split_whitespace();
    if !matches!(words.next()?, "mikasa" | "astra") || words.next()? != "run" {
        return None;
    }
    let mut out = Command {
        services: false,
        timeout: 120,
        source: String::new(),
    };
    while let Some(word) = words.next() {
        match word {
            "--services" => out.services = true,
            "--timeout-seconds" => out.timeout = words.next()?.parse().ok()?,
            file if file.ends_with(".mika") && out.source.is_empty() => out.source = file.into(),
            _ => return None,
        }
    }
    (!out.source.is_empty()).then_some(out)
}

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
/// The sidecar with each Mikasa program replaced by its compiled form, and the programs to compile.
fn compiled_sidecar(text: &str) -> (String, Vec<(String, String, bool)>) {
    let mut programs: Vec<(String, String, bool)> = Vec::new();
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        let split = line
            .split_once(':')
            .filter(|_| !line.trim_start().starts_with('#'));
        let Some((head, run)) =
            split.and_then(|(head, command)| Some((head, mikasa_run(command)?)))
        else {
            out.push_str(line);
            out.push('\n');
            continue;
        };
        let stem = run
            .source
            .trim_end_matches(".mika")
            .replace(['/', '\\', '.'], "_");
        let name = format!("{stem}.{}", if run.services { "mkp" } else { "exe" });
        if !programs.iter().any(|(_, known, _)| *known == name) {
            programs.push((run.source.clone(), name.clone(), run.services));
        }
        out.push_str(&if run.services {
            format!(
                "{head}: {RUNTIME}/mikasa-rt.exe --timeout-seconds {} {RUNTIME}/{name}\n",
                run.timeout
            )
        } else {
            format!("{head}: {RUNTIME}/{name}\n")
        });
    }
    (out, programs)
}

#[cfg(all(windows, target_arch = "x86_64"))]
/// The first of these files that exists.
fn first(paths: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    paths.into_iter().find(|p| p.is_file())
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn beside_me(name: &str) -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.with_file_name(name))
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn host() -> Result<PathBuf, String> {
    let named = std::env::var_os("MUI_NATIVE_BIN").map(PathBuf::from);
    // Honour a configured SDK before an older host shipped with the CLI.
    // Its sibling bin contains the hardware-accelerated host for this build.
    let sdk = std::env::var_os("MOCIDA_LIB_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .filter(|lib| lib.join("mocida_native.lib").is_file())
        .and_then(|lib| Some(lib.parent()?.join("bin/mui-native.exe")));
    let built = super::find_mocida_rs().into_iter().flat_map(|ws| {
        [
            ws.join("target/native/mui-native.exe"),
            ws.join("target/release/mui-native.exe"),
            ws.join("../build/mui-native-plain/native/mui-native.exe"),
        ]
    });
    first(
        named
            .into_iter()
            .chain(sdk)
            .chain(beside_me("mui-native.exe"))
            .chain(built),
    )
    .ok_or_else(|| {
        "mui-native.exe not found: put it beside mikasa.exe or name it in MUI_NATIVE_BIN".into()
    })
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn runtime() -> Result<PathBuf, String> {
    let named = std::env::var_os("MIKASA_RT_BIN").map(PathBuf::from);
    first(named.into_iter().chain(beside_me("mikasa-rt.exe"))).ok_or_else(|| {
        "mikasa-rt.exe not found: put it beside mikasa.exe or name it in MIKASA_RT_BIN".into()
    })
}

#[cfg(all(windows, target_arch = "x86_64"))]
/// Writes a file whole. What is already there and the same stays, so a running app is not disturbed.
fn put(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if std::fs::read(path).is_ok_and(|now| now == bytes) {
        return Ok(());
    }
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    let fresh = path.with_extension("new");
    std::fs::write(&fresh, bytes).map_err(fail)?;
    std::fs::rename(&fresh, path).map_err(|e| {
        let _ = std::fs::remove_file(&fresh);
        format!("{}: {e}; close the app if it is open", path.display())
    })
}

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
/// Marks a program as one with windows of its own: started from the desktop it opens no console.
fn without_console(image: &mut [u8]) -> Result<(), String> {
    let at = image
        .get(0x3c..0x40)
        .and_then(|b| usize::try_from(u32::from_le_bytes(b.try_into().ok()?)).ok())
        .filter(|&at| image.get(at..at + 4) == Some(b"PE\0\0"))
        .ok_or("mui-native.exe is not a Windows program")?;
    // The subsystem, 68 bytes into the optional header.
    let field = image
        .get_mut(at + 24 + 68..at + 24 + 70)
        .ok_or("mui-native.exe is cut short")?;
    field.copy_from_slice(&2u16.to_le_bytes());
    Ok(())
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
pub fn build(_: &Path, _: Option<&Path>, _: &Path) -> Result<PathBuf, String> {
    Err("native MocidaUI apps are built on Windows x64 for now; use --backend rust".into())
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub fn build(file: &Path, output: Option<&Path>, dist: &Path) -> Result<PathBuf, String> {
    let read = |p: &Path| std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()));
    let ui = read(file)?;
    let doc = mui_syntax::parse(&ui);
    let stem = file
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("the app needs a file name")?;
    let name = doc
        .app
        .as_ref()
        .and_then(|a| a.name.clone())
        .unwrap_or_else(|| stem.to_owned());
    let safe: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || " -_".contains(*c))
        .collect();
    let safe = if safe.trim().is_empty() {
        stem
    } else {
        safe.trim()
    };
    let out = output.map_or_else(
        || dist.join(safe).join(format!("{safe}.exe")),
        Path::to_path_buf,
    );
    let to = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let from = file
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;

    let mut entries = vec![
        Entry::data("MIKA_UI", ui.into_bytes()),
        Entry::data("MIKA_NAME", format!("{stem}.mika").into_bytes()),
    ];
    let sidecar = file.with_extension("sidecar");
    if sidecar.is_file() {
        let (text, programs) = compiled_sidecar(&read(&sidecar)?);
        if !programs.is_empty() {
            let dir = to.join(RUNTIME);
            std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            // Everything compiles before anything of a working app is replaced.
            let mut made = HashMap::new();
            for (source, name, services) in &programs {
                let source = from.join(source);
                let fail = |e| format!("{}: {e}", source.display());
                let bytes = if *services {
                    astra_vm::packaged::compile(&source).map_err(fail)?
                } else {
                    let exe = dir.join(name).with_extension("built");
                    astra_vm::native_cli::build(&source, Some(&exe), None).map_err(fail)?;
                    let bytes = std::fs::read(&exe).map_err(|e| e.to_string())?;
                    let _ = std::fs::remove_file(&exe);
                    bytes
                };
                made.insert(name, bytes);
            }
            for (name, bytes) in &made {
                put(&dir.join(name), bytes)?;
            }
            if programs.iter().any(|(_, _, services)| *services) {
                let rt = runtime()?;
                put(
                    &dir.join("mikasa-rt.exe"),
                    &std::fs::read(&rt).map_err(|e| format!("{}: {e}", rt.display()))?,
                )?;
            }
        }
        entries.push(Entry::data("MIKA_SIDECAR", text.into_bytes()));
    }
    let assets = from.join("assets");
    if let Some(icon) = first([
        assets.join("icons/app.ico"),
        assets.join("app.ico"),
        from.join("app.ico"),
    ]) {
        let bytes = std::fs::read(&icon).map_err(|e| format!("{}: {e}", icon.display()))?;
        entries.extend(resources::icon(&bytes).map_err(|e| format!("{}: {e}", icon.display()))?);
    }
    entries.push(resources::version(&name));

    let host = host()?;
    let mut image = std::fs::read(&host).map_err(|e| format!("{}: {e}", host.display()))?;
    without_console(&mut image)?;
    let fresh = out.with_extension("new");
    std::fs::write(&fresh, &image).map_err(|e| format!("{}: {e}", fresh.display()))?;
    let done = resources::write(&fresh, &entries).and_then(|()| {
        std::fs::rename(&fresh, &out)
            .map_err(|e| format!("{}: {e}; close the app if it is open", out.display()))
    });
    if done.is_err() {
        let _ = std::fs::remove_file(&fresh);
    }
    done?;
    if assets.is_dir() && to.canonicalize().ok() != from.canonicalize().ok() {
        super::copy_dir_recursive(&assets, &to.join("assets"))
            .map_err(|e| format!("assets: {e}"))?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mikasa_programs_of_a_sidecar_become_compiled_ones() {
        let (text, programs) = compiled_sidecar(
            "# a: mikasa run x.mika\ntray: App\nsave: a, b*\n\
             a!(a, b): mikasa run --services --timeout-seconds 0 net.mika\n\
             c@(c): mikasa run --services net.mika\nd: mikasa run tool.mika\ne: ffmpeg -version\n",
        );
        assert_eq!(
            text,
            "# a: mikasa run x.mika\ntray: App\nsave: a, b*\n\
             a!(a, b): runtime/mikasa-rt.exe --timeout-seconds 0 runtime/net.mkp\n\
             c@(c): runtime/mikasa-rt.exe --timeout-seconds 120 runtime/net.mkp\n\
             d: runtime/tool.exe\ne: ffmpeg -version\n"
        );
        assert_eq!(
            programs,
            [
                ("net.mika".into(), "net.mkp".into(), true),
                ("tool.mika".into(), "tool.exe".into(), false)
            ]
        );
    }

    #[test]
    fn the_console_mark_is_changed_only_in_a_program() {
        let mut image = vec![0u8; 0x200];
        assert!(without_console(&mut image).is_err());
        image[0x3c] = 0x80;
        image[0x80..0x84].copy_from_slice(b"PE\0\0");
        image[0x80 + 92] = 3;
        without_console(&mut image).unwrap();
        assert_eq!(image[0x80 + 92], 2);
        assert!(without_console(&mut image[..0x90]).is_err());
    }
}
