fn main() {
    match mikasa_managed::cli() {
        Ok(status) => std::process::exit(status),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
