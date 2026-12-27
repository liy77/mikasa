#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{env, fs, path::PathBuf, process::Command};

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// The local fixture reports argv and returns a nonzero code as a real process.
// No Docker daemon, external image, network, shell, or destructive operation.
#[test]
fn container_facade_executes_explicit_argv_on_astra_and_rust() {
    let dir = Scratch(env::temp_dir().join(format!("mikasa-container-cli-{}", std::process::id())));
    fs::create_dir(&dir.0).unwrap();
    let probe = dir.0.join("container-probe.exe");
    fs::write(dir.0.join("probe.rs"), r#"
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--version") => println!("fixture 1"),
        Some("ps") if args == ["ps", "--all"] => println!("list"),
        Some("pause") if args == ["pause", "--", "demo"] => println!("pause"),
        Some("unpause") if args == ["unpause", "--", "demo"] => println!("unpause"),
        Some("network") if args == ["network", "ls"] => println!("networks"),
        Some("volume") if args == ["volume", "ls"] => println!("volumes"),
        Some("inspect") if args == ["inspect", "--", "space ; & | $(not a shell)"] => println!("exact argv"),
        Some("fail") => { eprintln!("error text"); std::process::exit(7); },
        Some("wait") => std::thread::sleep(std::time::Duration::from_secs(1)),
        Some("binary") => std::io::Write::write_all(&mut std::io::stdout(), &[0xff, 0]).unwrap(),
        _ => std::process::exit(99),
    }
}
"#).unwrap();
    let compiled = Command::new("rustc")
        .arg(dir.0.join("probe.rs"))
        .arg("-o")
        .arg(&probe)
        .output()
        .unwrap();
    assert!(compiled.status.success(), "{compiled:?}");
    let path = probe.to_string_lossy().replace('\\', "/");
    let source = r#"
import { ContainerEngine, ContainerCommand, ContainerResult } from @container

func main() {
    engine = ContainerEngine::open("__PROBE__")
    println(engine.valid())
    ver = engine.version(5000)
    println(ver.valid() && ver.status() == 0 && ver.stdout_len() >= 9)
    bytes = ver.stdout_chunk(0,7)
    println(bytes.len() == 7 && bytes[0] == 102 && ver.stdout_text() != "")
    println(ver.close() == 0 && !ver.valid())
    listed = engine.all_containers(5000)
    println(listed.valid() && listed.status() == 0 && listed.stdout_len() >= 5)
    listed.close()
    inspected = engine.inspect("space ; & | $(not a shell)",5000)
    println(inspected.valid() && inspected.status() == 0 && inspected.stdout_len() >= 11)
    inspected.close()
    command = engine.command("fail")
    println(command.status() == 0)
    failed = command.run(5000)
    println(failed.valid() && failed.status() == 7 && failed.stderr_len() >= 11)
    err = failed.stderr_chunk(0,5)
    println(err.len() == 5 && err[0] == 101 && failed.stderr_text() != "")
    failed.close()
    println(command.close() == 0 && command.status() == -7)
    slow = engine.command("wait")
    timed = slow.run(5)
    println(!timed.valid() && timed.status() == -8)
    slow.close()
    invalid = engine.inspect("",5000)
    println(!invalid.valid() && invalid.status() == -1)
    binary = engine.command("binary")
    output = binary.run(5000)
    data = output.stdout_chunk(0,2)
    println(output.valid() && output.stdout_len() == 2 && output.stdout_text() == "" && data[0] == 255 && data[1] == 0)
    output.close()
    binary.close()
    paused = engine.pause("demo",5000)
    println(paused.valid() && paused.status()==0)
    paused.close()
    resumed = engine.unpause("demo",5000)
    println(resumed.valid() && resumed.status()==0)
    resumed.close()
    networks = engine.networks(5000)
    println(networks.valid() && networks.status()==0)
    networks.close()
    volumes = engine.volumes(5000)
    println(volumes.valid() && volumes.status()==0)
    volumes.close()
    println(engine.close() == 0 && !engine.valid())
    return
}
"#
    .replace("__PROBE__", &path);
    fs::write(dir.0.join("main.mika"), source).unwrap();
    fs::write(
        dir.0.join("properties.kson"),
        "name = 'container_cli_fixture'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    let exe = env!("CARGO_BIN_EXE_mikasa");
    let expected = "true\n".repeat(18);
    #[allow(unused_mut)]
    let mut routes: Vec<&[&str]> = vec![
        &["vm", "run"],
        &["vm", "run", "--owned"],
        &["vm", "native-services"],
    ];
    #[cfg(feature = "jit")]
    routes.push(&["jit"]);
    for route in routes {
        let out = Command::new(exe)
            .current_dir(&dir.0)
            .args(route)
            .arg("main.mika")
            .output()
            .unwrap();
        assert!(out.status.success(), "{route:?}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            expected,
            "{route:?}"
        );
    }
    // The Rust emitter's explicit legacy build invocation is updated when the
    // CLI's native-default work lands; this fixture is identical on each route.
    let emitted = Command::new(exe)
        .current_dir(&dir.0)
        .env("CARGO_NET_OFFLINE", "true")
        .env_remove("CFORGE_TARGET")
        .env_remove("CARGO_BUILD_TARGET")
        .args(["build", "--backend", "rust", "main.mika"])
        .output()
        .unwrap();
    assert!(emitted.status.success(), "{emitted:?}");
    let out = Command::new("cargo")
        .current_dir(dir.0.join("dist/rust"))
        .args(["run", "--offline", "--quiet"])
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", dir.0.join("rust-target"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        expected
    );
}

