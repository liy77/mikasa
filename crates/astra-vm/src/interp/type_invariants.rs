//! Checked values for ordinary Astra. Nothing is written until a candidate passes.
use super::*;

use mikasa_syntax::invariants::{self, Scalar, Spec};

impl Interpreter {
    pub(super) fn invariant_type_name(ty: &mikasa_syntax::expr::Type) -> Option<&str> {
        let mikasa_syntax::expr::Type::Named(name, args) = ty else {
            return None;
        };
        if !args.is_empty() {
            return None;
        }
        let raw = name.trim();
        let direct = raw
            .strip_prefix("&mut ")
            .or_else(|| raw.strip_prefix('&'))
            .unwrap_or(raw)
            .trim();
        Some(direct)
    }

    pub(super) fn invariant_parameters(
        types: &HashMap<String, Rc<Spec>>,
        params: &[mikasa_syntax::program::Param],
    ) -> Vec<(String, String)> {
        if types.is_empty() {
            return Vec::new();
        }
        params
            .iter()
            .filter_map(|param| {
                let name = Self::invariant_type_name(param.ty.as_ref()?)?;
                types
                    .contains_key(name)
                    .then(|| (param.name.clone(), name.to_owned()))
            })
            .collect()
    }

    pub(super) fn check_invariant_value(
        &self,
        name: &str,
        value: &Value,
        span: Span,
    ) -> Result<(), RuntimeError> {
        if let Some(spec) = self.invariant_types.get(name) {
            match value {
                Value::Struct {
                    name: actual,
                    fields,
                } if name == actual => {
                    if !self.invariant_eval(spec, &fields.borrow(), span)? {
                        return Err(Self::invariant_failure(name, span));
                    }
                }
                _ => {
                    return Err(RuntimeError::new(
                        format!("expected invariant value {name}, got {}", value.type_name()),
                        span,
                    ))
                }
            }
        }
        Ok(())
    }

    pub(super) fn register_invariant_types(&mut self, prog: &Program) -> Result<(), RuntimeError> {
        let mut specs = self.invariant_types.clone();
        let mut local = std::collections::HashSet::new();
        for item in &prog.items {
            if let Item::InvariantStruct(spec) = item {
                invariants::validate(spec).map_err(|e| RuntimeError::new(e.message, e.span))?;
                if !local.insert(spec.name.as_str())
                    || specs
                        .get(&spec.name)
                        .is_some_and(|prior| prior.as_ref() != spec)
                {
                    return Err(RuntimeError::new(
                        format!("duplicate invariant type {}", spec.name),
                        spec.span,
                    ));
                }
                specs.insert(spec.name.clone(), Rc::new(spec.clone()));
            }
        }
        for item in &prog.items {
            if let Some((name, span)) = match item {
                Item::Struct { name, span, .. }
                | Item::Class { name, span, .. }
                | Item::Enum { name, span, .. }
                | Item::TypeAlias { name, span, .. } => Some((name, *span)),
                _ => None,
            } {
                if specs.contains_key(name) {
                    return Err(RuntimeError::new(
                        format!("duplicate invariant type {name}"),
                        span,
                    ));
                }
            }
            if let Item::Impl { target, items, .. }
            | Item::Trait {
                name: target,
                items,
                ..
            } = item
            {
                if crate::bytecode::has_invariants(items) {
                    return Err(RuntimeError::new(
                        "type invariants are supported only on top-level structs",
                        Span::default(),
                    ));
                }
                if let Some(spec) = specs.get(target) {
                    for member in items {
                        if let Item::Function { name, span, .. }
                        | Item::GenericFunction { name, span, .. } = member
                        {
                            if name == "new"
                                || spec.fields.iter().any(|(field, _)| {
                                    name.strip_prefix("set_") == Some(field)
                                        || name.strip_prefix("try_set_") == Some(field)
                                })
                            {
                                return Err(RuntimeError::new(
                                    format!("invariant struct {target} reserves method {name}"),
                                    *span,
                                ));
                            }
                        }
                    }
                }
            }
        }
        self.invariant_types = specs;
        Ok(())
    }

    pub(super) fn invariant_eval(
        &self,
        spec: &Spec,
        fields: &HashMap<String, Value>,
        span: Span,
    ) -> Result<bool, RuntimeError> {
        let scope = Env::new();
        if fields.len() != spec.fields.len() {
            return Err(RuntimeError::new(
                format!("wrong field set for invariant type {}", spec.name),
                span,
            ));
        }
        for (field, t) in &spec.fields {
            let value = match (fields.get(field), t) {
                (Some(v @ Value::Int(_)), Scalar::Int)
                | (Some(v @ Value::Float(_)), Scalar::Float)
                | (Some(v @ Value::Bool(_)), Scalar::Bool) => v,
                _ => {
                    return Err(RuntimeError::new(
                        format!("invariant field {}.{field} must be {}", spec.name, t.rust()),
                        span,
                    ))
                }
            };
            scope.borrow_mut().define(field.clone(), value.clone());
        }
        for predicate in &spec.predicates {
            match self.contract_value(predicate, &scope, None)? {
                Value::Bool(true) => {}
                Value::Bool(false) => return Ok(false),
                _ => return Err(RuntimeError::new("type invariant is not boolean", span)),
            }
        }
        Ok(true)
    }

    pub(super) fn invariant_failure(name: &str, span: Span) -> RuntimeError {
        RuntimeError::new(format!("type invariant failed for {name}"), span)
    }

    pub(super) fn invariant_construct(
        &self,
        name: &str,
        fields: HashMap<String, Value>,
        span: Span,
    ) -> Result<Value, RuntimeError> {
        if let Some(spec) = self.invariant_types.get(name) {
            if !self.invariant_eval(spec, &fields, span)? {
                return Err(Self::invariant_failure(name, span));
            }
        }
        Ok(Value::Struct {
            name: name.to_owned(),
            fields: Rc::new(RefCell::new(fields)),
        })
    }

    pub(super) fn invariant_update(
        &self,
        spec: &Spec,
        fields: &Rc<RefCell<HashMap<String, Value>>>,
        field: &str,
        value: Value,
        span: Span,
    ) -> Result<bool, RuntimeError> {
        let mut candidate = fields.borrow().clone();
        if !candidate.contains_key(field) {
            return Err(RuntimeError::new(
                format!("no invariant field {}.{field}", spec.name),
                span,
            ));
        }
        candidate.insert(field.to_owned(), value);
        if !self.invariant_eval(spec, &candidate, span)? {
            return Ok(false);
        }
        *fields.borrow_mut() = candidate;
        Ok(true)
    }
}
