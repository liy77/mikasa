use std::io::{self, Write};

fn read() -> io::Result<String> {
    let text = std::fs::read_to_string("input.txt")?;
    if text.len() > 4096 {
        return Err(io::Error::other("limit exceeded"));
    }
    Ok(text)
}

fn main() -> io::Result<()> {
    let mut total = 0usize;
    for _ in 0..100 {
        total += read()?.len();
    }
    let text = read()?;
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{total}")?;
    stdout.write_all(text.as_bytes())
}
