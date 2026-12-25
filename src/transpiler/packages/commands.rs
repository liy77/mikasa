//! `mikasa init` and `mikasa install` — project scaffolding and a
//! cargo-free way to add dependencies straight into `properties.kson`.
//!
//! Neither command requires cargo/rustc. `init` writes a fresh project
//! skeleton; `install` resolves a crate version off crates.io (reusing
//! [`check_version_exists`]) and edits the `$dependencies` block of
//! `properties.kson` in place as text — the KSON parser is read-only
//! (it shells out to `lson`), so we never round-trip through it.
//! Optional `cargo fetch` only runs when cargo is already on PATH.

use astra_vm::terminal;
use colored::Colorize;
use std::collections::HashMap;
use std::{env, fs, path::Path};

use super::presentation as ui;
use super::registry::{resolve_version, Resolution};

const PROPERTIES_FILE: &str = "properties.kson";
/// Lock file pinning every dependency to the exact resolved version, so
/// `mikasa install` is reproducible (the `lson`/kson counterpart of Cargo.lock).
const LOCK_FILE: &str = "properties.lock";

/// `mikasa init` — scaffold `properties.kson`, `main.mika` and `.gitignore`
/// in the current directory. Existing files are never overwritten.
pub fn init() {
    let directory_name = env::current_dir()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let project_name = default_project_name(&directory_name);

    // properties.kson — the heart of the project. Refuse to clobber it.
    if Path::new(PROPERTIES_FILE).exists() {
        println!(
            "⚠️  {} already exists — leaving it untouched.",
            PROPERTIES_FILE.yellow()
        );
    } else {
        let properties = format!(
            "name = \"{name}\"\nversion = \"0.1.0\"\nedition = 2021\n\n# Optional project settings (uncomment to activate).\n# $runtime\n#     entry = \"main.mika\"\n#     backend = \"native\"\n#     services = true # grants host access; reviewed projects only\n# $cargo\n#     libm = \"0.2.16\"\n# $rust_adapters\n#     helper = \"./helper.rs\"\n\n$dependencies\n",
            name = project_name
        );
        if let Err(e) = fs::write(PROPERTIES_FILE, properties) {
            eprintln!("❌ Failed to write {}: {}", PROPERTIES_FILE, e);
            std::process::exit(1);
        }
        println!("✅ Created {}", PROPERTIES_FILE.green());
    }

    // main.mika — entry point. Top-level statements are wrapped into
    // `fn main()` by the parser, so a bare `println!` is the whole program.
    if Path::new("main.mika").exists() {
        println!(
            "⚠️  {} already exists — leaving it untouched.",
            "main.mika".yellow()
        );
    } else {
        let main_src =
            "// Welcome to Mikasa! Run this with: astra run\nprintln!(\"Hello, Mikasa!\")\n";
        if let Err(e) = fs::write("main.mika", main_src) {
            eprintln!("❌ Failed to write main.mika: {}", e);
            std::process::exit(1);
        }
        println!("✅ Created {}", "main.mika".green());
    }

    // .gitignore — keep the transpiler output and Rust build dir out of VCS.
    ensure_gitignore();

    println!(
        "\n🎉 Project {} ready. Try {} (VM) or {} (Native AOT; Rust is available with --backend rust).",
        project_name.bold(),
        "astra run".cyan(),
        "mikasa run".cyan()
    );
    println!(
        "Save project defaults in {} ($runtime); declare packages under $cargo and Rust sources under $rust_adapters. Review, then use {}. The old mikasa.toml is optional.",
        PROPERTIES_FILE.cyan(),
        "mikasa prepare --trust".cyan()
    );
}

// Directory names can contain spaces, dots, or quotes. Don't put those
// directly into KSON or generate a package that Cargo can't load.
fn default_project_name(directory_name: &str) -> String {
    let mut name = String::new();
    for ch in directory_name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            name.push(ch);
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
    }
    let name = name.trim_matches('-');
    if name.is_empty() || !name.bytes().any(|byte| byte.is_ascii_alphanumeric()) {
        "mikasa-app".to_owned()
    } else if name.as_bytes()[0].is_ascii_digit() {
        format!("mikasa-{name}")
    } else {
        name.to_owned()
    }
}

