//! Keep Mikasa conditional compilation on the same target as generated Cargo
//! code. Selection is lazy: unannotated sources don't need to consult Cargo
//! configuration or launch a target probe.
use mikasa_syntax::config::{filter_source, ConfigTarget};
use std::borrow::Cow;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

/// Top-level build context, inherited by local Mikasa path dependencies. Cargo
/// resolves their code for the root crate's target, not their own config files.
static ACTIVE: OnceLock<RustTarget> = OnceLock::new();

pub(crate) fn set_build_root(build_dir: &Path) {
    let _ = ACTIVE.set(RustTarget::new(build_dir));
}

pub(crate) fn with_target<T>(build_dir: &Path, action: impl FnOnce(&RustTarget) -> T) -> T {
    match ACTIVE.get() {
        Some(target) => action(target),
        None => action(&RustTarget::new(build_dir)),
    }
}

pub(crate) struct RustTarget {
    build_dir: PathBuf,
    facts: OnceLock<Result<TargetFacts, String>>,
}

struct TargetFacts {
    os: String,
    arch: String,
    family: String,
}

impl RustTarget {
    fn new(build_dir: &Path) -> Self {
        Self {
            build_dir: build_dir.to_path_buf(),
            facts: OnceLock::new(),
        }
    }

    pub(crate) fn filter<'a>(&self, path: &Path, source: &'a str) -> Result<Cow<'a, str>, String> {
        if !source.contains('#') || !source.contains("config") {
            return Ok(Cow::Borrowed(source));
        }
        let facts = self.facts.get_or_init(|| self.discover());
        let config = match facts {
            Ok(facts) => ConfigTarget::new(&facts.os, &facts.arch, &facts.family, "rust"),
            Err(err) => {
                // A sample attribute in a comment/string is not a gate. Only
                // report target discovery errors when real configuration is needed.
                return match filter_source(source, ConfigTarget::host("rust")) {
                    Ok(Cow::Borrowed(_)) => Ok(Cow::Borrowed(source)),
                    Ok(Cow::Owned(_)) => Err(err.clone()),
                    Err(e) => Err(format!("{}: {e}", path.display())),
                };
            }
        };
        filter_source(source, config).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub(crate) fn select_mikasa<'a>(
        &self,
        path: &Path,
        source: &'a str,
    ) -> Result<Cow<'a, str>, String> {
        self.select_mikasa_impl(path, source, None)
    }

    pub(crate) fn select_mikasa_for_check<'a>(
        &self,
        path: &Path,
        source: &'a str,
    ) -> Result<(Cow<'a, str>, Vec<mikasa_syntax::deprecated::Warning>), String> {
        let mut warnings = Vec::new();
        let selected = self.select_mikasa_impl(path, source, Some(&mut warnings))?;
        Ok((selected, warnings))
    }

    fn select_mikasa_impl<'a>(
        &self,
        path: &Path,
        source: &'a str,
        deprecations: Option<&mut Vec<mikasa_syntax::deprecated::Warning>>,
    ) -> Result<Cow<'a, str>, String> {
        let misspelled: Vec<_> = mikasa_syntax::spelling::check(source)
            .iter()
            .map(|one| format!("{}:{}", path.display(), one.located(source)))
            .collect();
        if !misspelled.is_empty() {
            return Err(misspelled.join("\n"));
        }
        mikasa_syntax::property_wrappers::validate_original(source)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let selected = self.filter(path, source)?;
        let macro_text = match mikasa_syntax::macros::expand_source(&selected)
            .map_err(|e| format!("{}: {e}", path.display()))?
            .source
        {
            Cow::Borrowed(_) => None,
            Cow::Owned(text) => Some(text),
        };
        let selected = macro_text.map(Cow::Owned).unwrap_or(selected);
        mikasa_syntax::property_wrappers::validate_original(&selected)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        // Templates may generate target-dependent declarations.
        let reselected = match self.filter(path, &selected)? {
            Cow::Borrowed(_) => None,
            Cow::Owned(text) => Some(text),
        };
        let selected = reselected.map(Cow::Owned).unwrap_or(selected);
        let lowered = match mikasa_syntax::comptime::lower_source(&selected)
            .map_err(|e| format!("{}: {e}", path.display()))?
        {
            Cow::Borrowed(_) => None,
            Cow::Owned(text) => Some(text),
        };
        let lowered = lowered.map(Cow::Owned).unwrap_or(selected);
        let diagnostic_target = self
            .facts
            .get()
            .and_then(|facts| facts.as_ref().ok())
            .map(|facts| ConfigTarget::new(&facts.os, &facts.arch, &facts.family, "rust"))
            .unwrap_or_else(|| ConfigTarget::host("rust"));
        if let Some(warnings) = deprecations {
            warnings.extend(mikasa_syntax::deprecated::analyze(
                &lowered,
                Some(path),
                diagnostic_target,
            ));
        } else {
            mikasa_syntax::deprecated::emit(&lowered, path, diagnostic_target, true);
        }
        let wrappers = mikasa_syntax::property_wrappers::lower_source(&lowered)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let lowered = match wrappers.source {
            Cow::Owned(text) => Cow::Owned(text),
            Cow::Borrowed(_) => lowered,
        };
        let classes = mikasa_syntax::inheritance::lower_source(&lowered)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let classes = match classes.source {
            Cow::Borrowed(_) => None,
            Cow::Owned(text) => Some(text),
        };
        let current = classes.map(Cow::Owned).unwrap_or(lowered);
        // Names the library had before; the program's own ones stay as they are.
        if mikasa_syntax::old_names::uses(&current).is_empty() {
            return Ok(current);
        }
        let own = mikasa_syntax::old_names::declared_near(path, &current);
        mikasa_syntax::old_names::warn(&current, path, &own);
        let renamed = match mikasa_syntax::old_names::rewrite(&current, &own) {
            Cow::Borrowed(_) => None,
            Cow::Owned(text) => Some(text),
        };
        Ok(renamed.map(Cow::Owned).unwrap_or(current))
    }

    fn discover(&self) -> Result<TargetFacts, String> {
        let build_dir = absolute(&self.build_dir)?;
        let target = match override_target("CFORGE_TARGET")? {
            t @ Some(_) => t,
            None => match override_target("CARGO_BUILD_TARGET")? {
                t @ Some(_) => t,
                None => cargo_config_target(&build_dir, cargo_home(&build_dir).as_deref())?,
            },
        };
        match target.as_deref() {
            None | Some("host-tuple") => {
                // Normally the target used to build this binary is also the
                // local Rust toolchain's host. An explicit compiler override
                // is not assumed to have the same host.
                if env::var_os("RUSTC").is_some() {
                    probe_rustc(None, &build_dir)
                } else {
                    Ok(TargetFacts {
                        os: env::consts::OS.into(),
                        arch: env::consts::ARCH.into(),
                        family: env::consts::FAMILY.into(),
                    })
                }
            }
            Some(triple) => match standard_target(triple) {
                Some((os, arch, family)) => Ok(TargetFacts {
                    os: os.into(),
                    arch: arch.into(),
                    family: family.into(),
                }),
                // Do not emulate Cargo's path/custom JSON resolution. Other
                // built-in triples are validated by rustc, never guessed.
                None if triple.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')) =>
                    probe_rustc(Some(triple), &build_dir),
                None => Err(format!(
                    "#[config] needs one built-in Cargo target; custom target {triple:?} is not supported"
                )),
            },
        }
    }
}

