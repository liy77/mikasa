use mikasa_precise::{to_rust, verify};

#[test]
fn scoped_imports_reexports_and_rust_paths() {
    let mika = r#"
import {self, Options, Outcome} from mui_runtime::native
import {providers} from crate
import {Picture as Image} from crate::capture
import {fs} from std
pub import {*} from win
#[cfg(target_os = "windows")]
pub import {
    start,
    stop,
} from win
func void test() {
    import {*} from super
    import {CommandExt} from @os::windows::process
    import {json} from serde_json
}
"#;
    let expected = r#"
use mui_runtime::native::{self, Options, Outcome};
use crate::{providers};
use crate::capture::{Picture as Image};
use std::{fs};
pub use win::{*};
#[cfg(target_os = "windows")]
pub use win::{start, stop,};
fn test() {
    use super::{*};
    use std::os::windows::process::{CommandExt};
    use serde_json::{json};
}
"#;
    let rust = to_rust(mika).expect("translate imports");
    verify::same(expected, &rust).unwrap_or_else(|e| panic!("{}\n{rust}", e.message));
}

#[test]
fn optionally_translate_moonfall_sources() {
    let Some(root) = std::env::var_os("MOONFALL_PRECISE_TEST_ROOT") else {
        return;
    };
    for dir in ["app", "host"] {
        let path = std::path::Path::new(&root).join(dir);
        for entry in std::fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|ext| ext == "mika") {
                let source = std::fs::read_to_string(&path).unwrap();
                let rust = to_rust(source.trim_start_matches('\u{feff}'))
                    .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                syn::parse_file(&rust).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            }
        }
    }
}
