use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Case(PathBuf);
impl Case {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "astra-old-field-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn put(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, text).unwrap();
        path
    }
    fn astra(&self, sub: &str, file: &Path, opts: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .arg(sub)
            .arg(file)
            .args(opts)
            .output()
            .unwrap()
    }
}
impl Drop for Case {
    fn drop(&mut self) {
        for name in [
            "main.mika",
            "helper.mika",
            "main.ast",
            "rejected.ast",
            "rejected.exe",
        ] {
            let _ = fs::remove_file(self.0.join(name));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

const HELPER: &str = r#"
struct Account { balance: int, enabled: bool }
func int credit(account: &mut Account, amount: int)
    ensures { account.balance == old(account.balance) + amount }
    ensures { account.enabled != old(account.enabled) && result == account.balance }
{
    account.balance = account.balance + amount
    account.enabled = !account.enabled
    if amount == 0 { return account.balance }
    return account.balance
}
func void fail(account: &mut Account)
    ensures { account.balance == old(account.balance) }
{
    account.balance = account.balance + 1
}
"#;

#[test]
fn imported_fields_are_snapshotted_in_source_and_v4() {
    let case = Case::new();
    case.put("helper.mika", HELPER);
    let source = case.put(
        "main.mika",
        r#"
import("helper.mika")
mut account = Account { balance: 7, enabled: false }
println("{}", credit(&mut account, 5))
println("{}", credit(&mut account, 0))
println("{}", account.balance)
fail(&mut account)
println("unreachable")
"#,
    );
    let artifact = case.0.join("main.ast");
    let build = case.astra("build", &source, &["-o", "main.ast"]);
    assert!(build.status.success(), "{build:?}");
    assert_eq!(&fs::read(&artifact).unwrap()[8..10], &4u16.to_le_bytes());
    // The artifact carries the declarations and field contracts after import.
    fs::remove_file(case.0.join("helper.mika")).unwrap();
    let from_artifact = case.astra("run", &artifact, &[]);
    case.put("helper.mika", HELPER);
    let from_source = case.astra("run", &source, &[]);
    for out in [from_source, from_artifact] {
        assert!(!out.status.success());
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "12\n12\n12\n"
        );
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("contract ensures failed in `fail`"),
            "{out:?}"
        );
    }
    let owned = case.astra("run", &source, &["--owned"]);
    assert!(!owned.status.success(), "{owned:?}");
    assert_eq!(
        String::from_utf8_lossy(&owned.stdout).replace("\r\n", "\n"),
        "12\n12\n12\n"
    );
    assert!(
        !String::from_utf8_lossy(&owned.stdout).contains("unreachable"),
        "{owned:?}"
    );
    let built = case.astra("build", &source, &["--owned", "-o", "rejected.ast"]);
    assert!(built.status.success(), "{built:?}");
    let artifact = case.0.join("rejected.ast");
    let from_owned = case.astra("run", &artifact, &["--owned"]);
    assert!(!from_owned.status.success(), "{from_owned:?}");
    assert_eq!(
        String::from_utf8_lossy(&from_owned.stdout).replace("\r\n", "\n"),
        "12\n12\n12\n"
    );
    let native = case.astra(
        "build",
        &source,
        &[
            "--native",
            "--target",
            "windows-x86_64",
            "-o",
            "rejected.exe",
        ],
    );
    assert!(native.status.success(), "{native:?}");
    assert!(case.0.join("rejected.exe").exists());
}

#[test]
fn missing_or_wrong_type_field_stops_before_vm_body() {
    let case = Case::new();
    let head = r#"
struct Account { balance: int }
struct Other { balance: int }
func int credit(account: &mut Account)
    ensures { result == old(account.balance) }
{
    println("body ran")
    return account.balance
}
"#;
    for value in [
        "Other { balance: 7 }",
        "Account { balance: false }",
        "Account {}",
    ] {
        let source = case.put(
            "main.mika",
            &format!("{head}\nmut account = {value}\ncredit(&mut account)\n"),
        );
        let out = case.astra("run", &source, &[]);
        assert!(!out.status.success() && out.stdout.is_empty(), "{out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("contract field `account.balance`"),
            "{out:?}"
        );
    }
}
