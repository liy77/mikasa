//! Explicit single-file front end for the proof kernel. No project lookup,
//! imports, callbacks, build scripts, or user program execution.
#![forbid(unsafe_code)]

use crate::mikasa_antt::{self, MAX_SOURCE_BYTES};
use std::{fs, io::Read, path::Path};

fn read_source(path: &Path) -> Result<String, String> {
    if path.extension().and_then(|s| s.to_str()) != Some("mproof") {
        return Err("expected a .mproof file".into());
    }
    let metadata = fs::metadata(path).map_err(|err| err.to_string())?;
    if !metadata.is_file() {
        return Err("expected a regular proof file".into());
    }
    let too_large = || format!("proof source exceeds {MAX_SOURCE_BYTES} bytes");
    if metadata.len() > MAX_SOURCE_BYTES as u64 {
        return Err(too_large());
    }
    let file = fs::File::open(path).map_err(|err| err.to_string())?;
    let mut source = Vec::new();
    file.take(MAX_SOURCE_BYTES as u64 + 1)
        .read_to_end(&mut source)
        .map_err(|err| err.to_string())?;
    if source.len() > MAX_SOURCE_BYTES {
        return Err(too_large());
    }
    String::from_utf8(source).map_err(|_| "proof source must be UTF-8".into())
}

pub(crate) fn run(path: &Path, json: bool) -> i32 {
    match read_source(path).and_then(|source| mikasa_antt::check(&source)) {
        Ok(report) => {
            let open = report.has_open();
            let status = if open { "open" } else { "proved" };
            if json {
                println!(
                    "{}",
                    serde_json::json!({"schema": 1, "status": status, "report": report})
                );
            } else {
                println!("{report}");
            }
            i32::from(open)
        }
        Err(error) => {
            if json {
                println!(
                    "{}",
                    serde_json::json!({"schema": 1, "status": "error", "error": error})
                );
            } else {
                eprintln!("mikasa proof: {error}");
            }
            2
        }
    }
}
