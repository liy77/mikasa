//! Stands in for `stdlib_pqc` in builds without the `crypto` feature.
use crate::{error::RuntimeError, value::Value};
use mikasa_syntax::ast::Span;
use mikasa_syntax::program::{ImportKind, Item};

pub(crate) const SOURCE_ONLY: &str = "pqc is not included in this build";

pub(crate) fn is_module(_: &str) -> bool {
    false
}

pub(crate) fn imports(_: &[Item]) -> bool {
    false
}

#[allow(dead_code)]
pub(crate) fn supported_import(_: &ImportKind) -> bool {
    false
}

#[allow(dead_code)]
pub(crate) fn dispatch(_: &str, _: &[Value], span: Span) -> Result<Value, RuntimeError> {
    Err(RuntimeError::new(SOURCE_ONLY, span))
}

/// No post-quantum value can exist without the feature.
#[derive(Clone, Debug)]
pub enum PqcValue {}

impl PqcValue {
    pub fn type_name(&self) -> &'static str {
        match *self {}
    }
}

impl std::fmt::Display for PqcValue {
    fn fmt(&self, _: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {}
    }
}
