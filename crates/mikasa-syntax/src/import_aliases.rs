//! Named aliases are proper source bindings. Astra's existing loader merges
//! modules into a flat execution namespace; resolve each file's aliases before
//! merging, never substitute arbitrary text, member names, or string literals.
use crate::{
    ast::Span,
    expr::{Block, Expr, ExprKind, Literal, Pattern, Stmt, StrPart, Type},
    program::{ClassMember, ImportKind, Item, Param, Program, ProgramError},
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};
use std::collections::{BTreeMap, BTreeSet};

pub fn declaration_name(item: &Item) -> Option<(&str, Span)> {
    match item {
        Item::Function { name, span, .. }
        | Item::GenericFunction { name, span, .. }
        | Item::TypeAlias { name, span, .. }
        | Item::Const { name, span, .. }
        | Item::Struct { name, span, .. }
        | Item::Class { name, span, .. }
        | Item::Enum { name, span, .. }
        | Item::Trait { name, span, .. } => Some((name, *span)),
        Item::InvariantStruct(spec) => Some((&spec.name, spec.span)),
        _ => None,
    }
}
fn error(span: Span, message: impl Into<String>) -> ProgramError {
    ProgramError {
        span,
        message: message.into(),
    }
}

pub fn validate(program: &mut Program) {
    let names: BTreeSet<_> = program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Import {
                kind: ImportKind::AliasedItems(names),
                ..
            } => Some(
                names
                    .iter()
                    .filter(|b| b.alias.is_some())
                    .map(|b| b.local()),
            ),
            _ => None,
        })
        .flatten()
        .collect();
    if names.is_empty() {
        return;
    }
    let mut seen = BTreeSet::new();
    for item in &program.items {
        if let Some((name, span)) = declaration_name(item) {
            if names.contains(name) {
                program.errors.push(error(
                    span,
                    format!("named import alias {name:?} conflicts with a declaration"),
                ));
            }
        }
        if let Item::Stmt(Stmt::Let { name, span, .. }) = item {
            if names.contains(name.as_str()) {
                program.errors.push(error(
                    *span,
                    format!("named import alias {name:?} conflicts with a global binding"),
                ));
            }
        }
        if let Item::Import {
            kind, path, span, ..
        } = item
        {
            if let ImportKind::AliasedItems(bindings) = kind {
                if let Some(lib) =
                    crate::builtin_catalog::get(path).filter(|lib| lib.closed_exports)
                {
                    for binding in bindings {
                        if let Some(message) = lib.missing_export(&binding.name) {
                            program
                                .errors
                                .push(error(*span, format!("{message} in {path:?}")));
                        }
                    }
                }
            }
            let locals: Vec<&str> = match kind {
                ImportKind::Alias(a) => vec![a],
                ImportKind::Items(names) => names.iter().map(String::as_str).collect(),
                ImportKind::AliasedItems(names) => names.iter().map(|b| b.local()).collect(),
                _ => vec![],
            };
            for local in locals {
                if names.contains(local) && !seen.insert(local) {
                    program.errors.push(error(
                        *span,
                        format!("duplicate named import alias {local:?}"),
                    ));
                }
                if names.contains(local) && reserved_binding(local) {
                    program.errors.push(error(
                        *span,
                        format!("named import alias {local:?} is a reserved language binding"),
                    ));
                }
            }
        }
    }
}

fn reserved_binding(name: &str) -> bool {
    matches!(
        name,
        "main"
            | "println"
            | "print"
            | "eprintln"
            | "eprint"
            | "dbg"
            | "panic"
            | "unreachable"
            | "Some"
            | "None"
            | "Ok"
            | "Err"
            | "vec"
            | "format"
            | "assert"
            | "assert_eq"
            | "assert_ne"
            | "int"
            | "float"
            | "bool"
            | "str"
            | "string"
            | "void"
            | "i32"
            | "i64"
            | "f32"
            | "f64"
            | "usize"
            | "Vec"
            | "Option"
            | "Result"
            | "String"
    ) || name.starts_with("native_")
        || name.starts_with("__mika")
}

