#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]
use std::{fs, process::Command};
#[test]
fn bounded_http_listener_exchange_across_backends() {
    let root = std::env::temp_dir().join(format!("astra-http-server-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let path = root.join("main.mika");
    fs::write(
        &path,
        include_str!("../../../examples/native/http_server.mika"),
    )
    .unwrap();
    #[allow(unused_mut)]
    let mut modes = vec![
        vec!["run"],
        vec!["run", "--owned"],
        vec!["native-services", "--timeout-seconds", "20"],
    ];
    #[cfg(feature = "jit")]
    modes.push(vec!["jit"]);
    for mode in modes {
        let output = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&root)
            .args(&mode)
            .arg(&path)
            .output()
            .unwrap();
        assert!(output.status.success(), "{mode:?}: {output:?}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert_eq!(
            stdout.lines().collect::<Vec<_>>(),
            vec!["true"; 15],
            "{mode:?}: {stdout}"
        );
    }
    fs::remove_dir_all(root).unwrap();
}
