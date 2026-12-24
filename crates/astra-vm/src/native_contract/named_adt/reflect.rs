//! Compiler-owned reflection snapshot over a checked nominal record. No
//! untyped runtime handle or host object is created; all values are copied
//! from real flattened scalar lanes at the source's `of` binding.
use super::{error, lit, var, Check, Def, Pass, Span, Type};
use mikasa_syntax::{
    expr::{BinOp, Block, Expr, ExprKind as E, Literal, Stmt, StrPart, StrTemplate, UnOp},
    program::{ImportKind, Item, Program},
};

#[derive(Clone)]
pub(super) struct Field {
    name: String,
    ty: Type,
    slot: Option<String>,
}
#[derive(Clone)]
pub(super) struct Snapshot {
    name: String,
    fields: Vec<Field>,
}

pub(super) fn imports(p: &mut Program) -> Check<bool> {
    let mut enabled = false;
    for item in &p.items {
        if let Item::Import {
            path, kind, span, ..
        } = item
        {
            if path.trim_matches(['\'', '\"']) != "reflect" || matches!(kind, ImportKind::File) {
                continue;
            }
            match kind {
                ImportKind::Items(names) if names.as_slice()==["of"] => {},
                ImportKind::Alias(alias) if alias=="reflect" => {},
                _=>return Err(error(*span,"checked reflection supports `import { of } from @reflect`; dynamic Value/Reflected imports require VM or Rust")),
            }
            enabled = true;
        }
    }
    if enabled {
        if p.items
            .iter()
            .any(|item| matches!(item,Item::Function{name,..} if name=="of"))
        {
            return Err("checked reflect of import conflicts with a local function".into());
        }
        p.items.retain(|item| !matches!(item,Item::Import{path,kind,..} if path.trim_matches(['\'', '\"'])=="reflect" && !matches!(kind,ImportKind::File)));
    }
    Ok(enabled)
}
fn string(v: &str, span: Span) -> Expr {
    lit(
        Literal::Str(StrTemplate {
            parts: vec![StrPart::Lit(v.into())],
        }),
        span,
    )
}
fn literal_string(e: &Expr) -> Option<&str> {
    match &e.kind {
        E::Literal(Literal::Str(t)) => match t.parts.as_slice() {
            [StrPart::Lit(s)] => Some(s),
            [] => Some(""),
            _ => None,
        },
        _ => None,
    }
}
fn type_name(ty: &Type) -> String {
    match ty {
        Type::Int => "int".into(),
        Type::Bool => "bool".into(),
        Type::Str => "str".into(),
        Type::Float | Type::Float32 => "float".into(),
        Type::Named(n, _) => n.clone(),
        _ => "unsupported".into(),
    }
}
fn matches_of(e: &Expr) -> bool {
    matches!(&e.kind,E::Ident(n) if n=="of")
        || matches!(&e.kind,E::Path{segments} if segments.as_slice()==["reflect","of"])
}
fn receiver(value: &Expr) -> Check<Option<&Expr>> {
    let E::Call {
        callee,
        args,
        turbofish,
    } = &value.kind
    else {
        return Ok(None);
    };
    let recv = if matches_of(callee) {
        let [arg] = args.as_slice() else {
            return Err(error(value.span, "reflect::of expects one concrete record"));
        };
        if let E::Unary {
            op: UnOp::Ref,
            expr,
        } = &arg.kind
        {
            expr.as_ref()
        } else {
            arg
        }
    } else if let E::Member {
        base,
        field,
        optional: false,
    } = &callee.kind
    {
        if field != "reflect" {
            return Ok(None);
        }
        if !args.is_empty() {
            return Err(error(value.span, "reflect() expects no arguments"));
        }
        base.as_ref()
    } else {
        return Ok(None);
    };
    if turbofish.is_some() {
        return Err(error(
            value.span,
            "checked reflection expects a concrete record without type arguments",
        ));
    }
    Ok(Some(recv))
}

