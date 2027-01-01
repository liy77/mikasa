//! `IntRange<a,b>` in a function header becomes `int` with a checked contract,
//! so the Rust backend enforces the interval instead of dropping it.

use std::borrow::Cow;

/// The interval at the start of `text`, and the length of its spelling.
fn interval(text: &str) -> Option<((i64, i64), usize)> {
    let inner = text.strip_prefix("IntRange<")?;
    let end = inner.find('>')?;
    let (low, high) = inner[..end].split_once(',')?;
    let bounds = (low.trim().parse().ok()?, high.trim().parse().ok()?);
    Some((bounds, "IntRange<".len() + end + 1))
}

fn header(line: &str) -> Option<String> {
    let start = line.trim_start();
    if !(start.starts_with("func ") || start.starts_with("pub func ")) {
        return None;
    }
    let (head, body) = line.split_at(line.rfind('{')?);
    if !head.contains("IntRange<") || head.contains("requires") || head.contains("ensures") {
        return None;
    }
    let (open, close) = (head.find('(')?, head.rfind(')')?);
    let mut requires = Vec::new();
    for parameter in head[open + 1..close].split(", ") {
        if let Some((name, ty)) = parameter.split_once(':') {
            if let Some(((low, high), _)) = interval(ty.trim_start()) {
                let name = name.trim();
                requires.push(format!("{name} >= {low} && {name} <= {high}"));
            }
        }
    }
    let func = head.find("func ")? + "func ".len();
    let ensures = interval(&head[func..])
        .map(|((low, high), _)| format!(" ensures {{ result >= {low} && result <= {high} }}"));
    let mut plain = head.to_owned();
    while let Some(at) = plain.find("IntRange<") {
        let (_, length) = interval(&plain[at..])?;
        plain.replace_range(at..at + length, "int");
    }
    if !requires.is_empty() {
        plain.push_str(&format!("requires {{ {} }} ", requires.join(" && ")));
    }
    if let Some(ensures) = ensures {
        plain.push_str(ensures.trim_start());
        plain.push(' ');
    }
    Some(plain + body)
}

pub(super) fn lower(source: &str) -> Cow<'_, str> {
    if !source.contains("IntRange<") {
        return Cow::Borrowed(source);
    }
    Cow::Owned(
        source
            .split_inclusive('\n')
            .map(|line| header(line).unwrap_or_else(|| line.to_owned()))
            .collect(),
    )
}