fn absolute(dir: &Path) -> Result<PathBuf, String> {
    let absolute = std::path::absolute(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    // Cargo resolves configs starting with its actual cwd. Canonicalize the
    // nearest existing ancestor even for a generated directory not yet present.
    for existing in absolute.ancestors() {
        if let Ok(canonical) = existing.canonicalize() {
            return Ok(canonical.join(absolute.strip_prefix(existing).unwrap_or(Path::new(""))));
        }
    }
    Ok(absolute)
}

fn override_target(var: &str) -> Result<Option<String>, String> {
    let target = match env::var(var) {
        Ok(value) => value,
        Err(env::VarError::NotPresent) => return Ok(None),
        Err(e) => return Err(format!("could not read {var}: {e}")),
    };
    let mut words = target.split_ascii_whitespace();
    match (words.next(), words.next()) {
        (Some(t), None) => Ok(Some(t.to_owned())),
        _ => Err(format!("#[config] requires exactly one target in {var}")),
    }
}

fn cargo_home(cwd: &Path) -> Option<PathBuf> {
    if let Some(path) = env::var_os("CARGO_HOME") {
        Some(cwd.join(path))
    } else {
        env::home_dir().map(|home| home.join(".cargo"))
    }
}

fn cargo_config_target(cwd: &Path, home: Option<&Path>) -> Result<Option<String>, String> {
    let configs = cwd.ancestors().map(|a| a.join(".cargo"));
    let mut chosen: Option<String> = None;
    let mut seen = std::collections::HashSet::new();
    for dir in configs.chain(home.map(Path::to_path_buf)) {
        if !seen.insert(dir.clone()) {
            continue;
        }
        let old = dir.join("config");
        let config = if old.is_file() {
            old
        } else {
            dir.join("config.toml")
        };
        let text = match fs::read_to_string(&config) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("{}: {e}", config.display())),
        };
        let parsed: toml::Table = text
            .parse()
            .map_err(|e| format!("{}: {e}", config.display()))?;
        // An arbitrary include introduces another config hierarchy not parsed
        // here. A CLI target can still pin the configuration and bypass it.
        if parsed.get("include").is_some() {
            return Err(format!(
                "{}: #[config] cannot infer the target through a Cargo config include; use --target",
                config.display()
            ));
        }
        let Some(target) = parsed.get("build").and_then(|build| build.get("target")) else {
            continue;
        };
        if let Some(triple) = target.as_str() {
            return match chosen {
                None => Ok(Some(triple.to_owned())),
                Some(_) => Err(format!(
                    "{}: conflicting Cargo build.target types; use --target",
                    config.display()
                )),
            };
        }
        if target.as_array().is_some_and(Vec::is_empty) {
            continue;
        }
        if let Some(array) = target.as_array().filter(|a| a.len() == 1) {
            if let Some(triple) = array[0].as_str() {
                if chosen.replace(triple.to_owned()).is_none() {
                    continue;
                }
            }
        }
        return Err(format!(
            "{}: #[config] requires one Cargo build.target; use --target",
            config.display()
        ));
    }
    Ok(chosen)
}

