use std::process::ExitCode;

fn main() -> ExitCode {
    let mut failed = 0;
    let mut out_dir = None;
    let mut files = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "-o" {
            out_dir = args.next();
        } else {
            files.push(a);
        }
    }
    for path in &files {
        let src = std::fs::read_to_string(path).expect("read");
        match mikasa_precise::verify::round_trip(&src) {
            Ok(mika) => {
                println!("ok   {path}");
                if let Some(dir) = &out_dir {
                    let name = std::path::Path::new(path)
                        .file_stem()
                        .unwrap()
                        .to_string_lossy();
                    std::fs::write(format!("{dir}/{name}.mika"), mika).expect("write");
                }
            }
            Err(e) => {
                failed += 1;
                if let Some(dir) = &out_dir {
                    let name = std::path::Path::new(path)
                        .file_stem()
                        .unwrap()
                        .to_string_lossy();
                    if let Ok(mika) = mikasa_precise::from_rust(&src) {
                        if let Ok(back) = mikasa_precise::to_rust(&mika) {
                            std::fs::write(format!("{dir}/{name}.back.rs"), back).expect("write");
                        }
                        std::fs::write(format!("{dir}/{name}.mika"), mika).expect("write");
                    }
                }
                println!("FAIL {path}\n{}", e.message);
            }
        }
    }
    if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
