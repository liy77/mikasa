//! Named tests: `test "name" { assert ... }` and seeded property tests.

use crate::interp::Interpreter;
use crate::loader;
use mikasa_syntax::program::{Item, Program};
use std::path::Path;

pub struct TestOptions<'a> {
    pub list: bool,
    pub filter: Option<&'a str>,
    pub cases: usize,
}

pub fn program_has_tests(program: &Program) -> bool {
    program
        .items
        .iter()
        .any(|item| matches!(item, Item::Test { .. }))
}

pub fn run_file(path: &Path, options: TestOptions<'_>) -> Result<String, String> {
    let resolved = loader::resolve_run_input(path).map_err(|e| e.to_string())?;
    let loader::RunInput::Program(resolved) = resolved else {
        return Err("named tests need a Mikasa source file".into());
    };
    run_program(&resolved.program, options)
}

pub fn run_program(program: &Program, options: TestOptions<'_>) -> Result<String, String> {
    if let Some(error) = program.errors.first() {
        return Err(error.message.clone());
    }
    let tests: Vec<_> = program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Test {
                name, seed, body, ..
            } => Some((name.clone(), seed.clone(), body.clone())),
            _ => None,
        })
        .filter(|(name, _, _)| options.filter.is_none_or(|filter| name.contains(filter)))
        .collect();
    if options.list {
        let mut out = String::new();
        for (name, seed, _) in &tests {
            if seed.is_some() {
                out.push_str(&format!("{name} (property)\n"));
            } else {
                out.push_str(&format!("{name}\n"));
            }
        }
        return Ok(out);
    }
    if tests.is_empty() {
        return Err("no tests matched".into());
    }
    let mut report = String::new();
    let mut failed = 0usize;
    for (name, seed, body) in &tests {
        let seeds: Vec<Option<i64>> = if seed.is_some() {
            (1..=options.cases as i64).map(Some).collect()
        } else {
            vec![None]
        };
        let mut case_error = None;
        for case in seeds {
            let mut interp = Interpreter::new();
            interp.load_program(program);
            let env = match interp.test_scope(program) {
                Ok(env) => env,
                Err(error) => {
                    case_error = Some(error.message);
                    break;
                }
            };
            if let (Some(seed_name), Some(value)) = (seed, case) {
                env.borrow_mut()
                    .define(seed_name.clone(), crate::value::Value::Int(value));
            }
            let mut ok = true;
            for stmt in &body.stmts {
                if let Err(error) = interp.exec_test_stmt(stmt, &env) {
                    case_error = Some(match case {
                        Some(value) => format!("{} (seed {value})", error.message),
                        None => error.message,
                    });
                    ok = false;
                    break;
                }
            }
            if ok {
                if let Some(tail) = &body.tail {
                    if let Err(error) = interp.eval_expr(tail, &env) {
                        case_error = Some(error.message);
                        ok = false;
                    }
                }
            }
            if !ok {
                break;
            }
        }
        if let Some(error) = case_error {
            failed += 1;
            report.push_str(&format!("test {name} ... FAILED\n  {error}\n"));
        } else if seed.is_some() {
            report.push_str(&format!("test {name} ... ok ({} cases)\n", options.cases));
        } else {
            report.push_str(&format!("test {name} ... ok\n"));
        }
    }
    report.push_str(&format!(
        "\n{} passed; {failed} failed\n",
        tests.len() - failed
    ));
    if failed == 0 {
        Ok(report)
    } else {
        Err(report)
    }
}
