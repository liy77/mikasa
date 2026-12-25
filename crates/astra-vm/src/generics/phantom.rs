//! Type-only marker specialization for scalar records.
//! Marker tags are part of nominal identity, never a runtime field.
use super::{error, type_list, type_params, Check, MAX_INSTANCES};
use mikasa_syntax::{
    ast::Span,
    expr::Type,
    program::{Field, Item},
};
use std::collections::{BTreeMap, HashMap, HashSet};

const PREFIX: &str = "@phantom ";
const MAX_FIELDS: usize = 8;

pub(super) fn field_marker(name: &str) -> Option<&str> {
    name.strip_prefix(PREFIX)
}

pub(crate) fn is_instance(name: &str) -> bool {
    name.starts_with(PREFIX)
}

#[derive(Clone)]
struct Template {
    params: Vec<String>,
    payload: Vec<Field>,
    span: Span,
}

#[derive(Default)]
pub(super) struct Records {
    templates: HashMap<String, Template>,
    tags: HashSet<String>,
    empty_tags: HashSet<String>,
    instances: BTreeMap<String, Item>,
}

impl Records {
    pub(super) fn new(items: &[Item]) -> Check<Self> {
        let mut records = Self::default();
        if !items.iter().any(|item| matches!(item, Item::Struct { fields, .. } if fields.iter().any(|f| field_marker(&f.name).is_some()))) {
            return Ok(records);
        }
        let mut duplicate_tags = HashSet::new();
        for item in items {
            match item {
                Item::Struct {
                    name,
                    generics: None,
                    fields,
                    ..
                } => {
                    if !records.tags.insert(name.clone()) {
                        duplicate_tags.insert(name.clone());
                    }
                    if fields.is_empty() {
                        records.empty_tags.insert(name.clone());
                    }
                }
                Item::Enum { name, .. } => {
                    if !records.tags.insert(name.clone()) {
                        duplicate_tags.insert(name.clone());
                    }
                }
                _ => {}
            }
        }
        for item in items {
            let Item::Struct {
                name,
                generics,
                fields,
                span,
            } = item
            else {
                continue;
            };
            let markers: Vec<_> = fields
                .iter()
                .filter_map(|f| field_marker(&f.name))
                .collect();
            if markers.is_empty() {
                continue;
            }
            let Some(generics) = generics else {
                return Err(error(
                    *span,
                    "phantom fields require declared struct type parameters",
                ));
            };
            let params = type_params(generics, *span)?;
            let unique: HashSet<_> = markers.iter().copied().collect();
            if unique.len() != markers.len()
                || unique.len() != params.len()
                || params.iter().any(|p| !unique.contains(p.as_str()))
            {
                return Err(error(
                    *span,
                    "each type parameter of a native phantom record must be marked exactly once",
                ));
            }
            let payload: Vec<_> = fields
                .iter()
                .filter(|f| field_marker(&f.name).is_none())
                .cloned()
                .collect();
            let mut names = HashSet::new();
            if payload.is_empty() || payload.len() > MAX_FIELDS {
                return Err(error(
                    *span,
                    "native phantom records require one to eight real scalar fields",
                ));
            }
            for f in &payload {
                if !matches!(f.ty, Some(Type::Int | Type::Bool | Type::Str)) {
                    return Err(error(f.span, "native phantom record payload must be int, bool, or string; use the parameter only as a marker"));
                }
                if f.name.starts_with("_phantom_") || !names.insert(&f.name) {
                    return Err(error(f.span, "reserved or duplicate phantom record field"));
                }
            }
            if records.tags.contains(name)
                || records
                    .templates
                    .insert(
                        name.clone(),
                        Template {
                            params,
                            payload,
                            span: *span,
                        },
                    )
                    .is_some()
            {
                return Err(error(*span, format!("duplicate type name {name}")));
            }
        }
        if records.enabled() && !duplicate_tags.is_empty() {
            return Err("duplicate phantom marker type declaration".into());
        }
        Ok(records)
    }

    pub(super) fn enabled(&self) -> bool {
        !self.templates.is_empty()
    }

    pub(super) fn declares(&self, name: &str) -> bool {
        self.templates.contains_key(name)
    }