#[cfg(test)]
#[test]
fn scaffold_name_is_safe_for_kson_and_cargo() {
    assert_eq!(default_project_name("hello-world"), "hello-world");
    assert_eq!(default_project_name("My Project.v2"), "My-Project-v2");
    assert_eq!(default_project_name("42 examples"), "mikasa-42-examples");
    assert_eq!(default_project_name("example\"\nname"), "example-name");
    assert_eq!(default_project_name("..."), "mikasa-app");
}

/// Append `dist/` and `target/` to `.gitignore`, creating it if needed and
/// skipping entries that are already present.
fn ensure_gitignore() {
    let wanted = ["/dist", "/target"];
    let existing = fs::read_to_string(".gitignore").unwrap_or_default();
    let already: Vec<&str> = existing.lines().map(str::trim).collect();

    let mut to_add = String::new();
    for entry in wanted {
        if !already
            .iter()
            .any(|l| *l == entry || *l == entry.trim_start_matches('/'))
        {
            to_add.push_str(entry);
            to_add.push('\n');
        }
    }

    if to_add.is_empty() {
        return;
    }

    let mut content = existing;
    if !content.is_empty() && !content.ends_with('\n') {
        content.push('\n');
    }
    content.push_str(&to_add);

    if let Err(e) = fs::write(".gitignore", content) {
        eprintln!("⚠️  Could not update .gitignore: {}", e);
    } else {
        println!("✅ Updated {}", ".gitignore".green());
    }
}

/// `mikasa install <name>[@version]` — resolve a version off crates.io and
/// record it in the `$dependencies` block of `properties.kson`.
pub async fn install(spec: &str) {
    if !Path::new(PROPERTIES_FILE).exists() {
        install_failure(&format!(
            "No {PROPERTIES_FILE} found. Run `mikasa init` first."
        ));
    }

    // Split `name@version`; a bare name resolves to the latest version.
    let (name, requested) = match install_spec(spec) {
        Ok(value) => value,
        Err(error) => install_failure(error),
    };

    ui::status("Resolving", &format!("{name}@{requested}"), ui::ACCENT);

    // For an explicit version we still verify it exists (but fall back to
    // the requested string offline / on miss). For `latest` we pull the
    // newest published version.
    let query = if requested == "latest" {
        "*"
    } else {
        requested
    };
    let (source, resolved) = resolve_version(name, query, None)
        .await
        .unwrap_or((Resolution::Unverified, requested.to_string()));

    let version = if source != Resolution::Unverified {
        let label = if source == Resolution::Cache {
            "Cached"
        } else {
            "Resolved"
        };
        ui::status(
            label,
            &format!("{name} {}", ui::display(&resolved)),
            ui::GOOD,
        );
        resolved
    } else if requested == "latest" {
        install_failure(&format!(
            "Could not resolve a version for {name}. Check the crate name or supply a version, e.g. `mikasa install {name}@1.0.0`."
        ));
    } else {
        // Explicit version that we couldn't verify — trust the user.
        ui::warning(&format!(
            "Could not verify {name}@{requested} against crates.io; keeping the requested value."
        ));
        requested.to_string()
    };

    match upsert_dependency(name, &version) {
        Ok(updated) => {
            let verb = if updated { "Updated" } else { "Added" };
            terminal::success(format!(
                "{verb} {name} => {} in {PROPERTIES_FILE}",
                ui::display(&version),
            ));
            // Keep the lock in sync with this single change.
            let mut locked = read_lock();
            locked.insert(name.to_string(), version.clone());
            let pairs: Vec<(String, String)> = locked.into_iter().collect();
            if let Err(e) = write_lock(&pairs) {
                ui::warning(&format!("Could not update {LOCK_FILE}: {e}"));
            }
        }
        Err(e) => {
            install_failure(&format!("Failed to update {PROPERTIES_FILE}: {e}"));
        }
    }
}

