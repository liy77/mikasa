//! Checked lexical destruction of local scalar-field resources.
//! The checked backends see only scalar locals and ordinary function calls.
use super::{error, Check};
use mikasa_syntax::{
    ast::Span,
    expr::{Block, Expr, ExprKind as E, Literal, Stmt, StrPart, Type, UnOp},
    program::{Item, Param, Program, DROP_SELF_MARKER},
};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum NativeResource {
    Mutex,
    Read,
    Write,
    ArcInt,
    ArcBool,
    ArcStr,
    ArcVecInt,
    ArcVecBool,
}

impl NativeResource {
    fn name(self) -> &'static str {
        match self {
            Self::Mutex => "MutexGuard",
            Self::Read => "RwLockReadGuard",
            Self::Write => "RwLockWriteGuard",
            Self::ArcInt => "Arc<i64>",
            Self::ArcBool => "Arc<bool>",
            Self::ArcStr => "Arc<str>",
            Self::ArcVecInt => "Arc<Vec<i64>>",
            Self::ArcVecBool => "Arc<Vec<bool>>",
        }
    }
    fn constructor(self) -> &'static str {
        match self {
            Self::Mutex => "mutex_guard",
            Self::Read => "rwlock_read_guard",
            Self::Write => "rwlock_write_guard",
            Self::ArcInt => "typed_arc_new_int",
            Self::ArcBool => "typed_arc_new_bool",
            Self::ArcStr => "typed_arc_new_str",
            Self::ArcVecInt => "typed_arc_new_vec_int",
            Self::ArcVecBool => "typed_arc_new_vec_bool",
        }
    }
    fn release(self) -> &'static str {
        match self {
            Self::Mutex => "guard_mutex_release",
            Self::Read => "guard_read_release",
            Self::Write => "guard_write_release",
            Self::ArcInt | Self::ArcBool | Self::ArcStr | Self::ArcVecInt | Self::ArcVecBool => {
                "typed_arc_drop"
            }
        }
    }
    fn is_arc(self) -> bool {
        matches!(
            self,
            Self::ArcInt | Self::ArcBool | Self::ArcStr | Self::ArcVecInt | Self::ArcVecBool
        )
    }
    fn ty(ty: &Type) -> Option<Self> {
        let Type::Named(name, args) = ty else {
            return None;
        };
        if !args.is_empty() {
            return None;
        }
        match name.replace(' ', "").as_str() {
            "MutexGuard" => Some(Self::Mutex),
            "RwLockReadGuard" => Some(Self::Read),
            "RwLockWriteGuard" => Some(Self::Write),
            "Arc<i64>" | "Arc<int>" => Some(Self::ArcInt),
            "Arc<bool>" => Some(Self::ArcBool),
            "Arc<str>" | "Arc<String>" | "Arc<string>" => Some(Self::ArcStr),
            "Arc<Vec<i64>>" | "Arc<Vec<int>>" => Some(Self::ArcVecInt),
            "Arc<Vec<bool>>" => Some(Self::ArcVecBool),
            _ => None,
        }
    }
    fn method(self, name: &str) -> Option<(&'static str, usize)> {
        Some(match (self, name) {
            (Self::Mutex, "get") => ("guard_mutex_get", 0),
            (Self::Mutex, "set") => ("guard_mutex_set", 1),
            (Self::Mutex, "wait") => ("guard_mutex_wait", 1),
            (Self::Read, "get") => ("guard_read_get", 0),
            (Self::Write, "get") => ("guard_write_get", 0),
            (Self::Write, "set") => ("guard_write_set", 1),
            (Self::ArcInt, "get") => ("typed_arc_get_int", 0),
            (Self::ArcBool, "get") => ("typed_arc_get_bool", 0),
            (Self::ArcStr, "get") => ("typed_arc_get_str", 0),
            (Self::ArcVecInt, "len") => ("typed_arc_vec_int_len", 0),
            (Self::ArcVecBool, "len") => ("typed_arc_vec_bool_len", 0),
            (Self::ArcVecInt, "get") => ("typed_arc_vec_int_get", 1),
            (Self::ArcVecBool, "get") => ("typed_arc_vec_bool_get", 1),
            _ => return None,
        })
    }
}

