//! Compiler of the managed AOT profile.

mod aio;
mod asm;
mod entry;
#[cfg(not(feature = "scalar"))]
mod fastint;
#[cfg(not(feature = "scalar"))]
mod gen;
mod interop;
pub use interop::ship as ship_libraries;
#[cfg(not(feature = "scalar"))]
mod kernel_code;
pub(crate) mod llvm;
mod prep;
#[cfg(feature = "scalar")]
mod scalar;
#[cfg(not(feature = "scalar"))]
mod scan;
mod stdlib;
mod ty;

use crate::abi::*;
use asm::*;
use mikasa_syntax::expr::{Block, Expr, Stmt, Type};
use mikasa_syntax::program::{ClassMember, ImportKind, Item, Param};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use ty::Ty;

pub type Res<T> = Result<T, String>;

pub fn is_managed(source: &str) -> bool {
    source
        .lines()
        .take(5)
        .any(|l| l.trim() == "// aot: managed")
}

#[derive(Clone, Debug)]
pub enum Sym {
    Func(usize),
    Class(usize),
    Enum(usize),
    Global(usize),
    Module(usize),
    Lib(String),
    LibItem(String),
}

pub struct Module {
    pub path: PathBuf,
    pub source: String,
    pub items: Vec<Item>,
    pub scope: HashMap<String, Sym>,
    pub kernels: HashSet<String>,
    /// Types that derive `Default`.
    pub defaults: HashSet<String>,
}

pub struct Func {
    pub name: String,
    pub module: usize,
    pub params: Vec<Param>,
    pub ret: Ty,
    pub body: Block,
    pub owner: Option<usize>,
    pub method: bool,
    pub ctor: bool,
    pub label: L,
}

pub struct Class {
    pub name: String,
    pub module: usize,
    pub fields: Vec<(String, Ty)>,
    pub methods: HashMap<String, usize>,
    pub statics: HashMap<String, usize>,
    pub ctor: Option<usize>,
    pub rules: Vec<mikasa_syntax::expr::Expr>,
}

pub struct EnumDef {
    pub name: String,
    pub variants: HashMap<String, u32>,
    /// Field names of variants written `Name { a: T, b: U }`.
    pub fields: HashMap<u32, Vec<String>>,
}

pub struct Global {
    pub name: String,
    pub module: usize,
    pub ty: Ty,
    pub value: Expr,
    pub changes: bool,
    pub init: L,
}

#[derive(Clone, Debug)]
enum Target {
    File(usize),
    Lib(String),
}

pub struct Compiler {
    pub modules: Vec<Module>,
    pub funcs: Vec<Func>,
    pub classes: Vec<Class>,
    pub enums: Vec<EnumDef>,
    pub globals: Vec<Global>,
    pub meta: Meta,
    pub asm: Asm,
    pub names: HashMap<String, u32>,
    pub builtins: HashMap<String, u32>,
    pub consts: HashMap<String, u32>,
    #[cfg(not(feature = "scalar"))]
    pub pending: Vec<gen::Lifted>,
    #[cfg(not(feature = "scalar"))]
    pub reach: gen::Reach,
    pub aliases: HashMap<(usize, String), Type>,
    visible_aliases: HashMap<usize, HashMap<String, (usize, String)>>,
    /// Bundled library modules and the library they belong to.
    bundled: HashMap<usize, String>,
    /// Every bundled declaration, shared by the bundled modules.
    shared: HashMap<String, Sym>,
    family: HashMap<(String, String), Sym>,
    libs: HashMap<String, Vec<(usize, mikasa_syntax::builtin_catalog::Source)>>,
    labels: HashMap<&'static str, usize>,
    imports: HashMap<(usize, String), Target>,
    /// Declarations written in each module, without its imports.
    own: Vec<HashSet<String>>,
}

/// Names of the types declared with `#[derive(.., Default, ..)]`.
fn derived_defaults(source: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut derived = false;
    for line in source.lines() {
        let mut line = line.trim();
        while let Some((attribute, rest)) = line.strip_prefix("#[").and_then(|l| l.split_once(']'))
        {
            derived |= attribute.starts_with("derive") && attribute.contains("Default");
            line = rest.trim();
        }
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        let line = line.strip_prefix("pub ").unwrap_or(line);
        if let Some(rest) = line
            .strip_prefix("struct ")
            .or_else(|| line.strip_prefix("class "))
        {
            let name = rest
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .next();
            if derived {
                out.extend(name.map(str::to_owned));
            }
        }
        derived = false;
    }
    out
}

