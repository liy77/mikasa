//! Implicit Tokio builtins — rewrite so Mikasa never needs `tokio::` in source.
//!
//! | Mikasa                         | Rust                                              |
//! |--------------------------------|---------------------------------------------------|
//! | `sleep(ms)`                    | `tokio::time::sleep(Duration::from_millis(ms)).await` |
//! | `spawn(async { … })` / `spawn({ … })` | `tokio::spawn(async move { … })`            |
//! | `timeout(ms, fut)`             | `tokio::time::timeout(Duration::from_millis(ms), fut).await` |
//! | `yield_now()`                  | `tokio::task::yield_now().await`                  |

use mikasa_syntax::tokenizer::{
    kind::TokenKind,
    tokens::{Data, Token},
};

fn synth(kind: TokenKind, value: &str) -> Token {
    Token::new(kind, value.to_string(), value.len(), Data::None, true)
}

fn is_trivia(t: &Token) -> bool {
    matches!(
        t.kind,
        TokenKind::Whitespace | TokenKind::Comment | TokenKind::DocComment
    )
}

fn next_sig(tokens: &[Token], mut idx: usize) -> Option<usize> {
    while idx < tokens.len() {
        if !is_trivia(&tokens[idx]) && tokens[idx].kind != TokenKind::Newline {
            return Some(idx);
        }
        idx += 1;
    }
    None
}

fn prev_sig(tokens: &[Token], mut idx: usize) -> Option<usize> {
    while idx > 0 {
        idx -= 1;
        if !is_trivia(&tokens[idx]) && tokens[idx].kind != TokenKind::Newline {
            return Some(idx);
        }
    }
    None
}

