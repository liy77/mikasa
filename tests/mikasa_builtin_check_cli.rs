use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static CTR: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "mikasa-builtin-check-{}-{}",
            std::process::id(),
            CTR.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn check(&self, source: &str) -> Output {
        let main = self.0.join("main.mika");
        fs::write(&main, source).unwrap();
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&self.0)
            .arg("check")
            .arg(main)
            .output()
            .unwrap()
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn reserved_libraries_are_known_to_fast_check_and_typos_match_lsp() {
    let temp = Scratch::new();
    let valid = temp.check(concat!(
        "import { input } from @std\n",
        "import { read_text_bounded } from @fs\n",
        "import { now_ms } from @time\n",
        "import { mutex_lock } from @sync\n",
        "import { min } from @cmp\n",
        "import { mqtt_publish } from @mqtt\n",
        "import { quic_client } from @quic\n",
        "func main() { println(min(1,2)) }\n",
    ));
    assert!(valid.status.success(), "{valid:?}");
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&valid.stdout),
        String::from_utf8_lossy(&valid.stderr)
    );
    assert!(
        !all.contains("not found") && !all.contains("unknown Mikasa"),
        "{all}"
    );
    let invalid = temp.check(concat!(
        "// source location must not be collapsed to the first line\n",
        "import { mni } from @cmp\n",
        "import { quic_client } from @qiuic\n",
        "func main() { pritnln(1) }\n",
    ));
    assert!(!invalid.status.success(), "{invalid:?}");
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&invalid.stdout),
        String::from_utf8_lossy(&invalid.stderr)
    );
    for expected in [
        "did you mean `min`",
        "did you mean `@quic`",
        "did you mean `println`",
    ] {
        assert!(all.contains(expected), "{expected}: {all}");
    }
    assert!(!all.contains("install @"), "{all}");
}
