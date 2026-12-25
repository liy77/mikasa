//! Terminal session for incremental execution.

use crate::interp::Interpreter;
use crate::loader;
use crate::value::Value;
use mikasa_syntax::tokenizer::{kind::TokenKind, tokenizer::Tokenizer};
use std::io::{self, IsTerminal, Write};
use std::path::Path;

/// Start a session on standard input. Piped sessions report failure if an
/// input failed, and continue reading so that later inputs can still run.
pub fn run(step_limit: Option<u64>) -> io::Result<bool> {
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    let interactive = stdin.is_terminal() && stdout.is_terminal();
    let mut interp = Interpreter::new();
    interp.set_step_limit(step_limit);
    crate::script_args::set(Vec::new());

    let mut pending = String::new();
    let mut line = String::new();
    let mut success = true;
    if interactive {
        writeln!(stdout, "Astra REPL   :help for commands")?;
    }

    loop {
        if interactive {
            let prompt = if pending.is_empty() {
                "astra> "
            } else {
                "  ...> "
            };
            write!(stdout, "{prompt}")?;
            stdout.flush()?;
        }
        line.clear();
        if stdin.read_line(&mut line)? == 0 {
            if !pending.is_empty() {
                eprintln!("astra: incomplete input at end of session");
                return Ok(false);
            }
            break;
        }
        match line.trim() {
            ":quit" | ":q" => break,
            ":cancel" => {
                pending.clear();
                continue;
            }
            ":reset" if pending.is_empty() => {
                interp = Interpreter::new();
                interp.set_step_limit(step_limit);
                continue;
            }
            ":help" if pending.is_empty() => {
                writeln!(
                    stdout,
                    ":reset  Reset the session\n:cancel Discard pending input\n:quit   Exit"
                )?;
                continue;
            }
            "" if pending.is_empty() => continue,
            _ => pending.push_str(&line),
        }
        if needs_more_input(&pending) {
            continue;
        }
        match evaluate(&mut interp, &pending) {
            Ok(Value::Unit) => {}
            Ok(value) => writeln!(stdout, "{value}")?,
            Err(err) => {
                success = false;
                eprintln!("astra: {err}");
            }
        }
        pending.clear();
    }
    Ok(interactive || success)
}

fn evaluate(interp: &mut Interpreter, source: &str) -> Result<Value, String> {
    let resolved = loader::resolve_source_wasm(source, Path::new("<repl>"))?;
    let modules = resolved
        .rs_imports
        .iter()
        .map(loader::RsImport::instantiate)
        .collect::<Result<Vec<_>, _>>()?;
    for (import, module) in resolved.rs_imports.iter().zip(modules) {
        interp.register_wasm(&import.names, module);
    }
    interp
        .run_fragment(&resolved.program)
        .map_err(|e| e.to_string())
}

fn needs_more_input(source: &str) -> bool {
    use TokenKind::*;
    let mut delimiters = Vec::new();
    for token in Tokenizer::new(source.to_owned()).tokenize() {
        match token.kind {
            BraceStart => delimiters.push('}'),
            BracketStart => delimiters.push(']'),
            ParenthesesStart | ParametersStart => delimiters.push(')'),
            BraceEnd | BracketEnd | ParenthesesEnd | ParametersEnd
                if delimiters.pop() != token.value.chars().next() =>
            {
                return false
            }
            _ => {}
        }
    }
    !delimiters.is_empty()
}