const NATIVE_RESOURCES: [NativeResource; 8] = [
    NativeResource::Mutex,
    NativeResource::Read,
    NativeResource::Write,
    NativeResource::ArcInt,
    NativeResource::ArcBool,
    NativeResource::ArcStr,
    NativeResource::ArcVecInt,
    NativeResource::ArcVecBool,
];
const ARC_NEW: &str = "<native typed Arc new>";
const ARC_SPAWN: &str = "<native sync spawn arc:";
fn arc_worker(name: &str) -> String {
    format!("<native sync arc worker:{name}>")
}
fn sync_name(name: &str) -> String {
    crate::native_sync::library_name(name)
}

#[derive(Clone)]
struct Spec {
    fields: Vec<(String, Type)>,
    cleanup: String,
    native: Option<NativeResource>,
}
struct Owner {
    name: String,
    spec: Spec,
    slots: Vec<String>,
    live: bool,
}
struct Lower<'a> {
    specs: &'a BTreeMap<String, Spec>,
    scopes: Vec<Vec<Owner>>,
    loops: Vec<usize>,
    next: usize,
    destructor: bool,
    arc_workers: &'a BTreeMap<String, NativeResource>,
}

pub(super) fn lower(program: &mut Program) -> Check<()> {
    let mut specs = BTreeMap::new();
    let mut helpers = Vec::new();
    // Only the trusted native linker can create these private constructors.
    for kind in NATIVE_RESOURCES {
        if program.items.iter().any(|item| matches!(item, Item::Function { name, .. } if *name == sync_name(kind.constructor()))) {
            specs.insert(kind.name().to_owned(), Spec {
                fields: Vec::new(), // no user-visible scalar identity
                cleanup: sync_name(kind.release()),
                native: Some(kind),
            });
        }
    }
    for item in &program.items {
        if let Item::Struct { name, .. }
        | Item::Class { name, .. }
        | Item::Enum { name, .. }
        | Item::Trait { name, .. } = item
        {
            if specs.get(name).is_some_and(|spec| spec.native.is_some())
                || name == "Arc" && specs.contains_key("Arc<i64>")
            {
                return Err(format!("native sync reserves the resource type {name}"));
            }
        }
    }
    for item in &program.items {
        let Item::Impl {
            trait_name: Some(trait_name),
            target,
            items,
            span,
        } = item
        else {
            continue;
        };
        if trait_name != "Drop" {
            continue;
        }
        let defs: Vec<_> = program
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Struct {
                    name,
                    generics: None,
                    fields,
                    ..
                } if name == target => Some(fields),
                _ => None,
            })
            .collect();
        let [fields] = defs.as_slice() else {
            return Err(error(
                *span,
                "Drop needs a unique non-generic resource struct",
            ));
        };
        let mut mapped = Vec::new();
        for field in *fields {
            let Some(ty @ (Type::Int | Type::Bool)) = &field.ty else {
                return Err(error(field.span, "checked Drop fields must be int or bool"));
            };
            if mapped.iter().any(|(name, _)| name == &field.name) {
                return Err(error(field.span, "duplicate checked resource field"));
            }
            mapped.push((field.name.clone(), ty.clone()));
        }
        if mapped.is_empty() || mapped.len() > 8 {
            return Err(error(
                *span,
                "a checked resource requires one to eight scalar fields",
            ));
        }
        let [Item::Function {
            name,
            params,
            return_type,
            is_unsafe: false,
            body,
            span: method,
        }] = items.as_slice()
        else {
            return Err(error(
                *span,
                "Drop impl requires exactly one safe drop method",
            ));
        };
        if name != "drop"
            || !matches!(params.as_slice(), [Param { name, ty: Some(Type::Named(marker, args)), .. }] if name == "self" && marker == DROP_SELF_MARKER && args.is_empty())
            || !matches!(return_type, Some(Type::Unit))
        {
            return Err(error(*method, "checked Drop requires a non-generic impl Drop for Resource with func void drop(&mut self)"));
        }
        let spec = Spec {
            fields: mapped,
            cleanup: format!("<resource cleanup {}>", specs.len()),
            native: None,
        };
        if specs.insert(target.clone(), spec.clone()).is_some() {
            return Err(error(*span, "duplicate Drop impl"));
        }
        helpers.push((spec, body.clone(), *method));
    }
    if specs.is_empty() {
        return Ok(());
    }

    let mut arc_workers = BTreeMap::new();
    if specs.contains_key("Arc<i64>") {
        for item in &program.items {
            if let Item::Function {
                name,
                params,
                return_type,
                span,
                ..
            } = item
            {
                if let Some(kind) = params
                    .iter()
                    .filter_map(|p| p.ty.as_ref())
                    .filter_map(NativeResource::ty)
                    .find(|k| k.is_arc())
                {
                    if params.len() != 1
                        || name == "main"
                        || !matches!(return_type, Some(Type::Int))
                    {
                        return Err(error(*span, "native Arc worker requires a single Arc<int>, Arc<bool>, Arc<str>, Arc<Vec<int>>, or Arc<Vec<bool>> argument and int result"));
                    }
                    if arc_workers.insert(name.clone(), kind).is_some() {
                        return Err(error(*span, "duplicate native Arc worker"));
                    }
                }
            }
        }
    }
    for item in &mut program.items {
        match item {
            Item::Function {
                name,
                params,
                return_type,
                body,
                span,
                ..
            } => {
                // Trusted library adapters intentionally manipulate their
                // hidden integer identities. They are not user resources.
                if name.starts_with("<native sync fn ")
                    || name.starts_with("<native sync once init:")
                {
                    continue;
                }
                if name == "drop" {
                    return Err(error(
                        *span,
                        "drop is reserved in a checked resource program",
                    ));
                }
                if let Some(kind) = arc_workers.get(name).copied() {
                    *name = arc_worker(name);
                    let p = &mut params[0];
                    let owner = p.name.clone();
                    let slot = "<native Arc worker owner>".to_owned();
                    p.name = slot.clone();
                    p.ty = Some(Type::Int);
                    let spec = specs.get(kind.name()).expect("linked Arc");
                    Lower::new(&specs, false, &arc_workers).block_with_owners(
                        body,
                        vec![Owner {
                            name: owner,
                            spec: spec.clone(),
                            slots: vec![slot],
                            live: true,
                        }],
                    )?;
                    continue;
                }
                if return_type
                    .iter()
                    .chain(params.iter().filter_map(|p| p.ty.as_ref()))
                    .any(|t| resource_type(t, &specs))
                {
                    return Err(error(
                        *span,
                        "checked resources cannot cross a function boundary",
                    ));
                }
                Lower::new(&specs, false, &arc_workers).block(body)?;
            }
            Item::Trait { name, span, .. } if name == "Drop" => {
                return Err(error(
                    *span,
                    "checked Drop must name the built-in Rust Drop trait",
                ));
            }
            Item::Import { kind, span, .. }
                if matches!(&*kind, mikasa_syntax::program::ImportKind::Alias(name) if name == "Drop" || name == "drop")
                    || matches!(&*kind, mikasa_syntax::program::ImportKind::Items(names) if names.iter().any(|name| matches!(name.as_str(), "Drop" | "drop"))) =>
            {
                return Err(error(
                    *span,
                    "checked Drop cannot shadow the trait or explicit drop function",
                ));
            }
            Item::Stmt(stmt) => {
                let mut block = Block {
                    span: stmt.span(),
                    stmts: vec![stmt.clone()],
                    tail: None,
                };
                let mut lower = Lower::new(&specs, true, &arc_workers);
                lower.block(&mut block)?;
                *stmt = block
                    .stmts
                    .pop()
                    .expect("top-level scalar statement was retained");
            }
            Item::Struct {
                name, fields, span, ..
            } if !specs.contains_key(name) => {
                if fields
                    .iter()
                    .filter_map(|f| f.ty.as_ref())
                    .any(|ty| resource_type(ty, &specs))
                {
                    return Err(error(
                        *span,
                        "checked resources cannot be nested in other types",
                    ));
                }
            }
            Item::Impl {
                trait_name,
                target,
                span,
                ..
            } if specs.contains_key(target) && trait_name.as_deref() != Some("Drop") => {
                return Err(error(
                    *span,
                    "checked resources do not support additional impl blocks",
                ));
            }
            _ => {}
        }
    }
    program.items.retain(|item| match item {
        Item::Struct { name, .. } => !specs.contains_key(name),
        Item::Impl {
            trait_name: Some(trait_name),
            target,
            ..
        } => trait_name != "Drop" || !specs.contains_key(target),
        _ => true,
    });

    for (spec, mut body, span) in helpers {
        let mut lower = Lower::new(&specs, true, &arc_workers);
        let slots: Vec<_> = spec.fields.iter().map(|_| lower.temp()).collect();
        let params = spec
            .fields
            .iter()
            .zip(&slots)
            .map(|((_, ty), slot)| Param {
                name: slot.clone(),
                ty: Some(ty.clone()),
                span,
            })
            .collect();
        lower.scopes.push(vec![Owner {
            name: "self".into(),
            spec: spec.clone(),
            slots,
            live: true,
        }]);
        lower.block(&mut body)?;
        program.items.push(Item::Function {
            name: spec.cleanup,
            params,
            return_type: None,
            body,
            is_unsafe: false,
            span,
        });
    }
    Ok(())
}

