#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "astra-services-parity-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn run(&self, mode: &[&str], source: &str, id: usize) -> Output {
        let case = self.0.join(id.to_string());
        fs::create_dir(&case).unwrap();
        fs::write(case.join("main.mika"), source).unwrap();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_astra"));
        cmd.current_dir(&case).args(mode).arg("main.mika");
        let output = run_bounded(&mut cmd, &case);
        assert!(
            !case.join("parity.bin").exists(),
            "fixture leaked file in mode {mode:?}"
        );
        output
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// Capture to files instead of pipes: verbose compiler diagnostics cannot deadlock
// a child on a full pipe while the harness is polling its deadline.
fn run_bounded(cmd: &mut Command, cwd: &Path) -> Output {
    let out = cwd.join("stdout");
    let err = cwd.join("stderr");
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(File::create(&out).unwrap())
        .stderr(File::create(&err).unwrap())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return Output {
                status,
                stdout: fs::read(out).unwrap(),
                stderr: fs::read(err).unwrap(),
            };
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "command timed out: {cmd:?}; stderr: {}",
                String::from_utf8_lossy(&fs::read(err).unwrap())
            );
        }
        thread::sleep(Duration::from_millis(5));
    }
}

fn modes() -> Vec<Vec<&'static str>> {
    #[allow(unused_mut)]
    let mut modes = vec![
        vec!["run"],
        vec!["run", "--owned"],
        vec!["native-services", "--timeout-seconds", "15"],
    ];
    #[cfg(feature = "jit")]
    modes.push(vec!["jit"]);
    modes
}

const PARITY: &str = include_str!("../../../examples/native/service_composition.mika");

#[test]
fn services_produce_identical_output_on_all_backends() {
    let p = Project::new();
    let expected = concat!(
        "buffer\ntrue\ntrue\n",
        "tcp\ntrue\ntrue\ntrue\ntrue\n",
        "udp\ntrue\ntrue\ntrue\ntrue\n",
        "io\ntrue\ntrue\ntrue\ntrue\n",
        "data\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\n",
        "system\ntrue\ntrue\ntrue\ntrue\n",
    );
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(&mode, PARITY, id);
        assert!(out.status.success(), "mode {mode:?}: {out:?}");
        let stdout = String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n");
        assert_eq!(
            stdout,
            expected,
            "mode {mode:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn gateway_rejects_unknown_operations_bad_ranges_and_pure_effects() {
    let p = Project::new();
    let cases = [
        ("func main() { println(native_service(999,0,0,0,0)) }","unknown"),
        ("import { anything } from @not_a_mikasa_library\nfunc main() {}","unknown Mikasa built-in library"),
        ("import { sha256 } from native_data\nfunc main() { println(sha256(1048576,1,0,32)) }","bounds"),
        ("import { wall_ms } from native_system\nfunc Pure<int> bad() { return wall_ms() }\nfunc main() { println(bad()) }","Pure"),
    ];
    let mut id = 0;
    for mode in modes() {
        for (source, needle) in cases {
            let out = p.run(&mode, source, id);
            id += 1;
            assert!(
                !out.status.success(),
                "mode {mode:?}, unexpectedly accepted {source}: {out:?}"
            );
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(
                stderr.to_lowercase().contains(&needle.to_lowercase()),
                "mode {mode:?} expected diagnostic {needle}, got {stderr}"
            );
        }
    }
}

#[test]
fn host_standard_streams_preserve_output_and_eof() {
    let p = Project::new();
    let src = r#"
import { buffer_write_text } from native_buffer
import { stdin_read, stdout_write, stderr_write, stdout_flush, stderr_flush } from native_io
func main() {
    println(stdin_read(0,8) == 0)
    n = buffer_write_text(0,"host")
    written = stdout_write(0,n)
    err = stderr_write(0,n)
    f1 = stdout_flush()
    f2 = stderr_flush()
    println(written == n && err == n && f1 == 0 && f2 == 0)
}
"#;
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(&mode, src, id + 20);
        assert!(out.status.success(), "mode {mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\nhosttrue\n"
        );
        assert_eq!(String::from_utf8(out.stderr).unwrap(), "host");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn direct_subprocess_receives_binary_stdin() {
    let p = Project::new();
    let src = r#"
import { buffer_write_text, buffer_write_i64, buffer_set, buffer_get } from native_buffer
import { process_run_with_input, process_status, process_stdout, process_output_len, io_close } from native_io
func main() {
    n = buffer_write_text(0,"/bin/cat")
    buffer_set(128,0)
    buffer_set(129,255)
    buffer_set(130,65)
    buffer_write_i64(256,128)
    buffer_write_i64(264,3)
    child = process_run_with_input(0,n,256,3000)
    println(child > 0)
    println(process_status(child) == 0)
    println(process_output_len(child,0) == 3)
    println(process_stdout(child,0,512,3) == 3)
    println(buffer_get(512) == 0 && buffer_get(513) == 255 && buffer_get(514) == 65)
    println(io_close(child) == 0)
}
"#;
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(&mode, src, id + 30);
        assert!(out.status.success(), "mode {mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(6)
        );
    }
}

#[test]
fn reserved_quic_import_binds_a_real_endpoint_on_every_backend() {
    let p = Project::new();
    let source = r#"
import { buffer_write_text, buffer_write_i64, buffer_get } from @buffer
import { quic_client, quic_local_addr, quic_endpoint_close } from @quic

func main() {
    bind_len = buffer_write_text(0,"127.0.0.1:0")
    alpn_len = buffer_write_text(32,"mika-quic/1")
    buffer_write_i64(64,0)
    buffer_write_i64(72,bind_len)
    buffer_write_i64(80,0)
    buffer_write_i64(88,0)
    buffer_write_i64(96,32)
    buffer_write_i64(104,alpn_len)
    endpoint = quic_client(64)
    println(endpoint > 0)
    n = quic_local_addr(endpoint,128,64)
    println(n > 0)
    println(buffer_get(128))
    println(quic_endpoint_close(endpoint,0,0,0) == 0)
}
"#;
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(&mode, source, id + 100);
        assert!(out.status.success(), "mode {mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\ntrue\n49\ntrue\n"
        );
    }
}