pub(super) fn install_spec(spec: &str) -> Result<(&str, &str), &'static str> {
    let (name, request) = spec.split_once('@').unwrap_or((spec, "latest"));
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        || !name.bytes().any(|byte| byte.is_ascii_alphanumeric())
    {
        return Err("Invalid crate name; use letters, digits, hyphens or underscores.");
    }
    // Permit Cargo requirements, not arbitrary text to interpolate into KSON.
    if request.trim().is_empty()
        || !request.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'.' | b'-'
                        | b'+'
                        | b'_'
                        | b'^'
                        | b'~'
                        | b'='
                        | b'<'
                        | b'>'
                        | b'*'
                        | b','
                        | b' '
                )
        })
    {
        return Err("Invalid version requirement; use a version such as 1.2.3 or a constraint such as ^1.2.");
    }
    Ok((name, request.trim()))
}

fn install_failure(message: &str) -> ! {
    terminal::error("mikasa install", message);
    std::process::exit(1);
}

/// `mikasa install` with no package — resolve **every** dependency listed in
/// `properties.kson`, then write a `properties.lock` pinning the exact versions.
/// Already-locked deps are reused (reproducible); only new or unlocked ones hit
/// the network. If cargo is on PATH, also runs `cargo fetch` to warm the
/// registry cache — otherwise the lock alone is enough (no cargo required).
pub async fn install_all() {
    if !Path::new(PROPERTIES_FILE).exists() {
        install_failure(&format!(
            "No {PROPERTIES_FILE} found. Run `mikasa init` first."
        ));
    }

    let deps = read_dependencies()
        .unwrap_or_else(|e| install_failure(&format!("Could not read {PROPERTIES_FILE}: {e}")));
    if deps.is_empty() {
        terminal::success(format!("No dependencies declared in {PROPERTIES_FILE}."));
        return;
    }

    ui::status(
        "Resolving",
        &format!(
            "{} {} from {PROPERTIES_FILE}",
            deps.len(),
            if deps.len() == 1 {
                "dependency"
            } else {
                "dependencies"
            }
        ),
        ui::ACCENT,
    );

    let lock = read_lock();
    let mut resolved: Vec<(String, String)> = Vec::new();
    let (mut reused, mut local, mut cached, mut verified, mut unresolved) =
        (0usize, 0usize, 0usize, 0usize, 0usize);

    for (name, req) in &deps {
        let label = ui::display(name);
        // Local path or inline object dependency — keep as-is without hitting crates.io.
        if req.starts_with("path:") || req.starts_with('{') {
            resolved.push((name.clone(), req.clone()));
            local += 1;
            ui::status("Local", &label, ui::MUTED);
            continue;
        }
        // Reuse the locked version when present and the request still names it
        // (exact pin) — that's the reproducible fast path, no network.
        if let Some(v) = lock.get(name) {
            if req == v || req == "*" || req.is_empty() || v.starts_with(&format!("{req}.")) {
                resolved.push((name.clone(), v.clone()));
                if is_concrete_version(v) {
                    reused += 1;
                    ui::status("Locked", &format!("{label} {}", ui::display(v)), ui::ACCENT);
                } else {
                    unresolved += 1;
                    ui::status(
                        "Unverified",
                        &format!("{label} {} (no exact pin)", ui::display(v)),
                        ui::CAUTION,
                    );
                }
                continue;
            }
        }

        let query = if req.is_empty() || req == "*" {
            "*"
        } else {
            req.as_str()
        };
        ui::status(
            "Checking",
            &format!("{label} {}", ui::display(query)),
            ui::MUTED,
        );
        let (source, ver) = resolve_version(name, query, None)
            .await
            .unwrap_or((Resolution::Unverified, req.clone()));
        match source {
            Resolution::Cache | Resolution::Registry => {
                let badge = if source == Resolution::Cache {
                    cached += 1;
                    "Cached"
                } else {
                    verified += 1;
                    "Resolved"
                };
                ui::status(badge, &format!("{label} {}", ui::display(&ver)), ui::GOOD);
                resolved.push((name.clone(), ver));
            }
            Resolution::Unverified => {
                resolved.push((name.clone(), req.clone()));
                unresolved += 1;
                ui::status(
                    "Unverified",
                    &format!("{label} {} (kept as requested)", ui::display(req)),
                    ui::CAUTION,
                );
            }
        }
    }

    match write_lock(&resolved) {
        Ok(_) => terminal::success(format!(
            "Wrote {LOCK_FILE}: {reused} reused, {local} local/custom, {cached} cached, {verified} resolved, {unresolved} unverified."
        )),
        Err(e) => {
            ui::warning(&format!("Could not write {LOCK_FILE}: {e}"));
            return;
        }
    }

    // Actually download the crates into the cargo registry cache.
    cargo_fetch_locked().await;
}