fn resource_type(ty: &Type, specs: &BTreeMap<String, Spec>) -> bool {
    if NativeResource::ty(ty).is_some_and(|kind| specs.contains_key(kind.name())) {
        return true;
    }
    match ty {
        Type::Named(name, args) => {
            specs.contains_key(name) || args.iter().any(|t| resource_type(t, specs))
        }
        Type::Option(t) | Type::Vec(t) => resource_type(t, specs),
        Type::Fn(args, result) => args
            .iter()
            .chain(std::iter::once(result.as_ref()))
            .any(|t| resource_type(t, specs)),
        _ => false,
    }
}

impl<'a> Lower<'a> {
    fn new(
        specs: &'a BTreeMap<String, Spec>,
        destructor: bool,
        arc_workers: &'a BTreeMap<String, NativeResource>,
    ) -> Self {
        Self {
            specs,
            scopes: Vec::new(),
            loops: Vec::new(),
            next: 0,
            destructor,
            arc_workers,
        }
    }

    fn temp(&mut self) -> String {
        let id = self.next;
        self.next += 1;
        format!("<resource local {id}>")
    }

    fn owner(&self, name: &str) -> Option<(usize, usize)> {
        self.scopes
            .iter()
            .enumerate()
            .rev()
            .find_map(|(scope, owners)| {
                owners
                    .iter()
                    .position(|o| o.name == name)
                    .map(|i| (scope, i))
            })
    }