/// `import js from @json` followed by `js.parse(text)`: bring in each
/// member the file uses and call it by its own name.
fn lower_module_aliases(program: &mut Program) {
    let mut modules = BTreeMap::<String, String>::new();
    for item in &program.items {
        if let Item::Import {
            kind: ImportKind::Alias(alias),
            path,
            ..
        } = item
        {
            let module = path.trim_matches(['\'', '"']);
            let module = module.strip_prefix('@').unwrap_or(module);
            // Checked reflection reads `reflect::of` itself.
            if module == "reflect" || module.is_empty() {
                continue;
            }
            if crate::builtin_imports::bundled_module(module).is_some()
                && crate::builtin_catalog::get(module).is_some()
            {
                modules.insert(alias.clone(), module.to_owned());
            }
        }
    }
    if modules.is_empty() {
        return;
    }
    let tokens: Vec<_> = Tokenizer::source_tokens(&program.source)
        .map(|(token, _)| token)
        .filter(|t| {
            !matches!(
                t.kind,
                TokenKind::Whitespace | TokenKind::Comment | TokenKind::DocComment
            )
        })
        .collect();
    let mut used = BTreeMap::<String, BTreeSet<String>>::new();
    let word = |s: &str| !s.is_empty() && s.chars().all(|c| c == '_' || c.is_alphanumeric());
    for (i, token) in tokens.iter().enumerate() {
        if matches!(
            token.kind,
            TokenKind::String | TokenKind::InterpolatedString
        ) {
            for (alias, module) in &modules {
                let needle = format!("{alias}::");
                for (at, _) in token.value.match_indices(&needle) {
                    let before = token.value[..at].chars().next_back();
                    if before.is_some_and(|c| c == '_' || c.is_alphanumeric() || c == ':') {
                        continue;
                    }
                    let member: String = token.value[at + needle.len()..]
                        .chars()
                        .take_while(|c| *c == '_' || c.is_alphanumeric())
                        .collect();
                    if crate::builtin_catalog::get(module)
                        .is_some_and(|lib| lib.symbols.contains_key(&member))
                    {
                        used.entry(alias.clone()).or_default().insert(member);
                    }
                }
            }
            continue;
        }
        if i > 0 && matches!(tokens[i - 1].value.as_str(), "::" | ".") {
            continue;
        }
        if modules.contains_key(&token.value) {
            if let (Some(sep), Some(member)) = (tokens.get(i + 1), tokens.get(i + 2)) {
                if sep.value == "::" && word(&member.value) {
                    used.entry(token.value.clone())
                        .or_default()
                        .insert(member.value.clone());
                }
            }
        } else if let Some((head, rest)) = token.value.split_once("::") {
            let member = rest.split("::").next().unwrap_or(rest);
            if modules.contains_key(head) && word(member) {
                used.entry(head.to_owned())
                    .or_default()
                    .insert(member.to_owned());
            }
        }
    }
    for (alias, members) in used.iter_mut() {
        let lib = crate::builtin_catalog::get(&modules[alias]);
        members.retain(|member| lib.is_some_and(|lib| lib.symbols.contains_key(member)));
    }
    used.retain(|_, members| !members.is_empty());
    let mut names = BTreeMap::new();
    let mut owners = BTreeMap::<String, String>::new();
    let mut errors = Vec::new();
    for item in &program.items {
        if let Item::Import {
            kind: ImportKind::Items(imported),
            path,
            ..
        } = item
        {
            for name in imported {
                owners.insert(name.clone(), path.trim_matches(['\'', '"']).to_owned());
            }
        }
    }
    let mut visibility = None;
    let mut renamed = BTreeMap::new();
    for (alias, members) in &used {
        let module = &modules[alias];
        for member in members {
            if let Some((_, span)) = program
                .items
                .iter()
                .filter_map(declaration_name)
                .find(|(name, _)| name == member)
            {
                let private_function = member != "main"
                    && program.items.iter().any(|item| {
                        matches!(item, Item::Function { name, .. } | Item::GenericFunction { name, .. } if name == member)
                    })
                    && visibility
                        .get_or_insert_with(|| crate::visibility::scan_program(program))
                        .is_private(member);
                if private_function {
                    renamed.insert(member.clone(), format!("__mika_local_{member}"));
                } else {
                    errors.push(error(
                        span,
                        format!(
                            "{alias}.{member} conflicts with a declaration in Astra's flat namespace"
                        ),
                    ));
                }
            }
            match owners.get(member) {
                Some(prior) if prior != module => errors.push(error(
                    Span::new(0, 0),
                    format!("Astra cannot flatten {member:?} from both {prior:?} and {module:?}"),
                )),
                _ => {
                    owners.insert(member.clone(), module.clone());
                }
            }
            names.insert(format!("{alias}::{member}"), member.clone());
        }
    }
    if !errors.is_empty() {
        program.errors.extend(errors);
        return;
    }
    for item in &mut program.items {
        if let Item::Import {
            kind: kind @ ImportKind::Alias(_),
            ..
        } = item
        {
            if let ImportKind::Alias(alias) = kind {
                if let Some(members) = used.get(alias) {
                    *kind = ImportKind::Items(members.iter().cloned().collect());
                }
            }
        }
    }
    lower_module_privates(program, &renamed);
    lower_module_privates(program, &names);
}

