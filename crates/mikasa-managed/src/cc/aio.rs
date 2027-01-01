//! `async`, `await`, `spawn`, `join!`, `select!` and `timeout`: a future is a task
//! on its own thread, started where it is created, and awaiting it joins it.
use mikasa_syntax::tokenizer::tokenizer::Tokenizer;

const PRELUDE: &str = include_str!("aio.mika");

struct Word {
    text: String,
    start: usize,
    end: usize,
}

fn words(source: &str) -> Vec<Word> {
    Tokenizer::source_tokens(source)
        .filter_map(|(token, range)| {
            let text = source.get(range.start..range.end)?.to_owned();
            let _ = token;
            let code =
                !text.trim().is_empty() && !text.starts_with("//") && !text.starts_with("/*");
            code.then_some(Word {
                text,
                start: range.start,
                end: range.end,
            })
        })
        .collect()
}

/// The word closing the bracket at `open`, and the commas directly inside it.
fn close(w: &[Word], open: usize) -> Option<(usize, Vec<usize>)> {
    let (mut depth, mut commas) = (0i32, Vec::new());
    for (i, word) in w.iter().enumerate().skip(open) {
        match word.text.as_str() {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => {
                depth -= 1;
                if depth == 0 {
                    return Some((i, commas));
                }
            }
            "," if depth == 1 => commas.push(i),
            _ => {}
        }
    }
    None
}

/// `None` when the program never asks for a task.
pub fn lower(source: &str) -> Option<String> {
    if !["async", "await", "spawn(", "join!", "select!"]
        .iter()
        .any(|k| source.contains(k))
    {
        return None;
    }
    let w = words(source);
    let at = |i: usize| w.get(i).map_or("", |x| x.text.as_str());
    let asks = (0..w.len()).any(|i| {
        matches!(at(i), "async" | "await")
            || (at(i) == "spawn" && at(i + 1) == "(" && at(i + 2) == "{")
            || (matches!(at(i), "join" | "select") && at(i + 1).starts_with('!'))
    });
    if !asks {
        return None;
    }
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut imports = std::collections::BTreeSet::new();
    for i in 0..w.len() {
        match at(i) {
            "async" if at(i + 1) == "{" => {
                let (end, _) = close(&w, i + 1)?;
                edits.push((w[i].start, w[i].end, "sync::spawn(move ||".into()));
                edits.push((w[end].end, w[end].end, ")".into()));
            }
            "async" if at(i + 1) == "func" => {
                let paren = (i + 2..w.len()).find(|&j| at(j) == "(")?;
                let name = paren - 1;
                let result = &w[i + 2..name];
                // `TaskResult` forwards a task as it is, and `main` is the runtime itself.
                if at(name) == "main" || result.iter().any(|t| t.text == "TaskResult") {
                    continue;
                }
                let (params_end, _) = close(&w, paren)?;
                let open = (params_end..w.len()).find(|&j| at(j) == "{")?;
                let (end, _) = close(&w, open)?;
                edits.push((w[i].start, w[i].end, String::new()));
                match result.first() {
                    Some(first) => {
                        edits.push((first.start, result[result.len() - 1].end, "Any".into()));
                    }
                    None => edits.push((w[name].start, w[name].start, "Any ".into())),
                }
                edits.push((
                    w[open].end,
                    w[open].end,
                    " return sync::spawn(move || {".into(),
                ));
                edits.push((w[end].start, w[end].start, "}) ".into()));
            }
            "spawn" if at(i + 1) == "(" && at(i + 2) == "{" => {
                edits.push((w[i].start, w[i].end, "sync::spawn".into()));
                edits.push((w[i + 2].start, w[i + 2].start, "move || ".into()));
            }
            "tokio" if at(i + 1).starts_with(':') => {
                // `tokio::sync::X` is the runtime's own `X`.
                let named =
                    (i + 1..w.len()).find(|&j| !at(j).starts_with(':') && at(j) != "sync")?;
                edits.push((w[i].start, w[named].start, String::new()));
                imports.insert(at(named).to_owned());
            }
            // A task here never panics into a `JoinError`, so its value is the `Ok` one.
            "unwrap" if i >= 2 && at(i - 2) == "await" && at(i + 1) == "(" && at(i + 2) == ")" => {
                edits.push((w[i - 1].start, w[i + 2].end, String::new()));
            }
            kind @ ("join" | "select") if at(i + 1).starts_with('!') => {
                let open = (i + 1..w.len()).find(|&j| at(j) == "(")?;
                let (end, mut commas) = close(&w, open)?;
                // A trailing comma separates nothing.
                if commas.last() == Some(&(end - 1)) {
                    commas.pop();
                    edits.push((w[end - 1].start, w[end - 1].end, String::new()));
                }
                let count = commas.len() + 1;
                edits.push((w[i].start, w[open].start, format!("__mika_{kind}{count}")));
                if kind == "select" {
                    for arm in std::iter::once(open).chain(commas) {
                        // `name = future => value`
                        let binding = at(arm + 1).to_owned();
                        let arrow = (arm + 3..end)
                            .find(|&j| at(j) == "=>" || (at(j) == "=" && at(j + 1) == ">"))?;
                        let arrow_end = w[arrow + usize::from(at(arrow) == "=")].end;
                        edits.push((w[arm + 1].start, w[arm + 2].end, String::new()));
                        edits.push((w[arrow].start, arrow_end, format!(", move |{binding}|")));
                    }
                }
            }
            _ => {}
        }
    }
    edits.sort_by_key(|e| (e.0, e.1));
    let (mut out, mut from) = (String::with_capacity(source.len() + PRELUDE.len()), 0);
    for (start, end, text) in edits {
        out.push_str(source.get(from..start)?);
        out.push_str(&text);
        from = end;
    }
    out.push_str(&source[from..]);
    out.push('\n');
    out.push_str(PRELUDE);
    for name in imports {
        out.push_str(&format!("import {{ {name} }} from @sync\n"));
    }
    Some(out)
}