    fn cleanup(&self, start: usize, span: Span) -> Vec<Stmt> {
        self.scopes[start..]
            .iter()
            .rev()
            .flatten()
            .filter(|o| o.live && o.name != "self")
            .map(|o| Stmt::Expr(call(o, span)))
            .collect()
    }

    fn block(&mut self, block: &mut Block) -> Check<()> {
        self.block_with_owners(block, Vec::new())
    }

    fn block_with_owners(&mut self, block: &mut Block, owners: Vec<Owner>) -> Check<()> {
        self.scopes.push(owners);
        let mut rewritten = Vec::new();
        for stmt in std::mem::take(&mut block.stmts) {
            self.statement(stmt, &mut rewritten)?;
        }
        if let Some(tail) = &mut block.tail {
            // A standalone final drop call is often represented as a tail.
            if let Some(call) = self.explicit_drop(tail)? {
                **tail = call;
            } else {
                self.expr(tail)?;
            }
        }
        let cleanup = self.cleanup(self.scopes.len() - 1, block.span);
        if let Some(tail) = &mut block.tail {
            if !cleanup.is_empty() {
                let name = self.temp();
                let span = tail.span;
                let value = std::mem::replace(tail, Box::new(ident(name.clone(), span)));
                rewritten.push(bind(name, None, *value));
            }
        }
        rewritten.extend(cleanup);
        block.stmts = rewritten;
        self.scopes.pop();
        Ok(())
    }

    fn loop_block(&mut self, body: &mut Block) -> Check<()> {
        self.loops.push(self.scopes.len());
        self.block(body)?;
        self.loops.pop();
        Ok(())
    }

    fn explicit_drop(&mut self, e: &Expr) -> Check<Option<Expr>> {
        let E::Call {
            callee,
            args,
            turbofish: None,
        } = &e.kind
        else {
            return Ok(None);
        };
        let (
            E::Ident(drop),
            [Expr {
                kind: E::Ident(name),
                ..
            }],
        ) = (&callee.kind, args.as_slice())
        else {
            return Ok(None);
        };
        if drop != "drop" {
            return Ok(None);
        }
        let Some((scope, index)) = self.owner(name) else {
            return Ok(None);
        };
        if self.destructor || scope + 1 != self.scopes.len() {
            return Err(error(
                e.span,
                "drop the resource only in its declaring statement scope",
            ));
        }
        let owner = &mut self.scopes[scope][index];
        if !owner.live {
            return Err(error(e.span, "resource is already dropped"));
        }
        owner.live = false;
        Ok(Some(call(owner, e.span)))
    }