pub fn lower_flat(program: &mut Program) {
    if !program.errors.is_empty() {
        return;
    }
    lower_module_aliases(program);
    let mut aliases = BTreeMap::<String, String>::new();
    let mut targets = BTreeSet::<String>::new();
    let mut counts = BTreeMap::<String, (String, Span)>::new();
    let mut errors = Vec::new();
    for item in &program.items {
        if let Item::Import {
            kind: ImportKind::AliasedItems(bindings),
            ..
        } = item
        {
            for b in bindings.iter().filter(|b| b.alias.is_some()) {
                let local = b.local();
                targets.insert(b.name.clone());
                if local != b.name {
                    aliases.insert(local.to_owned(), b.name.to_owned());
                }
            }
        }
    }
    if targets.is_empty() {
        return;
    }
    for item in &program.items {
        if let Some((name, span)) = declaration_name(item) {
            if targets.contains(name) {
                errors.push(error(span,format!("aliased import of {name:?} conflicts with a declaration in Astra's flat namespace")));
            }
        }
        if let Item::Stmt(Stmt::Let { name, span, .. }) = item {
            if targets.contains(name.as_str()) {
                errors.push(error(*span, format!("aliased import of {name:?} conflicts with a global binding in Astra's flat namespace")));
            }
        }
        if let Item::Import { kind, path, span } = item {
            let sources: Vec<&str> = match kind {
                ImportKind::Items(names) => names.iter().map(String::as_str).collect(),
                ImportKind::AliasedItems(names) => names.iter().map(|b| b.name.as_str()).collect(),
                _ => vec![],
            };
            for source in sources {
                if !targets.contains(source) {
                    continue;
                }
                if let Some((prior, _)) = counts.get(source) {
                    if prior != path {
                        errors.push(error(*span,format!("Astra cannot flatten aliased export {source:?} from both {prior:?} and {path:?}")));
                    }
                } else {
                    counts.insert(source.to_owned(), (path.clone(), *span));
                }
            }
        }
    }
    if !errors.is_empty() {
        program.errors.extend(errors);
        return;
    }
    let mut seen = BTreeSet::new();
    program.items.retain_mut(|item| {
        if let Item::Import { kind, path, .. } = item {
            if let ImportKind::AliasedItems(bindings) = kind {
                *kind = ImportKind::Items(bindings.iter().map(|b| b.name.clone()).collect());
            }
            if let ImportKind::Items(names) = kind {
                let had = !names.is_empty();
                names.retain(|name| {
                    !targets.contains(name) || seen.insert((path.clone(), name.clone()))
                });
                return !had || !names.is_empty();
            }
        }
        true
    });
    if aliases.is_empty() {
        return;
    }
    let mut walker = Walker {
        aliases: &aliases,
        members: None,
        statics: BTreeSet::new(),
        errors: Vec::new(),
        statics: BTreeSet::new(),
    };
    let mut global_scope = BTreeSet::new();
    for item in &mut program.items {
        walker.item(item, &mut global_scope);
    }
    program.errors.extend(walker.errors);
}