    pub(super) fn empty_tag(&self, name: &str) -> bool {
        self.enabled() && self.empty_tags.contains(name)
    }

    fn tag(&self, raw: &str, span: Span) -> Check<String> {
        if self.tags.contains(raw) {
            return Ok(raw.to_owned());
        }
        // Restrict to equivalent scalar aliases across the three backends.
        // In particular i32/u64 and i64 are *not* the same marker in Rust.
        Ok(match raw {
            "int" | "int64" | "i64" => "int",
            "bool" => "bool",
            "string" | "String" => "string",
            "void" | "()" => "void",
            _ => return Err(error(span, format!("unknown or unsupported phantom tag `{raw}`; use a declared enum/struct or int, bool, string, void"))),
        }.to_owned())
    }

    fn specialize(&mut self, head: &str, raw: &str, span: Span) -> Check<String> {
        let def = &self.templates[head];
        let tags = type_list(raw, span)?
            .into_iter()
            .map(|tag| self.tag(tag, span))
            .collect::<Check<Vec<_>>>()?;
        if tags.len() != def.params.len() {
            return Err(error(
                span,
                format!(
                    "{head} requires {} phantom tags, got {}",
                    def.params.len(),
                    tags.len()
                ),
            ));
        }
        let name = format!("{PREFIX}{head}<{}>", tags.join(","));
        if !self.instances.contains_key(&name) {
            if self.instances.len() >= MAX_INSTANCES {
                return Err(error(span, "phantom record specialization limit exceeded"));
            }
            self.instances.insert(
                name.clone(),
                Item::Struct {
                    name: name.clone(),
                    generics: None,
                    fields: def.payload.clone(),
                    span: def.span,
                },
            );
        }
        Ok(name)
    }

    pub(super) fn ty(&mut self, ty: &mut Type, span: Span) -> Check<()> {
        if !self.enabled() {
            return Ok(());
        }
        if let Type::Named(name, args) = ty {
            if is_instance(name) {
                return Ok(());
            }
            if self.empty_tag(name) {
                return Err(error(span, format!("{name} is a type-only phantom tag in Astra; use it as a marker argument, not a value")));
            }
            if self.declares(name) && args.is_empty() {
                return Err(error(
                    span,
                    format!("{name} requires explicit phantom tags"),
                ));
            }
            if let Some((head, _)) = name.split_once('<') {
                if self.declares(head) {
                    *name = self.specialize(head, &name[head.len()..], span)?;
                    return Ok(());
                }
            }
        }
        // The first version deliberately supports direct record annotations.
        // Ref, Vec, Option and nested marker arguments need their own lowering;
        // never silently erase a tag in one of these shapes.
        if self.contains(ty) {
            return Err(error(span, "phantom records currently require direct value types (not nested, borrowed or container type arguments)"));
        }
        Ok(())
    }

    fn contains(&self, ty: &Type) -> bool {
        match ty {
            Type::Named(name, args) => {
                self.templates
                    .keys()
                    .chain(self.empty_tags.iter())
                    .any(|key| {
                        name.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                            .any(|word| word == key)
                    })
                    || args.iter().any(|arg| self.contains(arg))
            }
            Type::Vec(inner) | Type::Option(inner) => self.contains(inner),
            Type::Fn(args, result) => {
                args.iter().any(|arg| self.contains(arg)) || self.contains(result)
            }
            _ => false,
        }
    }

    pub(super) fn literal(
        &mut self,
        name: &mut String,
        fields: &[(String, mikasa_syntax::expr::Expr)],
        spread: bool,
        span: Span,
    ) -> Check<()> {
        if self.empty_tag(name) {
            return Err(error(
                span,
                format!("{name} is a type-only phantom tag in Astra and cannot be constructed"),
            ));
        }
        if self.declares(name) {
            return Err(error(
                span,
                format!("{name} requires explicit tags: {name}::<Tag> {{ ... }}"),
            ));
        }
        if let Some((head, raw)) = name.split_once("::<") {
            if !self.declares(head) {
                return Err(error(
                    span,
                    format!("native generic literal {head} requires a declared phantom record"),
                ));
            }
            let def = &self.templates[head];
            let mut seen = HashSet::new();
            if spread
                || fields.len() != def.payload.len()
                || fields.iter().any(|(field, _)| {
                    !seen.insert(field) || !def.payload.iter().any(|f| f.name == *field)
                })
            {
                return Err(error(span, format!("{head} literal must list each real field exactly once (no marker fields or spread)")));
            }
            *name = self.specialize(head, &format!("<{raw}"), span)?;
        }
        Ok(())
    }

