//! The logical type of a checked vector row, before its two lanes are
//! encoded as physical i64 slots. Generic identities must retain this shape.
#![forbid(unsafe_code)]

use mikasa_syntax::expr::Type;

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub(crate) enum Lane {
    Int,
    Bool,
}

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub(crate) struct Row(pub(crate) [Lane; 2]);

impl Row {
    pub(crate) fn parse(ty: &Type) -> Option<Self> {
        let Type::Vec(ty) = ty else { return None };
        let Type::Named(spelling, args) = ty.as_ref() else {
            return None;
        };
        if !args.is_empty() {
            return None;
        }
        let body = spelling.strip_prefix('(')?.strip_suffix(')')?;
        let (a, b) = body.split_once(',')?;
        let lane = |name: &str| match name.trim() {
            "i64" | "int" => Some(Lane::Int),
            "bool" => Some(Lane::Bool),
            _ => None,
        };
        Some(Self([lane(a)?, lane(b.trim().trim_end_matches(','))?]))
    }

    const fn tuple(self) -> &'static str {
        match self.0 {
            [Lane::Int, Lane::Int] => "(int,int)",
            [Lane::Int, Lane::Bool] => "(int,bool)",
            [Lane::Bool, Lane::Int] => "(bool,int)",
            [Lane::Bool, Lane::Bool] => "(bool,bool)",
        }
    }

    pub(crate) fn ty(self) -> Type {
        Type::Vec(Box::new(Type::Named(self.tuple().into(), Vec::new())))
    }

    pub(crate) const fn spelling(self) -> &'static str {
        match self.0 {
            [Lane::Int, Lane::Int] => "Vec<(int,int)>",
            [Lane::Int, Lane::Bool] => "Vec<(int,bool)>",
            [Lane::Bool, Lane::Int] => "Vec<(bool,int)>",
            [Lane::Bool, Lane::Bool] => "Vec<(bool,bool)>",
        }
    }
}
