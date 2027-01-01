//! Names the build after its sources. A program compiled through LLVM asks the runtime
//! library for an entry with this name, so a library from other sources does not link.

use std::{fs, path::Path};

fn hash(dir: &Path, state: &mut u64) {
    let mut paths: Vec<_> = fs::read_dir(dir)
        .expect("sources")
        .map(|e| e.expect("sources").path())
        .collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            hash(&path, state);
            continue;
        }
        // Line endings differ between checkouts of the same sources.
        for byte in fs::read(&path)
            .expect("source")
            .into_iter()
            .filter(|b| *b != b'\r')
        {
            *state = (*state ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
        }
    }
}

fn main() {
    let mut state = 0xcbf2_9ce4_8422_2325;
    hash(Path::new("src"), &mut state);
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rustc-env=MIKASA_BUILD_ID={state:016x}");
}
