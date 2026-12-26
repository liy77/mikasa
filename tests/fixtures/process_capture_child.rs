// Test-only local program: binary stdout/stderr, no external service.
use std::io::{self, Read, Write};

fn main() {
    let mut data = Vec::new();
    io::stdin().read_to_end(&mut data).unwrap();
    let mut out = io::stdout().lock();
    if std::env::args().any(|a| a == "big") {
        let bytes: Vec<_> = (0..70_000usize).map(|i| (i % 256) as u8).collect();
        out.write_all(&bytes).unwrap();
    } else {
        out.write_all(&data).unwrap();
    }
    io::stderr().write_all(&[0, 255]).unwrap();
}