    pub(super) fn finish(self) -> impl Iterator<Item = Item> {
        self.instances.into_values()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikasa_syntax::{
        expr::{ExprKind, Stmt},
        program::parse_program,
    };

    const DECL: &str =
        "enum User { U }\nenum Order { O }\nstruct Id<Tag> { phantom Tag; value: int }\n";

    #[test]
    fn specialize_two_nominal_types_with_no_marker_storage() {
        let source = format!("{DECL}func int read(id: Id<User>) {{ return id.value }}\nfunc main() {{ a = Id::<User> {{ value: 42 }}; b = Id::<Order> {{ value: 9 }}; println(read(a)); println(b.value) }}");
        let mut program = parse_program(&source);
        assert!(program.errors.is_empty(), "{:?}", program.errors);
        super::super::expand(&mut program).unwrap();
        let instances: Vec<_> = program
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Struct {
                    name,
                    generics,
                    fields,
                    ..
                } if is_instance(name) => {
                    assert!(generics.is_none());
                    assert_eq!(fields.len(), 1);
                    assert_eq!(fields[0].name, "value");
                    Some(name.as_str())
                }
                _ => None,
            })
            .collect();
        assert_eq!(instances, ["@phantom Id<Order>", "@phantom Id<User>"]);
        let Item::Function { body, .. } = program
            .items
            .iter()
            .find(|item| matches!(item, Item::Function { name, .. } if name == "main"))
            .unwrap()
        else {
            panic!()
        };
        let Stmt::Let {
            value: Some(value), ..
        } = &body.stmts[0]
        else {
            panic!("{:?}", body)
        };
        let ExprKind::StructLit { name, .. } = &value.kind else {
            panic!("{:?}", value)
        };
        assert_eq!(name, "@phantom Id<User>");
        let lowered = crate::native_contract::prepare(&program).unwrap();
        let Item::Function { params, .. } = lowered
            .items
            .iter()
            .find(|item| matches!(item, Item::Function { name, .. } if name == "read"))
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(params.len(), 1, "marker adds no native argument lane");
        assert_eq!(params[0].ty, Some(Type::Int));
    }

    #[test]
    fn multiple_tags_preserve_order_and_canonical_scalar_aliases() {
        let src = "struct Pair<A,B> { phantom A, B; value: int }\nfunc main() { a = Pair::<int,bool> { value: 1 }; b = Pair::<bool,i64> { value: 2 }; c = Pair::<i64,bool> { value: 3 } }";
        let mut p = parse_program(src);
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        super::super::expand(&mut p).unwrap();
        let names = p
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Struct { name, .. } if is_instance(name) => Some(name.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            ["@phantom Pair<bool,int>", "@phantom Pair<int,bool>"]
        );
    }

    #[test]
    fn rejects_bad_markers_and_arity() {
        for (source, message) in [
            (
                format!("{DECL}func main() {{ a = Id::<i32> {{ value: 1 }} }}"),
                "unsupported phantom tag",
            ),
            (
                format!("{DECL}func main() {{ a = Id::<Unknown> {{ value: 1 }} }}"),
                "unsupported phantom tag",
            ),
            (
                format!("{DECL}func main() {{ a = Id::<User,Order> {{ value: 1 }} }}"),
                "requires 1 phantom tags",
            ),
            (
                format!("{DECL}func main() {{ a = Id {{ value: 1 }} }}"),
                "explicit tags",
            ),
            (
                format!("{DECL}func main() {{ a = Id::<User> {{ value: 1, other: 2 }} }}"),
                "real field exactly once",
            ),
            (
                "struct Id<T> { phantom U; value: int }\nfunc main() {}".into(),
                "marked exactly once",
            ),
        ] {
            let mut program = parse_program(&source);
            assert!(program.errors.is_empty(), "parser: {:?}", program.errors);
            let err = super::super::expand(&mut program).unwrap_err();
            assert!(err.contains(message), "{err}");
        }
    }
}
