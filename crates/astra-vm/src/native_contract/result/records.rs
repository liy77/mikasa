//! Checked record payloads use a fixed number of integer lanes after the tag.
//! Layouts are bounded before expansion and payloads are reconstructed only
//! inside the matching branch. There are no pointers into a dead frame.
use super::*;
#[derive(Default)]
pub(super) struct Records {
    defs: HashMap<String, Vec<(String, Type)>>,
    layouts: Vec<Layout>,
    pub(super) nested: Vec<(Pair, usize)>,
}
struct Layout {
    name: String,
    fields: Vec<(String, Lane)>,
    width: usize,
}
impl Records {
    pub(super) fn new(program: &Program) -> Self {
        let mut records = Self::default();
        for item in &program.items {
            if let Item::Struct {
                name,
                fields,
                generics: None,
                ..
            } = item
            {
                records.defs.insert(
                    name.clone(),
                    fields
                        .iter()
                        .map(|f| (f.name.clone(), f.ty.clone().unwrap_or(Type::Unit)))
                        .collect(),
                );
            }
        }
        records
    }
    pub(super) fn resolve(&mut self, name: &str, at: Span, native_text: bool) -> Check<Lane> {
        self.layout(name, at, native_text, &mut Vec::new())
    }
    fn layout(
        &mut self,
        name: &str,
        at: Span,
        native_text: bool,
        stack: &mut Vec<String>,
    ) -> Check<Lane> {
        if stack.len() >= 32 || stack.iter().any(|n| n == name) {
            return Err(error(at, "recursive or deeply nested Result record"));
        }
        if let Some(id) = self.layouts.iter().position(|r| r.name == name) {
            return Ok(Lane::Record(id));
        }
        let fields = self
            .defs
            .get(name)
            .ok_or_else(|| error(at, format!("unsupported checked Result payload {name}")))?
            .clone();
        if fields.is_empty() || fields.len() > 65 {
            return Err(error(at, "Result records need 1 to 65 scalar fields"));
        }
        stack.push(name.to_owned());
        let mut width = 0;
        let mut resolved = vec![];
        for (key, ty) in fields {
            let lane = match ty {
                Type::Int => Lane::Int,
                Type::Float => Lane::Float,
                Type::Bool => Lane::Bool,
                Type::Str if native_text => Lane::NativeText,
                Type::Named(n, args) if args.is_empty() => {
                    self.layout(&n, at, native_text, stack)?
                }
                _ => return Err(error(at, "unsupported checked Result record field")),
            };
            width += self.width(lane);
            if width > 65 {
                return Err(error(at, "Result record exceeds 65 scalar fields"));
            }
            resolved.push((key, lane));
        }
        stack.pop();
        let id = self.layouts.len();
        self.layouts.push(Layout {
            name: name.to_owned(),
            fields: resolved,
            width,
        });
        Ok(Lane::Record(id))
    }
    pub(super) fn nested(&mut self, p: Pair) -> Lane {
        let id = self
            .nested
            .iter()
            .position(|(known, _)| known == &p)
            .unwrap_or_else(|| {
                let i = self.nested.len();
                self.nested
                    .push((p, 1 + self.width(p.ok).max(self.width(p.err))));
                i
            });
        Lane::Nested(id, p.owns_payload())
    }
    pub(super) fn width(&self, lane: Lane) -> usize {
        match lane {
            Lane::Nested(id, _) => self.nested[id].1,
            Lane::Record(i) => self.layouts[i].width,
            _ => 1,
        }
    }
    pub(super) fn ty(&self, lane: Lane) -> Type {
        match lane {
            Lane::Nested(id, _) => self.nested[id].0.storage_type(),
            Lane::Record(i) => Type::Named(self.layouts[i].name.clone(), vec![]),
            _ => lane.ty(),
        }
    }
    pub(super) fn pack(&self, lane: Lane, value: Expr, at: Span, out: &mut Vec<Expr>) {
        match lane {
            Lane::Record(i) => {
                for (field, child) in &self.layouts[i].fields {
                    let next = Expr::new(
                        E::Member {
                            base: Box::new(value.clone()),
                            field: field.clone(),
                            optional: false,
                        },
                        at,
                    );
                    self.pack(*child, next, at, out)
                }
            }
            Lane::Float => out.push(invoke("native_math_to_bits64", vec![value], at)),
            Lane::Bool => out.push(Expr::new(
                E::If {
                    cond: Box::new(value),
                    then: Box::new(int(1, at)),
                    els: Some(Box::new(int(0, at))),
                },
                at,
            )),
            Lane::NativeText => out.push(invoke(NATIVE_TEXT_PACK, vec![value], at)),
            _ => out.push(value),
        }
    }
    pub(super) fn read(
        &self,
        lane: Lane,
        slot: &str,
        nested: bool,
        offset: &mut i64,
        at: Span,
    ) -> Expr {
        if let Lane::Record(i) = lane {
            let r = &self.layouts[i];
            return Expr::new(
                E::StructLit {
                    name: r.name.clone(),
                    fields: r
                        .fields
                        .iter()
                        .map(|(field, child)| {
                            (field.clone(), self.read(*child, slot, nested, offset, at))
                        })
                        .collect(),
                    spread: None,
                },
                at,
            );
        }
        let raw = if nested {
            index_expr(index(slot, 0, at), *offset, at)
        } else {
            index(slot, *offset, at)
        };
        *offset += 1;
        match lane {
            Lane::Bool => truth(raw, at),
            Lane::Float => invoke("native_math_from_bits64", vec![raw], at),
            Lane::NativeText => invoke(NATIVE_TEXT_UNPACK, vec![raw], at),
            _ => raw,
        }
    }
}
