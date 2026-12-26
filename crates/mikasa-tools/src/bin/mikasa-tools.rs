use std::{env, path::Path, process::ExitCode};
fn main() -> ExitCode {
    let mut args: Vec<_> = env::args_os().collect();
    let name = Path::new(&args[0])
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if mikasa_tools::Tool::is_name(&name) {
        args.insert(1, name.into());
    }
    mikasa_tools::Tool::run_direct(&args).unwrap_or_else(|| {
        eprintln!("Usage: mikasa-tools <grep|awk|sed|jq|fd|du> [arguments]");
        ExitCode::from(2)
    })
}
