//! Labeled `break` and `continue`, written as plain loops and one jump code, so
//! every backend that has loops has labels.

use crate::ast::Span;
use std::borrow::Cow;
use std::ops::Range;

const CODE: &str = "mika_jump__";

pub struct Lowered<'a> {
    pub source: Cow<'a, str>,
    /// `(start in the output, start in the input)` of each copied piece.
    pieces: Vec<(usize, usize)>,
}

impl<'a> Lowered<'a> {
    pub(crate) fn unchanged(source: &'a str) -> Self {
        Self {
            source: Cow::Borrowed(source),
            pieces: Vec::new(),
        }
    }

    /// Replaces each range, which must be in order, keeping spans mappable.
    pub(crate) fn apply(source: &'a str, edits: Vec<(Range<usize>, String)>) -> Self {
        let mut out = String::with_capacity(source.len() + 128);
        let mut pieces = Vec::with_capacity(edits.len() * 2 + 1);
        let mut from = 0;
        for (range, text) in edits {
            pieces.push((out.len(), from));
            out.push_str(&source[from..range.start]);
            pieces.push((out.len(), range.start));
            out.push_str(&text);
            from = range.end;
        }
        pieces.push((out.len(), from));
        out.push_str(&source[from..]);
        Self {
            source: Cow::Owned(out),
            pieces,
        }
    }

    pub fn original_span(&self, span: Span) -> Span {
        let map = |offset: u32| {
            let at = offset as usize;
            match self.pieces.iter().rev().find(|(out, _)| *out <= at) {
                Some((out, input)) => (input + (at - out)) as u32,
                None => offset,
            }
        };
        Span::new(map(span.start), map(span.end))
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Word<'a> {
    pub(crate) text: &'a str,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

/// Identifiers, labels, `=>` and single punctuation, without comments,
/// strings or character literals.
pub(crate) fn words(source: &str) -> Vec<Word<'_>> {
    let bytes = source.as_bytes();
    let ident = |b: u8| b == b'_' || b.is_ascii_alphanumeric() || b >= 0x80;
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        let next = bytes.get(i + 1).copied();
        match bytes[i] {
            b'/' if next == Some(b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if next == Some(b'*') => {
                i = source[i + 2..]
                    .find("*/")
                    .map_or(bytes.len(), |n| i + 4 + n);
                continue;
            }
            b'"' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                i += 1;
            }
            b'\'' => {
                let mut end = i + 1;
                while end < bytes.len() && ident(bytes[end]) {
                    end += 1;
                }
                if end == i + 1 || bytes.get(end) == Some(&b'\'') {
                    // A character literal.
                    i += 1;
                    while i < bytes.len() && bytes[i] != b'\'' && bytes[i] != b'\n' {
                        i += if bytes[i] == b'\\' { 2 } else { 1 };
                    }
                    i += 1;
                } else {
                    i = end;
                }
            }
            b if ident(b) => {
                while i < bytes.len() && ident(bytes[i]) {
                    i += 1;
                }
            }
            b'=' if next == Some(b'>') => i += 2,
            b if b.is_ascii_whitespace() => {
                i += 1;
                continue;
            }
            _ => i += 1,
        }
        out.push(Word {
            text: &source[start..i],
            start,
            end: i,
        });
    }
    out
}

struct Loop<'a> {
    label: Option<&'a str>,
    /// Brace depth of its body.
    depth: usize,
}

pub fn lower_source(source: &str) -> Lowered<'_> {
    let unchanged = || Lowered::unchanged(source);
    if !source.contains('\'') {
        return unchanged();
    }
    let words = words(source);
    let is_label = |w: &Word<'_>| w.text.len() > 1 && w.text.starts_with('\'');
    let opens_loop = |i: usize| {
        words.get(i).is_some_and(is_label)
            && words.get(i + 1).is_some_and(|w| w.text == ":")
            && words
                .get(i + 2)
                .is_some_and(|w| matches!(w.text, "loop" | "while" | "for"))
    };
    let labels: Vec<&str> = (0..words.len())
        .filter(|&i| opens_loop(i))
        .map(|i| words[i].text)
        .collect();
    if labels.is_empty() {
        return unchanged();
    }

    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    let mut loops: Vec<Loop<'_>> = Vec::new();
    // Labels targeted from a nested loop: their loop tests the jump code.
    let mut depth = 0;
    let mut pending: Option<Option<&str>> = None;
    let mut nesting = 0i32;
    let mut i = 0;
    while i < words.len() {
        let word = words[i];
        if opens_loop(i) {
            if !loops.iter().any(|l| l.label.is_some()) {
                edits.push((word.start..word.start, format!("mut {CODE} = 0\n")));
            }
            edits.push((word.start..words[i + 2].start, String::new()));
            pending = Some(Some(word.text));
            nesting = 0;
            i += 3;
            continue;
        }
        match word.text {
            "loop" | "while" => {
                pending = Some(None);
                nesting = 0;
            }
            // `impl Trait for Type` is not a loop.
            "for" if i == 0 || !words[i - 1].text.starts_with(char::is_alphabetic) => {
                pending = Some(None);
                nesting = 0;
            }
            "(" | "[" => nesting += 1,
            ")" | "]" => nesting -= 1,
            "{" => {
                depth += 1;
                if nesting == 0 {
                    if let Some(label) = pending.take() {
                        loops.push(Loop { label, depth });
                    }
                }
            }
            "}" => {
                if loops.last().is_some_and(|l| l.depth == depth) {
                    loops.pop();
                    if let Some(at) = loops.iter().rposition(|l| l.label.is_some()) {
                        let here = loops.len() - 1;
                        let mut check = String::new();
                        if let Some(target) = loops[here].label {
                            let n = labels.iter().position(|l| *l == target).unwrap_or(0) + 1;
                            let (brk, cnt) = (n * 2, n * 2 + 1);
                            check.push_str(&format!(
                                "\nif {CODE} == {brk} {{\n{CODE} = 0\nbreak\n}}\nif {CODE} == {cnt} {{\n{CODE} = 0\ncontinue\n}}"
                            ));
                        }
                        // A code for an outer loop keeps unwinding.
                        if here > 0
                            && (at < here || loops[..here].iter().any(|l| l.label.is_some()))
                        {
                            check.push_str(&format!("\nif {CODE} != 0 {{\nbreak\n}}"));
                        }
                        edits.push((word.end..word.end, check));
                    }
                }
                depth = depth.saturating_sub(1);
            }
            "break" | "continue" => {
                if let Some(target) = words.get(i + 1).filter(|w| is_label(w)) {
                    if let Some(at) = loops.iter().rposition(|l| l.label == Some(target.text)) {
                        let n = labels.iter().position(|l| *l == target.text).unwrap_or(0) + 1;
                        let mut text = if at + 1 == loops.len() {
                            word.text.to_owned()
                        } else {
                            let code = n * 2 + usize::from(word.text == "continue");
                            format!("{CODE} = {code}\nbreak")
                        };
                        if i > 0 && words[i - 1].text == "=>" {
                            text = format!("{{\n{text}\n}}");
                        }
                        edits.push((word.start..target.end, text));
                        i += 2;
                        continue;
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }

    Lowered::apply(source, edits)
}