fn parse_source(path: &Path, raw: &str, backend: &str) -> Res<Module> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let err = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let target = mikasa_syntax::config::ConfigTarget::new("windows", "x86_64", "windows", backend);
    let filtered = mikasa_syntax::config::filter_source(raw, target).map_err(|e| err(&e))?;
    // `comptime` may ask about a record that a macro declares: expand first then.
    let lowered = match mikasa_syntax::comptime::lower_source(&filtered) {
        Ok(lowered) => lowered,
        Err(e) => {
            let expanded = mikasa_syntax::macros::expand_source(&filtered).map_err(|_| err(&e))?;
            let lowered =
                mikasa_syntax::comptime::lower_source(&expanded.source).map_err(|_| err(&e))?;
            std::borrow::Cow::Owned(lowered.into_owned())
        }
    };
    let expanded = mikasa_syntax::macros::expand_source(&lowered).map_err(|e| err(&e.message))?;
    let wrappers =
        mikasa_syntax::property_wrappers::lower_source(&expanded.source).map_err(|e| err(&e))?;
    let classes =
        mikasa_syntax::inheritance::lower_source(&wrappers.source).map_err(|e| err(&e.message))?;
    let tasks = aio::lower(&classes.source);
    let source = tasks.as_deref().unwrap_or(&classes.source);
    // A registry crate is no built-in library: the adapter beside the file binds it.
    let source = source.replace("from @cargo/", "from \"cargo:");
    let source = interop::close_quotes(&source);
    let src = prep::prepare(&source, dir).map_err(|e| err(&e))?;
    let mut src = src;
    let mut p = mikasa_syntax::program::parse_managed_program(&src);
    if p.errors.is_empty() && mikasa_syntax::repr::has_explicit(raw) {
        // Preparation drops attributes, so the layouts are read from the source as written.
        let mut written = mikasa_syntax::program::parse_managed_program(&classes.source);
        written.source = classes.source.to_string();
        let methods = mikasa_syntax::repr::method_source(&written).map_err(|e| err(&e.message))?;
        src.push_str(&prep::prepare(&methods, dir).map_err(|e| err(&e))?);
        p = mikasa_syntax::program::parse_managed_program(&src);
    }
    if let Some(e) = p.errors.first() {
        return Err(format!(
            "{}: {}",
            locate(path, &src, e.span.start),
            e.message
        ));
    }
    Ok(Module {
        path: path.to_owned(),
        source: src,
        items: p.items,
        defaults: derived_defaults(raw),
        scope: HashMap::new(),
        #[cfg(not(feature = "scalar"))]
        kernels: kernel_code::marked(&lowered),
        #[cfg(feature = "scalar")]
        kernels: HashSet::new(),
    })
}

fn parse_file(path: &Path) -> Res<Module> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse_source(path, &raw, "native")
}

pub fn locate(path: &Path, src: &str, at: u32) -> String {
    let at = (at as usize).min(src.len());
    let mut at = at;
    while !src.is_char_boundary(at) {
        at -= 1;
    }
    let line = src[..at].matches('\n').count() + 1;
    let text = src.lines().nth(line - 1).unwrap_or("").trim();
    format!("{}:{line} ({text})", path.display())
}

fn variant_fields(v: &str) -> Option<(String, Vec<String>)> {
    let (name, rest) = v.split_once('{')?;
    let inner = rest.trim().trim_end_matches('}');
    let fields = ty::split_args(inner)
        .into_iter()
        .map(|f| f.split(':').next().unwrap().trim().to_owned())
        .collect();
    Some((name.trim().to_owned(), fields))
}

fn variant_parts(v: &str) -> (String, u32) {
    let v = v.trim();
    if let Some((n, f)) = variant_fields(v) {
        return (n, f.len() as u32);
    }
    match v.find('(') {
        Some(i) => {
            let inner = v[i + 1..].trim_end_matches(')');
            (v[..i].trim().to_owned(), ty::split_args(inner).len() as u32)
        }
        None => (v.split('=').next().unwrap().trim().to_owned(), 0),
    }
}

/// (exported name, local name) pairs of a named import.
fn named_items(kind: &ImportKind) -> Vec<(String, String)> {
    match kind {
        ImportKind::Items(ns) => ns.iter().map(|n| (n.clone(), n.clone())).collect(),
        ImportKind::AliasedItems(bs) => bs
            .iter()
            .map(|b| (b.name.clone(), b.local().to_owned()))
            .collect(),
        _ => Vec::new(),
    }
}

impl Compiler {
    fn new() -> Compiler {
        Compiler {
            modules: Vec::new(),
            funcs: Vec::new(),
            classes: Vec::new(),
            enums: Vec::new(),
            globals: Vec::new(),
            meta: Meta::default(),
            asm: Asm::default(),
            names: HashMap::new(),
            builtins: HashMap::new(),
            consts: HashMap::new(),
            #[cfg(not(feature = "scalar"))]
            pending: Vec::new(),
            #[cfg(not(feature = "scalar"))]
            reach: gen::Reach::default(),
            aliases: HashMap::new(),
            visible_aliases: HashMap::new(),
            bundled: HashMap::new(),
            shared: HashMap::new(),
            family: HashMap::new(),
            libs: HashMap::new(),
            labels: HashMap::new(),
            imports: HashMap::new(),
            own: Vec::new(),
        }
    }

    pub fn is_bundled(&self, m: usize) -> bool {
        self.bundled.contains_key(&m)
    }

