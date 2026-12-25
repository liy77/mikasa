//! VM errors and non-local control flow.

use mikasa_syntax::ast::Span;
use std::fmt;
use std::path::Path;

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

    pub fn report(&self, path: &Path, source: &str) -> String {
        let line = source_line(source, self.span);
        let path = path.display();
        match source.lines().nth(line - 1) {
            Some(text) => format!("{path}:{line}: {self}\n  {}", text.trim()),
            None => format!("{path}: {self}"),
        }
    }
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "runtime error: {}", self.message)?;
        for frame in &self.frames {
            write!(f, "\n  in {frame}")?;
        }
        Ok(())
    }
}

impl std::error::Error for RuntimeError {}

fn source_line(source: &str, span: Span) -> usize {
    let at = (span.start as usize).saturating_sub(2).min(source.len());
    1 + source.as_bytes()[..at]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
}
