//! Explicit local Cargo packages are ordinary Rust path dependencies in
//! the Rust transpiler. No Cargo process is started during import discovery.
#![forbid(unsafe_code)]

use mikasa_syntax::tokenizer::{kind::TokenKind, tokenizer::Tokenizer};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(crate) struct CargoImports {
    packages: BTreeMap<String, LocalCrate>,
    rewrites: usize,
}

struct LocalCrate {
    directory: PathBuf,
    rust_name: String,
}

impl CargoImports {
    /// Normalize the existing Mikasa import's module path, not its symbols.
    /// Keep the ordinary parser responsible for all other import syntax.
    pub(crate) fn rewrite<'a>(
        &mut self,
        importer: &Path,
        source: &'a str,
    ) -> Result<Cow<'a, str>, String> {
        if !source.contains("import") || !source.contains("./") {
            return Ok(Cow::Borrowed(source));
        }
        let base = importer.parent().unwrap_or_else(|| Path::new("."));
        let mut rewritten = String::new();
        let mut written = 0;
        for (token, range) in Tokenizer::source_tokens(source) {
            if token.kind != TokenKind::ModulePath {
                continue;
            }
            let path = token.value.trim().trim_matches(['"', '\'']);
            if (!path.starts_with("./") && !path.starts_with("../")) || path.contains("::") {
                continue;
            }
            let directory = base.join(path);
            let manifest = directory.join("Cargo.toml");
            if !manifest.is_file() {
                continue;
            }
            let directory = directory
                .canonicalize()
                .map_err(|e| format!("{}: {e}", directory.display()))?;
            if let Some(entry) = self
                .packages
                .values()
                .find(|entry| entry.directory == directory)
            {
                rewritten.push_str(&source[written..range.start]);
                rewritten.push_str(&format!("\"::{}\"", entry.rust_name));
                written = range.end;
                self.rewrites += 1;
                continue;
            }
            let text = fs::read_to_string(&manifest)
                .map_err(|e| format!("{}: {e}", manifest.display()))?;
            let table: toml::Table = text
                .parse()
                .map_err(|e| format!("{}: {e}", manifest.display()))?;
            let package = table
                .get("package")
                .and_then(|p| p.get("name"))
                .and_then(toml::Value::as_str)
                .filter(|name| dependency_key(name))
                .ok_or_else(|| {
                    format!(
                        "{}: expected a Cargo package with a valid name",
                        manifest.display()
                    )
                })?;
            let rust_name = table
                .get("lib")
                .and_then(|p| p.get("name"))
                .and_then(toml::Value::as_str)
                .unwrap_or(package)
                .replace('-', "_");
            if !rust_identifier(&rust_name) {
                return Err(format!(
                    "{}: invalid Rust library name {rust_name:?}",
                    manifest.display()
                ));
            }
            if let Some(previous) = self.packages.get(package) {
                if previous.directory != directory {
                    return Err(format!(
                        "{}: two local paths declare Cargo package {package:?}",
                        importer.display()
                    ));
                }
            }
            if self
                .packages
                .iter()
                .any(|(name, entry)| name != package && entry.rust_name == rust_name)
            {
                return Err(format!(
                    "{}: multiple local Cargo packages use Rust name {rust_name:?}",
                    importer.display()
                ));
            }
            self.packages.insert(
                package.to_owned(),
                LocalCrate {
                    directory,
                    rust_name: rust_name.clone(),
                },
            );
            rewritten.push_str(&source[written..range.start]);
            // Preserve a quoted import token through the streaming lexer.
            // An absolute Rust name disambiguates it from a local module.
            rewritten.push_str(&format!("\"::{rust_name}\""));
            written = range.end;
            self.rewrites += 1;
        }
        if written == 0 {
            return Ok(Cow::Borrowed(source));
        }
        rewritten.push_str(&source[written..]);
        Ok(Cow::Owned(rewritten))
    }

    pub(crate) fn rewrites(&self) -> usize {
        self.rewrites
    }

    pub(crate) fn paths(&self) -> impl Iterator<Item = (&str, String)> + '_ {
        self.packages.iter().map(|(name, entry)| {
            let path = entry.directory.to_string_lossy().replace('\\', "/");
            let path = path.strip_prefix("//?/").unwrap_or(&path).to_owned();
            (name.as_str(), path)
        })
    }
}

fn dependency_key(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn rust_identifier(name: &str) -> bool {
    name.as_bytes()
        .first()
        .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