fn standard_target(triple: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match triple {
        "x86_64-pc-windows-msvc" | "x86_64-pc-windows-gnu" => {
            Some(("windows", "x86_64", "windows"))
        }
        "aarch64-pc-windows-msvc" => Some(("windows", "aarch64", "windows")),
        "x86_64-unknown-linux-gnu" | "x86_64-unknown-linux-musl" => {
            Some(("linux", "x86_64", "unix"))
        }
        "aarch64-unknown-linux-gnu" | "aarch64-unknown-linux-musl" => {
            Some(("linux", "aarch64", "unix"))
        }
        "x86_64-apple-darwin" => Some(("macos", "x86_64", "unix")),
        "aarch64-apple-darwin" => Some(("macos", "aarch64", "unix")),
        "wasm32-unknown-unknown" => Some(("unknown", "wasm32", "wasm")),
        "wasm32-wasip1" | "wasm32-wasip2" => Some(("wasi", "wasm32", "wasm")),
        _ => None,
    }
}

fn probe_rustc(triple: Option<&str>, build_dir: &Path) -> Result<TargetFacts, String> {
    let compiler = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let mut cmd = Command::new(compiler);
    if let Some(dir) = build_dir.ancestors().find(|a| a.is_dir()) {
        cmd.current_dir(dir);
    }
    cmd.args(["--print", "cfg"]);
    if let Some(triple) = triple {
        cmd.args(["--target", triple]);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("#[config]: could not query Rust target: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "#[config]: unsupported Rust target {}: {}",
            triple.unwrap_or("host"),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let cfg = String::from_utf8_lossy(&out.stdout);
    let values = |key: &str| -> Vec<&str> {
        cfg.lines()
            .filter_map(|line| {
                let (name, value) = line.split_once('=')?;
                (name == key).then_some(value.strip_prefix('"')?.strip_suffix('"')?)
            })
            .collect()
    };
    let os = values("target_os");
    let arch = values("target_arch");
    let family = values("target_family");
    if let ([os], [arch]) = (os.as_slice(), arch.as_slice()) {
        Ok(TargetFacts {
            os: (*os).into(),
            arch: (*arch).into(),
            family: family.join(","),
        })
    } else {
        Err("#[config] cannot identify one OS and architecture for this target".into())
    }
}

/// Read, gate, then recursively expand inclusions. A disabled import must not
/// touch the filesystem, including imports inside previously included modules.
pub(crate) fn source_file(
    target: &RustTarget,
    path: &Path,
    cargo_imports: &mut crate::transpiler::source::interop::CargoImports,
) -> Result<String, String> {
    let source = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    match source_text(target, path, &source, cargo_imports)? {
        Cow::Borrowed(_) => Ok(source),
        Cow::Owned(prepared) => Ok(prepared),
    }
}

pub(crate) fn source_text<'a>(
    target: &RustTarget,
    path: &Path,
    source: &'a str,
    cargo_imports: &mut crate::transpiler::source::interop::CargoImports,
) -> Result<Cow<'a, str>, String> {
    let selected = prepare_file(target, path, source, cargo_imports)?;
    let base = path.parent().unwrap_or_else(|| Path::new("."));
    let expanded =
        mikasa_syntax::file_import::expand_file_imports_with(&selected, base, |file, src| {
            prepare_file(target, file, src, cargo_imports)
        })?;
    let expanded = match expanded {
        Cow::Owned(out) => Cow::Owned(out),
        Cow::Borrowed(_) => selected,
    };
    let expanded = match super::refinements::lower(&expanded) {
        Cow::Borrowed(_) => expanded,
        Cow::Owned(text) => Cow::Owned(text),
    };
    // Lower after textual imports so a linked project gets one implicit
    // @c import and duplicate declarations are checked across included files.
    let expanded = match mikasa_syntax::link::lower_source(&expanded)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .source
    {
        Cow::Borrowed(_) => expanded,
        Cow::Owned(text) => Cow::Owned(text),
    };
    if !expanded.contains('#') || !expanded.contains("needs") {
        return Ok(expanded);
    }
    match mikasa_syntax::capabilities::prepare_source(&expanded)
        .map_err(|e| format!("{}: {e}", path.display()))?
    {
        Cow::Borrowed(_) => Ok(expanded),
        Cow::Owned(ready) => Ok(Cow::Owned(ready)),
    }
}

