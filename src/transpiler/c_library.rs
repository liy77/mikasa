//! Host C ABI for explicit Mikasa exports. Everything but symbol publication is
//! safe Rust, and the function implementation is compiled with unsafe forbidden.
#![forbid(unsafe_code)]

use crate::parser::Parser;
use mikasa_syntax::{
    ast::Span,
    capabilities::{check_program, parse_for_check, strip_declarations, strip_js_exports},
    comptime::lower_source,
    config::{filter_source, ConfigTarget},
    lexicon::convert_type,
    program::Item,
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};
use std::{
    collections::{HashMap, HashSet},
    env,
    fmt::Write as _,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

pub(crate) struct Artifacts {
    pub(crate) library: PathBuf,
    pub(crate) header: PathBuf,
    pub(crate) flags: PathBuf,
}

#[derive(Clone, Copy)]
pub(super) enum AbiType {
    Value(&'static str, &'static str),
    Bool,
    String,
    Void,
}

impl AbiType {
    fn parse(ty: &str, result: bool, node: bool) -> Option<Self> {
        use AbiType::*;
        Some(match convert_type(ty).as_str() {
            "i8" => Value("i8", "int8_t"),
            "i16" => Value("i16", "int16_t"),
            "i32" => Value("i32", "int32_t"),
            "i64" => Value("i64", "int64_t"),
            "u8" => Value("u8", "uint8_t"),
            "u16" => Value("u16", "uint16_t"),
            "u32" => Value("u32", "uint32_t"),
            "u64" => Value("u64", "uint64_t"),
            "f32" => Value("f32", "float"),
            "f64" => Value("f64", "double"),
            "bool" => Bool,
            "String" if node => String,
            "()" if result => Void,
            _ => return None,
        })
    }

    pub(super) fn rust(self) -> &'static str {
        match self {
            Self::Value(rust, _) => rust,
            Self::Bool => "bool",
            Self::String => "String",
            Self::Void => "()",
        }
    }

    fn wire(self) -> &'static str {
        match self {
            Self::Bool => "u8",
            Self::String => unreachable!("Node-API string is not a C ABI type"),
            other => other.rust(),
        }
    }

    fn c(self) -> &'static str {
        match self {
            Self::Value(_, c) => c,
            Self::Bool => "uint8_t",
            Self::Void => "void",
            Self::String => unreachable!("Node-API string is not a C ABI type"),
        }
    }
}

pub(super) struct Export {
    pub(super) function: String,
    pub(super) name: String,
    pub(super) args: Vec<AbiType>,
    pub(super) result: AbiType,
}

pub(super) fn portable_name(name: &str) -> bool {
    mikasa_syntax::capabilities::portable_export_name(name)
}

fn signature(name: &str, alias: &str, header: &[&str], node: bool) -> Result<Export, String> {
    let kind = if node { "Node-API" } else { "C" };
    let invalid = || format!("expected a fixed scalar signature for {kind} export `{name}`");
    let open = header.iter().position(|&t| t == "(").ok_or_else(invalid)?;
    let close = header.iter().position(|&t| t == ")").ok_or_else(invalid)?;
    if close <= open {
        return Err(invalid());
    }
    // The effect AST intentionally groups all integers together. Read the
    // exact validated declaration spelling to preserve C ABI widths.
    let result = match (&header[..open], &header[close + 1..]) {
        (["func", function], []) if *function == name => "void",
        (["func", ty, function], []) if *function == name => ty,
        (["func", function], ["-", ">", ty]) if *function == name => ty,
        _ => return Err(invalid()),
    };
    let result = AbiType::parse(result, true, node)
        .ok_or_else(|| format!("unsupported {kind} return type `{result}` in `{name}`"))?;
    let args = header[open + 1..close]
        .strip_suffix(&[","])
        .unwrap_or(&header[open + 1..close]);
    let args = if args.is_empty() {
        Vec::new()
    } else {
        args.split(|&t| t == ",")
            .map(|param| match param {
                [_, ":", ty] => AbiType::parse(ty, false, node)
                    .ok_or_else(|| format!("unsupported {kind} parameter type `{ty}` in `{name}`")),
                _ => Err(invalid()),
            })
            .collect::<Result<_, _>>()?
    };
    Ok(Export {
        function: name.into(),
        name: alias.into(),
        args,
        result,
    })
}

