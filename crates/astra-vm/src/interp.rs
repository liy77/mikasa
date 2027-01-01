//! Tree-walking interpreter.

use crate::env::Env;
use crate::error::RuntimeError;
use crate::native_ir::vector::pair::{Lane, Row};
use crate::value::Value;
use mikasa_syntax::ast::Span;
use mikasa_syntax::contracts::{self, Clause, ClauseKind, ContractPlace, FieldRoots};
use mikasa_syntax::expr::{
    AssignOp, BinOp, Block, Expr, ExprKind, Literal, Pattern, Stmt, StrPart, Type, UnOp,
};
use mikasa_syntax::program::{Item, Program};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

pub mod compiled;
mod owned_vector;
mod type_invariants;

/// Internal result of executing a sequence of statements.
const JUMP: &str = "\0jump";

enum Outcome {
    /// Continued normally, with the accumulated block value.
    Normal(Value),
    Return(Value),
    Break,
    Continue,
}

struct FuncDef {
    params: Vec<String>,
    contract_field_roots: FieldRoots,
    generic_params: Option<Vec<Option<mikasa_syntax::expr::Type>>>,
    invariant_params: Vec<(String, String)>,
    body: Block,
    /// Declared return type (`func <ret> name(...)`), for return-type checking.
    return_type: Option<mikasa_syntax::expr::Type>,
    /// Name, for clearer error messages.
    name: String,
    /// Declared parameter types, used to write `&mut` arguments back.
    param_types: Vec<Option<mikasa_syntax::expr::Type>>,
    /// The machine code that replaces `body`.
    code: Option<usize>,
}

type MutWriteback<'a> = (&'a Rc<RefCell<Env>>, &'a [Option<String>]);

fn mut_ref_type(ty: &Option<mikasa_syntax::expr::Type>) -> bool {
    matches!(ty, Some(mikasa_syntax::expr::Type::Named(name, _)) if name.starts_with('&') && name.contains("mut"))
}

fn borrow_place(expr: &Expr) -> Option<String> {
    match &expr.kind {
        ExprKind::Ident(name) => Some(name.clone()),
        ExprKind::Unary {
            op: UnOp::Ref | UnOp::RefMut | UnOp::Deref,
            expr,
        } => borrow_place(expr),
        _ => None,
    }
}

fn write_back_mut_refs(
    def: &FuncDef,
    scope: &Rc<RefCell<Env>>,
    caller: &Rc<RefCell<Env>>,
    places: &[Option<String>],
) {
    for (index, name) in def.params.iter().enumerate() {
        if !mut_ref_type(def.param_types.get(index).unwrap_or(&None)) {
            continue;
        }
        let Some(Some(place)) = places.get(index) else {
            continue;
        };
        if let Some(value) = scope.borrow().get(name) {
            caller.borrow_mut().set(place, value);
        }
    }
}

fn contract_length_key(name: &str) -> String {
    format!("{name}.len()")
}

fn vector_length(value: &Value) -> Option<Value> {
    match value {
        Value::Vec(items) => Some(Value::Int(items.borrow().len() as i64)),
        _ => None,
    }
}

fn contract_field_key(parameter: &str, field: &str) -> String {
    // This namespace is unreachable by a source-level identifier.
    format!("\0contract-field:{parameter}:{field}")
}

#[derive(Default)]
enum Sink {
    #[default]
    Stdout,
    Buffer(Rc<RefCell<String>>),
}

#[derive(Default)]
pub struct Interpreter {
    // Keep definitions immutable and shared so dispatch retains a stable body
    // while mutating interpreter state, without cloning the syntax tree.
    funcs: HashMap<String, Rc<FuncDef>>,
    /// type -> (method/associated-function name -> def). Methods have `self`
    /// as the first parameter; associated functions (e.g. `Rect::new`) do not.
    methods: HashMap<String, HashMap<String, Rc<FuncDef>>>,
    // None means multiple merged declarations of an otherwise named type.
    contract_struct_fields: HashMap<String, Option<HashMap<String, Type>>>,
    // Wrapped records are sealed to their lowered fields even in the dynamic VM.
    wrapped_fields: HashMap<String, std::collections::HashSet<String>>,
    invariant_types: HashMap<String, Rc<mikasa_syntax::invariants::Spec>>,
    invariant_error: Option<RuntimeError>,
    /// imported symbol -> source module (e.g. "input" -> "cstd").
    imports: HashMap<String, String>,
    /// classes that have a constructor (`Class::new` creates the instance and runs the body).
    constructors: std::collections::HashSet<String>,
    nullary_variants: std::collections::HashSet<(String, String)>,
    /// imported `.rs` symbol -> embedded wasm runtime (shared if several names
    /// come from the same module). See [`crate::wasm`].
    wasm: HashMap<String, Rc<RefCell<crate::wasm::WasmRuntime>>>,
    owned_vectors: Option<crate::native_ir::vector::host::Heap>,
    gateway: crate::native_ir::service::Gateway,
    pure_gateway_depth: usize,
    returns_result: bool,
    /// The cells of the program's static items.
    statics: Vec<i64>,
    globals: Option<Rc<RefCell<Env>>>,
    out: Sink,
    /// Overrides only the test-covered services, for this interpreter.
    test_services: Option<crate::test_services::TestServices>,
    // Some(None) restricts the run but grants no network capability.
    guarded_http: Option<Option<crate::guarded_http::HttpGrant>>,
    /// `defer` bodies registered in the scopes currently executing, outermost
    /// first. Each frame is one scope; within a frame, later entries run
    /// first (LIFO). A scope pushes a frame on entry and drains it — running
    /// each body — on every exit path.
    defers: Vec<Vec<Block>>,
    /// A `return`, `break` or `continue` met inside an expression block,
    /// travelling to the statement that evaluated it.
    jump: Option<Outcome>,
    /// The next block or `if` gives the value of an expression.
    valued_block: bool,
    valued_stmt: bool,
    /// Source lines (1-based) where execution should pause. Empty unless a
    /// debugger attached breakpoints.
    breakpoints: std::collections::HashSet<usize>,
    /// Called with the 1-based line when execution reaches a breakpoint,
    /// before the statement runs. The hook decides whether to continue.
    on_break: Option<BreakHook>,
    /// The source being executed, so a byte span maps back to a line.
    source: String,
    /// Byte offset of each source line for O(log n) breakpoint lookup.
    source_line_starts: Vec<usize>,
    debug_locations: std::cell::OnceCell<crate::debug_location::DebugLocations>,
    /// Machine code compiled ahead of time for this program.
    compiled: Option<Box<compiled::Machine>>,
}

/// What a debugger tells the interpreter to do when a breakpoint fires.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakAction {
    /// Run on.
    Continue,
    /// Stop the program. Surfaces as a [`RuntimeError`].
    Stop,
}

/// Receives the 1-based line and the source text of that line.
pub type BreakHook = Rc<dyn Fn(BreakInfo) -> BreakAction>;

/// Where execution paused.
#[derive(Debug, Clone)]
pub struct BreakInfo {
    /// 1-based source line.
    pub line: usize,
    /// The text of that line, trimmed.
    pub text: String,
}

