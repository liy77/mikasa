//! Exercise real Rust-backed project builds, not just Precise translation.
use std::{env, fs, path::PathBuf, process::Command};

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn precise_project_build_resolves_named_rust_std_imports() {
    let f = Fixture(
        (0..100)
            .find_map(|i| {
                let dir =
                    env::temp_dir().join(format!("mikasa-precise-std-{}-{i}", std::process::id()));
                match fs::create_dir(&dir) {
                    Ok(()) => Some(dir),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
                    Err(e) => panic!("{e}"),
                }
            })
            .expect("fixture directory"),
    );
    fs::create_dir(f.0.join("src")).unwrap();
    fs::write(
        f.0.join("properties.kson"),
        "name = \"precise_libs_witness\"\nversion = \"0.1.0\"\nsyntax = \"precise\"\nsources = [\"src\"]\nmain = \"src/main.mika\"\nbin_name = \"precise_libs_witness\"\n",
    )
    .unwrap();
    fs::write(
        f.0.join("src/main.mika"),
        r#"import { Path, PathBuf } from @path
import { AtomicU64, AtomicPtr, Ordering, fence } from @atomic
import { c_void, c_int, CStr } from @c
import { Arc, Mutex } from @sync
import { HashMap } from @collections
import { Duration } from @time
import { null_mut } from @ptr

unsafe extern "C" func c_int callback(p: *mut c_void) {
    if p.is_null() { return 42 }
    return 0
}
func void main() {
    p = PathBuf::from("assets").join("café.png")
    assert_eq!(p.file_name().unwrap().to_str().unwrap(), "café.png")
    assert!(Path::new("assets").is_relative())
    n = AtomicU64::new(1)
    n.store(7, Ordering::Release)
    assert_eq!(n.load(Ordering::Acquire), 7)
    assert_eq!(n.fetch_add(2, Ordering::AcqRel), 7)
    fence(Ordering::SeqCst)
    assert_eq!(n.load(Ordering::Relaxed), 9)
    ptr = AtomicPtr::<c_void>::new(null_mut())
    assert!(ptr.load(Ordering::SeqCst).is_null())
    assert_eq!(unsafe { callback(null_mut()) }, 42)
    assert_eq!(CStr::from_bytes_with_nul(b"ok\0").unwrap().to_str().unwrap(), "ok")
    map = Arc::new(Mutex::new(HashMap::<i32, i32>::new()))
    map.lock().unwrap().insert(1, Duration::from_secs(42).as_secs() as i32)
    assert_eq!(map.lock().unwrap().get(&1), Some(&42))
    println!("precise libs passed")
}
"#,
    )
    .unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .current_dir(&f.0)
        .args(["build", "--backend", "rust", "."])
        .env_remove("CFORGE_TARGET")
        .env_remove("CFORGE_CHECK")
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("CARGO_TARGET_DIR")
        .env("CARGO_NET_OFFLINE", "true")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    let exe =
        f.0.join("dist")
            .join(format!("precise_libs_witness{}", env::consts::EXE_SUFFIX));
    let result = Command::new(exe).output().unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(
        String::from_utf8(result.stdout)
            .unwrap()
            .replace("\r\n", "\n"),
        "precise libs passed\n"
    );
}