#[test]
fn reserved_utilities_ignore_same_named_local_files_but_bare_imports_keep_working() {
    let p = Project::new();
    fs::write(
        p.0.join("grep.mika"),
        r#"pub func Vec<String> grep(text: string, pattern: string) { return ["local"] }"#,
    )
    .unwrap();
    for (module, expected) in [("@grep", "alpha"), ("grep", "local")] {
        fs::write(p.0.join("main.mika"), format!("import {{ grep }} from {module}\nfunc main() {{\n hits = grep(\"alpha\\nbeta\",\"alpha\")\n println(hits[0])\n}}\n")).unwrap();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_astra"));
        cmd.current_dir(&p.0).args(["run", "main.mika"]);
        let output = run_bounded(&mut cmd, &p.0);
        assert!(output.status.success(), "{module}: {output:?}");
        assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), expected);
    }
}

#[test]
fn managed_buffer_example_and_high_level_services() {
    let p = Project::new();
    let source = include_str!("../../../examples/native/buffer_objects.mika");
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(&mode, source, id + 200);
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(String::from_utf8(out.stdout).unwrap().replace("\r\n","\n"),
            "3\nabc\n-9223372036854775808\nba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad\n");
    }
}
#[test]
fn ergonomic_file_network_and_system_use_real_services() {
    let p = Project::new();
    let source = r#"
import { Buffer } from @buffer
import { write_file_buffer, file_open_path, file_read_into, io_close, file_unlink_path } from @io
import { tcp_listen_on, tcp_connect_to, tcp_accept, tcp_write_all_from, tcp_read_exact_into, socket_local_into, socket_close } from @tcp
import { system_platform, system_snapshot_json, system_memory_total } from @system
import { quic_client_on, quic_local_into, quic_endpoint_close } from @quic
import { http_request_url, http_header_text, http_close } from @http
func main() {
    data = Buffer::from("olá")
    println(write_file_buffer("parity.bin",data) == 4)
    file = file_open_path("parity.bin",1)
    out = Buffer::alloc(4)
    println(file_read_into(file,out) == 4)
    println(out.to_string())
    mut status = io_close(file)
    status = file_unlink_path("parity.bin")
    println(status == 0)
    listener = tcp_listen_on("127.0.0.1:0")
    adr = Buffer::alloc(64)
    count = socket_local_into(listener,adr)
    adr.truncate(count)
    client = tcp_connect_to(adr.to_string(),3000)
    peer = tcp_accept(listener,3000)
    println(tcp_write_all_from(client,data) == 4)
    println(tcp_read_exact_into(peer,out) == 4)
    println(out.to_string())
    status = socket_close(client)
    status = socket_close(peer)
    status = socket_close(listener)
    roots = Buffer::alloc(0)
    quic = quic_client_on("127.0.0.1:0","mika-quic/1",roots)
    println(quic > 0)
    addr2 = Buffer::alloc(64)
    println(quic_local_into(quic,addr2) > 0)
    status = quic_endpoint_close(quic,0,0,0)
    req = http_request_url("GET","http://127.0.0.1:8080/")
    println(req > 0)
    println(http_header_text(req,"Accept","text/plain") == 0)
    status = http_close(req)
    println(system_memory_total() > 0)
    println(system_platform().byte_len() > 0)
    println(system_snapshot_json().byte_len() > 0)
    addr2.free()
    roots.free()
    adr.free()
    out.free()
    data.free()
}
"#;
    let expected =
        "true\ntrue\nolá\ntrue\ntrue\ntrue\nolá\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\n";
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(&mode, source, id + 300);
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            expected
        );
    }
}
#[test]
fn managed_buffer_rejects_invalid_ranges_and_use_after_free() {
    let p = Project::new();
    for (id, code) in [
        "b = Buffer::alloc(3)\n println(b.get(3))",
        "b = Buffer::alloc(3)\n a = b\n b.free()\n println(a.length())",
        "b = Buffer::alloc(3)\n b.set(0,256)",
        "b = Buffer::from_bytes([255])\n println(b.to_string())",
    ]
    .into_iter()
    .enumerate()
    {
        let source = format!("import {{ Buffer }} from @buffer\nfunc main() {{\n{code}\n}}\n");
        for (j, mode) in modes().into_iter().enumerate() {
            let out = p.run(&mode, &source, 400 + id * 10 + j);
            assert!(!out.status.success(), "{mode:?}: {out:?}");
        }
    }
}