    fn native_initializer(&mut self, value: &mut Expr, ty: Option<&Type>) -> Check<Option<Spec>> {
        let span = value.span;
        let E::Call {
            callee,
            args,
            turbofish,
        } = &mut value.kind
        else {
            return Ok(None);
        };
        if turbofish.is_some() {
            return Ok(None);
        }
        let mut kind = None;
        let mut clone_slot = None;
        if let E::Ident(name) = &callee.kind {
            if name == ARC_NEW {
                kind = ty.and_then(NativeResource::ty).filter(|kind| kind.is_arc());
                if kind.is_none() {
                    return Err(error(
                        span,
                        "Arc::new needs an explicit Arc<int>, Arc<bool>, Arc<str>, Arc<Vec<int>>, or Arc<Vec<bool>> binding",
                    ));
                }
            } else {
                kind = NATIVE_RESOURCES
                    .into_iter()
                    .find(|kind| !kind.is_arc() && *name == sync_name(kind.constructor()));
            }
        } else if let E::Member {
            base,
            field,
            optional: false,
        } = &callee.kind
        {
            if field == "clone" {
                if let E::Ident(name) = &base.kind {
                    if let Some((scope, index)) = self.owner(name) {
                        let owner = &self.scopes[scope][index];
                        if let Some(k) = owner.spec.native.filter(|k| k.is_arc()) {
                            if !owner.live || !args.is_empty() {
                                return Err(error(
                                    span,
                                    "Arc clone needs a live owner and no arguments",
                                ));
                            }
                            kind = Some(k);
                            clone_slot = Some(owner.slots[0].clone());
                        }
                    }
                }
            }
        }
        let Some(kind) = kind else { return Ok(None) };
        let spec = self
            .specs
            .get(kind.name())
            .ok_or_else(|| error(span, "native resource import is missing"))?
            .clone();
        if self.destructor || ty.is_some_and(|t| NativeResource::ty(t) != Some(kind)) {
            return Err(error(
                span,
                "native resource needs a matching local binding",
            ));
        }
        if let Some(slot) = clone_slot {
            *callee = Box::new(ident(sync_name("typed_arc_clone"), span));
            args.push(ident(slot, span));
        } else {
            if args.len() != 1 {
                return Err(error(
                    span,
                    "native resource constructor requires one argument",
                ));
            }
            self.expr(&mut args[0])?;
            *callee = Box::new(ident(sync_name(kind.constructor()), span));
        }
        Ok(Some(spec))
    }

