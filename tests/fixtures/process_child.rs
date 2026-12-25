// Test-only process fixture: no shell, network, or external effects.
use std::{
    env,
    io::{self, Read},
    thread,
    time::Duration,
};
fn main() {
    let args: Vec<_> = env::args().collect();
    if args.get(1).is_some_and(|a| a == "sleep") {
        thread::sleep(Duration::from_secs(8));
        return;
    }
    let mut data = Vec::new();
    io::stdin().read_to_end(&mut data).unwrap();
    println!("ARG={}", args.get(2).map(String::as_str).unwrap_or(""));
    println!("ENV={}", env::var("MIKA_PROCESS_TEST").unwrap_or_default());
    println!(
        "DIR={}",
        env::current_dir()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy()
    );
    print!("IN=");
    for b in data {
        print!("{b:02x}");
    }
    eprint!("diagnostic");
    std::process::exit(7);
}