#[test]
fn managed_buffer_allocator_preserves_first_fit_after_free_and_truncate() {
    let p = Project::new();
    let source = include_str!("../../../examples/native/buffer_allocator.mika");
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(&mode, source, 450 + id);
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(14),
            "{mode:?}"
        );
    }
}

#[test]
fn expanded_managed_bank_reaches_last_byte_and_releases_it() {
    let p = Project::new();
    let source = r#"
import { Buffer } from @buffer
import { sha256 } from @data
func main() {
    b = Buffer::alloc(32505856)
    at = native_service(752,b.handle,0,0,0)
    println(at == 1048576)
    println(b.length() == 32505856)
    b.set(32505855,97)
    println(native_byte_get(33554431) == 97)
    println(sha256(33554431,1,0,32) == 32)
    println(native_byte_get(0) == 202 && native_byte_get(31) == 187)
    b.truncate(32505855)
    println(native_byte_get(33554431) == 0)
    b.free()
    println(native_byte_get(1048576) == 0)
}
"#;
    let freed = r#"
import { Buffer } from @buffer
import { sha256 } from @data
func main() {
    b = Buffer::alloc(1)
    b.set(0,99)
    b.free()
    println(sha256(1048576,1,0,32))
}
"#;
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(&mode, source, 490 + id);
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(7)
        );
        let out = p.run(&mode, freed, 495 + id);
        assert!(!out.status.success(), "{mode:?}: {out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("bounds"),
            "{out:?}"
        );
    }
}

#[test]
fn managed_document_api_handles_queries_edits_and_buffer_serialization() {
    let p = Project::new();
    let source = include_str!("../../../examples/native/easy_documents.mika");
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(&mode, source, 500 + id);
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(24)
        );
    }
}

#[test]
fn managed_compression_and_zip_use_upper_buffer_pool() {
    let p = Project::new();
    let source = include_str!("../../../examples/native/easy_compression_zip.mika");
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(&mode, source, 600 + id);
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(25)
        );
    }
}

#[test]
fn socket_classes_keep_multiple_endpoints_independent() {
    let p = Project::new();
    let source = include_str!("../../../examples/native/network_objects.mika");
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(&mode, source, id + 900);
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(20),
            "{mode:?}"
        );
    }
}

#[test]
fn record_returning_methods_do_not_write_back_an_immutable_receiver() {
    let p = Project::new();
    let source = r#"
class LocalResponse { status: int }
class LocalService {
    handle: int
    static LocalService create() { return LocalService { handle: 1 } }
    LocalResponse receive() { return LocalResponse { status: self.handle } }
    LocalService copy() { return LocalService { handle: self.handle + 1 } }
    int get() { return self.handle }
}
func main() {
    s = LocalService::create()
    println(s.receive().status == 1)
    println(s.copy().get() == 2)
    println(s.get() == 1)
    println(native_service(199,0,1,0,0) == -2)
}
"#;
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(&mode, source, id + 950);
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(4)
        );
    }
}

#[test]
fn archive_and_codec_objects_keep_independent_state() {
    let p = Project::new();
    let source = include_str!("../../../examples/native/compression_archive_classes.mika");
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(&mode, source, id + 1000);
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(50),
            "{mode:?}"
        );
    }
}

#[test]
fn event_emitters_fan_out_and_keep_independent_subscriptions() {
    let p = Project::new();
    let source = include_str!("../../../examples/native/event_objects.mika");
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(&mode, source, id + 1100);
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(24),
            "{mode:?}"
        );
    }
}

#[test]
fn platform_abi_queries_use_real_host_and_reject_other_platforms() {
    let p = Project::new();
    let source = include_str!("../../../examples/native/system_abi.mika");
    let abi = if cfg!(windows) { 1 } else { 5 };
    let expected = format!("{abi}\n{}", "true\n".repeat(11));
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(&mode, source, id);
        assert!(out.status.success(), "mode {mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            expected
        );
    }
}

#[test]
fn advanced_platform_abi_queries_use_real_host_and_reject_other_platforms() {
    let p = Project::new();
    let source = include_str!("../../../examples/native/system_abi_advanced.mika");
    let abi = if cfg!(windows) { 1 } else { 5 };
    let expected = format!("{abi}\n{}", "true\n".repeat(20));
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(&mode, source, id);
        assert!(out.status.success(), "mode {mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            expected
        );
    }
}

#[test]
fn socket_buffer_subranges_are_checked_before_real_io() {
    let p = Project::new();
    let source = include_str!("../../../examples/native/network_ranges.mika");
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(&mode, source, id + 1500);
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(20),
            "{mode:?}"
        );
    }
}