#[test]
fn typed_container_plan_secure_flags_config_and_lifecycle_reach_real_argv_without_daemon() {
    let dir =
        Scratch(env::temp_dir().join(format!("mikasa-container-plan-{}", std::process::id())));
    fs::create_dir(&dir.0).unwrap();
    let probe = dir.0.join("probe.exe");
    fs::write(dir.0.join("probe.rs"),r#"
fn main(){
  let a:Vec<String>=std::env::args().skip(1).collect();
  match a.first().map(String::as_str){
    Some("run")=>{
      let expected=["run","--name","demo","--pull","never","--network","bridge","--read-only","--cap-drop=ALL","--security-opt=no-new-privileges","--user","1000:1000","--memory","128m","--memory-swap","128m","--cpus","0.500","--pids-limit","64","--tmpfs","/tmp:rw,nosuid,noexec,nodev,size=8m,mode=1777","--detach","--env","EXAMPLE=space ; $(not a shell)","--mount","type=volume,source=cache,target=/cache","--mount","type=bind,source=/tmp/project,target=/data,readonly","--","alpine:3.20","--privileged"];
      assert_eq!(a,expected);
      println!("argv-ok");
    }
    Some("logs")=>{assert_eq!(a,["logs","--tail","250","--","demo"]);println!("logs-ok");}
    Some("stats")=>{assert_eq!(a,["stats","--no-stream","--","demo"]);println!("stats-ok");}
    _=>panic!("unexpected engine execution: {a:?}")
  }
}
"#).unwrap();
    let compiled = Command::new("rustc")
        .arg(dir.0.join("probe.rs"))
        .arg("-o")
        .arg(&probe)
        .output()
        .unwrap();
    assert!(compiled.status.success(), "{compiled:?}");
    let path = probe.to_string_lossy().replace('\\', "/");
    let source=r#"
import { ContainerPlan, ContainerEngine } from @containers
func main() {
    plan = ContainerPlan::linux("alpine:3.20","demo")
    println(plan.status() == 0)
    println(plan.memory_mib(128) == 0 && plan.cpu_milli(500) == 0)
    println(plan.pids_limit(64) == 0 && plan.user(1000,1000) == 0)
    println(plan.tmp_mib(8) == 0 && plan.network("bridge") == 0)
    println(plan.detached(true) == 0 && plan.pull_policy("never") == 0)
    println(plan.env("EXAMPLE","space ; $(not a shell)") == 0)
    println(plan.bind_read_only("/tmp/project","/data") == 0)
    println(plan.volume_read_write("cache","/cache") == 0)
    println(plan.command_arg("--privileged") == 0)
    count = plan.arg_count()
    println(count > 20 && plan.arg_at(0) == "run" && plan.arg_at(count-1) == "--privileged")
    result = plan.run("__PROBE__",5000)
    println(result.valid() && result.status()==0 && result.stdout_len()>0)
    result.close()
    println(plan.close()==0 && plan.status()==-7)
    config = ContainerPlan::from_json("{\"image\":\"alpine:3.20\",\"name\":\"demo\",\"memory_mib\":128,\"cpu_milli\":500,\"pids\":64,\"uid\":1000,\"gid\":1000,\"tmp_mib\":8,\"network\":\"bridge\",\"detached\":true,\"env\":{\"EXAMPLE\":\"space ; $(not a shell)\"},\"mounts\":[{\"kind\":\"bind\",\"source\":\"/tmp/project\",\"target\":\"/data\",\"read_only\":true},{\"kind\":\"volume\",\"source\":\"cache\",\"target\":\"/cache\",\"read_only\":false}],\"args\":[\"--privileged\"]}")
    println(config.status()==0)
    copy = config.run("__PROBE__",5000)
    println(copy.valid() && copy.status()==0)
    copy.close()
    config.close()
    bad = ContainerPlan::linux("alpine:3.20","bad")
    println(bad.network("host") == -1 && bad.status() == -1)
    refused = bad.run("__PROBE__",5000)
    println(!refused.valid() && refused.status()==-1)
    bad.close()
    rejected = ContainerPlan::from_json("{\"image\":\"alpine\",\"name\":\"bad\",\"privileged\":true}")
    println(rejected.status()==-1)
    safe = ContainerPlan::linux("alpine:3.20","safe")
    println(safe.bind_read_only("/var/run/docker.sock","/data")==-1 && safe.status()==-1)
    safe.close()
    engine = ContainerEngine::open("__PROBE__")
    logs = engine.logs_tail("demo",250,5000)
    println(logs.valid() && logs.status()==0)
    logs.close()
    stats = engine.stats("demo",5000)
    println(stats.valid() && stats.status()==0)
    stats.close()
    _closed = engine.close()
}
"#.replace("__PROBE__",&path);
    fs::write(dir.0.join("main.mika"), source).unwrap();
    fs::write(
        dir.0.join("properties.kson"),
        "name = 'container_plan_fixture'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    let exe = env!("CARGO_BIN_EXE_mikasa");
    let expected = "true\n".repeat(20);
    #[allow(unused_mut)]
    let mut routes: Vec<&[&str]> = vec![
        &["vm", "run"],
        &["vm", "run", "--owned"],
        &["vm", "native-services"],
    ];
    #[cfg(feature = "jit")]
    routes.push(&["jit"]);
    for route in routes {
        let out = Command::new(exe)
            .current_dir(&dir.0)
            .args(route)
            .arg("main.mika")
            .output()
            .unwrap();
        assert!(out.status.success(), "{route:?}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            expected,
            "{route:?}: {out:?}"
        );
    }
    let emitted = Command::new(exe)
        .current_dir(&dir.0)
        .env("CARGO_NET_OFFLINE", "true")
        .env_remove("CFORGE_TARGET")
        .env_remove("CARGO_BUILD_TARGET")
        .args(["build", "--backend", "rust", "main.mika"])
        .output()
        .unwrap();
    assert!(emitted.status.success(), "{emitted:?}");
    let out = Command::new("cargo")
        .current_dir(dir.0.join("dist/rust"))
        .args(["run", "--offline", "--quiet"])
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", dir.0.join("rust-target"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        expected,
        "{out:?}"
    );
}

#[test]
fn typed_stats_inspection_and_runtime_update_use_real_structured_argv() {
    let dir =
        Scratch(env::temp_dir().join(format!("mikasa-container-metrics-{}", std::process::id())));
    fs::create_dir(&dir.0).unwrap();
    let probe = dir.0.join("probe.exe");
    fs::write(dir.0.join("probe.rs"),r##"
fn main(){
    let a:Vec<String>=std::env::args().skip(1).collect();
    let name=a.last().map(String::as_str).unwrap_or("");
    match a.first().map(String::as_str){
        Some("stats")=>{
            assert_eq!(a,["stats","--no-stream","--format","json","--",name]);
            match name {
                "docker"=>println!("{}",r#"{"MemUsage":"2.5MiB / 1GiB","CPUPerc":"120.25%","PIDs":"7","MemPerc":"0.25%","NetIO":"1.2kB / 0B","BlockIO":"0B / 1MB"}"#),
                "podman"=>println!("{}",r#"[{"mem_usage":"3.092 MB / 16.7 GB","cpu_percent":"--","pids":"2","mem_percent":"0.02%","netio":"-- / --","blocki":"-- / --"}]"#),
                "podman-current"=>println!("{}",r#"[{"mem_usage":"3.092 MB / 16.7 GB","cpu_percent":"--","pids":"2","mem_percent":"0.02%","net_io":"1.2kB / 3kB","block_io":"4kB / 2MB"}]"#),
                "bad"=>println!("{}",r#"[{},{}]"#),
                "failed"=>std::process::exit(17),
                "large"=>println!("{}","x".repeat(65537)),
                _=>panic!("unexpected target")
            }
        }
        Some("inspect")=>{
            assert_eq!(a,["inspect","--type","container","--","docker"]);
            println!("{}",r#"[{"HostConfig":{"Memory":268435456,"MemorySwap":536870912,"NanoCpus":500000000,"PidsLimit":32,"RestartPolicy":{"Name":"on-failure","MaximumRetryCount":2}},"State":{"Running":true,"Pid":123,"ExitCode":0}}]"#);
        }
        Some("update")=>{
            if name=="failed"{std::process::exit(19)}
            if a[1]=="--restart"{
                assert_eq!(a,["update","--restart","on-failure:5","--","docker"]);
            }else{
                assert_eq!(a,["update","--cpus","0.250","--memory","134217728","--memory-swap","268435456","--pids-limit","32","--","docker"]);
            }
            println!("ok");
        }
        _=>panic!("unexpected invocation: {a:?}")
    }
}
"##).unwrap();
    let compiled = Command::new("rustc")
        .arg(dir.0.join("probe.rs"))
        .arg("-o")
        .arg(&probe)
        .output()
        .unwrap();
    assert!(compiled.status.success(), "{compiled:?}");
    let path = probe.to_string_lossy().replace('\\', "/");
    let source = r#"
import { ContainerEngine, ContainerStats, ContainerInspect } from @containers
func main() {
    engine = ContainerEngine::open("__PROBE__")
    s = engine.sample("docker",5000)
    println(s.valid() && s.status()==0)
    println(s.memory_used_bytes()==2621440 && s.memory_limit_bytes()==1073741824)
    println(s.cpu_milli_percent()==120250 && s.memory_milli_percent()==250)
    println(s.pids()==7 && s.network_received_bytes()==1200 && s.network_sent_bytes()==0)
    println(s.block_read_bytes()==0 && s.block_written_bytes()==1000000)
    p = engine.sample("podman",5000)
    println(p.valid() && p.memory_used_bytes()==3092000 && p.memory_limit_bytes()==16700000000)
    println(p.cpu_milli_percent()==-1 && p.pids()==2 && p.network_received_bytes()==-1)
    println(p.network_sent_bytes()==-1 && p.block_read_bytes()==-1 && p.block_written_bytes()==-1)
    current = engine.sample("podman-current",5000)
    println(current.valid() && current.memory_used_bytes()==3092000 && current.memory_limit_bytes()==16700000000 && current.pids()==2)
    println(current.network_received_bytes()==1200 && current.network_sent_bytes()==3000)
    println(current.block_read_bytes()==4000 && current.block_written_bytes()==2000000)
    bad = engine.sample("bad",5000)
    println(!bad.valid() && bad.memory_used_bytes()==-1)
    failed = engine.sample("failed",5000)
    println(!failed.valid() && failed.status()==17)
    oversized = engine.sample("large",5000)
    println(!oversized.valid() && oversized.status()==-9)
    blocked = engine.sample("--all",5000)
    println(!blocked.valid() && blocked.status()==-1)
    i = engine.inspect_resources("docker",5000)
    println(i.valid() && i.memory_limit_bytes()==268435456 && i.memory_swap_limit_bytes()==536870912)
    println(i.cpu_milli()==500 && i.pids_limit()==32 && i.running_state()==1)
    println(i.pid()==123 && i.exit_code()==0 && i.restart_mode()==1 && i.restart_max_retries()==2)
    updated = engine.update_resources("docker",250,128,256,32,5000)
    println(updated.valid() && updated.status()==0)
    updated.close()
    restart = engine.set_restart_policy("docker","on-failure",5,5000)
    println(restart.valid() && restart.status()==0)
    restart.close()
    rejects = engine.update_resources("docker",250,128,64,32,5000)
    println(!rejects.valid() && rejects.status()==-1)
    rejects.close()
    policy = engine.set_restart_policy("docker","always",5,5000)
    println(!policy.valid() && policy.status()==-1)
    policy.close()
    refused = engine.update_resources("failed",250,128,256,32,5000)
    println(refused.valid() && refused.status()==19)
    refused.close()
    _closed = engine.close()
}
"#
    .replace("__PROBE__", &path);
    fs::write(dir.0.join("main.mika"), source).unwrap();
    fs::write(
        dir.0.join("properties.kson"),
        "name = 'container_metrics_fixture'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    let exe = env!("CARGO_BIN_EXE_mikasa");
    let expected = "true\n".repeat(23);
    #[allow(unused_mut)]
    let mut routes: Vec<&[&str]> = vec![
        &["vm", "run"],
        &["vm", "run", "--owned"],
        &["vm", "native-services"],
    ];
    #[cfg(feature = "jit")]
    routes.push(&["jit"]);
    for route in routes {
        let out = Command::new(exe)
            .current_dir(&dir.0)
            .args(route)
            .arg("main.mika")
            .output()
            .unwrap();
        assert!(out.status.success(), "{route:?}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            expected,
            "{route:?}: {out:?}"
        );
    }
    let emitted = Command::new(exe)
        .current_dir(&dir.0)
        .env("CARGO_NET_OFFLINE", "true")
        .env_remove("CFORGE_TARGET")
        .env_remove("CARGO_BUILD_TARGET")
        .args(["build", "--backend", "rust", "main.mika"])
        .output()
        .unwrap();
    assert!(emitted.status.success(), "{emitted:?}");
    let out = Command::new("cargo")
        .current_dir(dir.0.join("dist/rust"))
        .args(["run", "--offline", "--quiet"])
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", dir.0.join("rust-target"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        expected,
        "{out:?}"
    );
}
