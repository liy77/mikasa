//! The runtime of a built program, without the compiler: the linker keeps only
//! what running the packed code reaches.

fn main() {
    let status = std::env::current_exe()
        .and_then(std::fs::read)
        .ok()
        .and_then(|image| mikasa_managed::run_packed(&image));
    match status {
        Some(status) => std::process::exit(status),
        None => {
            eprintln!("this runtime carries no program");
            std::process::exit(1);
        }
    }
}