    fn statement(&mut self, mut stmt: Stmt, out: &mut Vec<Stmt>) -> Check<()> {
        let span = stmt.span();
        match &mut stmt {
            Stmt::Let {
                name, ty, value, ..
            } => {
                if self.owner(name).is_some() {
                    return Err(error(span, "cannot shadow or rebind a checked resource"));
                }
                if let Some(expr) = value {
                    if let Some(spec) = self.native_initializer(expr, ty.as_ref())? {
                        let slot = self.temp();
                        out.push(bind(slot.clone(), Some(Type::Int), expr.clone()));
                        self.scopes
                            .last_mut()
                            .expect("native resource scope")
                            .push(Owner {
                                name: name.clone(),
                                spec,
                                slots: vec![slot],
                                live: true,
                            });
                        return Ok(());
                    }
                }
                if let Some(Expr {
                    kind:
                        E::StructLit {
                            name: constructor,
                            fields,
                            spread,
                        },
                    ..
                }) = value
                {
                    if let Some(spec) = self.specs.get(constructor) {
                        if self.destructor
                            || spread.is_some()
                            || fields.len() != spec.fields.len()
                            || ty
                                .as_ref()
                                .is_some_and(|t| *t != Type::Named(constructor.clone(), vec![]))
                        {
                            return Err(error(
                                span,
                                "checked resource needs a direct, complete local initializer",
                            ));
                        }
                        let mut slots = vec![String::new(); spec.fields.len()];
                        for (field, expr) in std::mem::take(fields) {
                            let Some(index) = spec.fields.iter().position(|(f, _)| f == &field)
                            else {
                                return Err(error(expr.span, "unknown checked resource field"));
                            };
                            if !slots[index].is_empty() {
                                return Err(error(
                                    expr.span,
                                    "duplicate resource initializer field",
                                ));
                            }
                            let mut expr = expr;
                            self.expr(&mut expr)?;
                            slots[index] = self.temp();
                            out.push(bind(
                                slots[index].clone(),
                                Some(spec.fields[index].1.clone()),
                                expr,
                            ));
                        }
                        self.scopes.last_mut().expect("resource scope").push(Owner {
                            name: name.clone(),
                            spec: spec.clone(),
                            slots,
                            live: true,
                        });
                        return Ok(());
                    }
                }
                if ty.as_ref().is_some_and(|t| resource_type(t, self.specs)) {
                    return Err(error(
                        span,
                        "checked resources require a direct local constructor",
                    ));
                }
                if let Some(e) = value {
                    self.expr(e)?;
                }
            }
            Stmt::Expr(expr) => {
                if let Some(call) = self.explicit_drop(expr)? {
                    *expr = call;
                } else {
                    self.expr(expr)?;
                }
            }
            Stmt::Return { value, .. } => {
                if let Some(e) = value {
                    self.expr(e)?;
                }
                let cleanup = self.cleanup(0, span);
                if !cleanup.is_empty() {
                    if let Some(e) = value.take() {
                        let name = self.temp();
                        out.push(bind(name.clone(), None, e));
                        *value = Some(ident(name, span));
                    }
                    out.extend(cleanup);
                }
            }
            Stmt::Break { .. } | Stmt::Continue { .. } => {
                let Some(&start) = self.loops.last() else {
                    return Err(error(span, "loop exit outside loop"));
                };
                out.extend(self.cleanup(start, span));
            }
            Stmt::If {
                cond,
                let_pattern,
                then,
                els,
                ..
            } => {
                if let_pattern.is_some() {
                    return Err(error(span, "if-let is outside checked resource scope"));
                }
                self.expr(cond)?;
                self.block(then)?;
                if let Some(els) = els {
                    let mut branch = Block {
                        stmts: vec![(**els).clone()],
                        tail: None,
                        span,
                    };
                    self.block(&mut branch)?;
                    **els = Stmt::BlockStmt(branch);
                }
            }
            Stmt::While {
                cond,
                let_pattern,
                body,
                ..
            } => {
                if let_pattern.is_some() {
                    return Err(error(span, "while-let is outside checked resource scope"));
                }
                self.expr(cond)?;
                self.loop_block(body)?;
            }
            Stmt::Loop { body, .. } => self.loop_block(body)?,
            Stmt::For {
                pattern,
                iter,
                body,
                ..
            } => {
                if !matches!(pattern, mikasa_syntax::expr::Pattern::Ident(name) if self.owner(name).is_none())
                {
                    return Err(error(span, "loop binding cannot shadow a checked resource"));
                }
                self.expr(iter)?;
                self.loop_block(body)?;
            }
            Stmt::BlockStmt(body) | Stmt::Defer { body, .. } => self.block(body)?,
            Stmt::Guard { cond, els, .. } => {
                self.expr(cond)?;
                self.block(els)?;
            }
            Stmt::IncDec { target, .. } => self.target(target)?,
            _ => {
                return Err(error(
                    span,
                    "unsupported statement in checked resource scope",
                ))
            }
        }
        out.push(stmt);
        Ok(())
    }

    fn member(&self, e: &Expr) -> bool {
        matches!(&e.kind, E::Member { base, .. } if matches!(&base.kind, E::Ident(name) if self.owner(name).is_some()))
    }

    fn target(&mut self, e: &mut Expr) -> Check<()> {
        if self.member(e)
            || matches!(&e.kind, E::Index { base, .. } if matches!(&base.kind, E::Ident(name) if self.owner(name).is_some()))
        {
            return Err(error(e.span, "checked resource fields are read-only"));
        }
        self.expr(e)
    }