pub(super) fn is_concrete_version(version: &str) -> bool {
    let mut core = version
        .split(['-', '+'])
        .next()
        .unwrap_or_default()
        .split('.');
    (0..3).all(|_| {
        core.next()
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    }) && core.next().is_none()
}

/// Optionally warm the cargo registry when cargo is available. Never required
/// for `mikasa install` itself — the lock file is already written.
async fn cargo_fetch_locked() {
    use std::process::Command;

    let cargo_ok = Command::new("cargo")
        .arg("-V")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !cargo_ok {
        ui::status(
            "Cache",
            "Skipping crate download: cargo not on PATH.",
            ui::MUTED,
        );
        return;
    }

    // Build ./dist/rust/Cargo.toml from properties.kson + a stub entry so the
    // manifest is valid for `cargo fetch` (which reads deps but doesn't build).
    crate::transpiler::build::generate_toml(Vec::new(), std::path::Path::new("./dist")).await;
    let src_dir = Path::new("./dist/rust/src");
    let _ = fs::create_dir_all(src_dir);
    let main_rs = src_dir.join("main.rs");
    if !main_rs.exists() {
        let _ = fs::write(&main_rs, "fn main() {}\n");
    }

    ui::status(
        "Downloading",
        "Warming the Cargo cache (cargo fetch).",
        ui::ACCENT,
    );
    let status = Command::new("cargo")
        .arg("fetch")
        .current_dir("./dist/rust")
        .output();
    match status {
        Ok(o) if o.status.success() => terminal::success("Crates downloaded into the Cargo cache."),
        Ok(o) => {
            ui::warning("cargo fetch failed; the existing lock file was kept.");
            let err = String::from_utf8_lossy(&o.stderr);
            for line in err.lines().take(4) {
                eprintln!("  {}", ui::display(line));
            }
        }
        Err(e) => ui::warning(&format!("Could not run cargo fetch: {e}")),
    }
}

/// Parse the `name = "value"` entries under a top-level `$section` in a KSON
/// file's text. Nested sub-sections and non-string values are skipped.
fn read_kson_section(text: &str, section: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut in_section = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        // A top-level (non-indented) token starts/ends a section.
        if !line.starts_with(char::is_whitespace) {
            in_section = trimmed == section;
            continue;
        }
        if !in_section {
            continue;
        }
        // `name = "value"` (string values only — crate versions).
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            let val = v.trim().trim_matches('"');
            if !key.is_empty() && !key.starts_with('$') && !val.is_empty() {
                out.push((key.to_string(), val.to_string()));
            }
        }
    }
    out
}

/// Dependencies declared under `$dependencies` in properties.kson.
pub(super) fn read_dependencies() -> std::io::Result<Vec<(String, String)>> {
    let text = fs::read_to_string(PROPERTIES_FILE)?;
    Ok(read_kson_section(&text, "$dependencies"))
}

/// The pinned versions from properties.lock, keyed by name.
fn read_lock() -> HashMap<String, String> {
    let Ok(text) = fs::read_to_string(LOCK_FILE) else {
        return HashMap::new();
    };
    read_kson_section(&text, "$locked").into_iter().collect()
}

/// Write properties.lock from the resolved (name, version) pairs, sorted for a
/// stable diff.
fn write_lock(pairs: &[(String, String)]) -> std::io::Result<()> {
    let mut sorted: Vec<(String, String)> = pairs.to_vec();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = String::new();
    out.push_str("# Auto-generated by mikasa — pinned dependency versions.\n");
    out.push_str("# Do not edit by hand; run `mikasa install` to regenerate.\n\n");
    out.push_str("$locked\n");
    for (name, version) in &sorted {
        out.push_str(&format!("    {} = \"{}\"\n", name, version));
    }
    fs::write(LOCK_FILE, out)
}