/// Rename private declarations and their local references before Astra merges
/// an imported module into the flat execution namespace. Reuse the same
/// scope-aware AST walker as named aliases; never rewrite arbitrary text.
pub fn lower_module_privates(program: &mut Program, names: &BTreeMap<String, String>) {
    if names.is_empty() {
        return;
    }
    let statics = program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Const {
                name,
                changes: true,
                ..
            } if names.contains_key(name) => Some(name.clone()),
            _ => None,
        })
        .collect();
    let mut walker = Walker {
        aliases: names,
        members: None,
        statics,
        errors: Vec::new(),
        statics: program
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Const {
                    name,
                    changes: true,
                    ..
                } if names.contains_key(name) => Some(name.clone()),
                _ => None,
            })
            .collect(),
    };
    let mut globals = BTreeSet::new();
    for item in &mut program.items {
        walker.item(item, &mut globals);
        let name = match item {
            Item::Function { name, .. }
            | Item::GenericFunction { name, .. }
            | Item::TypeAlias { name, .. }
            | Item::Const { name, .. }
            | Item::Struct { name, .. }
            | Item::Class { name, .. }
            | Item::Enum { name, .. }
            | Item::Trait { name, .. } => Some(name),
            Item::InvariantStruct(spec) => Some(&mut spec.name),
            _ => None,
        };
        if let Some(name) = name {
            if let Some(internal) = names.get(name) {
                *name = internal.clone();
            }
        }
    }
    program.errors.extend(walker.errors);
}

/// Give members, fields of literals and the last part of paths the name `rename` answers.
pub(crate) fn rename_members<'a>(
    program: &mut Program,
    rename: &'a dyn Fn(&str) -> Option<&'static str>,
) {
    let aliases = BTreeMap::new();
    let mut walker = Walker {
        aliases: &aliases,
        members: Some(rename),
        statics: BTreeSet::new(),
        errors: Vec::new(),
        statics: BTreeSet::new(),
    };
    let mut globals = BTreeSet::new();
    for item in &mut program.items {
        walker.item(item, &mut globals);
    }
}