    fn expr(&mut self, e: &mut Expr) -> Check<()> {
        let span = e.span;
        match &mut e.kind {
            E::Ident(name) if self.owner(name).is_some() => {
                return Err(error(
                    span,
                    "checked resource cannot move, escape, or be borrowed",
                ))
            }
            E::Member {
                base,
                field,
                optional,
            } => {
                if let E::Ident(name) = &base.kind {
                    if let Some((scope, index)) = self.owner(name) {
                        let o = &self.scopes[scope][index];
                        if !o.live {
                            return Err(error(span, "use of dropped resource"));
                        }
                        let index = o
                            .spec
                            .fields
                            .iter()
                            .position(|(f, _)| f == field)
                            .filter(|_| !*optional)
                            .ok_or_else(|| error(span, "unknown checked resource field"))?;
                        *e = ident(o.slots[index].clone(), span);
                        return Ok(());
                    }
                }
                self.expr(base)?;
            }
            E::Call {
                callee,
                args,
                turbofish,
            } => {
                if let E::Ident(name) = &callee.kind {
                    if let Some(worker) = name
                        .strip_prefix(ARC_SPAWN)
                        .and_then(|s| s.strip_suffix('>'))
                    {
                        let kind = self.arc_workers.get(worker).copied().ok_or_else(|| {
                            error(span, "spawn_arc needs a named native Arc worker")
                        })?;
                        let [Expr {
                            kind: E::Ident(owner),
                            ..
                        }] = args.as_slice()
                        else {
                            return Err(error(span, "spawn_arc requires one live local Arc owner"));
                        };
                        let (scope, index) = self.owner(owner).ok_or_else(|| {
                            error(span, "spawn_arc requires one live local Arc owner")
                        })?;
                        let owner = &self.scopes[scope][index];
                        if !owner.live
                            || owner.spec.native != Some(kind)
                            || turbofish.is_some()
                            || self.destructor
                        {
                            return Err(error(span, "spawn_arc worker and owner types must match"));
                        }
                        let retained = invocation(
                            &sync_name("typed_arc_clone"),
                            vec![ident(owner.slots[0].clone(), span)],
                            span,
                        );
                        *e = invocation(
                            &format!(
                                "{}{}>",
                                crate::native_sync::SPAWN_PREFIX,
                                arc_worker(worker)
                            ),
                            vec![retained],
                            span,
                        );
                        return Ok(());
                    }
                    if name == ARC_NEW
                        || NATIVE_RESOURCES
                            .iter()
                            .any(|kind| !kind.is_arc() && *name == sync_name(kind.constructor()))
                    {
                        return Err(error(
                            span,
                            "native resource construction requires a local binding",
                        ));
                    }
                }
                if let E::Member {
                    base,
                    field,
                    optional: false,
                } = &callee.kind
                {
                    if let E::Ident(name) = &base.kind {
                        if let Some((scope, index)) = self.owner(name) {
                            let owner = &self.scopes[scope][index];
                            if let Some(kind) = owner.spec.native {
                                if !owner.live || self.destructor || turbofish.is_some() {
                                    return Err(error(
                                        span,
                                        "use of dropped or inaccessible native resource",
                                    ));
                                }
                                let (method,count) = kind.method(field).ok_or_else(|| error(span, "unknown native resource method or clone outside a local binding"))?;
                                if args.len() != count {
                                    return Err(error(span, "wrong native resource method arity"));
                                }
                                let slot = owner.slots[0].clone();
                                for arg in args.iter_mut() {
                                    self.expr(arg)?;
                                }
                                let mut params = vec![ident(slot, span)];
                                params.append(args);
                                *e = invocation(&sync_name(method), params, span);
                                return Ok(());
                            }
                        }
                    }
                }
                if self.destructor
                    && !matches!(&callee.kind, E::Ident(n) if matches!(n.as_str(), "print" | "println" | "eprint" | "eprintln"))
                {
                    return Err(error(
                        span,
                        "checked Drop bodies may only call console output builtins",
                    ));
                }
                self.expr(callee)?;
                for a in args {
                    self.expr(a)?;
                }
            }
            E::Unary { op, expr } => {
                if matches!(op, UnOp::Ref | UnOp::RefMut)
                    && (self.member(expr)
                        || matches!(&expr.kind, E::Index { base, .. } if matches!(&base.kind, E::Ident(name) if self.owner(name).is_some())))
                {
                    return Err(error(span, "cannot borrow a checked resource field"));
                }
                self.expr(expr)?;
            }
            E::Assign { target, value, .. } => {
                self.target(target)?;
                self.expr(value)?;
            }
            E::Binary { lhs, rhs, .. } | E::NullCoalesce { lhs, rhs } => {
                self.expr(lhs)?;
                self.expr(rhs)?;
            }
            E::Index { base, index } => {
                if let E::Ident(name) = &base.kind {
                    if let Some((scope, pos)) = self.owner(name) {
                        let owner = &self.scopes[scope][pos];
                        if !owner.live || self.destructor {
                            return Err(error(
                                span,
                                "use of dropped or inaccessible native resource",
                            ));
                        }
                        let method = match owner.spec.native {
                            Some(NativeResource::ArcVecInt) => "typed_arc_vec_int_get",
                            Some(NativeResource::ArcVecBool) => "typed_arc_vec_bool_get",
                            _ => {
                                return Err(error(
                                    span,
                                    "only immutable Arc vectors can be indexed",
                                ))
                            }
                        };
                        let slot = owner.slots[0].clone();
                        self.expr(index)?;
                        *e = invocation(
                            &sync_name(method),
                            vec![ident(slot, span), *index.clone()],
                            span,
                        );
                        return Ok(());
                    }
                }
                self.expr(base)?;
                self.expr(index)?;
            }
            E::Range { start, end, .. } => {
                self.expr(start)?;
                self.expr(end)?;
            }
            E::Cast { expr, ty } => {
                if resource_type(ty, self.specs) {
                    return Err(error(span, "cannot cast to a checked resource"));
                }
                self.expr(expr)?;
            }
            E::Try { expr } => self.expr(expr)?,
            E::Array(items) | E::Tuple(items) => {
                for item in items {
                    self.expr(item)?;
                }
            }
            E::Ternary { cond, then, els } => {
                self.expr(cond)?;
                self.expr(then)?;
                self.expr(els)?;
            }
            E::If { cond, then, els } => {
                self.expr(cond)?;
                self.expr(then)?;
                if let Some(els) = els {
                    self.expr(els)?;
                }
            }
            E::Block(block) if block.stmts.is_empty() => {
                if let Some(tail) = &mut block.tail {
                    self.expr(tail)?;
                }
            }
            E::Match { scrutinee, arms } if !self.destructor => {
                use mikasa_syntax::expr::Pattern;
                self.expr(scrutinee)?;
                for arm in arms {
                    let Pattern::TupleStruct { name, elems } = &arm.pattern else {
                        return Err(error(span, "expected qualified variant in resource scope"));
                    };
                    if !name.contains("::")
                        || arm.guard.is_some()
                        || !elems.iter().all(|p| {
                            matches!(p, Pattern::Wildcard)
                                || matches!(p,Pattern::Ident(n) if self.owner(n).is_none())
                        })
                    {
                        return Err(error(
                            span,
                            "unsupported or shadowing variant arm in resource scope",
                        ));
                    }
                    self.expr(&mut arm.body)?;
                }
            }
            E::Block(_) | E::Closure { .. } | E::Match { .. } | E::Raw(_) => {
                return Err(error(
                    span,
                    "unsupported expression in checked resource scope",
                ));
            }
            E::StructLit {
                name,
                fields,
                spread,
            } => {
                if self.specs.contains_key(name) {
                    return Err(error(
                        span,
                        "checked resource construction must initialize a local binding",
                    ));
                }
                for (_, value) in fields {
                    self.expr(value)?;
                }
                if let Some(spread) = spread {
                    self.expr(spread)?;
                }
            }
            E::Literal(Literal::Str(data)) => {
                for p in &mut data.parts {
                    if let StrPart::Expr(inner) = p {
                        self.expr(inner)?;
                    }
                }
            }
            E::Path { .. } | E::Ident(_) | E::Literal(_) => {}
        }
        Ok(())
    }
}

fn ident(name: String, span: Span) -> Expr {
    Expr::new(E::Ident(name), span)
}

fn bind(name: String, ty: Option<Type>, expr: Expr) -> Stmt {
    Stmt::Let {
        name,
        mutable: false,
        ty,
        span: expr.span,
        value: Some(expr),
    }
}

fn call(owner: &Owner, span: Span) -> Expr {
    Expr::new(
        E::Call {
            callee: Box::new(ident(owner.spec.cleanup.clone(), span)),
            args: owner
                .slots
                .iter()
                .cloned()
                .map(|name| ident(name, span))
                .collect(),
            turbofish: None,
        },
        span,
    )
}

fn invocation(name: &str, args: Vec<Expr>, span: Span) -> Expr {
    Expr::new(
        E::Call {
            callee: Box::new(ident(name.to_owned(), span)),
            args,
            turbofish: None,
        },
        span,
    )
}
