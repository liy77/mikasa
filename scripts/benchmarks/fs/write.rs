use std::{fs::{self, OpenOptions}, io::{self, Write}};
fn main() -> io::Result<()> {
    for _ in 0..10 {
        let mut file = OpenOptions::new().write(true).create_new(true).open("staged.tmp")?;
        file.write_all(b"Mikasa filesystem benchmark: atomic file replacement.\n")?;
        file.sync_all()?;
        drop(file);
        fs::rename("staged.tmp", "output.txt")?;
    }
    println!("ok");
    Ok(())
}
