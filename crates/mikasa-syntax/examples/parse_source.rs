//! Dump parsed items and diagnostics for language migration tools.
use mikasa_syntax::program::{parse_managed_program, parse_program};
use std::{env, fs, io};

fn main() -> io::Result<()> {
    let file = env::args_os()
        .nth(1)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "expected a source file"))?;
    let source = fs::read_to_string(file)?;
    let program = if env::args_os().nth(2).is_some_and(|arg| arg == "--managed") {
        parse_managed_program(&source)
    } else {
        parse_program(&source)
    };
    for error in program.errors {
        println!("ERR {:?} {}", error.span, error.message);
    }
    println!("{:#?}", program.items);
    Ok(())
}
