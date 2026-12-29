use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "astra-pqc-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("create scratch: {error}"),
            }
        }
    }

    fn source(&self, text: &str) {
        fs::write(self.0.join("main.mika"), text).unwrap();
    }

    fn astra(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .args(args)
            .current_dir(&self.0)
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
fn ordinary_source_can_exchange_and_derive_without_exposing_handles() {
    let scratch = Scratch::new();
    scratch.source(r#"
import { keygen, public_key, export_public_key, import_public_key, encapsulate, decapsulate, derive_key_bytes } from @pqc
import { of } from @reflect
func main() {
    private_key = keygen().unwrap()
    public_wire = export_public_key(&public_key(&private_key).unwrap()).unwrap()
    peer = import_public_key(public_wire).unwrap()
    sent = encapsulate(&peer).unwrap()
    receiver = decapsulate(&private_key, sent.0).unwrap()
    tx = derive_key_bytes(&sent.1, "fixture/session/v1").unwrap()
    rx = derive_key_bytes(&receiver, "fixture/session/v1").unwrap()
    other_context = derive_key_bytes(&receiver, "fixture/other/v1").unwrap()

    println(export_public_key(&peer).unwrap().len(), sent.0.len(), tx.len())
    println(tx == rx, tx != other_context)
    println(private_key, receiver, of(private_key).len(), of(receiver).len())

    mut not_bytes = export_public_key(&peer).unwrap()
    not_bytes[0] = 256
    match import_public_key([]) {
        Err(error) => println(error),
        Ok(_) => println("unexpected accepted short public key"),
    }
    match import_public_key(not_bytes) {
        Err(error) => println(error),
        Ok(_) => println("unexpected accepted non-byte public key"),
    }
    match decapsulate(&private_key, []) {
        Err(error) => println(error),
        Ok(_) => println("unexpected accepted short ciphertext"),
    }
    match derive_key_bytes(&receiver, "") {
        Err(error) => println(error),
        Ok(_) => println("unexpected accepted empty context"),
    }
}
"#);
    let got = scratch.astra(&["run", "main.mika"]);
    assert!(
        got.status.success(),
        "{}",
        String::from_utf8_lossy(&got.stderr)
    );
    // Never echo actual stdout if handle redaction regresses.
    let expected = concat!(
        "1184 1088 32\n",
        "true true\n",
        "<pqc::PrivateKey: opaque> <pqc::SharedSecret: opaque> 0 0\n",
        "pqc_invalid_public_key\n",
        "pqc_invalid_public_key\n",
        "pqc_invalid_ciphertext\n",
        "pqc_invalid_context\n",
    );
    let output = std::str::from_utf8(&got.stdout).expect("valid UTF-8 test output");
    assert!(
        output.replace("\r\n", "\n") == expected,
        "PQC roundtrip, error, or opaque display markers differed"
    );
}

#[test]
fn source_only_import_is_denied_in_confined_and_build_routes_even_when_unused() {
    let scratch = Scratch::new();
    let source = "import { keygen } from @pqc\nfunc main() { println(123456) }\n";
    scratch.source(source);
    for (args, diagnostic) in [
        (vec!["run-guarded", "main.mika"], "guarded run"),
        (vec!["test", "main.mika"], "deterministic test"),
        (vec!["run", "--owned", "main.mika"], "checked ownership"),
        (
            vec!["build", "--owned", "main.mika", "-o", "owned.ast"],
            "checked ownership",
        ),
        (
            vec!["build", "main.mika", "-o", "ordinary.ast"],
            "ordinary source execution",
        ),
        (
            vec![
                "native",
                "--target",
                "windows-x86_64",
                "main.mika",
                "-o",
                "app.exe",
            ],
            "direct native",
        ),
        (
            vec!["check", "--native", "--target", "linux-x86_64", "main.mika"],
            "direct native",
        ),
    ] {
        let got = scratch.astra(&args);
        let stderr = String::from_utf8_lossy(&got.stderr);
        assert!(
            !got.status.success() && stderr.contains("pqc") && stderr.contains(diagnostic),
            "{args:?}: {stderr}"
        );
        assert!(
            !String::from_utf8_lossy(&got.stdout).contains("123456"),
            "{args:?}"
        );
    }
    for path in ["owned.ast", "ordinary.ast", "app.exe"] {
        assert!(!scratch.0.join(path).exists());
    }

    #[cfg(feature = "jit")]
    {
        let got = scratch.astra(&["jit", "main.mika"]);
        assert!(!got.status.success());
        assert!(String::from_utf8_lossy(&got.stderr).contains("pqc is not supported"));
    }

    // A metadata-only artifact from another writer must not enable PQC.
    let program = mikasa_syntax::program::parse_program(source);
    assert!(program.errors.is_empty());
    let bytes = astra_vm::bytecode::compile(&program.items, &[]);
    fs::write(scratch.0.join("other.ast"), bytes).unwrap();
    let got = scratch.astra(&["run", "other.ast"]);
    assert!(!got.status.success());
    assert!(String::from_utf8_lossy(&got.stderr).contains("ordinary source execution"));
}

#[test]
fn malformed_import_and_checked_effects_do_not_enable_host_randomness() {
    let scratch = Scratch::new();
    scratch.source("import * from @pqc\nfunc main() {}\n");
    let got = scratch.astra(&["run", "main.mika"]);
    assert!(!got.status.success());
    assert!(String::from_utf8_lossy(&got.stderr).contains("pqc requires named imports"));

    // The existing effect checker has no RNG capability. Until a precise
    // model exists, this source must not be accepted as effect-free.
    scratch.source("import { keygen } from @pqc\n#[needs()]\nfunc main() { keygen() }\n");
    let got = scratch.astra(&["run", "main.mika"]);
    assert!(!got.status.success(), "{got:?}");
    let stderr = String::from_utf8_lossy(&got.stderr);
    assert!(
        stderr.contains("needs @") && stderr.contains("keygen"),
        "{stderr}"
    );
}
