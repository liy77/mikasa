//! VM errors and non-local control flow.

use mikasa_syntax::ast::Span;

#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeError {
    pub message: String,
    pub span: Span,
    /// Calls traversed from the failing operation outward.
    pub frames: Vec<String>,
}

impl RuntimeError {
    pub fn new(message: impl Into<String>, span: Span) -> Self {
        Self {
            message: message.into(),
            span,
            frames: Vec::new(),
        }
    }

    pub fn in_call(mut self, name: &str) -> Self {
        self.frames.push(name.to_string());
        self
    }
}