type Scope = BTreeSet<String>;
type Rename<'a> = &'a dyn Fn(&str) -> Option<&'static str>;
struct Walker<'a> {
    aliases: &'a BTreeMap<String, String>,
    members: Option<Rename<'a>>,
    /// Statics of the module being renamed; `NAME = value` assigns to them.
    statics: BTreeSet<String>,
    errors: Vec<ProgramError>,
    /// Renamed `static mut` items: a plain assignment to one writes that item.
    statics: BTreeSet<String>,
}
impl Walker<'_> {
    fn member(&self, name: &mut String) {
        if let Some(new) = self.members.and_then(|rename| rename(name)) {
            *name = new.to_owned();
        }
    }
    fn rename(&mut self, name: &mut String, scope: &Scope, span: Span) {
        if scope.contains(name) {
            return;
        }
        if let Some(actual) = self.aliases.get(name) {
            if scope.contains(actual) {
                self.errors.push(error(span,format!("alias {name:?} resolves to {actual:?}, shadowed by a local binding in Astra; rename that binding")));
            } else {
                *name = actual.clone();
            }
        }
    }
    /// `llm::Kind`, when `llm` is a module imported as `self`: the name it has here.
    fn qualified(&self, head: &str, tail: &str) -> Option<&String> {
        self.aliases.get(&format!("{head}::{tail}"))
    }
    /// Takes the module off the front of a `::` path.
    fn path(&self, segments: &mut Vec<String>) {
        if let [head, tail, ..] = segments.as_slice() {
            if let Some(actual) = self.qualified(head, tail) {
                segments.splice(..2, [actual.clone()]);
            }
        }
    }
    fn type_name(&self, name: &mut String) {
        if name.contains("::") {
            // Longest runs of `word::word` in the text of a type.
            let mut from = 0;
            while let Some(at) = name[from..].find("::").map(|at| at + from) {
                let word = |c: char| c == '_' || c.is_alphanumeric();
                let head = name[..at].trim_end_matches(word).len();
                let rest = &name[at + 2..];
                let tail = at + 2 + rest.find(|c| !word(c)).unwrap_or(rest.len());
                let inner = name[..head].ends_with("::");
                match self.qualified(&name[head..at], &name[at + 2..tail]) {
                    Some(actual) if !inner => {
                        from = head + actual.len();
                        name.replace_range(head..tail, actual);
                    }
                    _ => from = at + 2,
                }
            }
        }
        // Type names may include references or qualified spellings. Replace
        // only whole identifiers in a type position, not value/member tokens.
        let mut out = String::new();
        let mut start = None;
        for (i, c) in name
            .char_indices()
            .chain(std::iter::once((name.len(), ' ')))
        {
            if c == '_' || c.is_alphanumeric() {
                start.get_or_insert(i);
            } else {
                if let Some(s) = start.take() {
                    let word = &name[s..i];
                    let prefix = name[..s].trim_end();
                    let suffix = name[i..].trim_start();
                    if prefix.ends_with("::")
                        || prefix.ends_with('\'')
                        || (suffix.starts_with(':') && !suffix.starts_with("::"))
                    {
                        out.push_str(word);
                    } else {
                        out.push_str(self.aliases.get(word).map_or(word, String::as_str));
                    }
                }
                if i < name.len() {
                    out.push(c);
                }
            }
        }
        *name = out;
    }
    fn ty(&self, ty: &mut Type) {
        match ty {
            Type::Named(name, args) => {
                self.type_name(name);
                for a in args {
                    self.ty(a);
                }
            }
            Type::Option(inner) | Type::Vec(inner) => self.ty(inner),
            Type::Fn(args, result) => {
                for a in args {
                    self.ty(a);
                }
                self.ty(result);
            }
            _ => {}
        }
    }
    fn optional_ty(&self, ty: &mut Option<Type>) {
        if let Some(ty) = ty {
            self.ty(ty);
        }
    }
    fn params(&self, params: &mut [Param], scope: &mut Scope) {
        for p in params {
            self.optional_ty(&mut p.ty);
            scope.insert(p.name.clone());
        }
    }
    fn generic_shadow(&mut self, raw: &str, span: Span) {
        let words = raw.trim_matches(['<', '>']).split(',');
        for word in words {
            let parameter = word
                .trim()
                .split([':', '='])
                .next()
                .unwrap_or_default()
                .trim();
            if self.aliases.contains_key(parameter) {
                self.errors.push(error(
                    span,
                    format!(
                        "generic parameter {parameter:?} shadows a named import alias in Astra"
                    ),
                ));
            }
        }
    }
    fn item(&mut self, item: &mut Item, globals: &mut Scope) {
        match item {
            Item::Function {
                params,
                return_type,
                body,
                ..
            } => {
                let mut scope = globals.clone();
                self.params(params, &mut scope);
                self.optional_ty(return_type);
                self.block(body, &mut scope);
            }
            Item::GenericFunction {
                type_params,
                params,
                return_type,
                body,
                span,
                ..
            } => {
                self.generic_shadow(type_params, *span);
                let mut scope = globals.clone();
                self.params(params, &mut scope);
                self.optional_ty(return_type);
                self.block(body, &mut scope);
            }
            Item::Struct {
                generics,
                fields,
                span,
                ..
            } => {
                if let Some(generics) = generics {
                    self.generic_shadow(generics, *span);
                }
                for f in fields {
                    self.optional_ty(&mut f.ty);
                }
            }
            Item::TypeAlias {
                type_params,
                value,
                span,
                ..
            } => {
                if let Some(g) = type_params {
                    self.generic_shadow(g, *span);
                }
                self.ty(value);
            }
            Item::Class { members, .. } => {
                for member in members {
                    match member {
                        ClassMember::Field(f) => self.optional_ty(&mut f.ty),
                        ClassMember::Constructor { params, body, .. } => {
                            let mut scope = globals.clone();
                            scope.insert("self".into());
                            self.params(params, &mut scope);
                            self.block(body, &mut scope);
                        }
                        ClassMember::Method {
                            params,
                            return_type,
                            body,
                            ..
                        } => {
                            let mut scope = globals.clone();
                            scope.insert("self".into());
                            self.params(params, &mut scope);
                            self.optional_ty(return_type);
                            self.block(body, &mut scope);
                        }
                    }
                }
            }
            Item::Impl {
                trait_name,
                target,
                items,
                ..
            } => {
                if let Some(tr) = trait_name {
                    self.type_name(tr);
                }
                self.type_name(target);
                for child in items {
                    self.item(child, globals);
                }
            }
            Item::Trait { items, .. } => {
                for child in items {
                    self.item(child, globals);
                }
            }
            Item::Enum { variants, .. } => {
                for variant in variants {
                    // The variant name is a declaration, not a type use.
                    if let Some(at) = variant.find(['(', '{']) {
                        let mut payload = variant[at..].to_owned();
                        self.type_name(&mut payload);
                        variant.truncate(at);
                        variant.push_str(&payload);
                    }
                }
            }
            Item::InvariantStruct(spec) => {
                let mut scope = globals.clone();
                scope.extend(spec.fields.iter().map(|(name, _)| name.clone()));
                for predicate in &mut spec.predicates {
                    self.expr(predicate, &scope);
                }
            }
            Item::Test { body, .. } => self.block(body, &mut globals.clone()),
            Item::Stmt(stmt) => self.stmt(stmt, globals),
            Item::Const { ty, value, .. } => {
                self.ty(ty);
                self.expr(value, globals);
            }
            Item::Import { .. } => {}
        }
    }
    fn variant_path(&self, name: &mut String) {
        let mut segments = name.split("::").map(str::to_owned).collect::<Vec<_>>();
        if segments.len() > 2 {
            self.path(&mut segments);
            *name = segments.join("::");
        }
    }
    fn pattern(&self, pattern: &mut Pattern, scope: &mut Scope) {
        match pattern {
            Pattern::Ident(name) => {
                scope.insert(name.clone());
            }
            Pattern::TupleStruct { name, elems } => {
                self.variant_path(name);
                if let Some((head, tail)) = name.split_once("::") {
                    if let Some(actual) = self.aliases.get(head) {
                        *name = format!("{actual}::{tail}");
                    }
                } else if let Some(actual) = self.aliases.get(name) {
                    *name = actual.clone();
                }
                for p in elems {
                    self.pattern(p, scope);
                }
            }
            Pattern::Or(elems) | Pattern::Tuple(elems) => {
                for p in elems {
                    self.pattern(p, scope);
                }
            }
            Pattern::Bind(name, p) => {
                scope.insert(name.clone());
                self.pattern(p, scope);
            }
            Pattern::Fields { name, fields, .. } => {
                self.variant_path(name);
                if let Some((head, tail)) = name.split_once("::") {
                    if let Some(actual) = self.aliases.get(head) {
                        *name = format!("{actual}::{tail}");
                    }
                }
                for (_, p) in fields {
                    self.pattern(p, scope);
                }
            }
            _ => {}
        }
    }
    fn block(&mut self, block: &mut Block, scope: &mut Scope) {
        for stmt in &mut block.stmts {
            self.stmt(stmt, scope);
        }
        if let Some(tail) = &mut block.tail {
            self.expr(tail, scope);
        }
    }
    fn branch(&mut self, block: &mut Block, scope: &Scope) {
        self.block(block, &mut scope.clone());
    }
    fn stmt(&mut self, stmt: &mut Stmt, scope: &mut Scope) {
        match stmt {
            Stmt::Let {
                name,
                mutable,
                ty,
                value,
                span,
            } => {
                self.optional_ty(ty);
                if let Some(value) = value {
                    self.expr(value, scope);
                }
                if !*mutable
                    && ty.is_none()
                    && value.is_some()
                    && self.statics.contains(name)
                    && !scope.contains(name)
                {
                    self.rename(name, scope, *span);
                } else {
                    scope.insert(name.clone());
                }
            }
            Stmt::Return { value, .. } | Stmt::Yield { value, .. } => {
                if let Some(value) = value {
                    self.expr(value, scope);
                }
            }
            Stmt::IncDec { target, .. } => self.expr(target, scope),
            Stmt::If {
                cond,
                let_pattern,
                then,
                els,
                ..
            } => {
                self.expr(cond, scope);
                let mut yes = scope.clone();
                if let Some(p) = let_pattern {
                    self.pattern(p, &mut yes);
                }
                self.block(then, &mut yes);
                if let Some(els) = els {
                    self.stmt(els, &mut scope.clone());
                }
            }
            Stmt::While {
                cond,
                let_pattern,
                body,
                ..
            } => {
                self.expr(cond, scope);
                let mut inside = scope.clone();
                if let Some(p) = let_pattern {
                    self.pattern(p, &mut inside);
                }
                self.block(body, &mut inside);
            }
            Stmt::Guard {
                cond,
                let_pattern,
                els,
                ..
            } => {
                self.expr(cond, scope);
                self.branch(els, scope);
                if let Some(p) = let_pattern {
                    self.pattern(p, scope);
                }
            }
            Stmt::For {
                pattern,
                iter,
                body,
                ..
            } => {
                self.expr(iter, scope);
                let mut inside = scope.clone();
                self.pattern(pattern, &mut inside);
                self.block(body, &mut inside);
            }
            Stmt::Loop { body, .. }
            | Stmt::Unsafe { body, .. }
            | Stmt::Defer { body, .. }
            | Stmt::BlockStmt(body) => self.branch(body, scope),
            Stmt::Expr(expr) => self.expr(expr, scope),
            Stmt::Contracts { clauses, .. } => {
                for c in clauses {
                    self.expr(&mut c.expr, scope);
                    if let crate::contracts::ClauseKind::Ghost(name) = &c.kind {
                        scope.insert(name.clone());
                    }
                }
            }
            _ => {}
        }
    }
    fn expr(&mut self, e: &mut Expr, scope: &Scope) {
        self.optional_ty(&mut e.ty);
        match &mut e.kind {
            ExprKind::Ident(name) => self.rename(name, scope, e.span),
            ExprKind::Path { segments } => {
                self.path(segments);
                if let [only] = segments.as_slice() {
                    e.kind = ExprKind::Ident(only.clone());
                    return;
                }
                if let Some(first) = segments.first_mut() {
                    self.rename(first, scope, e.span);
                }
                if let [_, .., last] = segments.as_mut_slice() {
                    self.member(last);
                }
            }
            ExprKind::Literal(Literal::Str(template)) => {
                for part in &mut template.parts {
                    if let StrPart::Expr(inner) = part {
                        self.expr(inner, scope);
                    }
                }
            }
            ExprKind::Literal(_) => {}
            ExprKind::Member { base, field, .. } => {
                self.member(field);
                self.expr(base, scope);
            }
            ExprKind::Call {
                callee,
                args,
                turbofish,
            } => {
                self.expr(callee, scope);
                for arg in args {
                    self.expr(arg, scope);
                }
                if let Some(raw) = turbofish {
                    self.type_name(raw);
                }
            }
            ExprKind::Index { base, index } => {
                self.expr(base, scope);
                self.expr(index, scope);
            }
            ExprKind::Cast { expr, ty } => {
                self.expr(expr, scope);
                self.ty(ty);
            }
            ExprKind::Try { expr } | ExprKind::Unary { expr, .. } => self.expr(expr, scope),
            ExprKind::Binary { lhs, rhs, .. } => {
                self.expr(lhs, scope);
                self.expr(rhs, scope);
            }
            ExprKind::NullCoalesce { lhs, rhs } => {
                self.expr(lhs, scope);
                self.expr(rhs, scope);
            }
            ExprKind::Ternary { cond, then, els } => {
                self.expr(cond, scope);
                self.expr(then, scope);
                self.expr(els, scope);
            }
            ExprKind::Assign { target, value, .. } => {
                self.expr(target, scope);
                self.expr(value, scope);
            }
            ExprKind::Range { start, end, .. } => {
                self.expr(start, scope);
                self.expr(end, scope);
            }
            ExprKind::Array(items) | ExprKind::Tuple(items) => {
                for item in items {
                    self.expr(item, scope);
                }
            }
            ExprKind::Closure { params, body } => {
                let mut inside = scope.clone();
                inside.extend(params.iter().cloned());
                self.expr(body, &inside);
            }
            ExprKind::StructLit {
                name,
                fields,
                spread,
            } => {
                self.type_name(name);
                for (field, value) in fields {
                    self.member(field);
                    self.expr(value, scope);
                }
                if let Some(spread) = spread {
                    self.expr(spread, scope);
                }
            }
            ExprKind::If { cond, then, els } => {
                self.expr(cond, scope);
                self.expr(then, scope);
                if let Some(els) = els {
                    self.expr(els, scope);
                }
            }
            ExprKind::Match { scrutinee, arms } => {
                self.expr(scrutinee, scope);
                for arm in arms {
                    let mut inside = scope.clone();
                    self.pattern(&mut arm.pattern, &mut inside);
                    if let Some(guard) = &mut arm.guard {
                        self.expr(guard, &inside);
                    }
                    self.expr(&mut arm.body, &inside);
                }
            }
            ExprKind::Block(block) => self.branch(block, scope),
            ExprKind::Raw(source) => {
                if Tokenizer::source_tokens(source).any(|(t, _)| {
                    matches!(t.kind, TokenKind::Identifier | TokenKind::ModuleVar)
                        && self.aliases.contains_key(&t.value)
                        && !scope.contains(&t.value)
                }) {
                    self.errors.push(error(
                        e.span,
                        "cannot resolve a named import alias inside unsupported Astra syntax",
                    ));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::{parse_diagnostics, parse_program};
    #[test]
    fn named_imports_resolve_only_unshadowed_references() {
        let source = r#"
import { min as smaller, max, min as again } from @cmp
func int shadow(smaller: int) { return smaller }
func int main() {
    a = smaller(5, 7)
    b = again(a, 9)
    return max(b, shadow(3))
}
"#;
        let parsed = parse_diagnostics(source);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        assert!(
            matches!(&parsed.items[0], Item::Import {kind: ImportKind::AliasedItems(bindings), ..} if bindings.iter().map(|b| b.local()).collect::<Vec<_>>() == ["smaller", "max", "again"])
        );
        let parsed = parse_program(source);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        assert!(
            matches!(&parsed.items[0], Item::Import {kind: ImportKind::Items(names), ..} if names == &["min", "max"])
        );
        let Item::Function { body, .. } = &parsed.items[1] else {
            panic!("expected function")
        };
        assert!(
            matches!(&body.stmts[0], Stmt::Return { value: Some(Expr {kind: ExprKind::Ident(name), ..}), .. } if name == "smaller")
        );
        let Item::Function { body, .. } = &parsed.items[2] else {
            panic!("expected function")
        };
        for stmt in &body.stmts[..2] {
            assert!(
                matches!(stmt, Stmt::Let {value:Some(Expr{kind:ExprKind::Call {callee,..},..}),..} if matches!(&callee.kind, ExprKind::Ident(name) if name=="min"))
            );
        }
    }
    #[test]
    fn field_names_and_string_literals_not_alias_references() {
        let src = r#"
import { min as value } from @cmp
struct Boxed { value: int }
func int read(boxed: Boxed) {
    println("value")
    return boxed.value
}
"#;
        let p = parse_program(src);
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        let Item::Function { body, .. } = &p.items[2] else {
            panic!("expected function")
        };
        assert!(
            matches!(&body.stmts[1], Stmt::Return { value: Some(Expr {kind: ExprKind::Member {field,..}, ..}), .. } if field == "value")
        );
    }
    #[test]
    fn refuses_ambiguous_and_misspelled_exports() {
        for (src, expected) in [
            ("import { min as x, max as x } from @cmp\n", "duplicate"),
            ("import { min as } from @cmp\n", "identifier after as"),
            (
                "import { min as x } from @cmp\nfunc int x() { return 1 }",
                "conflicts",
            ),
            (
                "import { min as x } from @cmp\nimport { min as y } from other\n",
                "flatten",
            ),
            ("import { minn as x } from @cmp\n", "minn"),
            (
                "import { min as x } from @cmp\nfunc int f(min: int) { return x(1, 2) }",
                "shadowed",
            ),
        ] {
            let p = parse_program(src);
            assert!(
                p.errors.iter().any(|e| e.message.contains(expected)),
                "{src}: {:?}",
                p.errors
            );
        }
    }
}