impl Pass<'_> {
    pub(super) fn snapshot(&mut self, stmt: &Stmt, out: &mut Vec<Stmt>) -> Check<bool> {
        if !self.reflect_enabled {
            return Ok(false);
        }
        let Stmt::Let {
            name,
            mutable,
            value: Some(value),
            ty,
            span,
        } = stmt
        else {
            return Ok(false);
        };
        let Some(recv) = receiver(value)? else {
            return Ok(false);
        };
        if *mutable
            || self.env.contains_key(name)
            || self.snapshots.contains_key(name)
            || ty
                .as_ref()
                .is_some_and(|ty| !matches!(ty,Type::Named(n,a) if n=="Reflected" && a.is_empty()))
        {
            return Err(error(
                *span,
                "checked reflection needs a fresh immutable local snapshot",
            ));
        }
        let Some((Some(record), slots)) = self.projection(recv) else {
            return Err(error(recv.span,"checked reflection of() needs an already evaluated concrete record local or parameter"));
        };
        let record = record.to_owned();
        let slots = slots.to_vec();
        let Some(Def::Record(fields)) = self.defs.get(&record).cloned() else {
            return Err(error(
                recv.span,
                "checked reflection supports concrete records, not tagged enums",
            ));
        };
        let mut snapshot = Snapshot {
            name: record,
            fields: Vec::new(),
        };
        let mut offset = 0;
        for (name, ty) in fields {
            let width = self.width(&ty);
            let slot = if matches!(
                ty,
                Type::Int | Type::Bool | Type::Str | Type::Float | Type::Float32
            ) {
                let slot = self.fresh();
                out.push(Stmt::Let {
                    name: slot.clone(),
                    mutable: false,
                    ty: Some(ty.clone()),
                    value: Some(var(&slots[offset], *span)),
                    span: *span,
                });
                Some(slot)
            } else {
                None
            };
            offset += width;
            snapshot.fields.push(Field { name, ty, slot });
        }
        snapshot.fields.sort_by(|a, b| a.name.cmp(&b.name));
        self.snapshots.insert(name.clone(), snapshot);
        self.env.insert(name.clone(), None);
        Ok(true)
    }

    pub(super) fn reflect_expr(&mut self, e: &mut Expr) -> Check<bool> {
        if !self.reflect_enabled {
            return Ok(false);
        }
        let span = e.span;
        if matches!(&e.kind,E::Ident(name) if self.snapshots.contains_key(name)) {
            return Err(error(
                span,
                "checked reflection snapshot cannot escape its lexical scope; use its methods",
            ));
        }
        let E::Call {
            callee,
            args,
            turbofish,
        } = &mut e.kind
        else {
            return Ok(false);
        };
        if matches_of(callee) {
            return Err(error(
                span,
                "checked reflection of() must initialize an immutable local snapshot",
            ));
        }
        let E::Member {
            base,
            field,
            optional: false,
        } = &callee.kind
        else {
            return Ok(false);
        };
        if field == "reflect" && self.kind(base).is_some() {
            return Err(error(
                span,
                "checked reflection must initialize an immutable local snapshot",
            ));
        }
        // Preserve the common legacy of(record).get("field").unwrap() idiom
        // when the field name and scalar type are statically known. A runtime
        // heterogeneous Value cannot cross the checked machine-word ABI.
        if field == "unwrap" && args.is_empty() {
            if let E::Call {
                callee: inner,
                args: keys,
                turbofish: None,
            } = &base.kind
            {
                if let E::Member {
                    base: owner,
                    field: method,
                    optional: false,
                } = &inner.kind
                {
                    if method == "get" {
                        if let E::Ident(name) = &owner.kind {
                            if let Some(snapshot) = self.snapshots.get(name) {
                                let [key] = keys.as_slice() else {
                                    return Err(error(span, "reflect.get needs a field name"));
                                };
                                let Some(key) = literal_string(key) else {
                                    return Err(error(span,"checked dynamic reflect.get needs a typed getter with fallback"));
                                };
                                let field =
                                    snapshot.fields.iter().find(|f| f.name == key).ok_or_else(
                                        || error(span, "cannot unwrap missing reflected field"),
                                    )?;
                                let slot = field.slot.as_ref().ok_or_else(|| {
                                    error(span, "checked reflect.get only unwraps scalar fields")
                                })?;
                                *e = var(slot, span);
                                return Ok(true);
                            }
                        }
                    }
                }
            }
        }
        let E::Ident(owner) = &base.kind else {
            return Ok(false);
        };
        let Some(snapshot) = self.snapshots.get(owner).cloned() else {
            return Ok(false);
        };
        if turbofish.is_some() {
            return Err(error(span, "reflection methods do not take type arguments"));
        }
        let method = field.as_str();
        let result=match method {
            "type_name"|"len"|"is_empty" => {
                if !args.is_empty(){return Err(error(span,"reflection metadata method takes no arguments"));}
                match method { "type_name"=>string(&snapshot.name,span),"len"=>lit(Literal::Int(snapshot.fields.len() as i64),span),_=>lit(Literal::Bool(snapshot.fields.is_empty()),span) }
            }
            "field_name"|"field_type"|"has"|"get_int"|"get_bool"|"get_str"|"get_float"=> {
                let getter=match method {"get_int"=>Some(Type::Int),"get_bool"=>Some(Type::Bool),"get_str"=>Some(Type::Str),"get_float"=>Some(Type::Float),_=>None};
                if args.len()!=if getter.is_some(){2}else{1}{return Err(error(span,"wrong reflection method arity"));}
                // Evaluate the dynamic key/index and fallback exactly once,
                // even when a matching value is found. Checked types enforce
                // string/int key and the selected fallback's scalar type.
                let mut values=std::mem::take(args);
                let mut key=values.remove(0); self.expr(&mut key)?;
                let key_slot=self.fresh();
                let mut stmts=vec![Stmt::Let{name:key_slot.clone(),mutable:false,ty:Some(if method=="field_name"{Type::Int}else{Type::Str}),value:Some(key),span}];
                let mut selected=if let Some(ty)=getter.clone(){
                    let mut fallback=values.remove(0); self.expr(&mut fallback)?;
                    let slot=self.fresh(); stmts.push(Stmt::Let{name:slot.clone(),mutable:false,ty:Some(ty),value:Some(fallback),span}); var(&slot,span)
                } else if method=="has" {lit(Literal::Bool(false),span)} else {string("",span)};
                for (i,f) in snapshot.fields.iter().enumerate().rev() {
                    let candidate=if let Some(ty)=&getter {
                        if &f.ty!=ty {continue;}
                        let Some(slot)=&f.slot else{continue;}; var(slot,span)
                    } else if method=="has" {lit(Literal::Bool(true),span)} else if method=="field_name"{string(&f.name,span)} else {string(&type_name(&f.ty),span)};
                    let key=if method=="field_name"{lit(Literal::Int(i as i64),span)}else{string(&f.name,span)};
                    let cond=Expr::new(E::Binary{op:BinOp::Eq,lhs:Box::new(var(&key_slot,span)),rhs:Box::new(key)},span);
                    selected=Expr::new(E::Ternary{cond:Box::new(cond),then:Box::new(candidate),els:Box::new(selected)},span);
                }
                Expr::new(E::Block(Block{stmts,tail:Some(Box::new(selected)),span}),span)
            }
            _=>return Err(error(span,format!("checked reflection does not expose heterogeneous `{method}`; use field_name/field_type and typed get_* with a fallback"))),
        };
        *e = result;
        Ok(true)
    }
}