/// Keep the existing project dependency table and direct lock in sync with
/// exact pins verified by the explicit Cargo fetch operation.
pub(super) fn record_fetched(
    resolved: &std::collections::BTreeMap<String, String>,
) -> std::io::Result<()> {
    let declared: HashMap<_, _> = read_dependencies()?.into_iter().collect();
    let mut locked = read_lock();
    let previous = locked.clone();
    for (name, version) in resolved {
        if declared.get(name) != Some(version) {
            upsert_dependency(name, version)?;
        }
        locked.insert(name.clone(), version.clone());
    }
    if previous != locked || !Path::new(LOCK_FILE).is_file() {
        write_lock(&locked.into_iter().collect::<Vec<_>>())?;
    }
    Ok(())
}

/// Forget an explicit Cargo dependency without deleting any registry cache.
pub(super) fn forget_fetched(name: &str) -> std::io::Result<()> {
    let text = fs::read_to_string(PROPERTIES_FILE)?;
    let mut lines = Vec::new();
    let mut in_dependencies = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        let indented = line.starts_with(char::is_whitespace);
        if !indented && !trimmed.is_empty() && !trimmed.starts_with('#') {
            in_dependencies = trimmed.trim_end() == "$dependencies";
        }
        if in_dependencies
            && indented
            && trimmed
                .split_once('=')
                .is_some_and(|(key, _)| key.trim() == name)
        {
            continue;
        }
        lines.push(line.to_owned());
    }
    let next = join_lines(&lines, &text);
    if next != text {
        fs::write(PROPERTIES_FILE, next)?;
    }
    let mut locked = read_lock();
    if locked.remove(name).is_some() {
        write_lock(&locked.into_iter().collect::<Vec<_>>())?;
    }
    Ok(())
}

/// Insert or update `name = "version"` inside the `$dependencies` section of
/// `properties.kson`, creating the section if it is missing. Returns `true`
/// when an existing entry was replaced.
fn upsert_dependency(name: &str, version: &str) -> std::io::Result<bool> {
    let text = fs::read_to_string(PROPERTIES_FILE)?;
    let dep_line = format!("    {} = \"{}\"", name, version);
    let mut lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();

    // Locate the `$dependencies` section header.
    let header_idx = lines.iter().position(|l| l.trim() == "$dependencies");

    let Some(header_idx) = header_idx else {
        // No section yet — append one at the end of the file.
        let mut out = text.trim_end().to_string();
        out.push_str("\n\n$dependencies\n");
        out.push_str(&dep_line);
        out.push('\n');
        fs::write(PROPERTIES_FILE, out)?;
        return Ok(false);
    };

    // The block runs until the next top-level key/section (a non-empty line
    // that doesn't start with whitespace) or EOF.
    let mut block_end = lines.len();
    for (i, line) in lines.iter().enumerate().skip(header_idx + 1) {
        if !line.trim().is_empty() && !line.starts_with(char::is_whitespace) {
            block_end = i;
            break;
        }
    }

    // Already present? Replace its version in place.
    let key_prefix = format!("{} ", name);
    for line in lines.iter_mut().take(block_end).skip(header_idx + 1) {
        let trimmed = line.trim_start();
        if trimmed.starts_with(&key_prefix) || trimmed.starts_with(&format!("{}=", name)) {
            *line = dep_line.clone();
            fs::write(PROPERTIES_FILE, join_lines(&lines, &text))?;
            return Ok(true);
        }
    }

    // Not present — insert at the end of the block (after the last
    // non-empty dependency line, so we don't strand it past blank lines).
    let mut insert_at = header_idx + 1;
    for (i, line) in lines
        .iter()
        .enumerate()
        .take(block_end)
        .skip(header_idx + 1)
    {
        if !line.trim().is_empty() {
            insert_at = i + 1;
        }
    }
    lines.insert(insert_at, dep_line);
    fs::write(PROPERTIES_FILE, join_lines(&lines, &text))?;
    Ok(false)
}

