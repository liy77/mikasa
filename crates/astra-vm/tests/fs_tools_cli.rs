#![forbid(unsafe_code)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Tree(PathBuf);

impl Tree {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "astra-fs-tools-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }

    fn file(&self, relative: impl AsRef<Path>, size: u64) -> PathBuf {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::File::create(&path).unwrap().set_len(size).unwrap();
        path
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .args(args)
            .env("PATH", "")
            .current_dir(&self.0)
            .output()
            .unwrap()
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn text(out: Output) -> String {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .unwrap()
        .replace('\\', "/")
        .replace("\r\n", "\n")
}

#[test]
fn fd_uses_depth_type_hidden_and_literal_name_selection() {
    let tree = Tree::new();
    tree.file("nested/CAFÉ.txt", 3);
    tree.file("nested/deeper/café.txt", 3);
    tree.file("nested/.café.txt", 3);
    tree.file("nested/.hidden/café.txt", 3);
    assert_eq!(
        text(tree.run(&["fd", "-i", "--max-depth", "1", "café", "nested"])),
        "nested/CAFÉ.txt\n"
    );
    let hidden = text(tree.run(&["fd", "-i", "-H", "CAFÉ", "nested"]));
    assert_eq!(hidden.lines().count(), 4, "{hidden}");
    assert!(hidden.lines().any(|p| p == "nested/.hidden/café.txt"));
    assert_eq!(
        text(tree.run(&["fd", "-t", "dir", "deep", "nested"])),
        "nested/deeper\n"
    );
    assert_eq!(text(tree.run(&["fd", "*.txt", "nested"])), "");
    assert_eq!(
        text(tree.run(&["fd", "-i", "café", "nested/CAFÉ.txt"])),
        "nested/CAFÉ.txt\n"
    );
}

#[test]
fn fd_filters_by_extension() {
    let tree = Tree::new();
    tree.file("data/a.JSON", 0);
    tree.file("data/b.tar.gz", 0);
    tree.file("data/c.jsonl", 0);
    tree.file("data/json", 0);
    tree.file("data/sub/.json", 0);
    assert_eq!(
        text(tree.run(&["fd", "-H", "-e", "json", "", "data"])),
        "data/a.JSON\n"
    );
    let mut both: Vec<String> = text(tree.run(&["fd", "-e", ".tar.gz", "-e", "jsonl", "", "data"]))
        .lines()
        .map(str::to_owned)
        .collect();
    both.sort();
    assert_eq!(both, ["data/b.tar.gz", "data/c.jsonl"]);
    assert_eq!(
        text(tree.run(&["fd", "-e", "gz", "a", "data"])),
        "data/b.tar.gz\n"
    );
}

#[test]
fn du_sums_large_logical_files_and_hidden_files_without_reading_contents() {
    let tree = Tree::new();
    let large = 64 * 1024 * 1024;
    tree.file("logs/current.txt", large);
    tree.file("logs/.hidden", 13);
    tree.file("logs/nested/data.json", 8);
    assert_eq!(
        text(tree.run(&["du", "logs"])),
        format!("{}\tlogs\n", large + 21)
    );
    assert_eq!(
        text(tree.run(&["du", "-0", "logs/nested/data.json"])),
        "8\tlogs/nested/data.json\0"
    );
    for arg in ["fd", "du"] {
        let args = if arg == "fd" {
            vec![arg, "", "absent"]
        } else {
            vec![arg, "absent"]
        };
        let out = tree.run(&args);
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("absent"));
    }
}

#[cfg(unix)]
#[test]
fn unix_paths_are_lossless_and_du_deduplicates_hard_links_without_following_symlinks() {
    use std::os::unix::{
        ffi::OsStrExt,
        fs::{symlink, MetadataExt},
    };

    let tree = Tree::new();
    let root = tree.file("report/original", 12345);
    // macOS filesystems can reject invalid UTF-8; still exercise embedded newlines there.
    #[cfg(target_os = "macos")]
    let raw_name = std::ffi::OsStr::new("raw-valid\nfile");
    #[cfg(not(target_os = "macos"))]
    let raw_name = std::ffi::OsStr::from_bytes(b"raw-\xff\nfile");
    tree.file(Path::new("report").join(raw_name), 17);
    fs::hard_link(&root, tree.0.join("report/hard-link")).unwrap();
    symlink(".", tree.0.join("report/cycle")).unwrap();
    symlink(&root, tree.0.join("report/symlink")).unwrap();

    let out = tree.run(&["fd", "-0", "raw-", "report"]);
    assert!(out.status.success());
    assert_eq!(
        out.stdout,
        [b"report/".as_slice(), raw_name.as_bytes(), b"\0"].concat()
    );
    assert_eq!(text(tree.run(&["fd", "symlink", "report"])), "");
    assert_eq!(text(tree.run(&["du", "report"])), "12362\treport\n");
    assert_eq!(
        text(tree.run(&["du", "--count-links", "report"])),
        "24707\treport\n"
    );
    let blocks = fs::metadata(root).unwrap().blocks()
        + fs::metadata(tree.0.join("report").join(raw_name))
            .unwrap()
            .blocks();
    assert_eq!(
        text(tree.run(&["du", "--allocated", "report"])),
        format!("{}\treport\n", 512 * blocks)
    );
}

#[test]
fn fd_ascii_fast_path_keeps_unicode_folding_and_literal_patterns() {
    let tree = Tree::new();
    tree.file("logs/KELVIN.txt", 1);
    tree.file("logs/K-sign.txt", 1);
    tree.file("logs/notes[1].txt", 1);
    let ascii = text(tree.run(&["fd", "-i", "Kelvin", "logs"]));
    assert_eq!(ascii, "logs/KELVIN.txt\n");
    let unicode = text(tree.run(&["fd", "-i", "k-sign", "logs"]));
    assert_eq!(unicode.to_lowercase(), "logs/k-sign.txt\n");
    assert_eq!(
        text(tree.run(&["fd", "[1]", "logs"])),
        "logs/notes[1].txt\n"
    );
}

#[test]
fn sed_accepts_the_extended_regex_flags() {
    let tree = Tree::new();
    fs::write(tree.0.join("a.txt"), "aaa\n").unwrap();
    for flag in ["-E", "-r", "--regexp-extended"] {
        assert_eq!(
            text(tree.run(&["sed", flag, "s/a+/x/", "a.txt"])),
            "x\n",
            "{flag}"
        );
    }
}