    fn load(&mut self, path: &Path, seen: &mut HashMap<PathBuf, usize>) -> Res<usize> {
        let key = path
            .canonicalize()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        if let Some(i) = seen.get(&key) {
            return Ok(*i);
        }
        let m = parse_file(path)?;
        let i = self.modules.len();
        seen.insert(key, i);
        self.modules.push(m);
        let root = self.modules[0]
            .path
            .parent()
            .unwrap_or(Path::new("."))
            .to_owned();
        let dir = path.parent().unwrap_or(Path::new(".")).to_owned();
        for (imp, at) in self.import_paths(i) {
            let bare = imp.trim_matches('"').trim_matches('\'');
            let rust =
                interop::module(&dir, bare).map_err(|e| format!("{}: {e}", self.at(i, at)))?;
            let target = if let Some(bridge) = rust {
                Target::File(self.load(&bridge, seen)?)
            } else if let Some(lib) = imp.strip_prefix('@') {
                Target::Lib(lib.to_owned())
            } else {
                let raw = imp.trim_matches('"').trim_matches('\'');
                let found = if raw.starts_with("crate::") {
                    match mikasa_syntax::crate_namespace::select(&root, raw, Path::is_file)? {
                        Some(c) if c.kind == mikasa_syntax::crate_namespace::Kind::Mikasa => {
                            Ok(c.path)
                        }
                        _ => Err(format!("{raw}: no Mikasa module")),
                    }
                } else {
                    mikasa_syntax::file_import::resolve_import_path(&dir, raw)
                };
                match found {
                    Ok(p) => Target::File(self.load(&p, seen)?),
                    Err(e) => match mikasa_syntax::builtin_imports::bundled_module(raw) {
                        Some(lib) if !raw.contains('/') && !raw.contains('.') => {
                            Target::Lib(lib.to_owned())
                        }
                        _ => return Err(format!("{}: {e}", self.at(i, at))),
                    },
                }
            };
            if let Target::Lib(lib) = &target {
                self.load_lib(lib)?;
            }
            self.imports.insert((i, imp), target);
        }
        Ok(i)
    }

    fn import_paths(&self, m: usize) -> Vec<(String, u32)> {
        self.modules[m]
            .items
            .iter()
            .filter_map(|it| match it {
                Item::Import { path, span, .. } => Some((path.clone(), span.start)),
                _ => None,
            })
            .collect()
    }

    pub fn at(&self, m: usize, offset: u32) -> String {
        locate(&self.modules[m].path, &self.modules[m].source, offset)
    }

    fn load_lib(&mut self, lib: &str) -> Res<()> {
        if self.libs.contains_key(lib) {
            return Ok(());
        }
        self.libs.insert(lib.to_owned(), Vec::new());
        if cfg!(feature = "scalar") {
            return Ok(());
        }
        let sources = stdlib::sources(lib);
        if sources.is_empty() {
            return Ok(());
        }
        for d in stdlib::deps(lib) {
            self.load_bundled(lib, &d)?;
        }
        let mut loaded = Vec::new();
        for s in sources {
            let m = self.load_bundled(lib, &s)?;
            loaded.push((m, s));
        }
        self.libs.insert(lib.to_owned(), loaded);
        Ok(())
    }

    fn load_bundled(
        &mut self,
        lib: &str,
        s: &mikasa_syntax::builtin_catalog::Source,
    ) -> Res<usize> {
        if let Some(m) = self.labels.get(s.label) {
            return Ok(*m);
        }
        let path = PathBuf::from(s.label);
        // Like the host API, `Task::hash` also takes text, and `wait_async` is a wait.
        let module = if s.source.contains("static Task hash(data: Buffer) {") {
            let text = s.source.replace(
                "static Task hash(data: Buffer) {",
                "static Task hash(input: Any) {\n        mut data = input\n        if sync::kind_of(input) == \"str\" { data = Buffer::from(input) }",
            )
            .replace(
                "    TaskResult wait(timeout_ms: int) {",
                "    TaskResult wait_async(timeout_ms: int) {\n        return __mika_task_wait(self.handle,timeout_ms)\n    }\n\n    TaskResult wait(timeout_ms: int) {",
            );
            parse_source(&path, &text, "vm")?
        } else if s.source.contains("for i in 0..size { native_byte_set(") {
            let fast = s
                .source
                .replace("for i in 0..size { native_byte_set(start+i,text.byte_at(i)) }", "__mika_buffer_write(start,text)")
                .replace("for i in 0..size { native_byte_set(at+i,text.byte_at(i)) }", "__mika_buffer_write(at,text)")
                .replace("for i in 0..size { native_byte_set(offset+i,value.byte_at(i)) }", "__mika_buffer_write(offset,value)")
                .replace(
                    "    void truncate(size: int) {",
                    "    void copy_to_address(address: int, index: int, count: int) {\n        __mika_buffer_out(native_service(752,self.handle,index,count,0),address,count)\n    }\n    void copy_from_address(address: int, index: int, count: int) {\n        __mika_buffer_in(native_service(752,self.handle,index,count,0),address,count)\n    }\n    void truncate(size: int) {",
                );
            parse_source(&path, &fast, "vm")?
        } else {
            parse_source(&path, s.source, "vm")?
        };
        let m = self.modules.len();
        self.modules.push(module);
        self.labels.insert(s.label, m);
        self.bundled.insert(m, lib.to_owned());
        for (imp, at) in self.import_paths(m) {
            let raw = imp.trim_start_matches('@');
            let target = mikasa_syntax::builtin_imports::bundled_module(raw)
                .ok_or_else(|| format!("{}: unsupported library import {imp}", self.at(m, at)))?
                .to_owned();
            self.load_lib(&target)?;
            self.imports.insert((m, imp), Target::Lib(target));
        }
        Ok(m)
    }