pub(super) fn prepare(
    source: &str,
    names: &[&str],
    node: bool,
) -> Result<(String, Vec<Export>), String> {
    let kind = if node { "Node-API" } else { "C" };
    let enabled = filter_source(source, ConfigTarget::host("rust")).map_err(|e| e.to_string())?;
    let expansion = mikasa_syntax::macros::expand_source(&enabled).map_err(|e| e.to_string())?;
    let enabled =
        filter_source(&expansion.source, ConfigTarget::host("rust")).map_err(|e| e.to_string())?;
    let lowered = lower_source(&enabled).map_err(|e| e.to_string())?;
    let (lowered, annotated) = strip_js_exports(&lowered).map_err(|e| e.to_string())?;
    if !node && !annotated.is_empty() {
        return Err("use js-lib for #[js.export] functions, not c-lib".into());
    }
    let (source, contracts) = strip_declarations(&lowered).map_err(|e| e.to_string())?;
    // Keep source/check spans intact; normalize only the Rust stream passed
    // to the legacy emitter. Export selection is the explicit wrapper list,
    // never the source module's visibility.
    let normalized = mikasa_syntax::visibility::normalize_rust_source(&source);
    let (tokens, errors) = Tokenizer::new(normalized).into_parts();
    if let Some(e) = errors.first() {
        return Err(e.to_string());
    }
    if tokens
        .iter()
        .any(|token| token.kind == TokenKind::Attribute)
    {
        return Err(format!(
            "{kind} libraries only allow #[config(...)] and #[needs(...)] attributes"
        ));
    }
    let program = parse_for_check(&source);
    if let Some(e) = program.errors.first() {
        return Err(format!("{kind} library source is not valid: {}", e.message));
    }
    let mut functions: HashMap<&str, Span> = HashMap::new();
    for item in &program.items {
        match item {
            Item::Function { name, span, is_unsafe: false, .. } => {
                if name.starts_with("__mika_c_") || (node && name.starts_with("__mika_node_")) {
                    return Err(format!("function name `{name}` uses the reserved {kind} wrapper prefix"));
                }
                if functions.insert(name, *span).is_some() {
                    return Err(format!("duplicate function `{name}`"));
                }
            }
            _ => return Err(format!("{kind} libraries currently accept one source with only safe top-level functions; imports and other items are not supported")),
        }
    }
    let contracts_by_name: HashSet<_> = contracts
        .iter()
        .map(|decl| decl.function.as_str())
        .collect();
    let lexemes: Vec<_> = Tokenizer::source_tokens(&source)
        .filter(|(token, range)| {
            !range.is_empty()
                && !matches!(
                    token.kind,
                    TokenKind::Whitespace
                        | TokenKind::Comment
                        | TokenKind::DocComment
                        | TokenKind::Newline
                        | TokenKind::Eof
                )
        })
        .collect();
    let mut requested: Vec<(&str, &str)> = annotated
        .iter()
        .map(|a| (a.function.as_str(), a.name.as_str()))
        .collect();
    let mut explicit = HashSet::new();
    for &name in names {
        if !explicit.insert(name) {
            return Err(format!("duplicate {kind} export `{name}`"));
        }
        // Repeating an annotated function with its original name is harmless;
        // explicitly selecting an aliased function keeps the declared alias.
        if !requested.iter().any(|(function, _)| *function == name) {
            requested.push((name, name));
        }
    }
    if node && (requested.is_empty() || requested.len() > 128) {
        return Err("select 1..128 Node-API functions using #[js.export] or --export".into());
    }
    let mut selected = HashSet::new();
    let exports = requested
        .into_iter()
        .map(|(name, alias)| {
            if !portable_name(name) || name == "main" {
                return Err(format!("invalid {kind} export name `{name}`"));
            }
            if !portable_name(alias) || (node && alias == "default") {
                return Err(format!("invalid {kind} export name `{alias}`"));
            }
            if !selected.insert(alias) {
                return Err(format!("duplicate {kind} export `{alias}`"));
            }
            let span = functions
                .get(name)
                .ok_or_else(|| format!("no top-level function `{name}` for {kind} export"))?;
            if !contracts_by_name.contains(name) {
                return Err(format!(
                    "{kind} export `{name}` requires an explicit #[needs(...)] contract"
                ));
            }
            let start =
                lexemes.partition_point(|(_, span_range)| span_range.start < span.start as usize);
            let header: Vec<_> = lexemes[start..]
                .iter()
                .take_while(|(token, range)| {
                    range.start < span.end as usize && token.kind != TokenKind::BraceStart
                })
                .map(|(token, _)| token.value.as_str())
                .collect();
            signature(name, alias, &header, node)
        })
        .collect::<Result<Vec<_>, _>>()?;
    check_program(&program, &contracts).map_err(|e| e.to_string())?;
    let mut parser = Parser::new(tokens);
    let implementation =
        mikasa_syntax::visibility::enforce_rust_exports(&source, &parser.parse_unformatted());
    if !parser.get_required_dependencies().is_empty() || !parser.std_lib_crates().is_empty() {
        return Err(format!("{kind} libraries currently cannot depend on Cargo packages or separately compiled Mikasa modules"));
    }
    Ok((implementation, exports))
}