/// Re-join lines, preserving the original file's trailing-newline style.
fn join_lines(lines: &[String], original: &str) -> String {
    let mut out = lines.join("\n");
    if original.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// `mikasa remove <name>` — remove a dependency from `properties.kson` and `properties.lock`.
pub fn remove(name: &str) {
    if !Path::new(PROPERTIES_FILE).exists() {
        terminal::error("mikasa remove", format!("No {PROPERTIES_FILE} found."));
        std::process::exit(1);
    }
    let Ok(text) = fs::read_to_string(PROPERTIES_FILE) else {
        terminal::error(
            "mikasa remove",
            format!("Could not read {PROPERTIES_FILE}."),
        );
        std::process::exit(1);
    };
    let mut lines: Vec<String> = Vec::new();
    let mut removed = false;
    let shown = ui::display(name);
    let mut in_dependencies = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        let indented = line.starts_with(char::is_whitespace);
        if !indented && !trimmed.is_empty() && !trimmed.starts_with('#') {
            in_dependencies = trimmed.trim_end() == "$dependencies";
        }
        if in_dependencies
            && indented
            && trimmed
                .split_once('=')
                .is_some_and(|(key, _)| key.trim() == name)
        {
            removed = true;
            continue;
        }
        lines.push(line.to_string());
    }
    if !removed {
        ui::warning(&format!(
            "Dependency `{shown}` not found in {PROPERTIES_FILE}."
        ));
        return;
    }
    if let Err(e) = fs::write(PROPERTIES_FILE, join_lines(&lines, &text)) {
        terminal::error(
            "mikasa remove",
            format!("Could not update {PROPERTIES_FILE}: {e}"),
        );
        std::process::exit(1);
    }
    let mut locked = read_lock();
    if locked.remove(name).is_some() {
        let pairs: Vec<(String, String)> = locked.into_iter().collect();
        if let Err(e) = write_lock(&pairs) {
            ui::warning(&format!("Could not update {LOCK_FILE}: {e}"));
        }
    }
    terminal::success(format!("Removed {shown} from {PROPERTIES_FILE}"));
}

/// `mikasa list` — print all declared dependencies and their locked versions.
pub fn list() {
    if !Path::new(PROPERTIES_FILE).exists() {
        terminal::error("mikasa list", format!("No {PROPERTIES_FILE} found."));
        return;
    }
    let deps = match read_dependencies() {
        Ok(deps) => deps,
        Err(e) => {
            terminal::error(
                "mikasa list",
                format!("Could not read {PROPERTIES_FILE}: {e}"),
            );
            return;
        }
    };
    let lock = read_lock();
    ui::title(&format!("Dependencies in {PROPERTIES_FILE}"));
    if deps.is_empty() {
        println!("  (no dependencies declared)");
        return;
    }
    if ui::interactive() {
        let width = deps
            .iter()
            .fold("Crate".len(), |width, (name, _)| {
                width.max(ui::display(name).chars().count())
            })
            .min(28);
        let query_width = deps
            .iter()
            .fold("Requested".len(), |width, (_, req)| {
                width.max(ui::display(req).chars().count())
            })
            .min(36);
        println!(
            "  {}  {}  {}",
            ui::style(ui::MUTED, &format!("{:<width$}", "Crate")),
            ui::style(ui::MUTED, &format!("{:<query_width$}", "Requested")),
            ui::style(ui::MUTED, "Locked")
        );
        for (name, spec) in deps {
            let pin = lock
                .get(&name)
                .map(|v| ui::style(ui::GOOD, &ui::display(v)))
                .unwrap_or_else(|| ui::style(ui::MUTED, "-"));
            println!(
                "  {}  {}  {pin}",
                ui::style(ui::EMPHASIS, &format!("{:<width$}", ui::display(&name))),
                ui::style(ui::ACCENT, &format!("{:<query_width$}", ui::display(&spec))),
            );
        }
        return;
    }
    // Preserve the established redirected row format.
    for (name, spec) in deps {
        let locked = lock
            .get(&name)
            .map(|v| format!(" (locked: {})", ui::display(v)))
            .unwrap_or_default();
        println!("  {} => {}{locked}", ui::display(&name), ui::display(&spec));
    }
}
