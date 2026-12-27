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

// Both the interpreter and the compiled program perform a real TLS/QUIC
// exchange through the public classes, using the test-only identity.
#[test]
fn secure_query_matches_across_backends() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let root = std::env::temp_dir().join(format!("astra-https-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    for (name, label, der) in [
        (
            "chain.pem",
            "CERTIFICATE",
            include_bytes!("../src/native_services/test_tls/server.der").as_slice(),
        ),
        (
            "key.pem",
            "PRIVATE KEY",
            include_bytes!("../src/native_services/test_tls/test-only-key.der").as_slice(),
        ),
    ] {
        let pem = STANDARD.encode(der);
        let lines = pem
            .as_bytes()
            .chunks(64)
            .map(|chunk| std::str::from_utf8(chunk).unwrap())
            .collect::<Vec<_>>()
            .join("\n");
        fs::write(
            root.join(name),
            format!("-----BEGIN {label}-----\n{lines}\n-----END {label}-----\n"),
        )
        .unwrap();
    }
    fs::write(
        root.join("ca.der"),
        include_bytes!("../src/native_services/test_tls/ca.der"),
    )
    .unwrap();
    let path = root.join("secure.mika");
    let source = include_str!("fixtures/https_query.mika");
    for (version, listener) in [
        (1, "listen_https"),
        (2, "listen_https"),
        (3, "listen_http3"),
    ] {
        let fixture = source
            .replace("listen_https", listener)
            .replace("protocol(2)", &format!("protocol({version})"))
            .replace("protocol() == 2", &format!("protocol() == {version}"));
        fs::write(&path, fixture).unwrap();
        #[allow(unused_mut)]
        let mut modes = vec!["run", "native-services"];
        #[cfg(feature = "jit")]
        modes.push("jit");
        for mode in modes {
            let output = Command::new(env!("CARGO_BIN_EXE_astra"))
                .current_dir(&root)
                .arg(mode)
                .arg(&path)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{mode}, HTTP/{version}: {output:?}"
            );
            let stdout = String::from_utf8(output.stdout).unwrap();
            assert_eq!(
                stdout.lines().collect::<Vec<_>>(),
                vec!["true"; 13],
                "{mode}, HTTP/{version}: {stdout}"
            );
        }
    }
    fs::remove_dir_all(root).unwrap();
}
