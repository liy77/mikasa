//! Actors, result builders and key paths, written as plain structs and calls,
//! so the backends that share this parser need no support of their own.

use crate::labels::{words, Lowered, Word};
use std::borrow::Cow;
use std::ops::Range;

/// The index of the `}` that closes the `{` at `open`.
fn closing(words: &[Word<'_>], open: usize) -> Option<usize> {
    let mut depth = 0;
    for (i, word) in words.iter().enumerate().skip(open) {
        match word.text {
            "{" => depth += 1,
            "}" => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

fn find(words: &[Word<'_>], from: usize, text: &str) -> Option<usize> {
    (from..words.len()).find(|&i| words[i].text == text)
}

fn name(word: &Word<'_>) -> bool {
    word.text
        .starts_with(|c: char| c.is_alphabetic() || c == '_')
}

/// `field: Type` pairs between the braces of a declaration, skipping bodies.
fn fields<'a>(
    source: &'a str,
    words: &[Word<'a>],
    open: usize,
    close: usize,
) -> Vec<(&'a str, &'a str)> {
    let mut out = Vec::new();
    let mut depth = 0;
    let mut i = open + 1;
    while i < close {
        match words[i].text {
            "{" => depth += 1,
            "}" => depth -= 1,
            ":" if depth == 0 && name(&words[i - 1]) => {
                let mut angle = 0;
                let mut end = i + 1;
                while end + 1 < close {
                    match words[end].text {
                        "<" => angle += 1,
                        ">" => angle -= 1,
                        _ => {}
                    }
                    let next = &words[end + 1];
                    if angle == 0
                        && (next.text == "," || source[words[end].end..next.start].contains('\n'))
                    {
                        break;
                    }
                    end += 1;
                }
                out.push((
                    words[i - 1].text,
                    &source[words[i + 1].start..words[end].end],
                ));
                i = end;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// The body of a builder function, one part per line that is not inside brackets.
fn parts<'a>(source: &'a str, words: &[Word<'a>], open: usize, close: usize) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut depth = 0;
    let mut start = None;
    for i in open + 1..close {
        let word = &words[i];
        start.get_or_insert(word.start);
        match word.text {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth -= 1,
            _ => {}
        }
        let next = &words[i + 1];
        let ends = i + 1 == close
            || (source[word.end..next.start].contains('\n') && !next.text.starts_with('.'));
        if depth == 0 && ends {
            if let Some(from) = start.take() {
                out.push(&source[from..word.end]);
            }
        }
    }
    out
}

pub fn lower_source(source: &str) -> Lowered<'_> {
    if !["actor", "codable", "@resultBuilder", "\\"]
        .iter()
        .any(|mark| source.contains(mark))
    {
        return Lowered::unchanged(source);
    }
    let words = words(source);
    let text = |i: usize| words.get(i).map_or("", |w| w.text);
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    let mut structs = Vec::new();
    let mut builders = Vec::new();
    let mut free = Vec::new();
    let mut paths: Vec<(String, String)> = Vec::new();
    let mut codables: Vec<&str> = Vec::new();
    let mut records = String::new();
    let coding = source.contains("codable");

    let mut i = 0;
    while i < words.len() {
        if coding {
            if text(i) == "codable"
                && matches!(text(i + 1), "struct" | "class")
                && text(i + 3) == "{"
            {
                if let Some(close) = closing(&words, i + 3) {
                    let owner = text(i + 2);
                    codables.push(owner);
                    let declared: Vec<String> = fields(source, &words, i + 3, close)
                        .iter()
                        .map(|(field, ty)| format!("{field}:{ty}"))
                        .collect();
                    records.push_str(&format!("{owner}[[{}]]", declared.join(";")));
                    edits.push((words[i].start..words[i + 1].start, String::new()));
                    i += 3;
                    continue;
                }
            }
            // `decode(Type, text)` and `x.decode::<Type>(text)`
            if text(i) == "decode"
                && text(i + 1) == "("
                && codables.contains(&text(i + 2))
                && text(i + 3) == ","
            {
                edits.push((
                    words[i].start..words[i + 3].end,
                    format!("{}::from_json(", text(i + 2)),
                ));
                i += 4;
                continue;
            }
            if text(i) == "decode"
                && text(i + 1) == ":"
                && text(i + 2) == ":"
                && text(i + 3) == "<"
                && text(i + 5) == ">"
            {
                edits.push((
                    words[i].start..words[i + 5].end,
                    format!("decode_{}", text(i + 4)),
                ));
                i += 6;
                continue;
            }
        }

        // `actor Name { fields methods }`
        if text(i) == "actor" && words.get(i + 1).is_some_and(name) && text(i + 2) == "{" {
            if let Some(close) = closing(&words, i + 2) {
                let actor = text(i + 1);
                let methods = (i + 3..close).find(|&j| text(j) == "func");
                let members = fields(source, &words, i + 2, methods.unwrap_or(close));
                let body_from = methods.map_or(words[close].start, |j| words[j].start);
                let declared: Vec<String> = members
                    .iter()
                    .map(|(field, ty)| format!("{field}: {ty}"))
                    .collect();
                let built: Vec<String> = members
                    .iter()
                    .map(|(field, _)| format!("{field}: {field}"))
                    .collect();
                edits.push((
                    words[i].start..body_from,
                    format!(
                        "struct {actor} {{\n{}\n}}\nimpl {actor} {{\nfunc {actor} new({}) {{\nreturn {actor} {{ {} }}\n}}\n",
                        declared.join("\n"),
                        declared.join(", "),
                        built.join(", ")
                    ),
                ));
                i = close + 1;
                continue;
            }
        }
        if text(i) == "struct" && words.get(i + 1).is_some_and(name) && text(i + 2) == "{" {
            if let Some(close) = closing(&words, i + 2) {
                structs.push((text(i + 1), fields(source, &words, i + 2, close)));
            }
        }
        // A builder's only method becomes a function, which every backend can
        // pass vectors to.
        if text(i) == "impl"
            && builders.contains(&text(i + 1))
            && text(i + 2) == "{"
            && text(i + 3) == "func"
        {
            if let Some(close) = closing(&words, i + 2) {
                let method =
                    (i + 4..close).find(|&j| text(j) == "build_block" && text(j + 1) == "(");
                let only = (i + 4..close).all(|j| text(j) != "func");
                if let (Some(at), true) = (method, only) {
                    edits.push((words[i].start..words[i + 3].start, String::new()));
                    edits.push((
                        words[at].start..words[at].end,
                        format!("mika_build_{}", text(i + 1)),
                    ));
                    edits.push((words[close].start..words[close].end, String::new()));
                    free.push(text(i + 1));
                    i = close + 1;
                    continue;
                }
            }
        }
        // `@resultBuilder` only marks its struct; `@Name func` builds with it.
        if text(i) == "@" && text(i + 1) == "resultBuilder" && text(i + 2) == "struct" {
            builders.push(text(i + 3));
            edits.push((words[i].start..words[i + 1].end, String::new()));
            i += 2;
            continue;
        }
        if text(i) == "@" && builders.contains(&text(i + 1)) && text(i + 2) == "func" {
            let found =
                find(&words, i + 3, "{").and_then(|open| Some((open, closing(&words, open)?)));
            if let Some((open, close)) = found {
                let built = parts(source, &words, open, close);
                edits.push((words[i].start..words[i + 1].end, String::new()));
                edits.push((words[open].end..words[close].start, {
                    let builder = text(i + 1);
                    let call = if free.contains(&builder) {
                        format!("mika_build_{builder}")
                    } else {
                        format!("{builder}::build_block")
                    };
                    format!("\nreturn {call}([{}])\n", built.join(", "))
                }));
                i = close + 1;
                continue;
            }
        }
        // `\Type.field`
        if text(i) == "\\" && words.get(i + 1).is_some_and(name) && text(i + 2) == "." {
            let (owner, field) = (text(i + 1).to_owned(), text(i + 3).to_owned());
            edits.push((
                words[i].start..words[i + 3].end,
                format!("mika_kp_{owner}_{field} {{ unused: false }}"),
            ));
            if !paths.contains(&(owner.clone(), field.clone())) {
                paths.push((owner, field));
            }
            i += 4;
            continue;
        }
        // `*path.get_mut(&mut value) = new` writes through the path.
        if text(i) == "*" && text(i + 2) == "." && text(i + 3) == "get_mut" && text(i + 4) == "(" {
            if let Some(end) = find(&words, i + 5, ")") {
                if text(end + 1) == "=" {
                    let stop = source[words[end + 1].end..]
                        .find('\n')
                        .map_or(source.len(), |n| words[end + 1].end + n);
                    let value = source[words[end + 1].end..stop].trim();
                    let target = &source[words[i + 5].start..words[end].start];
                    edits.push((
                        words[i].start..stop,
                        format!("{}.set({target}, {value})", text(i + 1)),
                    ));
                    i = end + 2;
                    while i < words.len() && words[i].start < stop {
                        i += 1;
                    }
                    continue;
                }
            }
        }
        i += 1;
    }
    if edits.is_empty() {
        return Lowered::unchanged(source);
    }

    let mut tail = String::new();
    // Copies of an actor share its state, which only some backends do.
    if source.contains("actor") && edits.iter().any(|(_, text)| text.contains("\nimpl ")) {
        tail.push_str("\nfunc void mika_shared_state__() {\n}\n");
    }
    let coded = ["to_json", "from_json", "encode", "decode", "JSON"];
    if !codables.is_empty() && coded.iter().any(|use_| source.contains(use_)) {
        tail.push_str(&codecs(
            &codables,
            &records.replace("[[", "{").replace("]]", "}"),
        ));
    }
    for (owner, field) in paths {
        let ty = structs
            .iter()
            .find(|(name, _)| *name == owner)
            .and_then(|(_, fields)| fields.iter().find(|(name, _)| *name == field))
            .map_or("int", |(_, ty)| ty);
        let path = format!("mika_kp_{owner}_{field}");
        tail.push_str(&format!(
            "\nstruct {path} {{\nunused: bool\n}}\nimpl {path} {{\nfunc {ty} get(self, value: &{owner}) {{\nreturn value.{field}\n}}\nfunc void set(self, value: &mut {owner}, new: {ty}) {{\nvalue.{field} = new\n}}\n}}\n"
        ));
    }
    if !tail.is_empty() {
        edits.push((source.len()..source.len(), tail));
    }
    let mut lowered = Lowered::apply(source, edits);
    if matches!(lowered.source, Cow::Borrowed(_)) {
        lowered = Lowered::unchanged(source);
    }
    lowered
}

/// The methods and coders of the `codable` types, written in the language.
fn codecs(names: &[&str], records: &str) -> String {
    // A brace inside a string literal is text, except after `$`.
    let records = format!("\"{records}\"");
    let mut out = String::new();
    let mut decoders = String::new();
    for name in names {
        out.push_str(&format!(
            "\nimpl {name} {{\nfunc string to_json(self) {{\nreturn mika_to_json(self, {records}, false)\n}}\nfunc string to_json_pretty(self) {{\nreturn mika_to_json(self, {records}, true)\n}}\nfunc from_json(text: &string) {{\nreturn mika_from_json(text, \"{name}\", {records})\n}}\n}}\n"
        ));
        decoders.push_str(&format!(
            "func decode_{name}(self, text: &string) {{\nreturn {name}::from_json(text)\n}}\n"
        ));
    }
    out.push_str(&format!(
        "\nstruct JSONEncoder {{\npretty: bool\n}}\nimpl JSONEncoder {{\nfunc JSONEncoder new() {{\nreturn JSONEncoder {{ pretty: false }}\n}}\nfunc JSONEncoder pretty() {{\nreturn JSONEncoder {{ pretty: true }}\n}}\nfunc string encode(self, value: &{first}) {{\nreturn mika_to_json(value, {records}, self.pretty)\n}}\n}}\nstruct JSONDecoder {{\nunused: bool\n}}\nimpl JSONDecoder {{\nfunc JSONDecoder new() {{\nreturn JSONDecoder {{ unused: false }}\n}}\n{decoders}}}\nfunc string encode(value: &{first}) {{\nreturn mika_to_json(value, {records}, false)\n}}\n",
        first = names[0],
    ));
    out
}

/// `will_set` and `did_set` blocks of a class field become a setter around a
/// renamed field, with a getter under the field's own name.
pub(crate) fn observers(source: &str) -> Lowered<'_> {
    if !source.contains("will_set") && !source.contains("did_set") {
        return Lowered::unchanged(source);
    }
    let words = words(source);
    let text = |i: usize| words.get(i).map_or("", |w| w.text);
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    for i in 0..words.len() {
        if text(i) != "class" || text(i + 2) != "{" {
            continue;
        }
        let Some(end) = closing(&words, i + 2) else {
            continue;
        };
        let class = text(i + 1);
        let mut stored = Vec::new();
        let mut rewritten = false;
        let mut built = false;
        let mut j = i + 3;
        while j < end {
            built |= text(j) == class && text(j + 1) == "(";
            // A plain field: `name: Type` ending its line.
            if text(j + 1) == ":"
                && text(j + 3) != "{"
                && name(&words[j])
                && !matches!(text(j - 1), "(" | ",")
                && source[words[j + 2].end..words[j + 3].start].contains('\n')
            {
                stored.push((
                    words[j].text.to_owned(),
                    words[j].text.to_owned(),
                    words[j + 2].text,
                ));
            }
            // `name: Type {` whose block starts with an observer.
            let open = (j + 2..end).take(8).find(|&k| text(k) == "{");
            let observed = text(j + 1) == ":"
                && open.is_some_and(|k| matches!(text(k + 1), "will_set" | "did_set"));
            let (true, Some(open), Some(close)) =
                (observed, open, open.and_then(|k| closing(&words, k)))
            else {
                j += 1;
                continue;
            };
            let field = text(j);
            let ty = &source[words[j + 2].start..words[open - 1].end];
            let body = |hook: &str| {
                let from = (open + 1..close).find(|&k| text(k) == hook)? + 1;
                let last = closing(&words, from)?;
                Some(&source[words[from].end..words[last].start])
            };
            stored.push((field.to_owned(), format!("__{field}"), ty));
            rewritten = true;
            edits.push((
                words[j].start..words[close].end,
                format!(
                    "__{field}: {ty}\n{ty} {field}(self) {{\nreturn self.__{field}\n}}\nvoid set_{field}(mut self, new_value: {ty}) {{\nold_value = self.__{field}\n{}\nself.__{field} = new_value\n{}\n}}\n",
                    body("will_set").unwrap_or(""),
                    body("did_set").unwrap_or("")
                ),
            ));
            j = close + 1;
        }
        // A class gets its methods through a constructor.
        if rewritten && !built {
            let params: Vec<String> = stored
                .iter()
                .map(|(p, _, ty)| format!("{p}: {ty}"))
                .collect();
            let sets: Vec<String> = stored
                .iter()
                .map(|(p, f, _)| format!("self.{f} = {p}"))
                .collect();
            edits.push((
                words[end].start..words[end].start,
                format!(
                    "{class}({}) {{\n{}\n}}\n",
                    params.join(", "),
                    sets.join("\n")
                ),
            ));
        }
    }
    Lowered::apply(source, edits)
}

/// A method that assigns to a field of `self` takes it as `mut self`. Struct
/// values are shared on the VM; compiled backends copy a plain `self` and
/// would lose the write.
pub(crate) fn mutating_methods(source: &str) -> Lowered<'_> {
    if !["self.", ".copied()", ".cloned()"]
        .iter()
        .any(|m| source.contains(m))
    {
        return Lowered::unchanged(source);
    }
    let words = words(source);
    let text = |i: usize| words.get(i).map_or("", |w| w.text);
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    for i in 0..words.len() {
        // `first()` and `last()` already give a value of their own.
        if matches!(text(i), "first" | "last")
            && (text(i + 1), text(i + 2), text(i + 3)) == ("(", ")", ".")
            && matches!(text(i + 4), "copied" | "cloned")
            && (text(i + 5), text(i + 6)) == ("(", ")")
        {
            edits.push((words[i + 3].start..words[i + 6].end, String::new()));
        }
        if text(i) != "(" || text(i + 1) != "self" || !matches!(text(i + 2), ")" | ",") {
            continue;
        }
        let Some(open) = find(&words, i + 2, "{") else {
            continue;
        };
        let Some(close) = closing(&words, open) else {
            continue;
        };
        // `self.a.b op= value`
        let writes = (open + 1..close).any(|j| {
            if text(j) != "self" || text(j + 1) != "." {
                return false;
            }
            let mut k = j + 2;
            while text(k + 1) == "." {
                k += 2;
            }
            let op = matches!(text(k + 1), "+" | "-" | "*" | "/" | "%");
            text(k + 1 + usize::from(op)) == "=" && text(k + 2 + usize::from(op)) != "="
        });
        if writes {
            let at = words[i + 1].start;
            edits.push((at..at, "mut ".into()));
        }
    }
    Lowered::apply(source, edits)
}