/// Resolve a real local Mikasa module before Rust codegen. External Cargo
/// imports and Rust siblings retain their own Rust visibility semantics.
fn visibility_source(importer: &Path, spelling: &str) -> Option<PathBuf> {
    let spelling = spelling.trim_matches('"').trim_matches('\'');
    if spelling.is_empty() || spelling.starts_with('@') {
        return None;
    }
    let dir = importer.parent().unwrap_or_else(|| Path::new("."));
    let mut root = dir;
    for ancestor in dir.ancestors() {
        if ancestor.join("properties.kson").is_file() {
            root = ancestor;
            break;
        }
    }
    let candidates = if let Some(path) = spelling.strip_prefix("crate::") {
        let path = path.replace("::", "/");
        vec![
            root.join("src").join(&path),
            root.join("crs").join(&path),
            root.join(&path),
        ]
    } else if let Some(path) = spelling.strip_prefix("self::") {
        vec![dir.join(path.replace("::", "/"))]
    } else if spelling.starts_with("super::") {
        let mut parent = dir;
        let mut rest = spelling;
        while let Some(next) = rest.strip_prefix("super::") {
            parent = parent.parent()?;
            rest = next;
        }
        vec![parent.join(rest.replace("::", "/"))]
    } else if spelling.contains("::") {
        if matches!(spelling.split("::").next(), Some("std" | "core" | "alloc")) {
            return None;
        }
        let path = spelling.replace("::", "/");
        vec![
            dir.join(&path),
            root.join("src").join(&path),
            root.join("crs").join(&path),
            root.join(&path),
        ]
    } else {
        vec![dir.join(spelling)]
    };
    let candidate = candidates.into_iter().find(|p| {
        p.is_file()
            || p.join("Cargo.toml").is_file()
            || p.with_extension("rs").is_file()
            || mikasa_syntax::ext::SOURCE_EXTS
                .iter()
                .any(|ext| p.with_extension(ext).is_file())
    })?;
    if ((spelling.starts_with("./") || spelling.starts_with("../"))
        && !matches!(
            candidate.extension().and_then(|s| s.to_str()),
            Some("rs" | "mika" | "crs")
        )
        && candidate.join("Cargo.toml").is_file())
        || candidate.with_extension("rs").is_file()
        || matches!(
            candidate.extension().and_then(|s| s.to_str()),
            Some("rs" | "mui" | "crm")
        )
    {
        return None;
    }
    mikasa_syntax::ext::SOURCE_EXTS.iter().find_map(|ext| {
        let path = if candidate.extension().and_then(|e| e.to_str()) == Some(*ext) {
            candidate.clone()
        } else {
            candidate.with_extension(ext)
        };
        path.is_file().then_some(path)
    })
}