    /// The symbol `name` exported by library `lib`.
    pub fn lib_sym(&self, lib: &str, name: &str) -> Option<Sym> {
        let full = format!("{lib}::{name}");
        if stdlib::runtime_type(lib, name) {
            return Some(Sym::LibItem(full));
        }
        if let Some(srcs) = self.libs.get(lib) {
            for (m, s) in srcs {
                if stdlib::exports(s, name) && self.own.get(*m).is_some_and(|o| o.contains(name)) {
                    if let Some(sym) = self.modules[*m].scope.get(name) {
                        return Some(sym.clone());
                    }
                }
            }
        }
        crate::rt::known_builtin(&full).then_some(Sym::LibItem(full))
    }

    /// The type alias `name` visible in module `m`, with the module that declares it.
    pub fn alias(&self, m: usize, name: &str) -> Option<(usize, &Type)> {
        if self.aliases.is_empty() {
            return None;
        }
        if let Some(found) = self.visible_aliases.get(&m) {
            let (o, n) = found.get(name)?;
            return self.aliases.get(&(*o, n.clone())).map(|t| (*o, t));
        }
        self.find_alias(m, name)
    }

    fn cache_aliases(&mut self) {
        if self.aliases.is_empty() {
            return;
        }
        let names: HashSet<String> = self.aliases.keys().map(|(_, n)| n.clone()).collect();
        for m in 0..self.modules.len() {
            let mut wanted = names.clone();
            for it in &self.modules[m].items {
                if let Item::Import { kind, .. } = it {
                    wanted.extend(named_items(kind).into_iter().map(|(_, l)| l));
                }
            }
            let mut seen = HashMap::new();
            for n in wanted {
                if let Some((o, t)) = self.find_alias(m, &n) {
                    let key = self
                        .aliases
                        .iter()
                        .find(|((k, _), v)| *k == o && std::ptr::eq(*v, t))
                        .map(|((_, k), _)| k.clone());
                    if let Some(k) = key {
                        seen.insert(n, (o, k));
                    }
                }
            }
            self.visible_aliases.insert(m, seen);
        }
    }

    fn find_alias(&self, m: usize, name: &str) -> Option<(usize, &Type)> {
        if let Some(t) = self.aliases.get(&(m, name.to_owned())) {
            return Some((m, t));
        }
        for it in &self.modules[m].items {
            let Item::Import { kind, path, .. } = it else {
                continue;
            };
            let Some(target) = self.imports.get(&(m, path.clone())) else {
                continue;
            };
            let wanted = match kind {
                ImportKind::Glob | ImportKind::File => Some(name.to_owned()),
                ImportKind::Alias(_) => None,
                _ => named_items(kind)
                    .into_iter()
                    .find(|(_, l)| l == name)
                    .map(|(n, _)| n),
            };
            let Some(w) = wanted else { continue };
            let from: Vec<usize> = match target {
                Target::File(t) => vec![*t],
                Target::Lib(l) => self
                    .libs
                    .get(l)
                    .map(|s| {
                        s.iter()
                            .filter(|(_, s)| stdlib::exports(s, &w))
                            .map(|(i, _)| *i)
                            .collect()
                    })
                    .unwrap_or_default(),
            };
            for f in from {
                if let Some(t) = self.aliases.get(&(f, w.clone())) {
                    return Some((f, t));
                }
            }
        }
        if self.is_bundled(m) {
            return self
                .aliases
                .iter()
                .find(|((o, n), _)| n == name && self.is_bundled(*o))
                .map(|((o, _), t)| (*o, t));
        }
        None
    }

    /// Resolves a module-level name.
    pub fn lookup(&self, m: usize, name: &str) -> Option<Sym> {
        if let Some(s) = self.modules[m].scope.get(name) {
            return Some(s.clone());
        }
        let lib = self.bundled.get(&m)?;
        if let Some(s) = self.family.get(&(lib.clone(), name.to_owned())) {
            return Some(s.clone());
        }
        if let Some(s) = self.shared.get(name) {
            return Some(s.clone());
        }
        let full = format!("{lib}::{name}");
        if crate::rt::known_builtin(&full) {
            return Some(Sym::LibItem(full));
        }
        None
    }