fn find_matching_paren(tokens: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0isize;
    for (i, tok) in tokens.iter().enumerate().skip(open) {
        match tok.kind {
            TokenKind::ParenthesesStart | TokenKind::ParametersStart => depth += 1,
            TokenKind::ParenthesesEnd | TokenKind::ParametersEnd => {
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

fn find_matching_brace(tokens: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0isize;
    for (i, tok) in tokens.iter().enumerate().skip(open) {
        match tok.kind {
            TokenKind::BraceStart => depth += 1,
            TokenKind::BraceEnd => {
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

/// True when `sleep`/`spawn`/… is a free call, not `foo.sleep(` / `::sleep(`.
fn is_free_call(tokens: &[Token], name_i: usize) -> bool {
    match prev_sig(tokens, name_i) {
        Some(p) if tokens[p].kind == TokenKind::Dot || tokens[p].value == "." => false,
        Some(p) if tokens[p].value == "::" => false,
        _ => true,
    }
}

/// `func … spawn(` / method signatures must not become `tokio::spawn(…)`.
fn is_fn_definition(tokens: &[Token], name_i: usize, open: usize, close: usize) -> bool {
    // Walk back for `func` before a statement boundary.
    let mut i = name_i;
    while let Some(p) = prev_sig(tokens, i) {
        let v = tokens[p].value.as_str();
        if v == "func" || v == "fn" {
            return true;
        }
        if matches!(v, ";" | "{" | "}" | "=>") {
            break;
        }
        i = p;
    }
    // Typed params (`&mut self`, `name: Type`) ⇒ signature, not a call.
    // Only look at top-level param list (depth 0), so `spawn({ let x: T })` still rewrites.
    let args = &tokens[open + 1..close];
    let mut depth = 0i32;
    let mut saw_colon = false;
    for t in args {
        match t.value.as_str() {
            "(" | "[" | "{" | "<" => depth += 1,
            ")" | "]" | "}" | ">" => depth = (depth - 1).max(0),
            ":" if depth == 0 => saw_colon = true,
            "self" if depth == 0 => return true,
            _ => {}
        }
    }
    if saw_colon {
        return true;
    }
    // `spawn(...) {` body — definition, not `spawn({ ... })` (brace inside parens).
    if let Some(after) = next_sig(tokens, close + 1) {
        if tokens[after].kind == TokenKind::BraceStart || tokens[after].value == "{" {
            // Call form is `spawn({ ... })` — brace is inside the parens, already closed.
            // A definition has `{` *after* the closing `)`.
            return true;
        }
    }
    false
}

/// Lower builtins from right to left. Nested calls have already been
/// transformed when the outer call is reached. Keep their original argument
/// tokens so variable bindings, interpolation and ordinary Mikasa syntax are
/// still handled by the usual parser.
pub(super) fn rewrite_async_builtins(mut tokens: Vec<Token>) -> Vec<Token> {
    // Prefix await first; implicit-await builtins recognize the resulting
    // postfix await and consume it rather than awaiting the result twice.
    // A single call inside a loop or an if without else is a statement.
    // Rust would otherwise use its result as the value of the whole block.
    for i in (0..tokens.len()).rev() {
        if tokens[i].kind != TokenKind::BraceStart {
            continue;
        }
        let Some(callee) = next_sig(&tokens, i + 1) else {
            continue;
        };
        if tokens[callee].kind != TokenKind::Identifier {
            continue;
        }
        let Some(open) = next_sig(&tokens, callee + 1).filter(|&j| tokens[j].value == "(") else {
            continue;
        };
        let Some(close) = find_matching_paren(&tokens, open) else {
            continue;
        };
        let Some(end) =
            next_sig(&tokens, close + 1).filter(|&j| tokens[j].kind == TokenKind::BraceEnd)
        else {
            continue;
        };
        if next_sig(&tokens, end + 1).is_some_and(|j| tokens[j].value == "else") {
            continue;
        }
        let control = tokens[..i]
            .iter()
            .rev()
            .take_while(|t| {
                !matches!(
                    t.kind,
                    TokenKind::BraceStart
                        | TokenKind::BraceEnd
                        | TokenKind::Semicolon
                        | TokenKind::Newline
                )
            })
            .any(|t| matches!(t.value.as_str(), "while" | "for" | "if"));
        if control {
            tokens.insert(close + 1, synth(TokenKind::Semicolon, ";"));
        }
    }
    rewrite_prefix_await(&mut tokens);
    rewrite_portable_task_delegates(&mut tokens);
    // A named synchronization import takes precedence over async shorthand.
    let sync_calls: std::collections::HashSet<_> = tokens
        .iter()
        .enumerate()
        .filter(|(_, t)| {
            t.kind == TokenKind::ModulePath
                && matches!(t.value.as_str(), "sync" | "@sync" | "@thread" | "@mpsc")
        })
        .flat_map(|(i, _)| {
            tokens[..i]
                .iter()
                .rev()
                .take_while(|t| t.value != "import")
                .filter(|t| matches!(t.value.as_str(), "spawn" | "yield_now" | "spawn_arc"))
                .map(|t| t.value.clone())
        })
        .collect();
    for i in (0..tokens.len()).rev() {
        let name = tokens[i].value.clone();
        if name == "spawn_arc" && sync_calls.contains(&name) && is_free_call(&tokens, i) {
            if let Some(open) = next_sig(&tokens, i + 1).filter(|&j| tokens[j].value == "(") {
                tokens.insert(open + 1, synth(TokenKind::Operator, "&"));
            }
            continue;
        }
        if !matches!(
            tokens[i].kind,
            TokenKind::Identifier | TokenKind::Keyword | TokenKind::ModuleVar | TokenKind::Param
        ) || !matches!(name.as_str(), "sleep" | "spawn" | "timeout" | "yield_now")
            || sync_calls.contains(&name)
            || !is_free_call(&tokens, i)
        {
            continue;
        }
        let Some(open) = next_sig(&tokens, i + 1) else {
            continue;
        };
        if !matches!(
            tokens[open].kind,
            TokenKind::ParenthesesStart | TokenKind::ParametersStart
        ) {
            continue;
        }
        let Some(close) = find_matching_paren(&tokens, open) else {
            continue;
        };
        if is_fn_definition(&tokens, i, open, close) {
            continue;
        }

        let args = tokens[open + 1..close].to_vec();
        let mut end = close + 1;
        if name != "spawn" {
            // The older bare builtin syntax implicitly awaits. Explicit
            // .await and prefix await are also accepted, but await once.
            if let Some(dot) = next_sig(&tokens, end) {
                if tokens[dot].kind == TokenKind::Dot {
                    if let Some(aw) = next_sig(&tokens, dot + 1) {
                        if tokens[aw].value == "await" {
                            end = aw + 1;
                        }
                    }
                }
            }
        }
        let replacement = match name.as_str() {
            "sleep" => duration_call("tokio::time::sleep", &args, None),
            "timeout" => {
                if let Some(c) = top_level_comma(&args) {
                    duration_call("tokio::time::timeout", &args[..c], Some(&args[c + 1..]))
                } else {
                    vec![synth(
                        TokenKind::Identifier,
                        "compile_error!(\"timeout expects milliseconds and a future\")",
                    )]
                }
            }
            "yield_now" => {
                if next_sig(&args, 0).is_some() {
                    vec![synth(
                        TokenKind::Identifier,
                        "compile_error!(\"yield_now takes no arguments\")",
                    )]
                } else {
                    vec![synth(
                        TokenKind::Identifier,
                        "tokio::task::yield_now().await",
                    )]
                }
            }
            "spawn" => rewrite_spawn(&args),
            _ => unreachable!(),
        };
        tokens.splice(i..end, replacement);
    }
    tokens
}

/// Keep `async func TaskResult f(...) { return await Task::sleep(...) }`
/// hot on both Astra and Tokio. Validate the exact same restricted declaration
/// with the shared native parser before removing the tail await; ordinary Rust
/// futures (and user-defined TaskResult types) are left untouched.
fn rewrite_portable_task_delegates(tokens: &mut Vec<Token>) {
    use mikasa_syntax::{
        expr::Type,
        program::{parse_native_program, Item},
    };
    let imports_tasks = tokens.iter().any(|t| {
        t.kind == TokenKind::ModulePath
            && matches!(
                t.value.as_str(),
                "@async" | "@task" | "@tasks" | "@native_tasks" | "native_tasks"
            )
    });
    if !imports_tasks {
        return;
    }
    let mut depth = 0usize;
    let mut ranges = Vec::new();
    for i in 0..tokens.len() {
        if tokens[i].kind == TokenKind::BraceStart {
            depth += 1;
        }
        if tokens[i].kind == TokenKind::BraceEnd {
            depth = depth.saturating_sub(1);
        }
        if depth != 0 || tokens[i].value != "async" || tokens[i].kind != TokenKind::Keyword {
            continue;
        }
        let Some(func) = next_sig(tokens, i + 1) else {
            continue;
        };
        if tokens[func].value != "func" {
            continue;
        }
        let Some(ty) = next_sig(tokens, func + 1) else {
            continue;
        };
        if tokens[ty].value != "TaskResult" {
            continue;
        }
        let Some(name) = next_sig(tokens, ty + 1) else {
            continue;
        };
        let Some(open) = next_sig(tokens, name + 1) else {
            continue;
        };
        if !matches!(
            tokens[open].kind,
            TokenKind::ParametersStart | TokenKind::ParenthesesStart
        ) {
            continue;
        }
        let Some(close) = find_matching_paren(tokens, open) else {
            continue;
        };
        let Some(body) = next_sig(tokens, close + 1) else {
            continue;
        };
        if tokens[body].kind != TokenKind::BraceStart {
            continue;
        }
        let Some(end) = find_matching_brace(tokens, body) else {
            continue;
        };
        let Some(await_i) = (body + 1..end).rev().find(|&k| {
            !is_trivia(&tokens[k])
                && !matches!(tokens[k].kind, TokenKind::Newline | TokenKind::Semicolon)
        }) else {
            continue;
        };
        if tokens[await_i].value != "await" {
            continue;
        }
        let Some(dot) = prev_sig(tokens, await_i) else {
            continue;
        };
        if tokens[dot].value != "." {
            continue;
        }
        let source = tokens[i..=end]
            .iter()
            .map(|t| t.value.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let parsed = parse_native_program(&source);
        if !parsed.errors.is_empty()
            || !matches!(parsed.items.as_slice(), [Item::Function {return_type:Some(Type::Named(t, args)), ..}] if t=="Task" && args.is_empty())
        {
            continue;
        }
        ranges.push((i, ty, dot, await_i));
    }
    for (i, ty, dot, await_i) in ranges.into_iter().rev() {
        tokens.drain(dot..=await_i);
        tokens[ty].value = "Task".into();
        tokens[ty].length = 4;
        tokens.remove(i);
    }
}

/// Scan a prefix-await operand: an atom followed by calls, indexing,
/// namespace paths or member access. Binary operators bind less tightly.
/// Parenthesize a compound future, or the await itself before accessing its
/// *result*: (await request()).value.
fn operand_end(tokens: &[Token], start: usize) -> Option<usize> {
    let first = tokens.get(start)?;
    let mut end = match first.kind {
        TokenKind::ParenthesesStart | TokenKind::ParametersStart => {
            find_matching_paren(tokens, start)? + 1
        }
        TokenKind::BraceStart => find_matching_brace(tokens, start)? + 1,
        TokenKind::Identifier
        | TokenKind::Keyword
        | TokenKind::Param
        | TokenKind::ModuleVar
        | TokenKind::ModulePath
        | TokenKind::Type => {
            if first.value == "async" {
                let mut b = next_sig(tokens, start + 1)?;
                if tokens[b].value == "move" {
                    b = next_sig(tokens, b + 1)?;
                }
                if tokens[b].kind != TokenKind::BraceStart {
                    return None;
                }
                find_matching_brace(tokens, b)? + 1
            } else {
                start + 1
            }
        }
        _ => return None,
    };
    loop {
        // Do not cross a statement newline looking for a chain.
        let mut p = end;
        while p < tokens.len() && is_trivia(&tokens[p]) {
            p += 1;
        }
        let Some(t) = tokens.get(p) else { break };
        match t.kind {
            TokenKind::ParenthesesStart | TokenKind::ParametersStart => {
                end = find_matching_paren(tokens, p)? + 1
            }
            TokenKind::BracketStart => {
                let mut depth = 0;
                let mut close = None;
                for (i, x) in tokens.iter().enumerate().skip(p) {
                    match x.kind {
                        TokenKind::BracketStart => depth += 1,
                        TokenKind::BracketEnd => {
                            depth -= 1;
                            if depth == 0 {
                                close = Some(i);
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                end = close? + 1;
            }
            TokenKind::Dot => {
                let member = next_sig(tokens, p + 1)?;
                if tokens[member].value == "await" {
                    break;
                }
                end = member + 1;
            }
            _ if t.value == "::" => {
                end = next_sig(tokens, p + 1)? + 1;
            }
            _ => break,
        }
    }
    Some(end)
}

fn rewrite_prefix_await(tokens: &mut Vec<Token>) {
    for i in (0..tokens.len()).rev() {
        if tokens[i].value != "await"
            || !matches!(
                tokens[i].kind,
                TokenKind::Identifier | TokenKind::Keyword | TokenKind::Param
            )
            || prev_sig(tokens, i)
                .is_some_and(|p| tokens[p].kind == TokenKind::Dot || tokens[p].value == "::")
        {
            continue;
        }
        let Some(start) = next_sig(tokens, i + 1) else {
            continue;
        };
        let Some(end) = operand_end(tokens, start) else {
            continue;
        };
        // Attach the postfix to the operand (not its surrounding arithmetic).
        // Keep the original tokens, including their source spans.
        let origin = tokens[i].clone();
        let mut dot = synth(TokenKind::Dot, ".");
        dot.set_origin(origin.clone());
        let mut aw = synth(TokenKind::Keyword, "await");
        aw.set_origin(origin);
        tokens.splice(end..end, [dot, aw]);
        tokens.drain(i..start);
    }
}

fn top_level_comma(args: &[Token]) -> Option<usize> {
    let mut depth = 0isize;
    for (i, t) in args.iter().enumerate() {
        match t.kind {
            TokenKind::ParenthesesStart
            | TokenKind::ParametersStart
            | TokenKind::BracketStart
            | TokenKind::BraceStart => depth += 1,
            TokenKind::ParenthesesEnd
            | TokenKind::ParametersEnd
            | TokenKind::BracketEnd
            | TokenKind::BraceEnd => depth -= 1,
            _ if depth == 0 && t.value == "," => return Some(i),
            _ => {}
        }
    }
    None
}

fn duration_call(name: &str, ms: &[Token], future: Option<&[Token]>) -> Vec<Token> {
    let mut out = vec![
        synth(TokenKind::Identifier, name),
        synth(TokenKind::ParenthesesStart, "("),
        synth(TokenKind::Identifier, "std::time::Duration::from_millis"),
        synth(TokenKind::ParenthesesStart, "("),
        synth(TokenKind::Identifier, "u64::try_from"),
        synth(TokenKind::ParenthesesStart, "("),
    ];
    out.extend(ms.iter().cloned());
    out.extend([
        synth(TokenKind::ParenthesesEnd, ")"),
        synth(
            TokenKind::Identifier,
            ".expect(\"milliseconds must be non-negative and fit in u64\")",
        ),
        synth(TokenKind::ParenthesesEnd, ")"),
    ]);
    if let Some(fut) = future {
        out.push(synth(TokenKind::Comma, ","));
        out.extend(fut.iter().cloned());
    }
    out.extend([
        synth(TokenKind::ParenthesesEnd, ")"),
        synth(TokenKind::Dot, "."),
        synth(TokenKind::Keyword, "await"),
    ]);
    out
}

fn rewrite_spawn(args: &[Token]) -> Vec<Token> {
    let mut i = next_sig(args, 0).unwrap_or(args.len());
    if args.get(i).is_some_and(|t| t.value == "async") {
        i = next_sig(args, i + 1).unwrap_or(args.len());
        if args.get(i).is_some_and(|t| t.value == "move") {
            i = next_sig(args, i + 1).unwrap_or(args.len());
        }
    }
    let mut out = vec![
        synth(TokenKind::Identifier, "tokio::spawn"),
        synth(TokenKind::ParenthesesStart, "("),
    ];
    if args.get(i).is_some_and(|t| t.kind == TokenKind::BraceStart)
        && find_matching_brace(args, i).is_some_and(|close| next_sig(args, close + 1).is_none())
    {
        out.push(synth(TokenKind::Keyword, "async"));
        out.push(synth(TokenKind::Keyword, "move"));
        out.extend(args[i..].iter().cloned());
    } else {
        out.extend(args.iter().cloned());
    }
    out.push(synth(TokenKind::ParenthesesEnd, ")"));
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    use mikasa_syntax::tokenizer::tokenizer::Tokenizer;

    #[test]
    fn portable_tail_task_is_hot_on_tokio_too() {
        let src = "import { Task, TaskResult } from @async\nasync func TaskResult timer(ms: int, n: int) { return await Task::sleep(ms,n) }\nasync func main() { a = timer(10,42) println((await a).value) }";
        let rust = crate::transpile_source(src);
        assert!(
            rust.contains("fn timer") && !rust.contains("async fn timer"),
            "{rust}"
        );
        assert!(rust.contains("-> Task"), "{rust}");
        assert!(rust.contains("#[tokio::main]"), "{rust}");
        let postfix = crate::transpile_source(
            &src.replace("await Task::sleep(ms,n)", "Task::sleep(ms,n).await"),
        );
        assert!(
            postfix.contains("fn timer") && !postfix.contains("async fn timer"),
            "{postfix}"
        );
        let unrelated = crate::transpile_source(
            "async func TaskResult timer(ms: int, n: int) { return await Task::sleep(ms,n) }",
        );
        assert!(unrelated.contains("async fn timer"), "{unrelated}");
    }

    #[test]
    fn sleep_inside_spawn_lowers_first() {
        let src = "spawn({\n  sleep(10)\n  println!(\"x\")\n})\n";
        let tokens = Tokenizer::new(src.to_string()).tokenize();
        let out = rewrite_async_builtins(tokens);
        let joined: String = out.iter().map(|t| t.value.clone()).collect();
        assert!(
            joined.contains("tokio::time::sleep"),
            "sleep not lowered: {joined}"
        );
        assert!(
            joined.contains("tokio::spawn"),
            "spawn not lowered: {joined}"
        );
        assert!(
            !joined.contains("sleep(10)"),
            "bare sleep remained: {joined}"
        );
    }

    #[test]
    fn method_named_spawn_is_not_tokio() {
        let src =
            "func Option<NodeId> spawn(&mut self, scene: &str, pos: Value) {\n  return None\n}\n";
        let tokens = Tokenizer::new(src.to_string()).tokenize();
        let out = rewrite_async_builtins(tokens);
        let joined: String = out.iter().map(|t| t.value.clone()).collect();
        assert!(
            !joined.contains("tokio::"),
            "fn spawn must not become tokio::spawn: {joined}"
        );
        assert!(
            joined.contains("spawn"),
            "fn spawn name was dropped: {joined}"
        );
    }
}