fn validate_local_visibility(
    target: &RustTarget,
    importer: &Path,
    source: &str,
) -> Result<(), String> {
    use mikasa_syntax::{
        program::{self, ImportKind, Item},
        visibility::{self, Visibility},
    };
    if visibility::unsupported_member_visibility(source).is_some() {
        return Err(format!(
            "{}: {}",
            importer.display(),
            visibility::MEMBER_VISIBILITY_ERROR
        ));
    }
    if !source.contains("import") && !source.contains("use") {
        return Ok(());
    }
    let parsed = program::parse_program(source);
    for item in parsed.items {
        let Item::Import {
            path: spelling,
            kind,
            ..
        } = item
        else {
            continue;
        };
        // `@name` is a built-in library, never a sibling file of that name.
        if matches!(kind, ImportKind::File) || source.contains(&format!("@{spelling}")) {
            continue;
        }
        let Some(path) = visibility_source(importer, &spelling) else {
            continue;
        };
        let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let selected = target.select_mikasa(&path, &text)?;
        let info = visibility::scan(&selected);
        let same = visibility::same_crate(importer, &path);
        if !same
            && info
                .declarations
                .values()
                .any(|decl| decl.visibility == Visibility::Crate)
        {
            return Err(format!("{}: {} does not export crate-private declarations across Mikasa projects; compile separate crates instead of merging them into one generated Rust crate",importer.display(),path.display()));
        }
        match kind {
            ImportKind::Items(names) => {
                for name in names {
                    if !info.is_exported(&name, same) {
                        return Err(format!(
                            "{}: {} does not export {name:?} to this module or crate",
                            importer.display(),
                            path.display()
                        ));
                    }
                }
            }
            ImportKind::AliasedItems(bindings) => {
                for binding in bindings {
                    if !info.is_exported(&binding.name, same) {
                        return Err(format!(
                            "{}: {} does not export {:?} to this module or crate",
                            importer.display(),
                            path.display(),
                            binding.name
                        ));
                    }
                }
            }
            ImportKind::Glob | ImportKind::Alias(_)
                if !same
                    && info
                        .declarations
                        .values()
                        .any(|decl| decl.visibility == Visibility::Crate) =>
            {
                return Err(format!(
                    "{}: use named public imports across crates; {} has pub(crate) declarations",
                    importer.display(),
                    path.display()
                ));
            }
            _ => {}
        }
    }
    Ok(())
}
pub(crate) fn enforce_generated_crate_boundary(
    root: &Path,
    file: &Path,
    source: &str,
) -> Result<(), String> {
    use mikasa_syntax::visibility::{self, Visibility};
    if visibility::same_crate(&root.join("__mika_project_root.mika"), file) {
        return Ok(());
    }
    if visibility::scan(source)
        .declarations
        .values()
        .any(|decl| decl.visibility == Visibility::Crate)
    {
        return Err(format!("{}: cannot merge a separate Mikasa crate with pub(crate) declarations into a generated Rust crate; build the projects separately",file.display()));
    }
    Ok(())
}

fn prepare_file<'a>(
    target: &RustTarget,
    file: &Path,
    source: &'a str,
    cargo_imports: &mut crate::transpiler::source::interop::CargoImports,
) -> Result<Cow<'a, str>, String> {
    match target.select_mikasa(file, source)? {
        Cow::Borrowed(source) => {
            validate_local_visibility(target, file, source)?;
            cargo_imports.rewrite(file, source)
        }
        Cow::Owned(selected) => {
            validate_local_visibility(target, file, &selected)?;
            match cargo_imports.rewrite(file, &selected)? {
                Cow::Borrowed(_) => Ok(Cow::Owned(selected)),
                Cow::Owned(mapped) => Ok(Cow::Owned(mapped)),
            }
        }
    }
}