fn generate(name: &str, implementation: &str, exports: &[Export]) -> (String, String) {
    let guard = format!("MIKA_{}_H", name.to_ascii_uppercase());
    let mut header = format!(
        "/* Generated by Mikasa. Boolean inputs: zero is false; outputs: 0 or 1. */\n\
         #ifndef {guard}\n#define {guard}\n\n#include <stdint.h>\n\n\
         #ifdef __cplusplus\nextern \"C\" {{\n#endif\n\n"
    );
    let mut implementation = format!(
        "#![deny(unsafe_code, improper_ctypes_definitions)]\n\
         #[allow(dead_code)]\nmod mikasa_impl {{\n#![forbid(unsafe_code)]\n{implementation}\n"
    );
    let mut wrappers = String::new();
    for (index, export) in exports.iter().enumerate() {
        let symbol = format!("mika_{name}_{}", export.name);
        let normal = export
            .args
            .iter()
            .enumerate()
            .map(|(index, ty)| format!("arg{index}: {}", ty.rust()))
            .collect::<Vec<_>>()
            .join(", ");
        let wire = export
            .args
            .iter()
            .enumerate()
            .map(|(index, ty)| format!("arg{index}: {}", ty.wire()))
            .collect::<Vec<_>>()
            .join(", ");
        let normal_args = (0..export.args.len())
            .map(|index| format!("arg{index}"))
            .collect::<Vec<_>>()
            .join(", ");
        let decode = export
            .args
            .iter()
            .enumerate()
            .map(|(index, ty)| match ty {
                AbiType::Bool => format!("arg{index} != 0"),
                _ => format!("arg{index}"),
            })
            .collect::<Vec<_>>()
            .join(", ");
        let c_arguments = if export.args.is_empty() {
            "void".into()
        } else {
            export
                .args
                .iter()
                .enumerate()
                .map(|(index, ty)| format!("{} arg{index}", ty.c()))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let function = &export.function;
        let result = export.result.rust();
        writeln!(implementation,
            "pub(super) fn __mika_c_call_{index}({normal}) -> {result} {{ {function}({normal_args}) }}"
        ).unwrap();
        let call = format!("mikasa_impl::__mika_c_call_{index}({decode})");
        let body = match export.result {
            AbiType::Bool => format!("u8::from({call})"),
            _ => call,
        };
        let wire_result = export.result.wire();
        // The only unsafe attribute: Rust must know we've deliberately
        // reserved an external symbol in this explicit library namespace.
        writeln!(
            wrappers,
            "#[allow(unsafe_code)]\n#[unsafe(export_name = \"{symbol}\")]\n\
             pub extern \"C\" fn __mika_c_export_{index}({wire}) -> {wire_result} {{ {body} }}"
        )
        .unwrap();
        writeln!(header, "{} {symbol}({c_arguments});", export.result.c()).unwrap();
    }
    writeln!(implementation, "}}\n{wrappers}").unwrap();
    writeln!(
        header,
        "\n#ifdef __cplusplus\n}}\n#endif\n\n#endif /* {guard} */"
    )
    .unwrap();
    (implementation, header)
}

struct Stage(PathBuf);

impl Stage {
    fn create(parent: &Path) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let path = parent.join(format!(
                ".mikasa-c-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn build(
    input: &Path,
    name: Option<&str>,
    exports: &[&str],
    output: Option<&Path>,
    default_output: &Path,
) -> Result<Artifacts, String> {
    if !input
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(mikasa_syntax::ext::is_source)
    {
        return Err("c-lib expects a single .mika source file".into());
    }
    let name = name.map(str::to_owned).unwrap_or_else(|| {
        input
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .replace('-', "_")
    });
    if !portable_name(&name) || name.bytes().any(|b| b.is_ascii_uppercase()) {
        return Err("use --name with lowercase ASCII letters, digits and single underscores, starting with a letter and ending with a letter or digit".into());
    }
    if exports.is_empty() {
        return Err("select at least one C function with --export".into());
    }
    let source =
        fs::read_to_string(input).map_err(|e| format!("cannot read {}: {e}", input.display()))?;
    let (implementation, exports) =
        prepare(&source, exports, false).map_err(|e| format!("{}: {e}", input.display()))?;
    let (implementation, header) = generate(&name, &implementation, &exports);
    let fallback = default_output.join("c").join(&name);
    let output = output.unwrap_or(&fallback);
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent).map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    let stage = Stage::create(parent).map_err(|e| format!("cannot stage C library: {e}"))?;
    let archive = if cfg!(target_env = "msvc") {
        format!("{name}.lib")
    } else {
        format!("lib{name}.a")
    };
    let header_name = format!("{name}.h");
    let flags_name = format!("{name}.link.txt");
    let write = |file: &str, bytes: &str| {
        fs::write(stage.0.join(file), bytes).map_err(|e| format!("cannot write {file}: {e}"))
    };
    write("bridge.rs", &implementation)?;
    let rustc = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let result = Command::new(rustc)
        .args([
            "--crate-type=staticlib",
            "--edition=2021",
            "--print=native-static-libs",
            "-C",
            "panic=abort",
            "-C",
            "overflow-checks=on",
            "-C",
            "opt-level=3",
            "-C",
            "strip=debuginfo",
            "--crate-name",
        ])
        .arg(format!("mika_{name}"))
        .arg("-o")
        .arg(stage.0.join(&archive))
        .arg(stage.0.join("bridge.rs"))
        .output()
        .map_err(|e| format!("cannot run rustc for c-lib: {e}"))?;
    let stderr = String::from_utf8_lossy(&result.stderr);
    if !result.status.success() {
        return Err(format!("rustc could not build the C library:\n{stderr}"));
    }
    let stdout = String::from_utf8_lossy(&result.stdout);
    let flags = stderr
        .lines()
        .chain(stdout.lines())
        .find_map(|line| {
            line.trim()
                .strip_prefix("note: native-static-libs:")
                .map(str::trim)
        })
        .unwrap_or_default();
    write(&header_name, &header)?;
    write(&flags_name, &format!("{flags}\n"))?;
    fs::create_dir_all(output).map_err(|e| format!("cannot create {}: {e}", output.display()))?;
    let publish = |file: &str| -> Result<PathBuf, String> {
        let path = output.join(file);
        fs::rename(stage.0.join(file), &path)
            .map_err(|e| format!("cannot publish {}: {e}", path.display()))?;
        Ok(path)
    };
    Ok(Artifacts {
        library: publish(&archive)?,
        header: publish(&header_name)?,
        flags: publish(&flags_name)?,
    })
}
