//! Optional hosted services: a build without one names the missing feature.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("astra-optional-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn run(&self, mode: &str, source: &str) -> Output {
        fs::write(self.0.join("main.mika"), source).unwrap();
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .args([mode, "main.mika"])
            .output()
            .unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn modes() -> &'static [&'static str] {
    if cfg!(all(
        target_arch = "x86_64",
        any(target_os = "linux", windows)
    )) {
        &["run", "native-services"]
    } else {
        &["run"]
    }
}

fn check(feature: &str, enabled: bool, import: &str, call: &str) {
    let scratch = Scratch::new(&format!("{feature}-{}", call.len()));
    let source = format!("{import}\nfunc main() {{\n    {call}\n    println(\"done\")\n}}\n");
    for mode in modes() {
        let out = scratch.run(mode, &source);
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let missing = text.contains(&format!("--features {feature}"));
        if enabled {
            assert!(
                out.status.success() && text.contains("done"),
                "{mode}: {text}"
            );
            assert!(!missing, "{mode}: {text}");
        } else {
            assert!(!out.status.success() && missing, "{mode}: {text}");
            assert!(!text.contains("done"), "{mode}: {text}");
        }
    }
}

#[test]
fn database() {
    check(
        "db",
        cfg!(feature = "db"),
        "import { Db } from @db",
        "handle = Db::open_sqlite(\"t.sqlite\")\n    _c = Db::close(handle)",
    );
}

#[test]
fn image() {
    check(
        "image",
        cfg!(feature = "image"),
        "import { Bitmap } from @image",
        "canvas = Bitmap::transparent(4, 3)\n    println(canvas.width())",
    );
}

#[test]
fn pdf() {
    check(
        "pdf",
        cfg!(feature = "pdf"),
        "import { PdfDocument } from @pdf",
        "doc = PdfDocument::create()\n    println(doc.add_page(100, 100))",
    );
}

#[test]
fn gpu() {
    check(
        "gpu",
        cfg!(feature = "gpu"),
        "import { GpuAdapter } from @gpu",
        "println(GpuAdapter::refresh(0))",
    );
}

#[test]
fn http3() {
    check(
        "quic",
        cfg!(feature = "quic"),
        "import { HttpRequest } from @http",
        "request = HttpRequest::get(\"https://127.0.0.1:9/\")\n    println(request.protocol(3))",
    );
}

#[test]
fn other_services_always_work() {
    let scratch = Scratch::new("core");
    let source = "import { Buffer } from @buffer\nimport { HttpRequest } from @http\nfunc main() {\n    data = Buffer::alloc(8)\n    request = HttpRequest::get(\"https://127.0.0.1:9/\")\n    println(data.length() + request.protocol(2))\n}\n";
    for mode in modes() {
        let out = scratch.run(mode, source);
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "8",
            "{mode}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