    fn declare(&mut self, _seen: &HashMap<PathBuf, usize>) -> Res<()> {
        self.own = vec![HashSet::new(); self.modules.len()];
        for m in 0..self.modules.len() {
            let items = self.modules[m].items.clone();
            for it in &items {
                match it {
                    Item::TypeAlias { name, value, .. } => {
                        self.aliases.insert((m, name.clone()), value.clone());
                    }
                    Item::Class { name, .. } => self.add_class(m, name),
                    Item::Struct { name, .. } => self.add_class(m, name),
                    Item::InvariantStruct(spec) => self.add_class(m, &spec.name),
                    Item::Enum { name, variants, .. } => {
                        let id = self.enums.len();
                        let mut map = HashMap::new();
                        let mut fields = HashMap::new();
                        for v in variants {
                            let (vn, arity) = variant_parts(v);
                            let vid = self.meta.variants.len() as u32;
                            if let Some((_, f)) = variant_fields(v) {
                                fields.insert(vid, f);
                            }
                            map.insert(vn.clone(), vid);
                            self.meta.variants.push(VariantInfo {
                                owner: name.clone(),
                                name: vn,
                                arity,
                            });
                        }
                        self.enums.push(EnumDef {
                            name: name.clone(),
                            variants: map,
                            fields,
                        });
                        self.define(m, name, Sym::Enum(id));
                    }
                    Item::Impl { target, .. } if self.is_bundled(m) => {
                        let head = target.split('<').next().unwrap_or(target).trim();
                        let declared = items.iter().any(|i| matches!(i, Item::Struct { name, .. } | Item::Class { name, .. } | Item::Enum { name, .. } if name == head));
                        if !declared && self.lookup(m, head).is_none() {
                            self.add_class(m, head);
                        }
                    }
                    Item::Trait { .. } if self.is_bundled(m) => {}
                    Item::Impl {
                        trait_name: Some(name),
                        span,
                        ..
                    } if name == "Drop" => {
                        return Err(format!(
                            "{}: the managed AOT does not run `Drop`",
                            self.at(m, span.start)
                        ));
                    }
                    Item::Impl { target, .. } if !target.contains(" for ") => {}
                    Item::Impl { span, .. } | Item::Trait { span, .. } => {
                        return Err(format!(
                            "{}: traits are not available in the managed AOT profile",
                            self.at(m, span.start)
                        ));
                    }
                    _ => {}
                }
            }
        }
        self.cache_aliases();
        // Imports of types first so signatures resolve.
        for m in 0..self.modules.len() {
            self.bind_imports(m, false)?;
        }
        for m in 0..self.modules.len() {
            let items = self.modules[m].items.clone();
            for it in items {
                match it {
                    Item::Function {
                        name,
                        params,
                        return_type,
                        body,
                        ..
                    }
                    | Item::GenericFunction {
                        name,
                        params,
                        return_type,
                        body,
                        ..
                    } => {
                        let ret = self.ty(m, return_type.as_ref().unwrap_or(&Type::Unit));
                        let id = self.func(m, name.clone(), params, ret, body, None, false, false);
                        self.define(m, &name, Sym::Func(id));
                    }
                    Item::Const {
                        name,
                        ty,
                        value,
                        changes,
                        ..
                    } => {
                        let ty = self.ty(m, &ty);
                        self.add_global(m, name, ty, value, changes);
                    }
                    Item::Stmt(Stmt::Let {
                        name,
                        mutable,
                        ty,
                        value: Some(value),
                        ..
                    }) => {
                        let ty = self.ty(m, ty.as_ref().unwrap_or(&Type::Unknown));
                        self.add_global(m, name, ty, value, mutable);
                    }
                    Item::Stmt(s) => {
                        return Err(format!(
                            "{}: top-level statements other than bindings belong in main",
                            self.at(m, s.span().start)
                        ));
                    }
                    Item::InvariantStruct(spec) => {
                        mikasa_syntax::invariants::validate(&spec)
                            .map_err(|e| format!("{}: {}", self.at(m, e.span.start), e.message))?;
                        let Some(Sym::Class(c)) = self.modules[m].scope.get(&spec.name).cloned()
                        else {
                            unreachable!()
                        };
                        for (f, t) in &spec.fields {
                            let t = match t {
                                mikasa_syntax::invariants::Scalar::Int => Ty::Int,
                                mikasa_syntax::invariants::Scalar::Float => Ty::Float,
                                mikasa_syntax::invariants::Scalar::Bool => Ty::Bool,
                            };
                            self.classes[c].fields.push((f.clone(), t));
                        }
                        self.classes[c].rules = spec.predicates.clone();
                    }
                    Item::Struct { name, fields, .. } => {
                        let Some(Sym::Class(c)) = self.modules[m].scope.get(&name).cloned() else {
                            unreachable!()
                        };
                        for f in fields {
                            let t = self.ty(m, f.ty.as_ref().unwrap_or(&Type::Unknown));
                            self.classes[c].fields.push((f.name, t));
                        }
                    }
                    Item::Impl { target, items, .. } => {
                        let head = target.split('<').next().unwrap_or(&target).trim();
                        let Some(Sym::Class(c)) = self.lookup(m, head) else {
                            if self.is_bundled(m) {
                                continue;
                            }
                            return Err(format!(
                                "`impl {head}`: only structs and classes take methods in the managed AOT profile"
                            ));
                        };
                        for f in items {
                            if let Item::Function {
                                name,
                                params,
                                return_type,
                                body,
                                ..
                            } = f
                            {
                                let ret = self.ty(m, return_type.as_ref().unwrap_or(&Type::Unit));
                                let method =
                                    params.first().is_some_and(|p| p.name.ends_with("self"));
                                let params: Vec<Param> = params
                                    .into_iter()
                                    .filter(|p| !p.name.ends_with("self"))
                                    .collect();
                                let owner = self.classes[c].name.clone();
                                let id = self.func(
                                    m,
                                    format!("{owner}::{name}"),
                                    params,
                                    ret,
                                    body,
                                    Some(c),
                                    method,
                                    false,
                                );
                                if method {
                                    self.classes[c].methods.insert(name, id);
                                } else {
                                    self.classes[c].statics.insert(name, id);
                                }
                            }
                        }
                    }
                    Item::Class { name, members, .. } => {
                        let Some(Sym::Class(c)) = self.modules[m].scope.get(&name).cloned() else {
                            unreachable!()
                        };
                        for mem in members {
                            match mem {
                                ClassMember::Field(f) => {
                                    let t = self.ty(m, f.ty.as_ref().unwrap_or(&Type::Unknown));
                                    self.classes[c].fields.push((f.name, t));
                                }
                                ClassMember::Constructor { params, body, .. } => {
                                    let id = self.func(
                                        m,
                                        format!("{name}::new"),
                                        params,
                                        Ty::Class(c),
                                        body,
                                        Some(c),
                                        false,
                                        true,
                                    );
                                    self.classes[c].ctor = Some(id);
                                }
                                ClassMember::Method {
                                    name: mn,
                                    params,
                                    return_type,
                                    body,
                                    ..
                                } => {
                                    let ret =
                                        self.ty(m, return_type.as_ref().unwrap_or(&Type::Unit));
                                    let is_static = mn.starts_with("__static_");
                                    let mn = mn.trim_start_matches("__static_").to_owned();
                                    let params: Vec<Param> = params
                                        .into_iter()
                                        .filter(|p| !p.name.ends_with("self"))
                                        .collect();
                                    let id = self.func(
                                        m,
                                        format!("{name}::{mn}"),
                                        params,
                                        ret,
                                        body,
                                        Some(c),
                                        !is_static,
                                        false,
                                    );
                                    if is_static {
                                        self.classes[c].statics.insert(mn, id);
                                    } else {
                                        self.classes[c].methods.insert(mn, id);
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        for m in 0..self.modules.len() {
            self.bind_imports(m, true)?;
        }
        self.meta.globals = self.globals.len() as u32;
        Ok(())
    }

    fn bind_imports(&mut self, m: usize, last: bool) -> Res<()> {
        let items: Vec<_> = self.modules[m]
            .items
            .iter()
            .filter_map(|it| match it {
                Item::Import { kind, path, span } => Some((kind.clone(), path.clone(), span.start)),
                _ => None,
            })
            .collect();
        for (kind, path, at) in items {
            let Some(target) = self.imports.get(&(m, path.clone())).cloned() else {
                continue;
            };
            match target {
                Target::Lib(lib) => match &kind {
                    ImportKind::Alias(a) => {
                        self.modules[m]
                            .scope
                            .insert(a.clone(), Sym::Lib(lib.clone()));
                    }
                    ImportKind::Glob | ImportKind::File => {
                        if last {
                            let names = self.lib_names(&lib);
                            for n in names {
                                if let Some(s) = self.lib_sym(&lib, &n) {
                                    self.modules[m].scope.entry(n).or_insert(s);
                                }
                            }
                        }
                    }
                    _ => {
                        for (n, local) in named_items(&kind) {
                            if n == "self" {
                                let src = &self.modules[m].source;
                                let written = src
                                    .get(at as usize..)
                                    .and_then(|s| s.split("from").nth(1))
                                    .and_then(|s| s.split_whitespace().next())
                                    .map(|s| {
                                        s.trim_start_matches('@').trim_end_matches(';').to_owned()
                                    });
                                if let Some(w) = written {
                                    self.modules[m].scope.insert(w, Sym::Lib(lib.clone()));
                                }
                                self.modules[m]
                                    .scope
                                    .insert(lib.clone(), Sym::Lib(lib.clone()));
                                continue;
                            }
                            match self.lib_sym(&lib, &n) {
                                Some(s) => {
                                    self.modules[m].scope.insert(local, s);
                                }
                                None if self.alias(m, &local).is_some() => {}
                                None if last => {
                                    let why = mikasa_syntax::builtin_catalog::get(&lib)
                                            .and_then(|l| l.missing_export(&n))
                                            .unwrap_or_else(|| format!("`{n}` of {lib} is not available in the managed AOT profile"));
                                    return Err(format!("{}: {why}", self.at(m, at)));
                                }
                                None => {}
                            }
                        }
                    }
                },
                Target::File(t) => match &kind {
                    ImportKind::Alias(a) => {
                        self.modules[m].scope.insert(a.clone(), Sym::Module(t));
                    }
                    ImportKind::Glob | ImportKind::File => {
                        let all: Vec<_> = self.own[t]
                            .iter()
                            .filter_map(|k| {
                                self.modules[t].scope.get(k).map(|v| (k.clone(), v.clone()))
                            })
                            .collect();
                        for (k, v) in all {
                            self.modules[m].scope.entry(k).or_insert(v);
                        }
                    }
                    _ => {
                        for (n, local) in named_items(&kind) {
                            if n == "self" {
                                let stem = self.modules[t]
                                    .path
                                    .file_stem()
                                    .map(|s| s.to_string_lossy().into_owned())
                                    .unwrap_or_default();
                                self.modules[m].scope.insert(stem, Sym::Module(t));
                                continue;
                            }
                            match self.modules[t].scope.get(&n).cloned() {
                                Some(s) => {
                                    self.modules[m].scope.insert(local, s);
                                }
                                None if self.aliases.contains_key(&(t, n.clone())) => {}
                                None if last => {
                                    return Err(format!("{}: {path} has no {n}", self.at(m, at)))
                                }
                                None => {}
                            }
                        }
                    }
                },
            }
        }
        Ok(())
    }

    fn lib_names(&self, lib: &str) -> Vec<String> {
        let mut out: Vec<String> = mikasa_syntax::builtin_catalog::get(lib)
            .map(|l| l.symbols.keys().cloned().collect())
            .unwrap_or_default();
        if let Some(srcs) = self.libs.get(lib) {
            for (m, s) in srcs {
                out.extend(
                    self.own[*m]
                        .iter()
                        .filter(|n| stdlib::exports(s, n))
                        .cloned(),
                );
            }
        }
        out
    }

    fn define(&mut self, m: usize, name: &str, s: Sym) {
        self.own[m].insert(name.to_owned());
        if let Some(lib) = self.bundled.get(&m) {
            self.family
                .entry((lib.clone(), name.to_owned()))
                .or_insert_with(|| s.clone());
            self.shared
                .entry(name.to_owned())
                .or_insert_with(|| s.clone());
        }
        self.modules[m].scope.insert(name.to_owned(), s);
    }

    fn add_class(&mut self, m: usize, name: &str) {
        let id = self.classes.len();
        self.classes.push(Class {
            name: name.to_owned(),
            module: m,
            fields: Vec::new(),
            methods: HashMap::new(),
            statics: HashMap::new(),
            ctor: None,
            rules: Vec::new(),
        });
        self.define(m, name, Sym::Class(id));
    }

    fn add_global(&mut self, m: usize, name: String, ty: Ty, value: Expr, changes: bool) {
        let id = self.globals.len();
        let init = self.asm.label();
        self.globals.push(Global {
            name: name.clone(),
            module: m,
            ty,
            value,
            changes,
            init,
        });
        self.define(m, &name, Sym::Global(id));
    }

    #[allow(clippy::too_many_arguments)]
    fn func(
        &mut self,
        module: usize,
        name: String,
        params: Vec<Param>,
        ret: Ty,
        body: Block,
        owner: Option<usize>,
        method: bool,
        ctor: bool,
    ) -> usize {
        let label = self.asm.label();
        self.funcs.push(Func {
            name,
            module,
            params,
            ret,
            body,
            owner,
            method,
            ctor,
            label,
        });
        self.funcs.len() - 1
    }

    pub fn ty(&self, m: usize, t: &Type) -> Ty {
        ty::resolve(self, m, t)
    }

    pub fn name_id(&mut self, n: &str) -> u32 {
        if let Some(i) = self.names.get(n) {
            return *i;
        }
        let i = self.meta.names.len() as u32;
        self.meta.names.push(n.to_owned());
        self.names.insert(n.to_owned(), i);
        i
    }

    pub fn builtin_id(&mut self, n: &str) -> Option<u32> {
        if let Some(i) = self.builtins.get(n) {
            return Some(*i);
        }
        if !crate::rt::known_builtin(n) {
            return None;
        }
        let i = self.meta.builtins.len() as u32;
        self.meta.builtins.push(n.to_owned());
        self.builtins.insert(n.to_owned(), i);
        Some(i)
    }

    pub fn const_id(&mut self, c: Const) -> u32 {
        let k = format!("{c:?}");
        if let Some(i) = self.consts.get(&k) {
            return *i;
        }
        let i = self.meta.consts.len() as u32;
        self.meta.consts.push(c);
        self.consts.insert(k, i);
        i
    }
}

/// Free-standing statements of an entry module without `main` become its body.
fn wrap_script(items: &mut Vec<Item>) {
    let has_main = items
        .iter()
        .any(|i| matches!(i, Item::Function { name, .. } if name == "main"));
    let script = items
        .iter()
        .any(|i| matches!(i, Item::Stmt(s) if !matches!(s, Stmt::Let { .. })));
    if has_main || !script {
        return;
    }
    let mut stmts = Vec::new();
    items.retain(|i| match i {
        Item::Stmt(s) => {
            stmts.push(s.clone());
            false
        }
        _ => true,
    });
    let span = stmts[0].span();
    items.push(Item::Function {
        name: "main".into(),
        params: Vec::new(),
        return_type: None,
        is_unsafe: false,
        body: Block {
            stmts,
            tail: None,
            span,
        },
        span,
    });
}

pub fn compile(entry: &Path, tests: bool) -> Res<(Vec<u8>, Meta)> {
    let (c, meta) = lower(entry, tests, false)?;
    Ok((c.asm.finish(), meta))
}

/// The program as LLVM IR. Code offsets in the metadata index `@mikasa_funcs`.
/// The IR, its metadata, and whether the program runs on the lean runtime.
pub fn compile_llvm(entry: &Path, tests: bool) -> Res<(String, Meta, bool)> {
    let (c, meta) = lower(entry, tests, true)?;
    let a = &c.asm;
    let kernels: Vec<usize> = a.kernels.iter().map(|k| k.2).collect();
    #[cfg(not(feature = "scalar"))]
    let twins = fastint::twins(&c.funcs, |f| f.ret == ty::Ty::Int);
    #[cfg(feature = "scalar")]
    let twins = llvm::Twins::default();
    let mut ir = llvm::emit(&a.ins, &a.frames, &a.table.borrow(), &kernels, &twins)?;
    ir.push_str(&a.kernel_assembly());
    // The lean runtime links no native service: it serves only programs that
    // import no library and call none of the host's builtins, C functions included.
    let lean = c.libs.is_empty()
        && meta.classes.iter().all(|class| class.rules.is_empty())
        && meta
            .builtins
            .iter()
            .all(|n| crate::rt::linked_for_lean(n))
        && !meta.builtins.iter().any(|name| {
            name.starts_with("__mika_")
                || name.starts_with("native_")
                || crate::rt::host::linked(name).is_some()
        });
    Ok((ir, meta, lean))
}

fn lower(entry: &Path, tests: bool, llvm: bool) -> Res<(Compiler, Meta)> {
    let mut c = Compiler::new();
    c.asm.llvm = llvm;
    let mut seen = HashMap::new();
    let root = c.load(entry, &mut seen)?;
    if !tests {
        wrap_script(&mut c.modules[root].items);
    }
    c.declare(&seen)?;
    let start = c.asm.label();
    entry::emit(&mut c, root, start, tests)?;
    #[cfg(feature = "scalar")]
    {
        for f in 0..c.funcs.len() {
            scalar::function(&mut c, f)?;
        }
        if !c.globals.is_empty() || !c.classes.is_empty() {
            return Err("scalar AOT does not support globals or classes".into());
        }
    }
    #[cfg(not(feature = "scalar"))]
    gen::program(&mut c)?;
    for i in 0..c.classes.len() {
        let methods: Vec<(String, usize)> = c.classes[i]
            .methods
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        let bound: Vec<(String, usize)> = methods
            .into_iter()
            .filter(|(_, f)| c.asm.bound(c.funcs[*f].label))
            .collect();
        let methods = bound
            .into_iter()
            .map(|(k, f)| {
                let at = c.asm.at(c.funcs[f].label) as u32;
                (c.name_id(&k), at)
            })
            .collect();
        let cl = &c.classes[i];
        c.meta.classes.push(ClassInfo {
            name: cl.name.clone(),
            fields: cl.fields.iter().map(|f| f.0.clone()).collect(),
            defaults: cl.fields.iter().map(|f| f.1.default()).collect(),
            rules: cl.rules.clone(),
            methods,
        });
    }
    // Function values were recorded by index.
    for k in &mut c.meta.consts {
        if let Const::Func(i) = k {
            *i = c.asm.at(c.funcs[*i as usize].label) as u32;
        }
    }
    c.meta.entry = c.asm.at(start) as u32;
    c.meta.tests = tests;
    c.meta.funcs = c
        .funcs
        .iter()
        .filter(|f| c.asm.bound(f.label))
        .map(|f| (c.asm.at(f.label) as u32, f.name.clone()))
        .collect();
    let meta = std::mem::take(&mut c.meta);
    Ok((c, meta))
}

#[cfg(all(test, not(feature = "scalar")))]
mod library_tests {
    use super::*;

    #[test]
    fn bundled_libraries_compile() {
        let mut seen = HashSet::new();
        let mut failures = Vec::new();
        for name in mikasa_syntax::builtin_imports::reserved_names() {
            let lib = mikasa_syntax::builtin_imports::resolve(&name)
                .unwrap()
                .to_owned();
            if !seen.insert(lib.clone()) || matches!(lib.as_str(), "pqc" | "reflect") {
                continue;
            }
            let mut c = Compiler::new();
            if let Err(e) = c.load_lib(&lib).and_then(|_| c.declare(&HashMap::new())) {
                failures.push(format!("{name}: {e}"));
                continue;
            }
            if let Some(l) = mikasa_syntax::builtin_catalog::get(&lib) {
                let missing: Vec<&str> = l
                    .symbols
                    .keys()
                    .filter(|s| {
                        c.lib_sym(&lib, s).is_none() && !c.aliases.keys().any(|(_, a)| a == *s)
                    })
                    .filter(|s| {
                        !(lib == "native_c" && l.symbols[*s].rust)
                            && !(lib == "http_guarded" && *s == "HttpTextResponse")
                            && !(lib == "sync" && matches!(s.as_str(), "get" | "set" | "wait"))
                            && !s.ends_with("_stream")
                    })
                    .map(String::as_str)
                    .collect();
                if !missing.is_empty() {
                    failures.push(format!("{name} lacks {}", missing.join(", ")));
                }
            }
            for e in gen::every_function(&mut c) {
                failures.push(format!("{name}: {e}"));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