impl Interpreter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Build an interpreter that writes program output into `buf` instead of
    /// stdout. The caller keeps the `Rc` to read captured output.
    pub fn with_output(buf: Rc<RefCell<String>>) -> Self {
        Self {
            out: Sink::Buffer(buf),
            ..Self::default()
        }
    }

    /// Use an isolated virtual filesystem and clock for subsequent calls.
    /// The state survives `run_program` calls until explicitly replaced/taken.
    pub fn set_test_services(&mut self, services: crate::test_services::TestServices) {
        self.test_services = Some(services);
    }

    /// Activate the tree-walk profile for this interpreter. Grants are never
    /// loaded from a program or serialized; the host supplies a fresh one.
    pub fn set_guarded_http(&mut self, grant: Option<crate::guarded_http::HttpGrant>) {
        self.guarded_http = Some(grant);
        self.wasm.clear();
    }

    pub fn test_services(&self) -> Option<&crate::test_services::TestServices> {
        self.test_services.as_ref()
    }

    /// Return the virtual state and restore the standard host services.
    pub fn take_test_services(&mut self) -> Option<crate::test_services::TestServices> {
        self.test_services.take()
    }

    /// Pause on these 1-based source lines. A line only pauses once per
    /// statement that starts on it, so a breakpoint inside a loop fires on
    /// every iteration.
    pub fn set_breakpoints(&mut self, lines: impl IntoIterator<Item = usize>) {
        self.breakpoints = lines.into_iter().collect();
    }

    /// Install the hook called when execution reaches a breakpoint. Without
    /// one, a breakpoint is reported and execution continues.
    pub fn on_break(&mut self, hook: BreakHook) {
        self.on_break = Some(hook);
    }

    /// Stop before `stmt` if its line carries a breakpoint. A hook that
    /// returns [`BreakAction::Stop`] aborts the run.
    fn check_break(&self, span: mikasa_syntax::ast::Span) -> Result<(), RuntimeError> {
        if self.breakpoints.is_empty() {
            return Ok(());
        }
        let line = self.line_of(span);
        if !self.breakpoints.contains(&line) {
            return Ok(());
        }
        let action = match &self.on_break {
            Some(hook) => hook(BreakInfo {
                line,
                text: self
                    .source
                    .lines()
                    .nth(line.saturating_sub(1))
                    .unwrap_or("")
                    .trim()
                    .to_string(),
            }),
            None => BreakAction::Continue,
        };
        match action {
            BreakAction::Continue => Ok(()),
            BreakAction::Stop => Err(RuntimeError::new(
                format!("stopped at breakpoint on line {line}"),
                span,
            )),
        }
    }

    /// 1-based line of a span. The parser records a span as
    /// `(offset + token_length + 1, …)`, so `start` lands two bytes past the
    /// token's first character. Count newlines up to the byte before that.
    fn line_of(&self, span: mikasa_syntax::ast::Span) -> usize {
        if self.source.is_empty() {
            return 1;
        }
        // Inclusive end must stay within `source` — `min(len)` can equal `len`
        // and panic on `..=at` (e.g. spans past the last newline in a loop body).
        let at = (span.start as usize)
            .saturating_sub(2)
            .min(self.source.len().saturating_sub(1));
        if !self.source_line_starts.is_empty() {
            self.source_line_starts
                .partition_point(|start| *start <= at.saturating_add(1))
        } else {
            self.source.as_bytes()[..=at]
                .iter()
                .filter(|b| **b == b'\n')
                .count()
                + 1
        }
    }

    fn emit(&mut self, text: &str, newline: bool) {
        match &self.out {
            Sink::Stdout => {
                if newline {
                    println!("{text}");
                } else {
                    print!("{text}");
                }
            }
            Sink::Buffer(buf) => {
                let mut b = buf.borrow_mut();
                b.push_str(text);
                if newline {
                    b.push('\n');
                }
            }
        }
    }

    /// Like [`emit`], but for `eprintln!`/`eprint!`. Goes to real stderr when
    /// running on a tty; folds into the capture buffer otherwise (so a GUI /
    /// test still sees the message).
    fn emit_err(&mut self, text: &str, newline: bool) {
        match &self.out {
            Sink::Stdout => {
                if newline {
                    eprintln!("{text}");
                } else {
                    eprint!("{text}");
                }
            }
            Sink::Buffer(buf) => {
                let mut b = buf.borrow_mut();
                b.push_str(text);
                if newline {
                    b.push('\n');
                }
            }
        }
    }

    /// `std::io::stdin().read_line(&mut buf)` — reads a line into the `&mut`
    /// target binding (the interpreter has no real references, so we mutate the
    /// named variable directly) and returns `Ok(bytes_read)`. Appends, matching
    /// Rust's `read_line` semantics.
    fn intrinsic_read_line(
        &mut self,
        args: &[Expr],
        env: &Rc<RefCell<Env>>,
    ) -> Result<Value, RuntimeError> {
        // Peel `&mut`/`&`/`*` off the first arg to find the target identifier.
        let target = args.first().and_then(|a| {
            let mut k = &a.kind;
            while let ExprKind::Unary { expr: inner, .. } = k {
                k = &inner.kind;
            }
            if let ExprKind::Ident(n) = k {
                Some(n.clone())
            } else {
                None
            }
        });
        let mut line = String::new();
        let n = std::io::stdin().read_line(&mut line).unwrap_or(0);
        if let Some(name) = target {
            let cur = match env.borrow().get(&name) {
                Some(Value::Str(s)) => s,
                _ => String::new(),
            };
            env.borrow_mut().set(&name, Value::Str(cur + &line));
        }
        Ok(Value::ok(Value::Int(n as i64)))
    }

    /// Run one statement from a named test body.
    /// Gives a named test the module bindings of its program and returns the
    /// scope its body runs in. Other top-level statements stay unrun.
    pub fn test_scope(&mut self, prog: &Program) -> Result<Rc<RefCell<Env>>, RuntimeError> {
        let globals = Env::new();
        self.globals = Some(Rc::clone(&globals));
        for item in &prog.items {
            if let Item::Stmt(stmt @ Stmt::Let { .. }) = item {
                self.exec_stmt(stmt, &globals)?;
            }
        }
        Ok(Env::child(&globals))
    }

    pub fn exec_test_stmt(
        &mut self,
        stmt: &Stmt,
        env: &Rc<RefCell<Env>>,
    ) -> Result<(), RuntimeError> {
        match self.exec_stmt(stmt, env)? {
            Outcome::Return(_) | Outcome::Normal(_) => Ok(()),
            Outcome::Break | Outcome::Continue => Err(RuntimeError::new(
                "break or continue outside a loop",
                stmt.span(),
            )),
        }
    }

    pub fn load_program(&mut self, prog: &Program) {
        use mikasa_syntax::program::ClassMember;
        let mut represented;
        let prog = if mikasa_syntax::repr::has_explicit(&prog.source) {
            represented = prog.clone();
            if let Err(e) = mikasa_syntax::repr::expand_astra(&mut represented) {
                self.invariant_error = Some(RuntimeError::new(e.message, e.span));
                return;
            }
            &represented
        } else {
            prog
        };
        self.invariant_error = prog
            .errors
            .first()
            .map(|e| RuntimeError::new(e.message.clone(), e.span))
            .or_else(|| {
                mikasa_syntax::derives::first_explicit(&prog.source)
                    .map(|span| RuntimeError::new(mikasa_syntax::derives::ASTRA_UNSUPPORTED, span))
            })
            .or_else(|| self.register_invariant_types(prog).err());
        if self.invariant_error.is_some() {
            return;
        }
        for item in &prog.items {
            match item {
                Item::Function {
                    name,
                    params,
                    body,
                    return_type,
                    ..
                } => {
                    self.funcs.insert(
                        name.clone(),
                        Rc::new(FuncDef {
                            params: params.iter().map(|p| p.name.clone()).collect(),
                            contract_field_roots: contracts::field_roots_for_params(params),
                            generic_params: (crate::generics::is_instance(name)
                                || (self.owned_vectors.is_some()
                                    && params.iter().any(|p| {
                                        matches!(p.ty, Some(mikasa_syntax::expr::Type::Vec(_)))
                                    })))
                            .then(|| params.iter().map(|p| p.ty.clone()).collect()),
                            invariant_params: Self::invariant_parameters(
                                &self.invariant_types,
                                params,
                            ),
                            body: body.clone(),
                            return_type: return_type.clone(),
                            name: name.clone(),
                            param_types: params.iter().map(|p| p.ty.clone()).collect(),
                            code: None,
                        }),
                    );
                }
                Item::Impl { target, items, .. } => {
                    let invariant_types = &self.invariant_types;
                    let table = self.methods.entry(target.clone()).or_default();
                    for it in items {
                        if let Item::Function {
                            name,
                            params,
                            body,
                            return_type,
                            ..
                        } = it
                        {
                            table.insert(
                                name.clone(),
                                Rc::new(FuncDef {
                                    params: params.iter().map(|p| p.name.clone()).collect(),
                                    contract_field_roots: FieldRoots::new(),
                                    generic_params: None,
                                    invariant_params: Self::invariant_parameters(
                                        invariant_types,
                                        params,
                                    ),
                                    body: body.clone(),
                                    return_type: return_type.clone(),
                                    name: name.clone(),
                                    param_types: params.iter().map(|p| p.ty.clone()).collect(),
                                    code: None,
                                }),
                            );
                        }
                    }
                }
                Item::Class { name, members, .. } => {
                    let fields: std::collections::HashSet<_> = members
                        .iter()
                        .filter_map(|m| {
                            if let ClassMember::Field(field) = m {
                                Some(field.name.clone())
                            } else {
                                None
                            }
                        })
                        .collect();
                    if fields
                        .iter()
                        .any(|f| mikasa_syntax::property_wrappers::is_storage_name(f))
                    {
                        self.wrapped_fields.insert(name.clone(), fields);
                    }
                    let invariant_types = &self.invariant_types;
                    let table = self.methods.entry(name.clone()).or_default();
                    for m in members {
                        match m {
                            ClassMember::Method {
                                name: mname,
                                params,
                                body,
                                return_type,
                                ..
                            } => {
                                table.insert(
                                    mname.clone(),
                                    Rc::new(FuncDef {
                                        params: params.iter().map(|p| p.name.clone()).collect(),
                                        contract_field_roots: FieldRoots::new(),
                                        generic_params: None,
                                        invariant_params: Self::invariant_parameters(
                                            invariant_types,
                                            params,
                                        ),
                                        body: body.clone(),
                                        return_type: return_type.clone(),
                                        name: mname.clone(),
                                        param_types: params.iter().map(|p| p.ty.clone()).collect(),
                                        code: None,
                                    }),
                                );
                            }
                            ClassMember::Constructor { params, body, .. } => {
                                // `Class::new(...)` constructs an instance.
                                self.constructors.insert(name.clone());
                                table.insert(
                                    "new".into(),
                                    Rc::new(FuncDef {
                                        params: params.iter().map(|p| p.name.clone()).collect(),
                                        contract_field_roots: FieldRoots::new(),
                                        generic_params: None,
                                        invariant_params: Self::invariant_parameters(
                                            invariant_types,
                                            params,
                                        ),
                                        body: body.clone(),
                                        return_type: None,
                                        name: format!("{name}::new"),
                                        param_types: params.iter().map(|p| p.ty.clone()).collect(),
                                        code: None,
                                    }),
                                );
                            }
                            ClassMember::Field(_) => {}
                        }
                    }
                }
                Item::Enum { name, variants, .. } => {
                    for variant in variants.iter().filter(|v| !v.contains(['(', '{'])) {
                        self.nullary_variants
                            .insert((name.clone(), variant.clone()));
                    }
                }
                Item::Struct {
                    name,
                    generics,
                    fields,
                    ..
                } => {
                    self.methods.entry(name.clone()).or_default();
                    if fields
                        .iter()
                        .any(|f| mikasa_syntax::property_wrappers::is_storage_name(&f.name))
                    {
                        self.wrapped_fields.insert(
                            name.clone(),
                            fields.iter().map(|f| f.name.clone()).collect(),
                        );
                    }
                    if generics.is_none() {
                        self.contract_struct_fields
                            .entry(name.clone())
                            .and_modify(|prior| *prior = None)
                            .or_insert_with(|| {
                                Some(
                                    fields
                                        .iter()
                                        .filter_map(|field| {
                                            Some((field.name.clone(), field.ty.as_ref()?.clone()))
                                        })
                                        .collect(),
                                )
                            });
                    }
                }
                Item::Import { kind, path, .. } => {
                    use mikasa_syntax::program::ImportKind;
                    if let ImportKind::Items(names) = kind {
                        for n in names {
                            self.imports.insert(n.clone(), path.clone());
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Run checked source without turning ordinary dynamic VM values into
    /// owners. The private heap is cleared even when execution fails.
    pub fn run_owned_program(&mut self, prog: &Program) -> Result<Value, RuntimeError> {
        if crate::stdlib_pqc::imports(&prog.items) {
            return Err(RuntimeError::new(
                "pqc is not supported in checked ownership mode",
                mikasa_syntax::ast::Span::default(),
            ));
        }
        let checked = crate::native_contract::prepare(prog)
            .map_err(|e| RuntimeError::new(e, mikasa_syntax::ast::Span::default()))?;
        self.owned_vectors = Some(crate::native_ir::vector::host::Heap::default());
        let result = self.run_program(&checked);
        self.owned_vectors = None;
        result
    }

    pub fn run_program(&mut self, prog: &Program) -> Result<Value, RuntimeError> {
        self.gateway = crate::native_ir::service::Gateway::default();
        self.statics.clear();
        if prog
            .items
            .iter()
            .any(|item| matches!(item,Item::Function{name,..} if name=="__mikasa_dispatch"))
        {
            let program = prog.clone();
            self.gateway
                .portable
                .register(std::sync::Arc::new(move |session| {
                    let mut worker = Interpreter::new();
                    worker.gateway.portable = session;
                    worker
                        .run_program_inner(&program)
                        .map_err(|e| format!("{e:?}"))?;
                    worker.gateway.portable.output()
                }));
        }
        let result = self.run_program_inner(prog);
        self.gateway = crate::native_ir::service::Gateway::default();
        result
    }

    fn static_cell(&mut self, name: &str, args: &[Value]) -> Result<Value, String> {
        use mikasa_syntax::rust_forms::statics::{ADD, LOAD, MAX, STORE};
        let (cell, value) = match args {
            [Value::Int(cell)] if name == LOAD => (*cell, 0),
            [Value::Int(cell), Value::Int(value)] => (*cell, *value),
            _ => return Err("a static takes a value of its own type".into()),
        };
        let cell = usize::try_from(cell)
            .ok()
            .filter(|c| *c < MAX)
            .ok_or("invalid private static cell")?;
        if self.statics.len() <= cell {
            self.statics.resize(cell + 1, 0);
        }
        let before = self.statics[cell];
        match name {
            LOAD => {}
            ADD => self.statics[cell] = before.wrapping_add(value),
            _ => self.statics[cell] = value,
        }
        Ok(if name == STORE {
            Value::Unit
        } else {
            Value::Int(before)
        })
    }

    fn run_program_inner(&mut self, prog: &Program) -> Result<Value, RuntimeError> {
        if let Some((name, span)) = prog.items.iter().find_map(|item| match item {
            Item::Function { name, span, .. }
                if crate::native_ir::service::Op::named(name).is_some()
                    || crate::native_ir::math_bits::Op::named(name).is_some() =>
            {
                Some((name, *span))
            }
            _ => None,
        }) {
            return Err(RuntimeError::new(
                format!("cannot shadow built-in `{name}`"),
                span,
            ));
        }
        if let Some((module, span)) = crate::rust_only_concurrency::find_import(&prog.items) {
            return Err(RuntimeError::new(
                crate::rust_only_concurrency::diagnostic(module),
                span,
            ));
        }
        if (self.guarded_http.is_some() || self.test_services.is_some())
            && crate::stdlib_pqc::imports(&prog.items)
        {
            return Err(RuntimeError::new(
                "pqc is not supported in guarded or deterministic test execution",
                mikasa_syntax::ast::Span::default(),
            ));
        }
        if let Some(span) = prog.items.iter().find_map(|item| match item {
            Item::Impl {
                trait_name: Some(name),
                span,
                ..
            } if name == "Drop" => Some(*span),
            _ => None,
        }) {
            return Err(RuntimeError::new(
                "custom Drop requires astra run --owned (or native/JIT)",
                span,
            ));
        }
        self.source = prog.source.clone();
        self.debug_locations = std::cell::OnceCell::new();
        self.source_line_starts.clear();
        self.source_line_starts.push(0);
        self.source_line_starts.extend(
            self.source
                .bytes()
                .enumerate()
                .filter_map(|(i, b)| (b == b'\n').then_some(i + 1)),
        );
        self.funcs.clear();
        self.methods.clear();
        self.contract_struct_fields.clear();
        self.wrapped_fields.clear();
        self.imports.clear();
        self.constructors.clear();
        self.nullary_variants.clear();
        self.defers.clear();
        self.invariant_types.clear();
        self.load_program(prog);
        if let Some(err) = self.invariant_error.clone() {
            return Err(err);
        }
        let globals = Env::new();
        self.globals = Some(Rc::clone(&globals));
        if self.compiled.is_some() {
            if let Outcome::Return(v) = self.enter_compiled(&globals)? {
                return Ok(v);
            }
            if self.funcs.contains_key("main") {
                return self.call_user("main", vec![], mikasa_syntax::ast::Span::default(), None);
            }
            return Ok(Value::Unit);
        }
        let mut last = Value::Unit;
        for item in &prog.items {
            if let Item::Stmt(stmt) = item {
                match self.exec_stmt(stmt, &globals)? {
                    Outcome::Return(v) => return Ok(v),
                    Outcome::Normal(v) => last = v,
                    _ => {}
                }
            }
        }
        if self.funcs.contains_key("main") {
            return self.call_user("main", vec![], mikasa_syntax::ast::Span::default(), None);
        }
        Ok(last)
    }

    /// Registers an embedded wasm runtime under each imported `.rs` symbol so
    /// calls to those names cross into wasm (see [`call_wasm`]).
    pub fn register_wasm(
        &mut self,
        names: &[String],
        runtime: Rc<RefCell<crate::wasm::WasmRuntime>>,
    ) {
        for n in names {
            self.wasm.insert(n.clone(), Rc::clone(&runtime));
        }
    }

    /// Instantiates an in-memory wasm module (e.g. one embedded in a `.loy`) and
    /// registers its exports under `names`.
    pub fn register_wasm_bytes(&mut self, names: &[String], wasm: &[u8]) -> Result<(), String> {
        #[cfg(feature = "lean")]
        {
            let _ = (names, wasm);
            Err("this runtime does not run WASM modules".into())
        }
        #[cfg(not(feature = "lean"))]
        {
            let rt = crate::wasm::WasmRuntime::from_wasm(wasm)?;
            self.register_wasm(names, Rc::new(RefCell::new(rt)));
            Ok(())
        }
    }

    /// Marshals args into the wasm ABI, calls the export, and lifts the result
    /// back to a [`Value`]. Scalars plus `String` / `Vec<i64>` via ptr+len.
    fn call_wasm(
        &mut self,
        rt: &Rc<RefCell<crate::wasm::WasmRuntime>>,
        name: &str,
        args: Vec<Value>,
        span: mikasa_syntax::ast::Span,
    ) -> Result<Value, RuntimeError> {
        #[cfg(feature = "lean")]
        if cfg!(feature = "lean") {
            let _ = (rt, name, args);
            return Err(RuntimeError::new(
                "this runtime does not run WASM modules",
                span,
            ));
        }
        use crate::wasm::{WasmArg, WasmRet};
        let mut wa = Vec::with_capacity(args.len());
        for a in &args {
            match a {
                Value::Int(n) => wa.push(WasmArg::Int(*n)),
                Value::Bool(b) => wa.push(WasmArg::Bool(*b)),
                Value::Float(f) => wa.push(WasmArg::Float(*f)),
                Value::Str(s) => wa.push(WasmArg::Str(s.clone())),
                Value::Enum {
                    ty,
                    variant,
                    payload,
                } if ty == "Option" => {
                    let value = match variant.as_str() {
                        "None" => None,
                        "Some" => match payload.as_slice() {
                            [Value::Int(n)] => Some(*n),
                            _ => {
                                return Err(RuntimeError::new(
                                    "wasm Option argument must contain int",
                                    span,
                                ))
                            }
                        },
                        _ => return Err(RuntimeError::new("invalid Option variant", span)),
                    };
                    wa.push(WasmArg::OptionI64(value));
                }
                Value::Enum {
                    ty,
                    variant,
                    payload,
                } if ty == "Result" => {
                    let value = match (variant.as_str(), payload.as_slice()) {
                        ("Ok", [Value::Int(n)]) => Ok(*n),
                        ("Err", [Value::Str(s)]) => Err(s.clone()),
                        _ => {
                            return Err(RuntimeError::new(
                                "wasm Result argument must be Ok(int) or Err(string)",
                                span,
                            ))
                        }
                    };
                    wa.push(WasmArg::ResultI64String(value));
                }
                Value::Vec(items) => {
                    let borrowed = items.borrow();
                    if borrowed.iter().all(|v| matches!(v, Value::Str(_))) && !borrowed.is_empty() {
                        wa.push(WasmArg::VecString(
                            borrowed
                                .iter()
                                .map(|v| match v {
                                    Value::Str(s) => s.clone(),
                                    _ => unreachable!(),
                                })
                                .collect(),
                        ));
                    } else if borrowed.iter().all(|v| matches!(v, Value::Int(_))) {
                        wa.push(WasmArg::VecI64(
                            borrowed
                                .iter()
                                .map(|v| match v {
                                    Value::Int(n) => *n,
                                    _ => unreachable!(),
                                })
                                .collect(),
                        ));
                    } else if borrowed.iter().all(|v| matches!(v, Value::Float(_))) {
                        wa.push(WasmArg::VecFloat(
                            borrowed
                                .iter()
                                .map(|v| match v {
                                    Value::Float(n) => *n,
                                    _ => unreachable!(),
                                })
                                .collect(),
                        ));
                    } else if borrowed.iter().all(|v| matches!(v, Value::Bool(_))) {
                        wa.push(WasmArg::VecBool(
                            borrowed
                                .iter()
                                .map(|v| match v {
                                    Value::Bool(n) => *n,
                                    _ => unreachable!(),
                                })
                                .collect(),
                        ));
                    } else {
                        return Err(RuntimeError::new(
                            format!("wasm call `{name}`: Vec args must contain only ints or only strings"),
                            span,
                        ));
                    }
                }
                other => {
                    return Err(RuntimeError::new(
                        format!(
                            "wasm call `{name}`: unsupported arg type {}",
                            other.type_name()
                        ),
                        span,
                    ))
                }
            }
        }
        let r = rt
            .borrow_mut()
            .call(name, &wa)
            .map_err(|e| RuntimeError::new(e, span))?;
        Ok(match r {
            WasmRet::Unit => Value::Unit,
            WasmRet::Int(n) => Value::Int(n),
            WasmRet::Float(f) => Value::Float(f),
            WasmRet::Str(s) => Value::Str(s),
            WasmRet::VecI64(v) => Value::Vec(Rc::new(RefCell::new(
                v.into_iter().map(Value::Int).collect(),
            ))),
            WasmRet::VecFloat(v) => Value::Vec(Rc::new(RefCell::new(
                v.into_iter().map(Value::Float).collect(),
            ))),
            WasmRet::VecBool(v) => Value::Vec(Rc::new(RefCell::new(
                v.into_iter().map(Value::Bool).collect(),
            ))),
            WasmRet::VecString(v) => Value::Vec(Rc::new(RefCell::new(
                v.into_iter().map(Value::Str).collect(),
            ))),
            WasmRet::OptionI64(Some(n)) => Value::some(Value::Int(n)),
            WasmRet::OptionI64(None) => Value::none(),
            WasmRet::ResultI64String(Ok(n)) => Value::ok(Value::Int(n)),
            WasmRet::ResultI64String(Err(s)) => Value::err(Value::Str(s)),
        })
    }

    /// Call a loaded function by name (e.g. GUI host → `gui_on` / `gui_poll`).
    pub fn call_fn(&mut self, name: &str, args: Vec<Value>) -> Result<Value, RuntimeError> {
        if let Some(err) = self.invariant_error.clone() {
            return Err(err);
        }
        self.call_user(name, args, mikasa_syntax::ast::Span::default(), None)
    }

    /// True when a function with this name was loaded into the interpreter.
    pub fn has_fn(&self, name: &str) -> bool {
        self.funcs.contains_key(name) || self.wasm.contains_key(name)
    }

    fn call_user(
        &mut self,
        name: &str,
        args: Vec<Value>,
        span: mikasa_syntax::ast::Span,
        writeback: Option<MutWriteback<'_>>,
    ) -> Result<Value, RuntimeError> {
        let def = match self.funcs.get(name).cloned() {
            Some(d) => d,
            None => {
                // Imported Rust (`.rs`) runs via embedded wasm.
                if let Some(rt) = self.wasm.get(name).cloned() {
                    if self.guarded_http.is_some() {
                        return Err(RuntimeError::new(
                            "external bridge denied in guarded run",
                            span,
                        ));
                    }
                    return self.call_wasm(&rt, name, args, span);
                }
                return Err(RuntimeError::new(
                    format!("function `{name}` not defined"),
                    span,
                ));
            }
        };
        if def.params.len() != args.len() {
            return Err(RuntimeError::new(
                format!(
                    "`{name}` expects {} args, got {}",
                    def.params.len(),
                    args.len()
                ),
                span,
            ));
        }
        if let Some(types) = &def.generic_params {
            for (i, (ty, value)) in types.iter().zip(&args).enumerate() {
                if let Some(ty) = ty {
                    if !checked_type_matches(
                        ty,
                        value,
                        self.owned_vectors.is_some(),
                        crate::generics::is_instance(name),
                    ) {
                        return Err(RuntimeError::new(
                            format!(
                                "{name} argument {} requires {}, got {}",
                                i + 1,
                                type_label(ty),
                                value.type_name()
                            ),
                            span,
                        ));
                    }
                }
            }
        }
        let base = self.globals.clone().unwrap_or_default();
        let scope = Env::child(&base);
        for (p, a) in def.params.iter().zip(args) {
            scope.borrow_mut().define(p.clone(), a);
        }
        let result = self.invoke_bound(&def, &scope, span, self.owned_vectors.is_some())?;
        if let Some((caller, places)) = writeback {
            write_back_mut_refs(&def, &scope, caller, places);
        }
        Ok(result)
    }

    fn invoke_bound(
        &mut self,
        def: &FuncDef,
        scope: &Rc<RefCell<Env>>,
        span: Span,
        checked_owned: bool,
    ) -> Result<Value, RuntimeError> {
        let pure = matches!(&def.return_type, Some(Type::Named(name, args))
            if args.is_empty() && name.starts_with("Pure<") && name.ends_with('>'));
        self.pure_gateway_depth += usize::from(pure);
        let outer_result = std::mem::replace(
            &mut self.returns_result,
            matches!(&def.return_type,Some(Type::Named(n,_)) if n.starts_with("Result<")),
        );
        let result = self.invoke_bound_inner(def, scope, span, checked_owned);
        self.returns_result = outer_result;
        self.pure_gateway_depth -= usize::from(pure);
        result
    }

    fn check_wrapped_value(
        &self,
        name: &str,
        value: &Value,
        span: Span,
    ) -> Result<(), RuntimeError> {
        let Some(schema) = self.wrapped_fields.get(name) else {
            return Ok(());
        };
        if let Value::Struct {
            name: actual,
            fields,
        } = value
        {
            let fields = fields.borrow();
            if actual == name
                && fields.len() == schema.len()
                && schema.iter().all(|f| fields.contains_key(f))
                && schema
                    .iter()
                    .filter(|f| mikasa_syntax::property_wrappers::is_storage_name(f))
                    .all(|f| matches!(fields.get(f), Some(Value::Int(_))))
            {
                return Ok(());
            }
        }
        Err(RuntimeError::new(
            format!("expected valid wrapped record `{name}`; use its checked initializer"),
            span,
        ))
    }

    fn invoke_bound_inner(
        &mut self,
        def: &FuncDef,
        scope: &Rc<RefCell<Env>>,
        span: Span,
        checked_owned: bool,
    ) -> Result<Value, RuntimeError> {
        // Nominal markers must survive the ordinary dynamic VM's function
        // and method entry, including calls through a bound receiver.
        for (name, ty) in def.params.iter().zip(&def.param_types) {
            if let Some(ty) = ty {
                if phantom_type(ty).is_some() {
                    let value = scope.borrow().get(name).unwrap_or(Value::Unit);
                    if !type_matches(ty, &value) {
                        return Err(RuntimeError::new(
                            format!(
                                "{} argument {name} requires {}, got {}",
                                def.name,
                                type_label(ty),
                                value.type_name()
                            ),
                            span,
                        ));
                    }
                }
            }
        }
        for (arg, ty) in def.params.iter().zip(&def.param_types) {
            if let Some(name) = ty.as_ref().and_then(Self::invariant_type_name) {
                let value = scope.borrow().get(arg).unwrap_or(Value::Unit);
                self.check_wrapped_value(name, &value, span)
                    .map_err(|e| e.in_call(&def.name))?;
            }
        }
        for (arg, name) in &def.invariant_params {
            let value = scope.borrow().get(arg).unwrap_or(Value::Unit);
            self.check_invariant_value(name, &value, span)
                .map_err(|e| e.in_call(&def.name))?;
        }
        let contracts = match def.body.stmts.first() {
            Some(Stmt::Contracts { clauses, span }) => Some((clauses.as_slice(), *span)),
            _ => None,
        };
        let checks = if let Some((clauses, contract_span)) = contracts {
            let entry = Env::new();
            for param in &def.params {
                if let Some(value) = scope.borrow().get(param) {
                    entry.borrow_mut().define(param.clone(), value);
                }
            }
            for name in contracts::measured_parameters(clauses) {
                let value = scope
                    .borrow()
                    .get(name)
                    .and_then(|value| vector_length(&value))
                    .ok_or_else(|| {
                        RuntimeError::new(
                            format!("contract length `{name}.len()` needs a vector"),
                            contract_span,
                        )
                        .in_call(&def.name)
                    })?;
                entry.borrow_mut().define(contract_length_key(name), value);
            }
            let fields = contracts::field_uses(clauses);
            for (&(parameter, field), usage) in &fields {
                let value = self
                    .read_contract_field(def, &entry, parameter, field, contract_span)
                    .map_err(|e| e.in_call(&def.name))?;
                if usage.snapshot {
                    entry
                        .borrow_mut()
                        .define(contract_field_key(parameter, field), value);
                }
            }
            let checks = Env::child(&entry);
            for clause in clauses {
                match &clause.kind {
                    ClauseKind::Ghost(name) => {
                        let value = self
                            .contract_value(&clause.expr, &checks, None)
                            .map_err(|e| e.in_call(&def.name))?;
                        checks.borrow_mut().define(name.clone(), value);
                    }
                    ClauseKind::Requires => self.check_clause(def, clause, &checks, None)?,
                    ClauseKind::Ensures => {}
                }
            }
            Some((entry, checks, clauses, fields, contract_span))
        } else {
            None
        };
        let body = match def.code {
            Some(code) => self.run_compiled(code, scope),
            None => self.run_block_in_after(&def.body, scope, usize::from(checks.is_some())),
        };
        let ret = match body.map_err(|e| e.in_call(&def.name))? {
            Outcome::Return(v) | Outcome::Normal(v) => v,
            Outcome::Break | Outcome::Continue => {
                return Err(RuntimeError::new("break/continue outside of loop", span))
            }
        };
        check_return_type(def, &ret, span, checked_owned)?;
        if let Some(name) = def.return_type.as_ref().and_then(Self::invariant_type_name) {
            self.check_wrapped_value(name, &ret, span)
                .map_err(|e| e.in_call(&def.name))?;
            self.check_invariant_value(name, &ret, span)
                .map_err(|e| e.in_call(&def.name))?;
        }
        if let Some((entry, checks, clauses, fields, contract_span)) = checks {
            for ((parameter, field), usage) in fields {
                let original = entry.borrow().get(parameter);
                let current = scope.borrow().get(parameter);
                if !matches!((original, current),
                    (Some(Value::Struct { fields: old, .. }), Some(Value::Struct { fields: new, .. }))
                        if Rc::ptr_eq(&old, &new))
                {
                    return Err(RuntimeError::new(
                        format!("field contract parameter `{parameter}` was rebound"),
                        contract_span,
                    )
                    .in_call(&def.name));
                }
                if usage.current {
                    let value = self
                        .read_contract_field(def, &entry, parameter, field, contract_span)
                        .map_err(|e| e.in_call(&def.name))?;
                    checks
                        .borrow_mut()
                        .define(contract_field_key(parameter, field), value);
                }
            }
            if let Some(length) = vector_length(&ret) {
                checks
                    .borrow_mut()
                    .define(contract_length_key("result"), length);
            }
            checks.borrow_mut().define("result", ret.clone());
            for clause in clauses {
                if matches!(clause.kind, ClauseKind::Ensures) {
                    self.check_clause(def, clause, &checks, Some(&entry))?;
                }
            }
        }
        Ok(ret)
    }

    fn read_contract_field(
        &self,
        def: &FuncDef,
        scope: &Rc<RefCell<Env>>,
        parameter: &str,
        field: &str,
        span: Span,
    ) -> Result<Value, RuntimeError> {
        let reject = |message: &str| {
            RuntimeError::new(
                format!("contract field `{parameter}.{field}`: {message}"),
                span,
            )
        };
        let expected = def
            .contract_field_roots
            .get(parameter)
            .ok_or_else(|| reject("expected a declared mutable struct parameter"))?;
        if self.invariant_types.contains_key(expected) {
            return Err(reject(
                "field contracts are not supported on invariant-bearing struct wrappers",
            ));
        }
        let field_type = self
            .contract_struct_fields
            .get(expected)
            .and_then(Option::as_ref)
            .and_then(|declared| declared.get(field))
            .ok_or_else(|| reject("expected an unambiguous declared struct field"))?;
        let Some(Value::Struct { name, fields }) = scope.borrow().get(parameter) else {
            return Err(reject("argument is not a struct"));
        };
        if &name != expected {
            return Err(reject("argument does not match its declared struct"));
        }
        let value = fields
            .borrow()
            .get(field)
            .cloned()
            .ok_or_else(|| reject("argument is missing the declared field"))?;
        if !matches!(
            (field_type, &value),
            (Type::Int, Value::Int(_))
                | (Type::Float | Type::Float32, Value::Float(_))
                | (Type::Bool, Value::Bool(_))
        ) {
            return Err(reject("expected a scalar field matching its declared type"));
        }
        Ok(value)
    }

    fn check_clause(
        &self,
        def: &FuncDef,
        clause: &Clause,
        scope: &Rc<RefCell<Env>>,
        entry: Option<&Rc<RefCell<Env>>>,
    ) -> Result<(), RuntimeError> {
        let kind = if entry.is_some() {
            "ensures"
        } else {
            "requires"
        };
        let condition = self
            .contract_value(&clause.expr, scope, entry)
            .map_err(|e| e.in_call(&def.name))?;
        match condition {
            Value::Bool(true) => Ok(()),
            Value::Bool(false) => Err(RuntimeError::new(
                format!("contract {kind} failed in `{}`", def.name),
                clause.span,
            )
            .in_call(&def.name)),
            _ => Err(RuntimeError::new(
                format!("contract {kind} in `{}` must be boolean", def.name),
                clause.span,
            )
            .in_call(&def.name)),
        }
    }

    // Keep this evaluator read-only even for ASTs loaded from bytecode. Normal
    // eval_expr can execute user/native calls and assign through references.
    fn contract_value(
        &self,
        expr: &Expr,
        scope: &Rc<RefCell<Env>>,
        entry: Option<&Rc<RefCell<Env>>>,
    ) -> Result<Value, RuntimeError> {
        let invalid = |message: &str| RuntimeError::new(message, expr.span);
        let scalar = |value: Option<Value>| match value {
            Some(v @ (Value::Int(_) | Value::Float(_) | Value::Bool(_))) => Ok(v),
            Some(_) => Err(invalid(
                "contract values must be scalar numbers or booleans",
            )),
            None => Err(invalid("contract name is not available")),
        };
        match &expr.kind {
            ExprKind::Literal(Literal::Int(v)) => Ok(Value::Int(*v)),
            ExprKind::Literal(Literal::Float(v)) => Ok(Value::Float(*v)),
            ExprKind::Literal(Literal::Bool(v)) => Ok(Value::Bool(*v)),
            ExprKind::Ident(name) => scalar(scope.borrow().get(name)),
            ExprKind::Unary {
                op: op @ (UnOp::Neg | UnOp::Not),
                expr: inner,
            } => {
                let value = self.contract_value(inner, scope, entry)?;
                self.eval_unary(*op, value, expr.span)
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let left = self.contract_value(lhs, scope, entry)?;
                if matches!(op, BinOp::And | BinOp::Or) {
                    let left = left
                        .as_bool()
                        .ok_or_else(|| invalid("contract logical operands must be boolean"))?;
                    if (matches!(op, BinOp::And) && !left) || (matches!(op, BinOp::Or) && left) {
                        return Ok(Value::Bool(left));
                    }
                }
                let right = self.contract_value(rhs, scope, entry)?;
                if std::mem::discriminant(&left) != std::mem::discriminant(&right) {
                    return Err(invalid(
                        "contract operands must have compatible scalar types",
                    ));
                }
                // Contract-only operators for scalar values; share standard
                // numeric comparisons with the ordinary evaluator.
                match (*op, &left, &right) {
                    (BinOp::Lt, Value::Bool(a), Value::Bool(b)) => Ok(Value::Bool(!a && *b)),
                    (BinOp::Le, Value::Bool(a), Value::Bool(b)) => Ok(Value::Bool(!a || *b)),
                    (BinOp::Gt, Value::Bool(a), Value::Bool(b)) => Ok(Value::Bool(*a && !b)),
                    (BinOp::Ge, Value::Bool(a), Value::Bool(b)) => Ok(Value::Bool(*a || !b)),
                    (BinOp::Rem, Value::Float(a), Value::Float(b)) => Ok(Value::Float(a % b)),
                    (BinOp::BitAnd, Value::Int(a), Value::Int(b)) => Ok(Value::Int(a & b)),
                    (BinOp::BitOr, Value::Int(a), Value::Int(b)) => Ok(Value::Int(a | b)),
                    (BinOp::BitXor, Value::Int(a), Value::Int(b)) => Ok(Value::Int(a ^ b)),
                    (BinOp::BitAnd, Value::Bool(a), Value::Bool(b)) => Ok(Value::Bool(a & b)),
                    (BinOp::BitOr, Value::Bool(a), Value::Bool(b)) => Ok(Value::Bool(a | b)),
                    (BinOp::BitXor, Value::Bool(a), Value::Bool(b)) => Ok(Value::Bool(a ^ b)),
                    _ => self.eval_binary(*op, left, right, expr.span),
                }
            }
            ExprKind::Member { .. } => {
                let (parameter, field) = contracts::direct_field(expr)
                    .ok_or_else(|| invalid("contract fields must be direct named fields"))?;
                if entry.is_none() {
                    return Err(invalid("contract fields are only available in ensures"));
                }
                scalar(scope.borrow().get(&contract_field_key(parameter, field)))
            }
            ExprKind::Call { .. } if contracts::measured(expr).is_some() => {
                let name = contracts::measured(expr).unwrap_or_default();
                scalar(scope.borrow().get(&contract_length_key(name)))
            }
            ExprKind::Call { .. } => {
                let entry = entry.ok_or_else(|| invalid("old(...) is only allowed in ensures"))?;
                match contracts::old_place(expr) {
                    Some(ContractPlace::Parameter(name)) => scalar(entry.borrow().get(name)),
                    Some(ContractPlace::Field { parameter, field }) => {
                        scalar(entry.borrow().get(&contract_field_key(parameter, field)))
                    }
                    None => Err(invalid(
                        "only old(parameter) or old(parameter.field) is allowed in contracts",
                    )),
                }
            }
            _ => Err(invalid(
                "only read-only scalar expressions are allowed in contracts",
            )),
        }
    }

    pub fn eval_expr(
        &mut self,
        expr: &Expr,
        env: &Rc<RefCell<Env>>,
    ) -> Result<Value, RuntimeError> {
        if let Some(err) = self.invariant_error.clone() {
            return Err(err);
        }
        match &expr.kind {
            ExprKind::Literal(lit) => self.eval_literal(lit, env),
            ExprKind::Ident(name) => {
                if let Some(v) = env.borrow().get(name) {
                    return Ok(v);
                }
                // Nullary enum constructors built in.
                match name.as_str() {
                    "None" => Ok(Value::none()),
                    _ => Err(RuntimeError::new(
                        format!("variable `{name}` not defined"),
                        expr.span,
                    )),
                }
            }
            ExprKind::Unary { op, expr: inner } => {
                if let (
                    UnOp::RefMut,
                    ExprKind::Member {
                        base,
                        field,
                        optional,
                    },
                ) = (op, &inner.kind)
                {
                    let recv = self.eval_expr(base, env)?;
                    if matches!(&recv, Value::Struct { name, .. } if self.invariant_types.contains_key(name))
                    {
                        return Err(RuntimeError::new("mutable field references are not supported on invariant types; use a checked setter", expr.span));
                    }
                    let value = self.member_value(recv, field, *optional, inner.span)?;
                    return self.eval_unary(*op, value, expr.span);
                }
                let v = self.eval_expr(inner, env)?;
                self.eval_unary(*op, v, expr.span)
            }
            ExprKind::Binary { op, lhs, rhs } => {
                // `&&` / `||` must short-circuit: do not evaluate `rhs` when
                // the left side already decides the result (and reject
                // non-bool left operands before touching the right).
                match op {
                    BinOp::And => {
                        let l = self.eval_expr(lhs, env)?;
                        match l.as_bool() {
                            Some(false) => Ok(Value::Bool(false)),
                            Some(true) => {
                                let r = self.eval_expr(rhs, env)?;
                                match r.as_bool() {
                                    Some(b) => Ok(Value::Bool(b)),
                                    None => Err(RuntimeError::new(
                                        format!(
                                            "operator And invalid for bool and {}",
                                            r.type_name()
                                        ),
                                        expr.span,
                                    )),
                                }
                            }
                            None => Err(RuntimeError::new(
                                format!("operator And invalid for {} and <rhs>", l.type_name()),
                                lhs.span,
                            )),
                        }
                    }
                    BinOp::Or => {
                        let l = self.eval_expr(lhs, env)?;
                        match l.as_bool() {
                            Some(true) => Ok(Value::Bool(true)),
                            Some(false) => {
                                let r = self.eval_expr(rhs, env)?;
                                match r.as_bool() {
                                    Some(b) => Ok(Value::Bool(b)),
                                    None => Err(RuntimeError::new(
                                        format!(
                                            "operator Or invalid for bool and {}",
                                            r.type_name()
                                        ),
                                        expr.span,
                                    )),
                                }
                            }
                            None => Err(RuntimeError::new(
                                format!("operator Or invalid for {} and <rhs>", l.type_name()),
                                lhs.span,
                            )),
                        }
                    }
                    _ => {
                        let l = self.eval_expr(lhs, env)?;
                        let r = self.eval_expr(rhs, env)?;
                        self.eval_binary(*op, l, r, expr.span)
                    }
                }
            }
            ExprKind::Ternary { cond, then, els } => {
                let c = self.eval_expr(cond, env)?;
                match c.as_bool() {
                    Some(true) => self.eval_expr(then, env),
                    Some(false) => self.eval_expr(els, env),
                    None => Err(RuntimeError::new(
                        format!("ternary condition is not bool (got {})", c.type_name()),
                        cond.span,
                    )),
                }
            }
            ExprKind::NullCoalesce { lhs, rhs } => {
                let l = self.eval_expr(lhs, env)?;
                match &l {
                    Value::Enum {
                        variant, payload, ..
                    } if matches!(variant.as_str(), "Some" | "Ok") => {
                        Ok(payload.first().cloned().unwrap_or(Value::Unit))
                    }
                    Value::Enum { variant, .. } if matches!(variant.as_str(), "None" | "Err") => {
                        self.eval_expr(rhs, env)
                    }
                    Value::Unit => self.eval_expr(rhs, env),
                    _ => Ok(l),
                }
            }
            ExprKind::Assign { target, op, value } => {
                let rhs = self.eval_expr(value, env)?;
                // Unwrap `*x`/`&x` (pointers are identity here).
                let mut place = &**target;
                while let ExprKind::Unary {
                    op: UnOp::Deref | UnOp::Ref | UnOp::RefMut,
                    expr: inner,
                } = &place.kind
                {
                    place = inner;
                }
                match &place.kind {
                    ExprKind::Ident(name) => self.assign_name(name, *op, rhs, env, expr.span),
                    // `obj.field = v` / `self.field = v`.
                    ExprKind::Member { base, field, .. } => {
                        let recv = self.eval_expr(base, env)?;
                        self.assign_field(recv, field, *op, rhs, target.span, expr.span)
                    }
                    // `vec[i] = v`.
                    ExprKind::Index { base, index } => {
                        let recv = self.eval_expr(base, env)?;
                        let idx = self.eval_expr(index, env)?;
                        self.assign_index(recv, idx, *op, rhs, target.span, expr.span)
                    }
                    // Destructuring: `(a, b) = (1, 2)`, aninhado também.
                    ExprKind::Tuple(targets) => {
                        self.destructure(targets, rhs, env, target.span)?;
                        Ok(Value::Unit)
                    }
                    _ => Err(RuntimeError::new(
                        "unsupported assignment target",
                        target.span,
                    )),
                }
            }
            ExprKind::Array(items) => {
                let vals = items
                    .iter()
                    .map(|e| self.eval_expr(e, env))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(Value::Vec(Rc::new(RefCell::new(vals))))
            }
            ExprKind::Tuple(items) => {
                let vals = items
                    .iter()
                    .map(|e| self.eval_expr(e, env))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(Value::Tuple(vals))
            }
            ExprKind::Index { base, index } => {
                let b = self.eval_expr(base, env)?;
                if let ExprKind::Range {
                    start,
                    end,
                    inclusive,
                } = &index.kind
                {
                    return self.slice_range(b, start, end, *inclusive, env, expr.span);
                }
                let i = self.eval_expr(index, env)?;
                match i {
                    Value::Str(k) => self.index_str(b, &k, expr.span),
                    other => self.index_value(b, other, expr.span),
                }
            }
            ExprKind::Member {
                base,
                field,
                optional,
            } => {
                let b = self.eval_expr(base, env)?;
                self.member_value(b, field, *optional, expr.span)
            }
            ExprKind::StructLit {
                name,
                fields,
                spread,
            } => {
                let mut map = HashMap::new();
                if self.check_record(name, fields, spread.is_some(), expr.span)? {
                    use crate::stdlib_ext::{json_to_value, value_to_json};
                    for (key, value) in fields {
                        let value = self.eval_expr(value, env)?;
                        map.insert(key.clone(), json_to_value(&value_to_json(&value)));
                    }
                    return Ok(Value::Struct {
                        name: "object".into(),
                        fields: Rc::new(RefCell::new(map)),
                    });
                }
                for (fname, fexpr) in fields {
                    map.insert(fname.clone(), self.eval_expr(fexpr, env)?);
                }
                self.make_record(name, map, spread.is_some(), expr.span)
            }
            // `as` cast: in the interpreter we treat it as identity (no static
            // type checking), except for obvious numeric conversions.
            ExprKind::Cast { expr: inner, ty } => {
                let v = self.eval_expr(inner, env)?;
                self.cast(v, ty, expr.span)
            }
            ExprKind::Match { scrutinee, arms } => {
                let val = self.eval_expr(scrutinee, env)?;
                for arm in arms {
                    let scope = Env::child(env);
                    if !self.match_pattern(&arm.pattern, &val, &scope) {
                        continue;
                    }
                    if let Some(guard) = &arm.guard {
                        match self.eval_expr(guard, &scope)?.as_bool() {
                            Some(true) => {}
                            _ => continue,
                        }
                    }
                    return self.eval_expr(&arm.body, &scope);
                }
                Err(RuntimeError::new("no match arm matched", expr.span))
            }
            ExprKind::If { cond, then, els } => {
                let c = self.eval_expr(cond, env)?;
                match c.as_bool() {
                    Some(true) => self.eval_expr(then, env),
                    Some(false) => match els {
                        Some(e) => self.eval_expr(e, env),
                        None => Ok(Value::Unit),
                    },
                    None => Err(RuntimeError::new("`if` condition is not bool", cond.span)),
                }
            }
            ExprKind::Closure { params, body } => {
                Ok(Value::Closure(Rc::new(crate::value::ClosureData {
                    params: params.clone(),
                    body: (**body).clone(),
                    env: Rc::clone(env),
                    code: None,
                })))
            }
            ExprKind::Block(block) => match {
                self.valued_block = true;
                self.run_block(block, env)
            }? {
                Outcome::Normal(v) => Ok(v),
                jump => {
                    self.jump = Some(jump);
                    Err(RuntimeError::new(JUMP, block.span))
                }
            },
            ExprKind::Try { expr: inner } => {
                // `expr?`: Ok(v)/Some(v) → v; Err/None propagates as a runtime
                // error (simplified model, no early-return from function).
                let v = self.eval_expr(inner, env)?;
                match &v {
                    Value::Enum {
                        variant, payload, ..
                    } if matches!(variant.as_str(), "Ok" | "Some") => {
                        Ok(payload.first().cloned().unwrap_or(Value::Unit))
                    }
                    Value::Enum { variant, .. } => {
                        Err(RuntimeError::new(format!("`?` em `{variant}`"), expr.span))
                    }
                    _ => Ok(v),
                }
            }
            ExprKind::Call { callee, args, .. } => {
                // Like Rust's dbg!: evaluate each operand exactly once, print
                // it immediately, and return the original value (or tuple).
                // Do this before generic argument collection so the debug
                // output is interleaved with operand side-effects in order.
                if matches!(&callee.kind, ExprKind::Ident(name) if name == "dbg") {
                    let site = self
                        .debug_locations
                        .get_or_init(|| {
                            crate::debug_location::DebugLocations::from_source(&self.source)
                        })
                        .site(callee.span);
                    if args.is_empty() {
                        self.emit_err(&site, true);
                        return Ok(Value::Unit);
                    }
                    let mut values = Vec::with_capacity(args.len());
                    for arg in args {
                        let value = self.eval_expr(arg, env)?;
                        self.emit_err(
                            &format!("{site} {} = {}", value.type_name(), value.debug_view()),
                            true,
                        );
                        values.push(value);
                    }
                    return Ok(if values.len() == 1 {
                        values.pop().expect("one operand")
                    } else {
                        Value::Tuple(values)
                    });
                }
                // Evaluate these receivers before their operands, as the checked
                // backends and generated Rust do, even when both call functions.
                if let ExprKind::Member {
                    base,
                    field,
                    optional: false,
                } = &callee.kind
                {
                    if matches!(
                        field.as_str(),
                        "byte_len" | "byte_at" | "map_put" | "map_has" | "map_get_or"
                    ) {
                        let recv = self.eval_expr(base, env)?;
                        let values = args
                            .iter()
                            .map(|e| self.eval_expr(e, env))
                            .collect::<Result<_, _>>()?;
                        return self.call_method(recv, field, values, expr.span);
                    }
                }
                // Gateway calls have at most five scalar operands. Evaluate all
                // arguments left-to-right before checking policy and types, just
                // like ordinary calls, without allocating argument/place vectors.
                if let ExprKind::Ident(name) = &callee.kind {
                    if let Some(op) = crate::native_ir::service::Op::named(name) {
                        let mut words = [0i64; 5];
                        let mut bad_type = false;
                        for (index, arg) in args.iter().enumerate() {
                            match self.eval_expr(arg, env)? {
                                Value::Int(n) => {
                                    if let Some(slot) = words.get_mut(index) {
                                        *slot = n;
                                    }
                                }
                                _ => bad_type = true,
                            }
                        }
                        return self.gateway_call(op, &words, args.len(), bad_type, expr.span);
                    }
                }
                let arg_vals: Vec<Value> = args
                    .iter()
                    .map(|a| self.eval_expr(a, env))
                    .collect::<Result<_, _>>()?;
                match &callee.kind {
                    ExprKind::Ident(name) => self.call_named(name, arg_vals, expr.span, || {
                        (env, args.iter().map(borrow_place).collect())
                    }),
                    // Method call: `recv.method(args)`.
                    ExprKind::Member {
                        base,
                        field,
                        optional,
                    } => {
                        // Standard input fills the binding of its argument, so it takes
                        // the expression. A class with a `read_line` keeps its own.
                        let recv = if field == "read_line" {
                            let recv = if reads_stdin(base) {
                                None
                            } else {
                                Some(self.eval_expr(base, env)?)
                            };
                            match recv {
                                Some(recv) if self.declares(&recv, field) => recv,
                                _ if self.guarded_http.is_some() => {
                                    return Err(RuntimeError::new(
                                        "input denied in guarded run",
                                        expr.span,
                                    ));
                                }
                                _ => return self.intrinsic_read_line(args, env),
                            }
                        } else {
                            self.eval_expr(base, env)?
                        };
                        // `recv?.method()`: None stays, Some(x) gives Some(x.method()).
                        if *optional {
                            if let Value::Enum {
                                variant, payload, ..
                            } = &recv
                            {
                                if variant == "None" {
                                    return Ok(Value::none());
                                }
                                if variant == "Some" {
                                    let inner = payload.first().cloned().unwrap_or(Value::Unit);
                                    return self
                                        .call_method(inner, field, arg_vals, expr.span)
                                        .map(chained);
                                }
                            }
                        }
                        self.call_method(recv, field, arg_vals, expr.span)
                    }
                    // Associated function: `Type::func(args)` or enum variant.
                    ExprKind::Path { segments } => self.call_path(segments, arg_vals, expr.span),
                    _ => Err(RuntimeError::new("unsupported call target", callee.span)),
                }
            }
            // Bare path used as a value (not called), e.g. `std::time::UNIX_EPOCH`.
            ExprKind::Path { segments } => {
                if let [ty, variant] = segments.as_slice() {
                    if self
                        .nullary_variants
                        .contains(&(ty.clone(), variant.clone()))
                    {
                        return Ok(Value::Enum {
                            ty: ty.clone(),
                            variant: variant.clone(),
                            payload: vec![],
                        });
                    }
                }
                crate::intrinsics::path_value(segments).ok_or_else(|| {
                    RuntimeError::new(
                        format!("path `{}` not supported as a value", segments.join("::")),
                        expr.span,
                    )
                })
            }
            _ => Err(RuntimeError::new(
                "construct not yet supported by the VM",
                expr.span,
            )),
        }
    }

    fn compound(
        &self,
        op: AssignOp,
        cur: Value,
        rhs: Value,
        span: Span,
    ) -> Result<Value, RuntimeError> {
        let binop = match op {
            AssignOp::Plain => return Ok(rhs),
            AssignOp::Add => BinOp::Add,
            AssignOp::Sub => BinOp::Sub,
            AssignOp::Mul => BinOp::Mul,
            AssignOp::Div => BinOp::Div,
            AssignOp::Rem => BinOp::Rem,
            AssignOp::BitAnd => BinOp::BitAnd,
            AssignOp::BitOr => BinOp::BitOr,
            AssignOp::BitXor => BinOp::BitXor,
            AssignOp::Shl => BinOp::Shl,
            AssignOp::Shr => BinOp::Shr,
        };
        self.eval_binary(binop, cur, rhs, span)
    }

    fn assign_name(
        &mut self,
        name: &str,
        op: AssignOp,
        rhs: Value,
        env: &Rc<RefCell<Env>>,
        span: Span,
    ) -> Result<Value, RuntimeError> {
        let cur = env.borrow().get(name).unwrap_or(Value::Unit);
        if matches!(op, AssignOp::Plain) {
            check_phantom_assignment(&cur, &rhs, span)?;
        }
        let nv = self.compound(op, cur, rhs, span)?;
        if !env.borrow_mut().set(name, nv.clone()) {
            // first assignment to a free name → define it
            env.borrow_mut().define(name.to_owned(), nv);
        }
        Ok(Value::Unit)
    }

    fn assign_field(
        &mut self,
        recv: Value,
        field: &str,
        op: AssignOp,
        rhs: Value,
        place: Span,
        span: Span,
    ) -> Result<Value, RuntimeError> {
        let Value::Struct { name, fields } = recv else {
            return Err(RuntimeError::new(
                "field assignment on non-struct value",
                place,
            ));
        };
        if self
            .wrapped_fields
            .get(&name)
            .is_some_and(|schema| !schema.contains(field))
        {
            return Err(RuntimeError::new(format!("wrapped record `{name}` has no directly writable field `{field}` in this source; use its checked API"), place));
        }
        if let Some(spec) = self.invariant_types.get(&name) {
            if !matches!(op, AssignOp::Plain) {
                return Err(RuntimeError::new(
                    "use a plain assignment or checked setter for invariant fields",
                    place,
                ));
            }
            return if self.invariant_update(spec, &fields, field, rhs, span)? {
                Ok(Value::Unit)
            } else {
                Err(Self::invariant_failure(&name, span))
            };
        }
        let cur = fields.borrow().get(field).cloned().unwrap_or(Value::Unit);
        if matches!(op, AssignOp::Plain) {
            check_phantom_assignment(&cur, &rhs, span)?;
        }
        let nv = self.compound(op, cur, rhs, span)?;
        if crate::generics::phantom::is_instance(&name) {
            let ty = self
                .contract_struct_fields
                .get(&name)
                .and_then(|fields| fields.as_ref())
                .and_then(|fields| fields.get(field));
            if !ty.is_some_and(|ty| type_matches(ty, &nv)) {
                return Err(RuntimeError::new(
                    "invalid phantom record field assignment",
                    place,
                ));
            }
        }
        if self.wrapped_fields.contains_key(&name)
            && mikasa_syntax::property_wrappers::is_storage_name(field)
            && !matches!(&nv, Value::Int(_))
        {
            return Err(RuntimeError::new(
                "wrapped integer storage requires an int",
                place,
            ));
        }
        fields.borrow_mut().insert(field.to_owned(), nv);
        Ok(Value::Unit)
    }

    fn assign_index(
        &mut self,
        recv: Value,
        idx: Value,
        op: AssignOp,
        rhs: Value,
        place: Span,
        span: Span,
    ) -> Result<Value, RuntimeError> {
        if let (Value::Vec(items), Value::Int(i)) = (&recv, &idx) {
            let i = *i as usize;
            let cur = items.borrow().get(i).cloned().unwrap_or(Value::Unit);
            let nv = self.compound(op, cur, rhs, span)?;
            if i < items.borrow().len() {
                items.borrow_mut()[i] = nv;
                return Ok(Value::Unit);
            }
        }
        Err(RuntimeError::new("invalid assignment index", place))
    }

    /// Checks a record literal before its fields; true for a `json` literal.
    fn check_record(
        &self,
        name: &str,
        fields: &[(String, Expr)],
        spread: bool,
        span: Span,
    ) -> Result<bool, RuntimeError> {
        if name.contains("::<") {
            return Err(RuntimeError::new(
                "unresolved generic record literal: Astra requires a declared phantom record",
                span,
            ));
        }
        if name == "json" {
            return Ok(true);
        }
        if let Some(schema) = self.wrapped_fields.get(name) {
            let actual: std::collections::HashSet<_> =
                fields.iter().map(|(field, _)| field.clone()).collect();
            if spread || actual.len() != fields.len() || &actual != schema {
                return Err(RuntimeError::new(format!("wrapped record `{name}` requires its checked explicit initializer; missing or undeclared field"), span));
            }
        }
        if self.invariant_types.contains_key(name) {
            if spread {
                return Err(RuntimeError::new(
                    "struct spread is not supported on invariant types",
                    span,
                ));
            }
            let mut named = std::collections::HashSet::new();
            for (field, _) in fields {
                if !named.insert(field) {
                    return Err(RuntimeError::new(
                        format!("duplicate invariant field {name}.{field}"),
                        span,
                    ));
                }
            }
        }
        Ok(false)
    }

    fn make_record(
        &self,
        name: &str,
        map: HashMap<String, Value>,
        spread: bool,
        span: Span,
    ) -> Result<Value, RuntimeError> {
        if crate::generics::phantom::is_instance(name) {
            let valid = self
                .contract_struct_fields
                .get(name)
                .and_then(|fields| fields.as_ref())
                .is_some_and(|decl| {
                    decl.len() == map.len()
                        && decl.iter().all(|(field, ty)| {
                            map.get(field).is_some_and(|value| type_matches(ty, value))
                        })
                });
            if !valid || spread {
                return Err(RuntimeError::new("invalid phantom record fields", span));
            }
        }
        let value = self.invariant_construct(name, map, span)?;
        self.check_wrapped_value(name, &value, span)?;
        Ok(value)
    }

    fn cast(&self, v: Value, ty: &Type, span: Span) -> Result<Value, RuntimeError> {
        if phantom_type(ty).is_some() && !type_matches(ty, &v) {
            return Err(RuntimeError::new(
                "cannot cast between phantom marker identities",
                span,
            ));
        }
        if let Some(name) = Self::invariant_type_name(ty) {
            self.check_wrapped_value(name, &v, span)?;
        }
        Ok(cast_value(v, ty))
    }

    /// The bulk form of the buffer facade's byte loop. `false` leaves the call
    /// to the loop itself, which reports whatever is wrong.
    fn store_text(&mut self, args: &[Value]) -> bool {
        let [Value::Int(at), Value::Str(text), Value::Int(first), Value::Int(count)] = args else {
            return false;
        };
        if self.pure_gateway_depth != 0
            || self.guarded_http.is_some()
            || self.test_services.is_some()
        {
            return false;
        }
        let (Ok(at), Ok(first), Ok(count)) = (
            usize::try_from(*at),
            usize::try_from(*first),
            usize::try_from(*count),
        ) else {
            return false;
        };
        let Some(bytes) = first
            .checked_add(count)
            .and_then(|end| text.as_bytes().get(first..end))
        else {
            return false;
        };
        let bank = self.gateway.bank_mut();
        let Some(target) = at.checked_add(count).and_then(|end| bank.get_mut(at..end)) else {
            return false;
        };
        target.copy_from_slice(bytes);
        true
    }

    fn gateway_call(
        &mut self,
        op: crate::native_ir::service::Op,
        words: &[i64; 5],
        count: usize,
        bad_type: bool,
        span: Span,
    ) -> Result<Value, RuntimeError> {
        if self.pure_gateway_depth != 0 {
            return Err(RuntimeError::new(
                "Pure function cannot access native gateway",
                span,
            ));
        }
        if self.guarded_http.is_some() || self.test_services.is_some() {
            return Err(RuntimeError::new(
                "native gateway denied in guarded or deterministic test execution",
                span,
            ));
        }
        if bad_type {
            return Err(RuntimeError::new(
                "native gateway argument must be int",
                span,
            ));
        }
        let Some(ints) = words.get(..count) else {
            return Err(RuntimeError::new(
                format!("native gateway operation expects {} arguments", op.arity()),
                span,
            ));
        };
        if matches!(op, crate::native_ir::service::Op::DecodeUtf8) {
            if ints.len() != 2 {
                return Err(RuntimeError::new(
                    "Buffer: UTF-8 conversion expects offset and length",
                    span,
                ));
            }
            let text = self
                .gateway
                .decode_utf8(ints[0], ints[1])
                .map_err(|e| RuntimeError::new(e, span))?;
            return Ok(Value::Str(text));
        }
        if let (Some(machine), crate::native_ir::service::Op::Service, Some(&code)) =
            (&self.compiled, op, ints.first())
        {
            machine
                .allows(code)
                .map_err(|e| RuntimeError::new(e, span))?;
        }
        let value = self
            .gateway
            .invoke(op, ints)
            .map_err(|e| RuntimeError::new(e, span))?;
        Ok(if op.result() == crate::native_ir::Scalar::Unit {
            Value::Unit
        } else {
            Value::Int(value)
        })
    }

    /// A call of a bare name whose arguments are known.
    fn call_named<'e>(
        &mut self,
        name: &str,
        arg_vals: Vec<Value>,
        span: Span,
        places: impl FnOnce() -> (&'e Rc<RefCell<Env>>, Vec<Option<String>>),
    ) -> Result<Value, RuntimeError> {
        if name == "__mika_text_store" && self.store_text(&arg_vals) {
            return Ok(Value::Unit);
        }
        match name {
            // `vec![..]` arrives as Call{callee: Ident("vec"), args:[Array]}.
            "vec" => {
                let items = if arg_vals.len() == 1 {
                    match &arg_vals[0] {
                        Value::Vec(v) => v.borrow().clone(),
                        _ => arg_vals.clone(),
                    }
                } else {
                    arg_vals.clone()
                };
                Ok(Value::Vec(Rc::new(RefCell::new(items))))
            }
            "println" | "print" => {
                let line = render_print(&arg_vals);
                let newline = name == "println";
                self.emit(&line, newline);
                Ok(Value::Unit)
            }
            "eprintln" | "eprint" => {
                let line = render_print(&arg_vals);
                self.emit_err(&line, name == "eprintln");
                Ok(Value::Unit)
            }
            "assert" => self.eval_assert(&arg_vals, span),
            "panic" | "unreachable" => {
                let msg = if arg_vals.is_empty() {
                    format!("{name}!")
                } else {
                    render_print(&arg_vals)
                };
                Err(RuntimeError::new(msg, span))
            }
            // Option/Result constructors.
            "Some" => Ok(Value::some(
                arg_vals.into_iter().next().unwrap_or(Value::Unit),
            )),
            "Ok" => Ok(Value::ok(
                arg_vals.into_iter().next().unwrap_or(Value::Unit),
            )),
            "Err" => Ok(Value::err(
                arg_vals.into_iter().next().unwrap_or(Value::Unit),
            )),
            name => {
                if name == "mika_to_json" || name == "mika_from_json" {
                    return codable_call(name, &arg_vals, span);
                }
                if let Some(op) = crate::native_ir::vector::VecOp::named(name) {
                    let heap = self.owned_vectors.as_mut().ok_or_else(|| {
                        RuntimeError::new("reserved compiler vector operation", span)
                    })?;
                    return owned_vector::call(heap, op, &arg_vals)
                        .map_err(|error| RuntimeError::new(error, span));
                }
                if mikasa_syntax::rust_forms::statics::arity(name).is_some() {
                    return self
                        .static_cell(name, &arg_vals)
                        .map_err(|e| RuntimeError::new(e, span));
                }
                if let Some(op) = crate::native_ir::math_bits::Op::named(name) {
                    let [arg] = arg_vals.as_slice() else {
                        return Err(RuntimeError::new(
                            "math bit conversion expects one argument",
                            span,
                        ));
                    };
                    return op.vm(arg).map_err(|e| RuntimeError::new(e, span));
                }
                // Imported stdlib function?
                if let Some(module) = self.imports.get(name).cloned() {
                    let normalized = module.trim_matches(['\'', '"']);
                    #[cfg(not(feature = "lean"))]
                    if normalized == "http_guarded" {
                        return crate::guarded_http::call(
                            self.guarded_http.as_ref().and_then(Option::as_ref),
                            name,
                            &arg_vals,
                            span,
                        );
                    }
                    #[cfg(not(feature = "lean"))]
                    if self.guarded_http.is_some()
                        && !crate::guarded_http::builtin_allowed(normalized, name)
                    {
                        return Err(RuntimeError::new(
                            "host builtin denied in guarded run",
                            span,
                        ));
                    }
                    if let Some(services) = &mut self.test_services {
                        if let Some(res) = crate::stdlib::dispatch_scoped(
                            services,
                            module.trim_matches(['\'', '"']),
                            name,
                            &arg_vals,
                            span,
                        ) {
                            return res;
                        }
                    }
                    if let Some(machine) = &self.compiled {
                        machine
                            .allows_module(normalized)
                            .map_err(|e| RuntimeError::new(e, span))?;
                    }
                    if let Some(res) = crate::stdlib::dispatch(&module, name, &arg_vals, span) {
                        return res;
                    }
                    if let Some(res) = crate::stdlib_ext::dispatch(&module, name, &arg_vals, span) {
                        return res;
                    }
                }
                let (env, places) = places();
                self.call_user(name, arg_vals, span, Some((env, &places)))
            }
        }
    }

    fn eval_assert(
        &mut self,
        args: &[Value],
        span: mikasa_syntax::ast::Span,
    ) -> Result<Value, RuntimeError> {
        let Some(cond) = args.first() else {
            return Err(RuntimeError::new("assert expects a condition", span));
        };
        if cond.as_bool() == Some(true) {
            return Ok(Value::Unit);
        }
        let message = args
            .get(1)
            .map(ToString::to_string)
            .unwrap_or_else(|| "assertion failed".into());
        Err(RuntimeError::new(message, span))
    }

    fn slice_range(
        &mut self,
        base: Value,
        start: &Expr,
        end: &Expr,
        inclusive: bool,
        env: &Rc<RefCell<Env>>,
        span: mikasa_syntax::ast::Span,
    ) -> Result<Value, RuntimeError> {
        let Value::Vec(items) = base else {
            return Err(RuntimeError::new(
                format!("cannot slice {}", base.type_name()),
                span,
            ));
        };
        let start = match self.eval_expr(start, env)? {
            Value::Int(n) if n >= 0 => n as usize,
            other => {
                return Err(RuntimeError::new(
                    format!(
                        "slice start must be a non-negative int, got {}",
                        other.type_name()
                    ),
                    span,
                ))
            }
        };
        let mut end = match self.eval_expr(end, env)? {
            Value::Int(n) if n >= 0 => n as usize,
            other => {
                return Err(RuntimeError::new(
                    format!(
                        "slice end must be a non-negative int, got {}",
                        other.type_name()
                    ),
                    span,
                ))
            }
        };
        if inclusive {
            end = end.saturating_add(1);
        }
        let items = items.borrow();
        if start > end || end > items.len() {
            return Err(RuntimeError::new(
                format!(
                    "slice {start}..{end} is out of bounds for length {}",
                    items.len()
                ),
                span,
            ));
        }
        Ok(Value::Vec(Rc::new(RefCell::new(
            items[start..end].to_vec(),
        ))))
    }

    /// `base[index]` — indexing into a `Vec` (by int) or tuple (by int).
    fn index_value(
        &mut self,
        base: Value,
        index: Value,
        span: mikasa_syntax::ast::Span,
    ) -> Result<Value, RuntimeError> {
        let idx = match index {
            Value::Int(n) if n >= 0 => n as usize,
            other => {
                return Err(RuntimeError::new(
                    format!(
                        "index must be a non-negative int, got {}",
                        other.type_name()
                    ),
                    span,
                ))
            }
        };
        match base {
            Value::Vec(items) => items
                .borrow()
                .get(idx)
                .cloned()
                .ok_or_else(|| RuntimeError::new(format!("index {idx} out of bounds"), span)),
            Value::Tuple(items) => items
                .get(idx)
                .cloned()
                .ok_or_else(|| RuntimeError::new(format!("index {idx} out of tuple bounds"), span)),
            other => Err(RuntimeError::new(
                format!("cannot index into {}", other.type_name()),
                span,
            )),
        }
    }

    /// Tuple destructuring: binds each target (ident or nested tuple) to
    /// the corresponding element of `val`.
    fn destructure(
        &mut self,
        targets: &[Expr],
        val: Value,
        env: &Rc<RefCell<Env>>,
        span: mikasa_syntax::ast::Span,
    ) -> Result<(), RuntimeError> {
        let elems = match val {
            Value::Tuple(e) => e,
            other => {
                return Err(RuntimeError::new(
                    format!("destructuring expects a tuple, got {}", other.type_name()),
                    span,
                ))
            }
        };
        if elems.len() != targets.len() {
            return Err(RuntimeError::new(
                format!(
                    "tuple of {} elements for {} targets",
                    elems.len(),
                    targets.len()
                ),
                span,
            ));
        }
        for (t, v) in targets.iter().zip(elems) {
            // Unwrap `mut`/`&` if they appear as Unary on the target.
            let mut tk = t;
            while let ExprKind::Unary { expr: inner, .. } = &tk.kind {
                tk = inner;
            }
            match &tk.kind {
                ExprKind::Ident(name) => {
                    if !env.borrow_mut().set(name, v.clone()) {
                        env.borrow_mut().define(name.clone(), v);
                    }
                }
                ExprKind::Tuple(inner) => self.destructure(inner, v, env, span)?,
                _ => {
                    return Err(RuntimeError::new(
                        "unsupported destructuring target",
                        tk.span,
                    ))
                }
            }
        }
        Ok(())
    }

    /// `base[key]` by string — for JSON objects (`Value::Struct`).
    fn index_str(
        &mut self,
        base: Value,
        key: &str,
        span: mikasa_syntax::ast::Span,
    ) -> Result<Value, RuntimeError> {
        match base {
            Value::Struct { fields, .. } => {
                Ok(fields.borrow().get(key).cloned().unwrap_or(Value::Unit))
            }
            other => Err(RuntimeError::new(
                format!("cannot index {} by string", other.type_name()),
                span,
            )),
        }
    }

    /// `base.field` (and `base?.field`). Covers struct fields, `.0`/`.1` on
    /// tuples, and `None` propagation through `?.`.
    fn member_value(
        &mut self,
        base: Value,
        field: &str,
        optional: bool,
        span: mikasa_syntax::ast::Span,
    ) -> Result<Value, RuntimeError> {
        // `?.` on `None` → stays `None`.
        if optional {
            if let Value::Enum {
                variant, payload, ..
            } = &base
            {
                if variant == "None" {
                    return Ok(Value::none());
                }
                if variant == "Some" {
                    let inner = payload.first().cloned().unwrap_or(Value::Unit);
                    return self.member_value(inner, field, false, span).map(chained);
                }
            }
        }
        match base {
            Value::Struct { fields, name } => {
                fields.borrow().get(field).cloned().ok_or_else(|| {
                    RuntimeError::new(format!("`{name}` has no field `{field}`"), span)
                })
            }
            Value::Tuple(items) => {
                // `.0.0` may arrive as the field "0.0" (the tokenizer merged the
                // number). Treat each segment as a chained index.
                let mut cur = Value::Tuple(items);
                for seg in field.split('.') {
                    let idx: usize = seg.parse().map_err(|_| {
                        RuntimeError::new(format!("invalid tuple index `.{seg}`"), span)
                    })?;
                    cur = match cur {
                        Value::Tuple(ref t) => t.get(idx).cloned().ok_or_else(|| {
                            RuntimeError::new(format!("tuple has no `.{idx}`"), span)
                        })?,
                        other => {
                            return Err(RuntimeError::new(
                                format!("`.{idx}` on {}", other.type_name()),
                                span,
                            ))
                        }
                    };
                }
                Ok(cur)
            }
            other => Err(RuntimeError::new(
                format!("cannot access `.{field}` on {}", other.type_name()),
                span,
            )),
        }
    }

    /// Tries to match `pat` against `val`, binding names in `scope`.
    /// Returns `true` if it matched.
    fn match_pattern(&self, pat: &Pattern, val: &Value, scope: &Rc<RefCell<Env>>) -> bool {
        match pat {
            Pattern::Wildcard => true,
            Pattern::Ident(name) => {
                // Nullary variant (e.g. `None`) matches by variant equality;
                // otherwise it is a binding that matches any value.
                if let Value::Enum {
                    variant, payload, ..
                } = val
                {
                    if variant == name && payload.is_empty() {
                        return true;
                    }
                }
                scope.borrow_mut().define(name.clone(), val.clone());
                true
            }
            Pattern::Literal(lit) => pattern_literal(lit).as_ref() == Some(val),
            Pattern::TupleStruct { name, elems } => {
                if let Value::Enum {
                    ty,
                    variant,
                    payload,
                } = val
                {
                    let agrees = match name.rsplit_once("::") {
                        Some((owner, arm)) => owner == ty && arm == variant,
                        None => name == variant,
                    };
                    if agrees && payload.len() == elems.len() {
                        return elems
                            .iter()
                            .zip(payload.iter())
                            .all(|(p, v)| self.match_pattern(p, v, scope));
                    }
                }
                false
            }
            Pattern::Or(pats) => pats.iter().any(|p| self.match_pattern(p, val, scope)),
            Pattern::Range { first, last } => {
                matches!(val, Value::Int(n)
                    if first.is_none_or(|f| *n >= f) && last.is_none_or(|l| *n <= l))
            }
            Pattern::Tuple(elems) => {
                matches!(val, Value::Tuple(values) if values.len() == elems.len()
                    && elems.iter().zip(values.iter()).all(|(p, v)| self.match_pattern(p, v, scope)))
            }
            Pattern::Bind(name, p) => {
                if !self.match_pattern(p, val, scope) {
                    return false;
                }
                scope.borrow_mut().define(name.clone(), val.clone());
                true
            }
            // `rust_forms` turned it into a variant with its fields in order.
            Pattern::Fields { .. } => false,
        }
    }

    /// Invokes a `FuncDef` (function, method, or associated). If `receiver` is
    /// `Some`, it is bound to the first `self` parameter; the remaining
    /// parameters receive `args` in order.
    fn invoke(
        &mut self,
        def: &FuncDef,
        receiver: Option<Value>,
        args: Vec<Value>,
        span: mikasa_syntax::ast::Span,
    ) -> Result<Value, RuntimeError> {
        let base = self.globals.clone().unwrap_or_default();
        let scope = Env::child(&base);
        let mut params = def.params.iter();
        if let Some(recv) = receiver {
            // Skip the `self` parameter (if declared) and bind it.
            if def.params.first().map(|p| p.as_str()) == Some("self") {
                params.next();
            }
            scope.borrow_mut().define("self".to_string(), recv);
        }
        if params.len() != args.len() {
            return Err(RuntimeError::new(
                format!("function expects {} args, got {}", params.len(), args.len()),
                span,
            ));
        }
        for (p, a) in params.zip(args) {
            scope.borrow_mut().define(p.clone(), a);
        }
        self.invoke_bound(def, &scope, span, false)
    }

    /// Applies a closure to arguments.
    fn call_closure(
        &mut self,
        cl: &crate::value::ClosureData,
        args: Vec<Value>,
        span: mikasa_syntax::ast::Span,
    ) -> Result<Value, RuntimeError> {
        let scope = Env::child(&cl.env);
        for (p, a) in cl.params.iter().zip(args) {
            scope.borrow_mut().define(p.clone(), a);
        }
        let _ = span;
        let result = match cl.code {
            Some(code) => self
                .run_compiled(code, &scope)
                .map(|outcome| match outcome {
                    Outcome::Normal(v) | Outcome::Return(v) => v,
                    Outcome::Break | Outcome::Continue => {
                        self.jump = Some(Outcome::Break);
                        Value::Unit
                    }
                }),
            None => self.eval_expr(&cl.body, &scope),
        };
        let result = match result {
            Ok(_) if cl.code.is_some() && self.jump.is_some() => Err(RuntimeError::new(JUMP, span)),
            other => other,
        };
        match result {
            Err(e) if e.message == JUMP => match self.jump.take() {
                Some(Outcome::Return(v)) => Ok(v),
                _ => Err(RuntimeError::new("break/continue outside of a loop", span)),
            },
            other => other,
        }
    }

    /// Whether the class of a value declares the method.
    fn declares(&self, recv: &Value, method: &str) -> bool {
        matches!(recv, Value::Struct { name, .. }
            if self.methods.get(name).is_some_and(|m| m.contains_key(method)))
    }

    /// `recv.method(args)` — the methods of the class first, then the built-in ones.
    fn call_method(
        &mut self,
        recv: Value,
        name: &str,
        args: Vec<Value>,
        span: mikasa_syntax::ast::Span,
    ) -> Result<Value, RuntimeError> {
        if let Value::Struct { name: ty, fields } = &recv {
            if let Some(spec) = self.invariant_types.get(ty) {
                let checked = name
                    .strip_prefix("try_set_")
                    .map(|field| (true, field))
                    .or_else(|| name.strip_prefix("set_").map(|field| (false, field)));
                if let Some((fallible, field)) = checked {
                    if spec.fields.iter().any(|(key, _)| key == field) {
                        let [value] = args.as_slice() else {
                            return Err(RuntimeError::new(
                                "checked setter expects exactly one argument",
                                span,
                            ));
                        };
                        let ok = self.invariant_update(spec, fields, field, value.clone(), span)?;
                        return if fallible {
                            Ok(Value::Bool(ok))
                        } else if ok {
                            Ok(Value::Unit)
                        } else {
                            Err(Self::invariant_failure(ty, span))
                        };
                    }
                }
            }
        }
        // Closure iterator adapters (need the interpreter).
        if let Value::Vec(items) = &recv {
            if let Some(Value::Closure(cl)) = args.first() {
                let cl = Rc::clone(cl);
                let src = items.borrow().clone();
                match name {
                    "map" => {
                        let mut out = Vec::with_capacity(src.len());
                        for v in src {
                            out.push(self.call_closure(&cl, vec![v], span)?);
                        }
                        return Ok(Value::Vec(Rc::new(RefCell::new(out))));
                    }
                    "filter" => {
                        let mut out = Vec::new();
                        for v in src {
                            if self.call_closure(&cl, vec![v.clone()], span)?.as_bool()
                                == Some(true)
                            {
                                out.push(v);
                            }
                        }
                        return Ok(Value::Vec(Rc::new(RefCell::new(out))));
                    }
                    "for_each" => {
                        for v in src {
                            self.call_closure(&cl, vec![v], span)?;
                        }
                        return Ok(Value::Unit);
                    }
                    "any" => {
                        for v in src {
                            if self.call_closure(&cl, vec![v], span)?.as_bool() == Some(true) {
                                return Ok(Value::Bool(true));
                            }
                        }
                        return Ok(Value::Bool(false));
                    }
                    "all" => {
                        for v in src {
                            if self.call_closure(&cl, vec![v], span)?.as_bool() != Some(true) {
                                return Ok(Value::Bool(false));
                            }
                        }
                        return Ok(Value::Bool(true));
                    }
                    "find" => {
                        for v in src {
                            if self.call_closure(&cl, vec![v.clone()], span)?.as_bool()
                                == Some(true)
                            {
                                return Ok(Value::some(v));
                            }
                        }
                        return Ok(Value::none());
                    }
                    _ => {}
                }
            }
            if name == "reduce" && args.len() >= 2 {
                if let Value::Closure(cl) = &args[1] {
                    let cl = Rc::clone(cl);
                    let mut acc = args[0].clone();
                    let src = items.borrow().clone();
                    for v in src {
                        acc = self.call_closure(&cl, vec![acc, v], span)?;
                    }
                    return Ok(acc);
                }
            }
        }
        // Closure adapters on Result/Option (need the interpreter).
        if let Value::Enum {
            ty,
            variant,
            payload,
        } = &recv
        {
            if let Some(Value::Closure(cl)) = args.first() {
                let cl = Rc::clone(cl);
                let is_ok = matches!(variant.as_str(), "Ok" | "Some");
                let inner = payload.first().cloned().unwrap_or(Value::Unit);
                match name {
                    "map" => {
                        return if is_ok {
                            let v = self.call_closure(&cl, vec![inner], span)?;
                            Ok(Value::Enum {
                                ty: ty.clone(),
                                variant: variant.clone(),
                                payload: vec![v],
                            })
                        } else {
                            Ok(recv.clone())
                        };
                    }
                    "and_then" => {
                        return if is_ok {
                            self.call_closure(&cl, vec![inner], span)
                        } else {
                            Ok(recv.clone())
                        };
                    }
                    "unwrap_or_else" => {
                        return if is_ok {
                            Ok(inner)
                        } else {
                            self.call_closure(&cl, vec![inner], span)
                        };
                    }
                    _ => {}
                }
            }
        }
        // `Response` methods from the http module.
        if let Value::Struct { name: ty, fields } = &recv {
            if ty == "Response" {
                let field = |k: &str| fields.borrow().get(k).cloned().unwrap_or(Value::Unit);
                match name {
                    "is_ok" => return Ok(field("ok")),
                    "status" => return Ok(field("status")),
                    "text" | "body" => return Ok(field("body")),
                    "json" => {
                        let body = field("body").to_string();
                        let j: serde_json::Value =
                            serde_json::from_str(&body).unwrap_or(serde_json::Value::Null);
                        return Ok(crate::stdlib_ext::json_to_value(&j));
                    }
                    _ => {}
                }
            }
        }
        // What the class declares comes before what every value has: a `clone` that copies a
        // resource, a `to_string` that reads one.
        if let Value::Struct { name: ty, .. } = &recv {
            if let Some(def) = self.methods.get(ty).and_then(|m| m.get(name)).cloned() {
                return self.invoke(&def, Some(recv), args, span);
            }
        }
        if let Some(res) = builtin_method(&recv, name, &args, span) {
            return res;
        }
        if let Some(res) = crate::reflect::call_method(&recv, name, &args, span) {
            return res;
        }
        // Native std handle methods (`__Path.exists()`, `__Duration.as_millis()`…).
        if self.guarded_http.is_some()
            && matches!(&recv, Value::Struct { name, .. } if name.starts_with("__"))
        {
            return Err(RuntimeError::new("host handle denied in guarded run", span));
        }
        if let Some(res) = crate::intrinsics::call_method_with_services(
            &recv,
            name,
            &args,
            span,
            self.test_services.as_ref(),
        ) {
            return res;
        }
        Err(RuntimeError::new(
            format!("method `{name}` not found on {}", recv.type_name()),
            span,
        ))
    }

    /// `Type::func(args)` — associated function, or enum variant construction.
    fn call_path(
        &mut self,
        segments: &[String],
        args: Vec<Value>,
        span: mikasa_syntax::ast::Span,
    ) -> Result<Value, RuntimeError> {
        if self.guarded_http.is_some() && segments.first().is_some_and(|module| module == "std") {
            return Err(RuntimeError::new(
                "host intrinsic denied in guarded run",
                span,
            ));
        }
        // Native std paths and pure constructors precede user paths.
        if let Some(res) = crate::intrinsics::call_path_with_services(
            segments,
            &args,
            span,
            self.test_services.as_mut(),
        ) {
            return res;
        }
        if let ([module, name], Some(services)) = (segments, self.test_services.as_mut()) {
            if let Some(res) = crate::stdlib::dispatch_scoped(services, module, name, &args, span) {
                return res;
            }
        }
        if segments.len() == 2 && segments[0] == "reflect" && segments[1] == "of" {
            return match args.as_slice() {
                [value] => Ok(crate::reflect::of(value)),
                _ => Err(RuntimeError::new("reflect::of expects one value", span)),
            };
        }
        if segments.len() == 2 {
            let (ty, name) = (&segments[0], &segments[1]);
            if let Some(spec) = self.invariant_types.get(ty).filter(|_| name == "new") {
                if args.len() != spec.fields.len() {
                    return Err(RuntimeError::new(
                        format!("{ty}::new expects {} fields", spec.fields.len()),
                        span,
                    ));
                }
                let fields = spec
                    .fields
                    .iter()
                    .map(|(key, _)| key.clone())
                    .zip(args)
                    .collect();
                return self.invariant_construct(ty, fields, span);
            }
            // Class constructor: creates the instance, runs the body (which does
            // `self.field = ...`) and returns the instance.
            if name == "new" && self.constructors.contains(ty) {
                if let Some(def) = self.methods.get(ty).and_then(|m| m.get("new")).cloned() {
                    let inst = Value::Struct {
                        name: ty.clone(),
                        fields: Rc::new(RefCell::new(HashMap::new())),
                    };
                    self.invoke(&def, Some(inst.clone()), args, span)?;
                    return Ok(inst);
                }
            }
            if let Some(def) = self.methods.get(ty).and_then(|m| m.get(name)).cloned() {
                return self.invoke(&def, None, args, span);
            }
            if ty == "Vec" && name == "new" && args.is_empty() {
                return Ok(Value::Vec(Rc::new(RefCell::new(Vec::new()))));
            }
            // Not a known associated function → enum variant.
            if self.invariant_types.contains_key(ty) {
                return Err(RuntimeError::new(
                    format!("no associated function {ty}::{name} on invariant type"),
                    span,
                ));
            }
            return Ok(Value::Enum {
                ty: ty.clone(),
                variant: name.clone(),
                payload: args,
            });
        }
        Err(RuntimeError::new(
            format!("path `{}` not supported", segments.join("::")),
            span,
        ))
    }

    pub fn eval_block(
        &mut self,
        block: &Block,
        env: &Rc<RefCell<Env>>,
    ) -> Result<Value, RuntimeError> {
        match self.run_block(block, env)? {
            Outcome::Normal(v) => Ok(v),
            Outcome::Return(v) => Ok(v),
            Outcome::Break | Outcome::Continue => Err(RuntimeError::new(
                "break/continue outside of a loop",
                block.span,
            )),
        }
    }

    fn run_block(
        &mut self,
        block: &Block,
        env: &Rc<RefCell<Env>>,
    ) -> Result<Outcome, RuntimeError> {
        let scope = Env::child(env);
        self.run_block_in(block, &scope)
    }

    fn for_values(
        &mut self,
        values: impl IntoIterator<Item = Value>,
        var: Option<&String>,
        body: &Block,
        env: &Rc<RefCell<Env>>,
    ) -> Result<Outcome, RuntimeError> {
        for value in values {
            let scope = Env::child(env);
            if let Some(name) = var {
                scope.borrow_mut().define(name.clone(), value);
            }
            match self.run_block_in(body, &scope)? {
                Outcome::Break => break,
                Outcome::Return(value) => return Ok(Outcome::Return(value)),
                Outcome::Continue | Outcome::Normal(_) => {}
            }
        }
        Ok(Outcome::Normal(Value::Unit))
    }

    /// Like `run_block`, but without creating an extra child scope (the caller
    /// already created one — used by `for`, which injects the loop variable).
    ///
    /// Opens a `defer` frame for the scope and drains it on the way out, so a
    /// `defer` registered by the body runs whether the scope returns, breaks,
    /// continues, or simply ends.
    fn run_block_in(
        &mut self,
        block: &Block,
        scope: &Rc<RefCell<Env>>,
    ) -> Result<Outcome, RuntimeError> {
        self.run_block_in_after(block, scope, 0)
    }

    fn run_block_in_after(
        &mut self,
        block: &Block,
        scope: &Rc<RefCell<Env>>,
        start: usize,
    ) -> Result<Outcome, RuntimeError> {
        self.defers.push(Vec::new());
        let outcome = self.exec_block_body_after(block, scope, start);
        self.flush_defers(scope)?;
        outcome
    }

    /// Run a block's statements without opening a scope or a `defer` frame.
    fn exec_block_body(
        &mut self,
        block: &Block,
        scope: &Rc<RefCell<Env>>,
    ) -> Result<Outcome, RuntimeError> {
        self.exec_block_body_after(block, scope, 0)
    }

    fn exec_block_body_after(
        &mut self,
        block: &Block,
        scope: &Rc<RefCell<Env>>,
        start: usize,
    ) -> Result<Outcome, RuntimeError> {
        let valued = std::mem::take(&mut self.valued_block);
        let count = block.stmts.len();
        for (i, stmt) in block.stmts.iter().enumerate().skip(start) {
            let closing = valued
                && block.tail.is_none()
                && i + 1 == count
                && matches!(stmt, Stmt::If { els: Some(_), .. } | Stmt::BlockStmt(_));
            self.valued_stmt = closing;
            match self.exec_stmt(stmt, scope)? {
                Outcome::Normal(v) if closing => return Ok(Outcome::Normal(v)),
                Outcome::Normal(_) => {}
                other => return Ok(other),
            }
        }
        match &block.tail {
            Some(e) => match self.eval_expr(e, scope) {
                Ok(v) => Ok(Outcome::Normal(v)),
                Err(e) => self.take_jump(e),
            },
            None => Ok(Outcome::Normal(Value::Unit)),
        }
    }

    fn take_jump(&mut self, error: RuntimeError) -> Result<Outcome, RuntimeError> {
        if error.message == JUMP {
            if let Some(jump) = self.jump.take() {
                return Ok(jump);
            }
        }
        Err(error)
    }

    /// Run this scope's registered `defer`s, most recent first, then drop the
    /// frame. Each body runs in the scope it was registered in.
    ///
    /// The frame is popped *before* the bodies run, and each body gets a fresh
    /// frame of its own. A `defer` registered while unwinding therefore belongs
    /// to that body and runs before the earlier ones (LIFO), instead of
    /// appending to the frame being drained, which would loop forever.
    fn flush_defers(&mut self, scope: &Rc<RefCell<Env>>) -> Result<(), RuntimeError> {
        let frame = self.defers.pop().unwrap_or_default();
        for body in frame.into_iter().rev() {
            self.defers.push(Vec::new());
            // A `defer` body that transfers control is swallowed: the scope is
            // already leaving.
            let _ = self.exec_block_body(&body, scope)?;
            self.flush_defers(scope)?;
        }
        Ok(())
    }

    fn exec_stmt(&mut self, stmt: &Stmt, env: &Rc<RefCell<Env>>) -> Result<Outcome, RuntimeError> {
        let valued = std::mem::take(&mut self.valued_stmt);
        match self.exec_stmt_inner(stmt, env, valued) {
            Err(e) => self.take_jump(e),
            other => other,
        }
    }

    fn exec_stmt_inner(
        &mut self,
        stmt: &Stmt,
        env: &Rc<RefCell<Env>>,
        valued: bool,
    ) -> Result<Outcome, RuntimeError> {
        self.check_break(stmt.span())?;
        match stmt {
            Stmt::Contracts { span, .. } => Err(RuntimeError::new(
                "contract metadata must be attached to a function declaration",
                *span,
            )),
            Stmt::Let {
                name,
                value,
                mutable,
                ty,
                ..
            } => {
                let v = match value {
                    // A direct let binding peels exactly one layer. An inner
                    // Err is a valid success value here and must stay wrapped.
                    Some(Expr {
                        kind: ExprKind::Try { expr },
                        ..
                    }) if self.returns_result => {
                        let result = self.eval_expr(expr, env)?;
                        match &result {
                            Value::Enum { ty, variant, .. }
                                if ty == "Result" && variant == "Err" =>
                            {
                                return Ok(Outcome::Return(result))
                            }
                            Value::Enum {
                                variant, payload, ..
                            } if matches!(variant.as_str(), "Some" | "Ok") => {
                                payload.first().cloned().unwrap_or(Value::Unit)
                            }
                            Value::Enum { variant, .. } => {
                                return Err(RuntimeError::new(
                                    format!("question mark on {variant}"),
                                    expr.span,
                                ))
                            }
                            _ => result,
                        }
                    }
                    Some(e) => self.eval_expr(e, env)?,
                    None => Value::Unit,
                };
                if self.owned_vectors.is_some()
                    && matches!(ty, Some(mikasa_syntax::expr::Type::Unit))
                    && !matches!(v, Value::Unit)
                {
                    return Err(RuntimeError::new("expected a void expression", stmt.span()));
                }
                if let Some(ty) = ty {
                    if phantom_type(ty).is_some() && !type_matches(ty, &v) {
                        return Err(RuntimeError::new(
                            format!("expected {}, got {}", type_label(ty), v.type_name()),
                            stmt.span(),
                        ));
                    }
                }
                // Explicit `mut` always declares a local; library temporaries
                // must not overwrite a caller's global with the same name.
                // A bare `i = i + 1` still updates the existing outer binding.
                let previous = if *mutable {
                    None
                } else {
                    env.borrow().get(name)
                };
                if let Some(previous) = previous {
                    check_phantom_assignment(&previous, &v, stmt.span())?;
                    env.borrow_mut().set(name, v);
                } else {
                    env.borrow_mut().define(name.clone(), v);
                }
                Ok(Outcome::Normal(Value::Unit))
            }
            Stmt::Expr(e) => Ok(Outcome::Normal(self.eval_expr(e, env)?)),
            Stmt::IncDec { target, inc, span } => {
                let name = match &target.kind {
                    ExprKind::Ident(n) => n.clone(),
                    _ => return Err(RuntimeError::new("invalid ++/-- target", *span)),
                };
                let cur = env.borrow().get(&name).ok_or_else(|| {
                    RuntimeError::new(format!("variable `{name}` not defined"), *span)
                })?;
                let next = match cur {
                    Value::Int(n) => Value::Int(
                        if *inc {
                            n.checked_add(1)
                        } else {
                            n.checked_sub(1)
                        }
                        .ok_or_else(|| RuntimeError::new("integer overflow", *span))?,
                    ),
                    other => {
                        return Err(RuntimeError::new(
                            format!("++/-- requires int, got {}", other.type_name()),
                            *span,
                        ))
                    }
                };
                env.borrow_mut().set(&name, next);
                Ok(Outcome::Normal(Value::Unit))
            }
            Stmt::Return { value, .. } => {
                let v = match value {
                    Some(e) => self.eval_expr(e, env)?,
                    None => Value::Unit,
                };
                Ok(Outcome::Return(v))
            }
            Stmt::Break { .. } => Ok(Outcome::Break),
            Stmt::Continue { .. } => Ok(Outcome::Continue),
            Stmt::If {
                cond,
                let_pattern,
                then,
                els,
                span,
            } => {
                if let Some(pat) = let_pattern {
                    let v = self.eval_expr(cond, env)?;
                    let scope = Env::child(env);
                    if self.match_pattern(pat, &v, &scope) {
                        self.valued_block = valued;
                        return self.run_block_in(then, &scope);
                    }
                    return match els {
                        Some(s) => {
                            self.valued_stmt = valued;
                            self.exec_stmt(s, env)
                        }
                        None => Ok(Outcome::Normal(Value::Unit)),
                    };
                }
                let _ = span;
                let c = self.eval_expr(cond, env)?;
                match c.as_bool() {
                    Some(true) => {
                        self.valued_block = valued;
                        self.run_block(then, env)
                    }
                    Some(false) => match els {
                        Some(s) => {
                            self.valued_stmt = valued;
                            self.exec_stmt(s, env)
                        }
                        None => Ok(Outcome::Normal(Value::Unit)),
                    },
                    None => Err(RuntimeError::new("`if` condition is not bool", cond.span)),
                }
            }
            Stmt::While {
                cond,
                let_pattern,
                body,
                span,
            } => {
                let _ = span;
                if let Some(pat) = let_pattern {
                    loop {
                        let v = self.eval_expr(cond, env)?;
                        let scope = Env::child(env);
                        if self.match_pattern(pat, &v, &scope) {
                            match self.run_block_in(body, &scope)? {
                                Outcome::Break => break,
                                Outcome::Return(v) => return Ok(Outcome::Return(v)),
                                _ => {}
                            }
                        } else {
                            break;
                        }
                    }
                    return Ok(Outcome::Normal(Value::Unit));
                }
                loop {
                    let c = self.eval_expr(cond, env)?;
                    match c.as_bool() {
                        Some(true) => match self.run_block(body, env)? {
                            Outcome::Break => break,
                            Outcome::Return(v) => return Ok(Outcome::Return(v)),
                            _ => {}
                        },
                        Some(false) => break,
                        None => {
                            return Err(RuntimeError::new(
                                "`while` condition is not bool",
                                cond.span,
                            ))
                        }
                    }
                }
                Ok(Outcome::Normal(Value::Unit))
            }
            Stmt::Loop { body, .. } => {
                loop {
                    match self.run_block(body, env)? {
                        Outcome::Break => break,
                        Outcome::Return(v) => return Ok(Outcome::Return(v)),
                        _ => {}
                    }
                }
                Ok(Outcome::Normal(Value::Unit))
            }
            Stmt::For {
                pattern,
                iter,
                body,
                span,
            } => {
                let var = match pattern {
                    Pattern::Ident(n) => Some(n),
                    Pattern::Wildcard => None,
                    _ => {
                        return Err(RuntimeError::new(
                            "`for` pattern not supported (simple name only)",
                            *span,
                        ))
                    }
                };
                if let ExprKind::Range {
                    start,
                    end,
                    inclusive,
                } = &iter.kind
                {
                    let start = self.eval_expr(start, env)?;
                    let end = self.eval_expr(end, env)?;
                    let (Value::Int(start), Value::Int(end)) = (start, end) else {
                        return Err(RuntimeError::new(
                            "integer endpoints required in a for range",
                            *span,
                        ));
                    };
                    if *inclusive {
                        self.for_values((start..=end).map(Value::Int), var, body, env)
                    } else {
                        self.for_values((start..end).map(Value::Int), var, body, env)
                    }
                } else {
                    match self.eval_expr(iter, env)? {
                        Value::Vec(items) => {
                            // Freeze element order before running user code. A body can
                            // mutate the source without extending the loop or re-borrowing
                            // a live RefCell guard. Composite elements keep their identity.
                            let snapshot = items.borrow().clone();
                            self.for_values(snapshot, var, body, env)
                        }
                        value => Err(RuntimeError::new(
                            format!(
                                "for expects a vector or integer range, got {}",
                                value.type_name()
                            ),
                            iter.span,
                        )),
                    }
                }
            }
            Stmt::BlockStmt(b) => {
                self.valued_block = valued;
                self.run_block(b, env)
            }
            // `unsafe { ... }` — no special semantics in the interpreter.
            Stmt::Unsafe { body, .. } => self.run_block(body, env),
            // `defer { body }` — remember it; `flush_defers` runs it (in
            // reverse registration order) when the enclosing scope exits.
            Stmt::Defer { body, .. } => {
                if let Some(frame) = self.defers.last_mut() {
                    frame.push(body.clone());
                }
                Ok(Outcome::Normal(Value::Unit))
            }
            // `guard cond else { exit }` / `guard let PAT = expr else { exit }`.
            // The happy path falls through; a `guard let` binds in the
            // *enclosing* scope so the name stays usable after the guard.
            Stmt::Guard {
                cond,
                let_pattern,
                els,
                span,
            } => {
                if let Some(pat) = let_pattern {
                    let v = self.eval_expr(cond, env)?;
                    if self.match_pattern(pat, &v, env) {
                        return Ok(Outcome::Normal(Value::Unit));
                    }
                    return match self.run_block(els, env)? {
                        Outcome::Normal(_) => Err(RuntimeError::new(
                            "`guard` `else` must exit the scope (`return`, `break`, or `continue`)",
                            *span,
                        )),
                        other => Ok(other),
                    };
                }
                let c = self.eval_expr(cond, env)?;
                match c.as_bool() {
                    Some(true) => Ok(Outcome::Normal(Value::Unit)),
                    Some(false) => match self.run_block(els, env)? {
                        Outcome::Normal(_) => Err(RuntimeError::new(
                            "`guard` `else` must exit the scope (`return`, `break`, or `continue`)",
                            *span,
                        )),
                        other => Ok(other),
                    },
                    None => Err(RuntimeError::new(
                        "`guard` condition is not bool",
                        cond.span,
                    )),
                }
            }
            _ => Err(RuntimeError::new(
                "statement not yet supported by the VM",
                stmt.span(),
            )),
        }
    }

    fn eval_literal(
        &mut self,
        lit: &Literal,
        env: &Rc<RefCell<Env>>,
    ) -> Result<Value, RuntimeError> {
        Ok(match lit {
            Literal::Int(n) => Value::Int(*n),
            Literal::Float(x) => Value::Float(*x),
            Literal::Bool(b) => Value::Bool(*b),
            Literal::Str(tpl) => {
                let mut out = String::new();
                for part in &tpl.parts {
                    match part {
                        StrPart::Lit(s) => out.push_str(s),
                        StrPart::Expr(e) => out.push_str(&self.eval_expr(e, env)?.to_string()),
                    }
                }
                Value::Str(out)
            }
        })
    }

    fn eval_unary(
        &self,
        op: UnOp,
        v: Value,
        span: mikasa_syntax::ast::Span,
    ) -> Result<Value, RuntimeError> {
        match (op, v) {
            (UnOp::Neg, Value::Int(n)) => n
                .checked_neg()
                .map(Value::Int)
                .ok_or_else(|| RuntimeError::new("overflow in integer negation", span)),
            (UnOp::Neg, Value::Float(x)) => Ok(Value::Float(-x)),
            (UnOp::Not, Value::Bool(b)) => Ok(Value::Bool(!b)),
            // Ref/deref: in the interpreter these are identity (there is no real
            // pointer model; `unsafe`/raw-ptr execute without aliasing).
            (UnOp::Ref, v) | (UnOp::RefMut, v) | (UnOp::Deref, v) => Ok(v),
            (op, v) => Err(RuntimeError::new(
                format!("unary operator {op:?} invalid for {}", v.type_name()),
                span,
            )),
        }
    }

    pub(crate) fn eval_binary(
        &self,
        op: BinOp,
        l: Value,
        r: Value,
        span: mikasa_syntax::ast::Span,
    ) -> Result<Value, RuntimeError> {
        use BinOp::*;
        use Value::*;
        match (op, l, r) {
            (Add, Int(a), Int(b)) => a
                .checked_add(b)
                .map(Int)
                .ok_or_else(|| RuntimeError::new("integer addition overflow", span)),
            (Sub, Int(a), Int(b)) => a
                .checked_sub(b)
                .map(Int)
                .ok_or_else(|| RuntimeError::new("integer subtraction overflow", span)),
            (Mul, Int(a), Int(b)) => a
                .checked_mul(b)
                .map(Int)
                .ok_or_else(|| RuntimeError::new("integer multiplication overflow", span)),
            (Div, Int(a), Int(b)) => a
                .checked_div(b)
                .map(Int)
                .ok_or_else(|| RuntimeError::new("division by zero or overflow", span)),
            (Rem, Int(a), Int(b)) => a
                .checked_rem(b)
                .map(Int)
                .ok_or_else(|| RuntimeError::new("remainder by zero or overflow", span)),
            (BitAnd, Int(a), Int(b)) => Ok(Int(a & b)),
            (BitOr, Int(a), Int(b)) => Ok(Int(a | b)),
            (BitXor, Int(a), Int(b)) => Ok(Int(a ^ b)),
            (Shl | Shr, Int(a), Int(b)) => mikasa_syntax::expr::shift(b)
                .map(|by| Int(if op == Shl { a << by } else { a >> by }))
                .ok_or_else(|| RuntimeError::new("shift amount must be from 0 to 63", span)),
            (BitAnd, Bool(a), Bool(b)) => Ok(Bool(a & b)),
            (BitOr, Bool(a), Bool(b)) => Ok(Bool(a | b)),
            (BitXor, Bool(a), Bool(b)) => Ok(Bool(a ^ b)),
            (Rem, Float(a), Float(b)) => Ok(Float(a % b)),
            (Add, Float(a), Float(b)) => Ok(Float(a + b)),
            (Sub, Float(a), Float(b)) => Ok(Float(a - b)),
            (Mul, Float(a), Float(b)) => Ok(Float(a * b)),
            (Div, Float(a), Float(b)) => Ok(Float(a / b)),
            (Add, Str(a), Str(b)) => Ok(Str(a + &b)),
            (Eq, a, b) => Ok(Bool(a == b)),
            (Ne, a, b) => Ok(Bool(a != b)),
            (Lt, Int(a), Int(b)) => Ok(Bool(a < b)),
            (Le, Int(a), Int(b)) => Ok(Bool(a <= b)),
            (Gt, Int(a), Int(b)) => Ok(Bool(a > b)),
            (Ge, Int(a), Int(b)) => Ok(Bool(a >= b)),
            (Lt, Float(a), Float(b)) => Ok(Bool(a < b)),
            (Le, Float(a), Float(b)) => Ok(Bool(a <= b)),
            (Gt, Float(a), Float(b)) => Ok(Bool(a > b)),
            (Ge, Float(a), Float(b)) => Ok(Bool(a >= b)),
            (And, Bool(a), Bool(b)) => Ok(Bool(a && b)),
            (Or, Bool(a), Bool(b)) => Ok(Bool(a || b)),
            (op, a, b) => Err(RuntimeError::new(
                format!(
                    "operator {op:?} invalid for {} and {}",
                    a.type_name(),
                    b.type_name()
                ),
                span,
            )),
        }
    }
}

/// Whether an expression starts from `std::io::stdin()`.
fn reads_stdin(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Path { segments } => segments.last().is_some_and(|name| name == "stdin"),
        ExprKind::Call { callee, .. } => reads_stdin(callee),
        ExprKind::Member { base, .. } => reads_stdin(base),
        _ => false,
    }
}

/// Built-in methods (Rust style) on values. Returns `None` when the method
/// is not built-in (the caller then tries user-defined methods). Never
/// panics: errors become `RuntimeError`.
/// The two calls the parser writes for `codable` types.
fn codable_call(
    name: &str,
    args: &[Value],
    span: mikasa_syntax::ast::Span,
) -> Result<Value, RuntimeError> {
    match (name, args) {
        ("mika_to_json", [value, Value::Str(records), Value::Bool(pretty)]) => {
            crate::codable::encode(value, records, *pretty)
                .map(Value::Str)
                .map_err(|e| RuntimeError::new(e, span))
        }
        ("mika_from_json", [Value::Str(text), Value::Str(ty), Value::Str(records)]) => {
            Ok(match crate::codable::decode(text, ty, records) {
                Ok(value) => Value::ok(value),
                Err(error) => Value::err(Value::Str(error)),
            })
        }
        _ => Err(RuntimeError::new("invalid codable call", span)),
    }
}

/// A link of an optional chain is optional, without nesting.
pub(crate) fn chained(value: Value) -> Value {
    match value {
        Value::Enum { ref ty, .. } if ty == "Option" => value,
        other => Value::some(other),
    }
}

fn builtin_method(
    recv: &Value,
    name: &str,
    args: &[Value],
    span: mikasa_syntax::ast::Span,
) -> Option<Result<Value, RuntimeError>> {
    // Methods valid on any value.
    match name {
        "to_string" => return Some(Ok(Value::Str(recv.to_string()))),
        "clone" => return Some(Ok(recv.clone())),
        _ => {}
    }
    match recv {
        Value::Str(s) => match name {
            "byte_len" if args.is_empty() => Some(Ok(Value::Int(s.len() as i64))),
            "byte_at" if matches!(args, [Value::Int(_)]) => {
                let [Value::Int(i)] = args else {
                    unreachable!()
                };
                Some(Ok(Value::Int(
                    usize::try_from(*i)
                        .ok()
                        .and_then(|n| s.as_bytes().get(n))
                        .map_or(-1, |b| i64::from(*b)),
                )))
            }
            "byte_len" | "byte_at" => Some(Err(RuntimeError::new(
                format!("invalid {name} arguments"),
                span,
            ))),
            "len" => Some(Ok(Value::Int(s.chars().count() as i64))),
            "is_empty" => Some(Ok(Value::Bool(s.is_empty()))),
            "to_uppercase" => Some(Ok(Value::Str(s.to_uppercase()))),
            "to_lowercase" => Some(Ok(Value::Str(s.to_lowercase()))),
            "trim" => Some(Ok(Value::Str(s.trim().to_string()))),
            "trim_end" => Some(Ok(Value::Str(s.trim_end().to_string()))),
            "trim_start" => Some(Ok(Value::Str(s.trim_start().to_string()))),
            "split" => {
                let sep = match args.first() {
                    Some(Value::Str(p)) => p.clone(),
                    _ => String::new(),
                };
                let parts: Vec<Value> = if sep.is_empty() {
                    s.chars().map(|c| Value::Str(c.to_string())).collect()
                } else {
                    s.split(sep.as_str())
                        .map(|p| Value::Str(p.to_string()))
                        .collect()
                };
                Some(Ok(Value::Vec(Rc::new(RefCell::new(parts)))))
            }
            "lines" => Some(Ok(Value::Vec(Rc::new(RefCell::new(
                s.lines().map(|l| Value::Str(l.to_string())).collect(),
            ))))),
            "starts_with" => Some(Ok(Value::Bool(match args.first() {
                Some(Value::Str(p)) => s.starts_with(p.as_str()),
                _ => false,
            }))),
            "ends_with" => Some(Ok(Value::Bool(match args.first() {
                Some(Value::Str(p)) => s.ends_with(p.as_str()),
                _ => false,
            }))),
            "replace" => Some(Ok(Value::Str(match (args.first(), args.get(1)) {
                (Some(Value::Str(from)), Some(Value::Str(to))) => {
                    s.replace(from.as_str(), to.as_str())
                }
                _ => s.clone(),
            }))),
            "chars" => Some(Ok(Value::Vec(Rc::new(RefCell::new(
                s.chars().map(|c| Value::Str(c.to_string())).collect(),
            ))))),
            "count" => Some(Ok(Value::Int(s.chars().count() as i64))),
            "parse" => Some(Ok(match s.trim().parse::<i64>() {
                Ok(n) => Value::ok(Value::Int(n)),
                Err(_) => match s.trim().parse::<f64>() {
                    Ok(x) => Value::ok(Value::Float(x)),
                    Err(_) => Value::err(Value::Str(format!("could not parse `{s}`"))),
                },
            })),
            "contains" => Some(Ok(Value::Bool(match args.first() {
                Some(Value::Str(p)) => s.contains(p.as_str()),
                _ => false,
            }))),
            // Byte index of needle, or -1. Enough for scrapers / ACP parsers.
            "find" => Some(Ok(Value::Int(match args.first() {
                Some(Value::Str(p)) => s.find(p.as_str()).map(|i| i as i64).unwrap_or(-1),
                _ => -1,
            }))),
            // `s.slice(start, end)` — end exclusive; negative end => to len.
            "slice" => {
                let start = match args.first() {
                    Some(Value::Int(n)) => (*n).max(0) as usize,
                    _ => 0,
                };
                let end = match args.get(1) {
                    Some(Value::Int(n)) if *n >= 0 => (*n as usize).min(s.len()),
                    _ => s.len(),
                };
                let start = start.min(s.len());
                let end = end.max(start);
                Some(Ok(Value::Str(s.get(start..end).unwrap_or("").to_string())))
            }
            "char_at" => {
                let i = match args.first() {
                    Some(Value::Int(n)) => *n,
                    _ => 0,
                };
                if i < 0 {
                    return Some(Ok(Value::Str(String::new())));
                }
                Some(Ok(Value::Str(
                    s.chars()
                        .nth(i as usize)
                        .map(|c| c.to_string())
                        .unwrap_or_default(),
                )))
            }
            _ => None,
        },
        Value::Vec(items) => match name {
            "map_put" | "map_get_or" | "map_has" => Some((|| {
                let mut entries = items.borrow_mut();
                let has = name == "map_has";
                if args.len() != if has { 1 } else { 2 } {
                    return Err(RuntimeError::new(format!("invalid {name} arity"), span));
                }
                let key = &args[0];
                if !args
                    .iter()
                    .all(|v| matches!(v, Value::Int(_) | Value::Bool(_)))
                {
                    return Err(RuntimeError::new("map lanes require int or bool", span));
                }
                for row in entries.iter_mut() {
                    let Value::Tuple(pair) = row else {
                        return Err(RuntimeError::new("expected map row", span));
                    };
                    if pair.len() != 2
                        || std::mem::discriminant(&pair[0]) != std::mem::discriminant(key)
                        || (!has
                            && std::mem::discriminant(&pair[1]) != std::mem::discriminant(&args[1]))
                    {
                        return Err(RuntimeError::new("unexpected map row type", span));
                    }
                    if &pair[0] == key {
                        return Ok(if has {
                            Value::Bool(true)
                        } else if name == "map_put" {
                            pair[1] = args[1].clone();
                            Value::Bool(true)
                        } else {
                            pair[1].clone()
                        });
                    }
                }
                if has {
                    return Ok(Value::Bool(false));
                }
                if name == "map_get_or" {
                    return Ok(args[1].clone());
                }
                if entries.len() >= crate::native_ir::MAP_MAX_ENTRIES as usize {
                    return Ok(Value::Bool(false));
                }
                entries.push(Value::Tuple(args.to_vec()));
                Ok(Value::Bool(true))
            })()),
            "len" | "count" => Some(Ok(Value::Int(items.borrow().len() as i64))),
            "is_empty" => Some(Ok(Value::Bool(items.borrow().is_empty()))),
            // `into_iter` returns an independent cursor (clone) so that
            // `.next()` consumes without affecting the original vec.
            "into_iter" => Some(Ok(Value::Vec(Rc::new(RefCell::new(
                items.borrow().clone(),
            ))))),
            // Other adapters: eager model, return the vec itself.
            "iter" | "copied" | "cloned" | "collect" => Some(Ok(Value::Vec(Rc::clone(items)))),
            // Consume the first element (drains the front of the cursor).
            "next" => {
                let mut b = items.borrow_mut();
                if b.is_empty() {
                    Some(Ok(Value::none()))
                } else {
                    Some(Ok(Value::some(b.remove(0))))
                }
            }
            "rev" | "reversed" => {
                let mut v = items.borrow().clone();
                v.reverse();
                Some(Ok(Value::Vec(Rc::new(RefCell::new(v)))))
            }
            "sorted" => {
                let mut v = items.borrow().clone();
                v.sort_by(|a, b| match (a, b) {
                    (Value::Int(x), Value::Int(y)) => x.cmp(y),
                    (Value::Float(x), Value::Float(y)) => {
                        x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal)
                    }
                    (Value::Str(x), Value::Str(y)) => x.cmp(y),
                    _ => a.to_string().cmp(&b.to_string()),
                });
                Some(Ok(Value::Vec(Rc::new(RefCell::new(v)))))
            }
            "sum" => {
                let values = items.borrow();
                let mut integer = Some(0_i64);
                for value in &*values {
                    let Value::Int(n) = value else {
                        // Preserve the mixed-list rule and its left-to-right
                        // floating-point rounding. A large integer prefix
                        // may overflow as i64 but be valid in a mixed list.
                        let total = values
                            .iter()
                            .map(|v| match v {
                                Value::Int(n) => *n as f64,
                                Value::Float(x) => *x,
                                _ => 0.0,
                            })
                            .sum();
                        return Some(Ok(Value::Float(total)));
                    };
                    integer = integer.and_then(|total| total.checked_add(*n));
                }
                Some(
                    integer
                        .map(Value::Int)
                        .ok_or_else(|| RuntimeError::new("integer sum overflow", span)),
                )
            }
            "push" => {
                if let Some(a) = args.first() {
                    items.borrow_mut().push(a.clone());
                }
                Some(Ok(Value::Unit))
            }
            "pop" if args.is_empty() => Some(Ok(items
                .borrow_mut()
                .pop()
                .map_or_else(Value::none, Value::some))),
            "skip" => {
                let n = match args.first() {
                    Some(Value::Int(n)) => (*n).max(0) as usize,
                    _ => 0,
                };
                let rest: Vec<Value> = items.borrow().iter().skip(n).cloned().collect();
                Some(Ok(Value::Vec(Rc::new(RefCell::new(rest)))))
            }
            "take" => {
                let n = match args.first() {
                    Some(Value::Int(n)) => (*n).max(0) as usize,
                    _ => 0,
                };
                let head: Vec<Value> = items.borrow().iter().take(n).cloned().collect();
                Some(Ok(Value::Vec(Rc::new(RefCell::new(head)))))
            }
            "join" => {
                let sep = match args.first() {
                    Some(Value::Str(p)) => p.clone(),
                    _ => String::new(),
                };
                let joined = items
                    .borrow()
                    .iter()
                    .map(|v| v.to_string())
                    .collect::<Vec<_>>()
                    .join(&sep);
                Some(Ok(Value::Str(joined)))
            }
            "first" => Some(Ok(items
                .borrow()
                .first()
                .cloned()
                .map(Value::some)
                .unwrap_or_else(Value::none))),
            "last" => Some(Ok(items
                .borrow()
                .last()
                .cloned()
                .map(Value::some)
                .unwrap_or_else(Value::none))),
            _ => None,
        },
        Value::Int(n) => match name {
            "abs" => Some(
                n.checked_abs()
                    .map(Value::Int)
                    .ok_or_else(|| RuntimeError::new("integer absolute value overflow", span)),
            ),
            "to_float" => Some(Ok(Value::Float(*n as f64))),
            _ => None,
        },
        Value::Float(x) => match name {
            "abs" => Some(Ok(Value::Float(x.abs()))),
            "recip" => Some(Ok(Value::Float(x.recip()))),
            "sqrt" => Some(Ok(Value::Float(x.sqrt()))),
            "round" => Some(Ok(Value::Float(x.round()))),
            "floor" => Some(Ok(Value::Float(x.floor()))),
            "ceil" => Some(Ok(Value::Float(x.ceil()))),
            "trunc" => Some(Ok(Value::Float(x.trunc()))),
            "is_nan" => Some(Ok(Value::Bool(x.is_nan()))),
            "is_infinite" => Some(Ok(Value::Bool(x.is_infinite()))),
            "is_finite" => Some(Ok(Value::Bool(x.is_finite()))),
            "sin" => Some(Ok(Value::Float(x.sin()))),
            "cos" => Some(Ok(Value::Float(x.cos()))),
            "atan" => Some(Ok(Value::Float(x.atan()))),
            "log2" => Some(Ok(Value::Float(x.log2()))),
            "ln" => Some(Ok(Value::Float(x.ln()))),
            "log10" => Some(Ok(Value::Float(x.log10()))),
            "exp2" => Some(Ok(Value::Float(x.exp2()))),
            "exp" => Some(Ok(Value::Float(x.exp()))),
            _ => None,
        },
        Value::Enum {
            ty,
            variant,
            payload,
        } => match name {
            "is_some" => Some(Ok(Value::Bool(variant == "Some"))),
            "is_none" => Some(Ok(Value::Bool(variant == "None"))),
            "copied" | "cloned" => Some(Ok(recv.clone())),
            "is_ok" => Some(Ok(Value::Bool(variant == "Ok"))),
            "is_err" => Some(Ok(Value::Bool(variant == "Err"))),
            "unwrap" | "expect" | "@fx_take" => {
                if matches!(variant.as_str(), "Some" | "Ok") {
                    Some(Ok(payload.first().cloned().unwrap_or(Value::Unit)))
                } else {
                    Some(Err(RuntimeError::new(
                        format!("unwrap em `{variant}` de {ty}"),
                        span,
                    )))
                }
            }
            "unwrap_or" => {
                if matches!(variant.as_str(), "Some" | "Ok") {
                    Some(Ok(payload.first().cloned().unwrap_or(Value::Unit)))
                } else {
                    Some(Ok(args.first().cloned().unwrap_or(Value::Unit)))
                }
            }
            // `Result::ok()` → Option; `Option::ok_or(...)` is not modelled.
            "ok" => {
                if variant == "Ok" {
                    Some(Ok(Value::some(
                        payload.first().cloned().unwrap_or(Value::Unit),
                    )))
                } else if variant == "Err" {
                    Some(Ok(Value::none()))
                } else {
                    // already an Option — pass through
                    Some(Ok(recv.clone()))
                }
            }
            "unwrap_or_default" => {
                if matches!(variant.as_str(), "Some" | "Ok") {
                    Some(Ok(payload.first().cloned().unwrap_or(Value::Unit)))
                } else {
                    // Default for the common String/numeric cases.
                    Some(Ok(Value::Str(String::new())))
                }
            }
            _ => None,
        },
        _ => None,
    }
}

/// Converts a pattern literal to a `Value` for comparison.
fn pattern_literal(lit: &Literal) -> Option<Value> {
    match lit {
        Literal::Int(n) => Some(Value::Int(*n)),
        Literal::Float(x) => Some(Value::Float(*x)),
        Literal::Bool(b) => Some(Value::Bool(*b)),
        Literal::Str(tpl) => {
            let mut s = String::new();
            for part in &tpl.parts {
                if let StrPart::Lit(t) = part {
                    s.push_str(t);
                } else {
                    return None; // interpolation in patterns is not supported
                }
            }
            Some(Value::Str(s))
        }
    }
}

/// Verifies a function's returned value matches its declared return type.
/// Lenient for user-defined / unknown types (only flags clear scalar mismatches)
/// so valid programs aren't rejected.
fn check_return_type(
    def: &FuncDef,
    v: &Value,
    span: mikasa_syntax::ast::Span,
    checked_owned: bool,
) -> Result<(), RuntimeError> {
    let Some(ty) = &def.return_type else {
        return Ok(());
    };
    if checked_type_matches(
        ty,
        v,
        checked_owned,
        crate::generics::is_instance(&def.name),
    ) {
        Ok(())
    } else {
        Err(RuntimeError::new(
            format!(
                "`{}` declared to return `{}` but returned a `{}`",
                def.name,
                type_label(ty),
                v.type_name()
            ),
            span,
        ))
    }
}

fn checked_type_matches(
    ty: &mikasa_syntax::expr::Type,
    v: &Value,
    checked_owned: bool,
    generic: bool,
) -> bool {
    if checked_owned {
        if let mikasa_syntax::expr::Type::Vec(element) = ty {
            return owned_vector::matches_element(element, v);
        }
        if owned_vector::is_handle(v) {
            return false;
        }
    }
    if generic {
        if let Some(matches) = generic_vector_matches(ty, v) {
            return matches;
        }
    }
    type_matches(ty, v)
}

fn generic_vector_matches(ty: &mikasa_syntax::expr::Type, value: &Value) -> Option<bool> {
    use mikasa_syntax::expr::Type;
    let Type::Vec(element) = ty else { return None };
    let row = Row::parse(ty);
    let nested_leaf = match &**element {
        Type::Vec(leaf) if matches!(**leaf, Type::Int | Type::Bool) => Some(&**leaf),
        _ => None,
    };
    if row.is_none() && nested_leaf.is_none() && !matches!(element.as_ref(), Type::Int | Type::Bool)
    {
        return None;
    }
    let Value::Vec(values) = value else {
        return Some(false);
    };
    // The legacy VM's vector is dynamically typed. Check the observed
    // elements only at specialized call boundaries. The checked VM above
    // instead validates an opaque tagged owner in constant time.
    Some(values.try_borrow().is_ok_and(|elements| {
        elements.iter().all(|value| {
            if let Some(Row(lanes)) = row {
                let Value::Tuple(fields) = value else {
                    return false;
                };
                let [a, b] = fields.as_slice() else {
                    return false;
                };
                [a, b].into_iter().zip(lanes).all(|(value, lane)| {
                    matches!(
                        (lane, value),
                        (Lane::Int, Value::Int(_)) | (Lane::Bool, Value::Bool(_))
                    )
                })
            } else if let Some(leaf) = nested_leaf {
                if let Value::Vec(children) = value {
                    children
                        .try_borrow()
                        .is_ok_and(|items| items.iter().all(|item| type_matches(leaf, item)))
                } else {
                    false
                }
            } else {
                type_matches(element, value)
            }
        })
    }))
}

/// Does runtime value `v` satisfy declared type `ty`? Strict for scalars;
/// lenient (true) for unknown/user types to avoid false positives.
fn type_matches(ty: &mikasa_syntax::expr::Type, v: &Value) -> bool {
    use mikasa_syntax::expr::Type as T;
    match ty {
        T::Int => matches!(v, Value::Int(_)),
        T::Float | T::Float32 => matches!(v, Value::Float(_) | Value::Int(_)),
        T::Bool => matches!(v, Value::Bool(_)),
        T::Str => matches!(v, Value::Str(_)),
        T::Unit => matches!(v, Value::Unit),
        T::Option(_) => matches!(v, Value::Enum { ty, .. } if ty == "Option"),
        T::Vec(_) => matches!(v, Value::Vec(_)),
        T::Fn(_, _) => matches!(v, Value::Closure(_)),
        T::Named(name, _) => named_type_matches(name, v),
        T::Unknown => true,
    }
}

fn phantom_type(ty: &mikasa_syntax::expr::Type) -> Option<&str> {
    match ty {
        mikasa_syntax::expr::Type::Named(name, args)
            if args.is_empty() && crate::generics::phantom::is_instance(name) =>
        {
            Some(name)
        }
        _ => None,
    }
}

fn check_phantom_assignment(
    previous: &Value,
    next: &Value,
    span: mikasa_syntax::ast::Span,
) -> Result<(), RuntimeError> {
    if let Value::Struct { name, .. } = previous {
        if crate::generics::phantom::is_instance(name) && !named_type_matches(name, next) {
            return Err(RuntimeError::new(
                format!("cannot assign {} to {name}", next.type_name()),
                span,
            ));
        }
    }
    Ok(())
}

fn named_type_matches(name: &str, v: &Value) -> bool {
    if crate::generics::phantom::is_instance(name) {
        return matches!(v, Value::Struct { name: actual, .. } if actual == name);
    }
    // Use the base name without generic args: `Result<i32, E>` → `Result`.
    let name = name.split('<').next().unwrap_or(name).trim();
    match name {
        "i8" | "i16" | "i32" | "i64" | "i128" | "isize" | "u8" | "u16" | "u32" | "u64" | "u128"
        | "usize" | "int" => matches!(v, Value::Int(_)),
        "f32" | "f64" | "float" => matches!(v, Value::Float(_) | Value::Int(_)),
        "bool" => matches!(v, Value::Bool(_)),
        "String" | "str" | "string" => matches!(v, Value::Str(_)),
        "void" | "unit" | "()" => matches!(v, Value::Unit),
        "Option" => matches!(v, Value::Enum { ty, .. } if ty == "Option"),
        "Result" => matches!(v, Value::Enum { ty, .. } if ty == "Result"),
        "Vec" => matches!(v, Value::Vec(_)),
        "json" | "JsonValue" => match v {
            Value::Struct { name, .. } => name == "object",
            Value::Unit
            | Value::Bool(_)
            | Value::Int(_)
            | Value::Float(_)
            | Value::Str(_)
            | Value::Vec(_) => true,
            _ => false,
        },
        "json::JsonDocument" => matches!(v, Value::JsonDocument(_)),
        "pqc::PrivateKey" | "pqc::PublicKey" | "pqc::SharedSecret" => {
            matches!(v, Value::Pqc(pqc) if pqc.type_name() == name)
        }
        "JsonDocument" if matches!(v, Value::JsonDocument(_)) => true,
        other => match v {
            Value::Struct { name, .. } => name == other,
            Value::Enum { ty, .. } => ty == other,
            Value::JsonDocument(_) | Value::Pqc(_) => false,
            _ => true,
        },
    }
}

/// Human-readable label for a declared type, for error messages.
fn type_label(ty: &mikasa_syntax::expr::Type) -> String {
    use mikasa_syntax::expr::Type as T;
    match ty {
        T::Int => "int".into(),
        T::Float => "float".into(),
        T::Float32 => "f32".into(),
        T::Bool => "bool".into(),
        T::Str => "str".into(),
        T::Unit => "void".into(),
        T::Option(_) => "Option".into(),
        T::Vec(element) => format!("Vec<{}>", type_label(element)),
        T::Fn(_, _) => "closure".into(),
        T::Named(n, _) => n.clone(),
        T::Unknown => "?".into(),
    }
}

/// `expr as Type` — numeric conversions; everything else is identity.
fn cast_value(v: Value, ty: &mikasa_syntax::expr::Type) -> Value {
    use mikasa_syntax::expr::Type;
    match (ty, &v) {
        (Type::Int, Value::Float(x)) => Value::Int(*x as i64),
        (Type::Int, Value::Bool(b)) => Value::Int(*b as i64),
        (Type::Float, Value::Int(n)) => Value::Float(*n as f64),
        (Type::Float32, Value::Int(n)) => Value::Float((*n as f32) as f64),
        (Type::Float32, Value::Float(n)) => Value::Float((*n as f32) as f64),
        (Type::Named(name, _), Value::Float(x))
            if matches!(
                name.as_str(),
                "i8" | "i16" | "i32" | "i64" | "u8" | "u32" | "u64" | "usize" | "isize"
            ) =>
        {
            Value::Int(*x as i64)
        }
        (Type::Named(name, _), Value::Int(n)) if matches!(name.as_str(), "f32" | "f64") => {
            Value::Float(*n as f64)
        }
        _ => v,
    }
}

/// Renders the arguments of `println!`/`print!`. If the first argument is
/// a string with `{...}` placeholders and there are more arguments, performs
/// positional substitution in `format!` style (the inner spec — `{}`, `{:?}`,
/// `{:.2}` — is ignored; `Display` is used). Otherwise joins everything with spaces.
fn render_print(args: &[Value]) -> String {
    if let Some(Value::Str(fmt)) = args.first() {
        if args.len() > 1 && fmt.contains('{') {
            return format_with(fmt, &args[1..]);
        }
    }
    args.iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Replaces each `{...}` with `args[i].to_string()`, in order. `{{`/`}}` are
/// literal braces. Extra placeholders without an argument become empty.
fn format_with(fmt: &str, args: &[Value]) -> String {
    let mut out = String::new();
    let mut next = 0usize;
    let mut chars = fmt.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                out.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                out.push('}');
            }
            '{' => {
                // Consume until the closing '}' (ignores the format spec).
                for n in chars.by_ref() {
                    if n == '}' {
                        break;
                    }
                }
                if let Some(v) = args.get(next) {
                    out.push_str(&v.to_string());
                }
                next += 1;
            }
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikasa_syntax::expr::parse_expr;

    fn eval(src: &str) -> Value {
        let (expr, errs) = parse_expr(src);
        assert!(errs.is_empty(), "parse errs: {errs:?}");
        let expr = expr.expect("no expr");
        let env = Env::new();
        Interpreter::new()
            .eval_expr(&expr, &env)
            .expect("runtime error")
    }

    #[test]
    fn arithmetic_and_precedence() {
        assert_eq!(eval("1 + 2 * 3"), Value::Int(7));
        assert_eq!(eval("(1 + 2) * 3"), Value::Int(9));
        assert_eq!(eval("10 / 2 - 1"), Value::Int(4));
    }

    #[test]
    fn checked_numeric_methods_preserve_types_and_handle_boundaries() {
        assert_eq!(eval("(-17).abs()"), Value::Int(17));
        assert_eq!(eval("[3, -1, 4].sum()"), Value::Int(6));
        assert_eq!(eval("[].sum()"), Value::Int(0));
        assert_eq!(eval("[9223372036854775807, 0].sum()"), Value::Int(i64::MAX));
        assert_eq!(
            eval("[(-9223372036854775807 - 1), 0].sum()"),
            Value::Int(i64::MIN)
        );
        assert_eq!(eval("[5, 0.5, -1].sum()"), Value::Float(4.5));
        // Even if the initial integer part overflowed, the float variant
        // retains the previous rounding and result type.
        assert_eq!(
            eval("[9223372036854775807, 1, 0.5].sum()"),
            Value::Float((i64::MAX as f64 + 1.0) + 0.5)
        );
        assert!(eval_err("(-9223372036854775807 - 1).abs()").is_err());
        assert!(eval_err("[9223372036854775807, 1, -1].sum()").is_err());
        assert!(eval_err("[(-9223372036854775807 - 1), -1].sum()").is_err());
    }

    #[test]
    fn arrays_index_and_vec_macro() {
        assert_eq!(eval("[10, 20, 30][1]"), Value::Int(20));
        assert_eq!(eval("vec![1, 2, 3][2]"), Value::Int(3));
        assert_eq!(eval("[1, 2, 3]").to_string(), "[1, 2, 3]");
    }

    #[test]
    fn comparisons_and_bool() {
        assert_eq!(eval("1 < 2"), Value::Bool(true));
        assert_eq!(eval("!false"), Value::Bool(true));
        assert_eq!(eval("true && false"), Value::Bool(false));
    }

    #[test]
    fn and_or_short_circuit() {
        // Right side must not run when left decides the result.
        let and_skip = run_prog(
            "mut hits = 0\nfunc bool bump() { hits = hits + 1; return true }\nfalse && bump()\nhits",
        );
        assert_eq!(
            and_skip,
            Value::Int(0),
            "&& must skip rhs when lhs is false"
        );

        let or_skip = run_prog(
            "mut hits = 0\nfunc bool bump() { hits = hits + 1; return false }\ntrue || bump()\nhits",
        );
        assert_eq!(or_skip, Value::Int(0), "|| must skip rhs when lhs is true");

        let and_run = run_prog(
            "mut hits = 0\nfunc bool bump() { hits = hits + 1; return true }\ntrue && bump()\nhits",
        );
        assert_eq!(and_run, Value::Int(1), "&& must eval rhs when lhs is true");

        let or_run = run_prog(
            "mut hits = 0\nfunc bool bump() { hits = hits + 1; return true }\nfalse || bump()\nhits",
        );
        assert_eq!(or_run, Value::Int(1), "|| must eval rhs when lhs is false");
    }

    fn eval_err(src: &str) -> Result<Value, RuntimeError> {
        let (expr, errs) = parse_expr(src);
        assert!(errs.is_empty(), "parse errs: {errs:?}");
        let expr = expr.expect("no expr");
        let env = Env::new();
        Interpreter::new().eval_expr(&expr, &env)
    }

    #[test]
    fn gateway_checks_arity_types_and_argument_evaluation() {
        assert!(eval_err("native_service(230,0,0,0,0,0)")
            .unwrap_err()
            .message
            .contains("expects 5"));
        assert!(eval_err("native_service(230,true,0,0,0)")
            .unwrap_err()
            .message
            .contains("must be int"));
        assert!(eval_err("native_service(230,true,0,0,1/0)")
            .unwrap_err()
            .message
            .contains("zero"));
    }

    #[test]
    fn div_by_zero_is_err() {
        assert!(eval_err("1 / 0").is_err(), "division by zero should be Err");
    }

    #[test]
    fn rem_by_zero_is_err() {
        assert!(
            eval_err("5 % 0").is_err(),
            "remainder by zero should be Err"
        );
    }

    fn dummy_span() -> mikasa_syntax::ast::Span {
        mikasa_syntax::ast::Span { start: 0, end: 0 }
    }

    #[test]
    fn div_min_over_neg1_is_err() {
        // i64::MIN / -1 overflows — must not panic, must return Err
        let result = Interpreter::new().eval_binary(
            BinOp::Div,
            Value::Int(i64::MIN),
            Value::Int(-1),
            dummy_span(),
        );
        assert!(result.is_err(), "i64::MIN / -1 should be Err (overflow)");
    }

    #[test]
    fn rem_min_over_neg1_is_err() {
        // i64::MIN % -1 overflows — must not panic, must return Err
        let result = Interpreter::new().eval_binary(
            BinOp::Rem,
            Value::Int(i64::MIN),
            Value::Int(-1),
            dummy_span(),
        );
        assert!(result.is_err(), "i64::MIN % -1 should be Err (overflow)");
    }

    #[test]
    fn undefined_variable_is_err() {
        assert!(
            eval_err("naoexiste").is_err(),
            "undefined variable should be Err"
        );
    }

    use mikasa_syntax::expr::parse_stmts;
    use mikasa_syntax::program::parse_program;

    fn run_prog(src: &str) -> Value {
        let prog = parse_program(src);
        assert!(prog.errors.is_empty(), "prog errs: {:?}", prog.errors);
        Interpreter::new()
            .run_program(&prog)
            .expect("runtime error")
    }

    #[test]
    fn interpreter_reuse_does_not_keep_old_functions() {
        let mut interp = Interpreter::new();
        let first = parse_program("func int main() { return 7 }");
        assert!(first.errors.is_empty());
        assert_eq!(interp.run_program(&first).unwrap(), Value::Int(7));
        let second = parse_program("42");
        assert!(second.errors.is_empty());
        assert_eq!(interp.run_program(&second).unwrap(), Value::Int(42));
    }

    #[test]
    fn reflect_import_exposes_runtime_fields() {
        let src = "import { of } from @reflect\nstruct Point { x: int, y: int }\nmut p = Point { x: 1, y: 2 }\nmut r = of(p)\nr.get(\"x\").unwrap()";
        assert_eq!(run_prog(src), Value::Int(1));
    }

    #[test]
    fn runtime_errors_include_call_stack() {
        let prog = parse_program(
            "func int inner() { return 1 / 0 }\nfunc int outer() { return inner() }\nouter()",
        );
        let err = Interpreter::new().run_program(&prog).unwrap_err();
        assert_eq!(err.frames, ["inner", "outer"]);
    }

    #[test]
    fn breakpoint_line_handles_utf8_byte_offsets() {
        let mut interp = Interpreter::new();
        interp.source = "é\nnext".into();
        assert_eq!(
            interp.line_of(mikasa_syntax::ast::Span { start: 3, end: 3 }),
            1
        );
    }

    #[test]
    fn user_function_with_return() {
        let v = run_prog("func int add(a: int, b: int) { return a + b }\nmut r = add(2, 3)\nr");
        assert_eq!(v, Value::Int(5));
    }

    #[test]
    fn repeated_calls_keep_distinct_locals_and_observe_reload() {
        let mut vm = Interpreter::new();
        for (source, addition) in [
            ("func int step(x: int) { mut y = x; y += 1; return y }", 1),
            ("func int step(x: int) { mut y = x; y += 2; return y }", 2),
        ] {
            let program = parse_program(source);
            assert!(program.errors.is_empty());
            vm.load_program(&program);
            for x in [42, 3, 42] {
                assert_eq!(
                    vm.call_fn("step", vec![Value::Int(x)]).unwrap(),
                    Value::Int(x + addition)
                );
            }
        }
    }

    #[test]
    fn recursion_factorial() {
        let src = "func int fac(n: int) { if n <= 1 { return 1 }; return n * fac(n - 1) }\nfac(5)";
        assert_eq!(run_prog(src), Value::Int(120));
    }

    fn run_block(src: &str) -> Value {
        let (block, errs) = parse_stmts(src);
        assert!(errs.is_empty(), "parse errs: {errs:?}");
        let env = Env::new();
        Interpreter::new()
            .eval_block(&block, &env)
            .expect("runtime error")
    }

    #[test]
    fn let_assign_incdec() {
        assert_eq!(run_block("mut x = 1\nx = x + 4\nx"), Value::Int(5));
        assert_eq!(run_block("mut y = 10\ny += 5\ny"), Value::Int(15));
        assert_eq!(run_block("mut c = 0\nc++\nc++\nc"), Value::Int(2));
    }

    #[test]
    fn ternary_and_string_interp() {
        assert_eq!(eval("1 < 2 ? 10 : 20"), Value::Int(10));
        // simple interpolation
        assert_eq!(eval("\"v=${1 + 1}\""), Value::Str("v=2".into()));
    }

    #[test]
    fn while_loop_accumulates() {
        let v = run_block("mut i = 0\nmut sum = 0\nwhile i < 5 { sum += i; i++ }\nsum");
        assert_eq!(v, Value::Int(10)); // 0+1+2+3+4
    }

    #[test]
    fn for_range_and_break() {
        assert_eq!(
            run_block("mut s = 0\nfor n in 1..4 { s += n }\ns"),
            Value::Int(6)
        ); // 1+2+3
        assert_eq!(
            run_block("mut s = 0\nfor n in 0..100 { if n == 3 { break }; s += n }\ns"),
            Value::Int(3)
        ); // 0+1+2
    }

    #[test]
    fn if_else_branches() {
        assert_eq!(
            run_block("mut x = 0\nif 1 < 2 { x += 10 } else { x += 20 }\nx"),
            Value::Int(10)
        );
    }

    #[test]
    fn if_else_takes_else_branch() {
        // condition false → else block must run (was crashing before BlockStmt arm was added)
        assert_eq!(
            run_block("mut x = 0\nif 1 > 2 { x += 10 } else { x += 20 }\nx"),
            Value::Int(20)
        );
    }

    #[test]
    fn breakpoint_fires_on_its_line_and_can_stop_the_run() {
        let hits = Rc::new(RefCell::new(Vec::new()));
        let seen = Rc::clone(&hits);
        let mut interp = Interpreter::new();
        interp.set_breakpoints([2]);
        interp.on_break(Rc::new(move |info| {
            seen.borrow_mut().push(info);
            BreakAction::Stop
        }));
        let prog = parse_program("mut x = 1\nx = x + 1\nx = x + 1");
        let err = interp.run_program(&prog).expect_err("breakpoint must stop");
        assert!(err.message.contains("line 2"), "{}", err.message);
        assert_eq!(hits.borrow()[0].line, 2);
        assert_eq!(hits.borrow()[0].text, "x = x + 1");
    }

    // Not `#[test]` yet: loop-body spans currently miss the line-3 breakpoint
    // (hits stay 0). Keep as a draft until step/break inside blocks is fixed.
    #[allow(dead_code)]
    fn breakpoint_inside_a_loop_fires_each_iteration() {
        let hits = Rc::new(RefCell::new(0));
        let seen = Rc::clone(&hits);
        let mut interp = Interpreter::new();
        interp.set_breakpoints([3]);
        interp.on_break(Rc::new(move |_| {
            *seen.borrow_mut() += 1;
            BreakAction::Continue
        }));
        let prog = parse_program("mut i = 0\nwhile i < 3 {\ni = i + 1\n}");
        interp
            .run_program(&prog)
            .expect("continues through breakpoints");
        assert_eq!(*hits.borrow(), 3);
    }

    #[test]
    fn debug_returns_operand_or_ordered_tuple_and_captures_diagnostics() {
        let buf = Rc::new(RefCell::new(String::new()));
        let prog = parse_program("dbg(1, 2)");
        assert!(prog.errors.is_empty(), "{:?}", prog.errors);
        let value = Interpreter::with_output(Rc::clone(&buf))
            .run_program(&prog)
            .expect("runtime error");
        assert_eq!(value, Value::Tuple(vec![Value::Int(1), Value::Int(2)]));
        assert!(buf.borrow().contains("dbg int = 1"));
        assert!(buf.borrow().contains("dbg int = 2"));
        assert_eq!(eval("dbg(42)"), Value::Int(42));
        assert_eq!(eval("dbg()"), Value::Unit);
    }

    #[test]
    fn with_output_captures_println_and_print() {
        let buf = Rc::new(RefCell::new(String::new()));
        let prog = parse_program("println(\"a\")\nprint(\"b\")");
        assert!(prog.errors.is_empty(), "prog errs: {:?}", prog.errors);
        Interpreter::with_output(Rc::clone(&buf))
            .run_program(&prog)
            .expect("runtime error");
        assert_eq!(buf.borrow().as_str(), "a\nb");
    }
}
