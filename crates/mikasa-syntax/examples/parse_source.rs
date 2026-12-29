//! Dump parsed items and diagnostics for language migration tools.
use mikasa_syntax::program::parse_program;
use std::{env, fs, io};

fn main() -> io::Result<()> {
    let file = env::args_os().nth(1).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "expected a source file")
    })?;
    let program = parse_program(&fs::read_to_string(file)?);
    for error in program.errors {
        println!("ERR {:?} {}", error.span, error.message);
    }
    println!("{:#?}", program.items);
    Ok(())
}
