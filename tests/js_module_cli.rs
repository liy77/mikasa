//! Runtime discovery and persistent typed module exports over the public CLI.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "mikasa-js-module-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn mikasa(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .current_dir(dir)
        .env_remove("CFORGE_TARGET")
        .env_remove("CARGO_BUILD_TARGET")
        .args(args)
        .output()
        .unwrap()
}
fn ok(out: Output) -> String {
    assert!(
        out.status.success(),
        "status={:?}\nstdout={}\nstderr={}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
}
fn installed(name: &str) -> bool {
    Command::new(name)
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success())
}
fn typescript_available() -> bool {
    if installed("bun") || installed("deno") {
        return true;
    }
    let Ok(out) = Command::new("node").arg("--version").output() else {
        return false;
    };
    let version = String::from_utf8_lossy(&out.stdout);
    let mut numbers = version.trim().trim_start_matches('v').split('.');
    let major = numbers
        .next()
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(0);
    let minor = numbers
        .next()
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(0);
    major >= 23 || major == 22 && minor >= 18
}

fn quoted(path: &Path) -> String {
    serde_json::to_string(&path.to_string_lossy().replace('\\', "/")).unwrap()
}

const MODULE: &str = r#"
let count=0;
module.exports={
 increment(n){console.log('module log');count+=n;return count;},
 current(){return count;},
 async double(n){return n*2;},
 fraction(n){return n/2;},
 hello(s){return 'hello '+s;},
 isReady(){return true;},
 nullValue(){return null;},
 undefinedValue(){},
 listValue(){return [1,2];},
 objectValue(){return {x:1};},
 big(){return 9007199254740993n;},
 bytes(){return Uint8Array.from([0,255,42]);},
 fail(){throw Error('expected module exception');},
 hang(){while(true){}},
 label:'start'
};
"#;
const TS: &str = r#"
let n:number=0;
export function increment(x:number):number { n+=x; return n; }
export default (s:string):string => "hello "+s;
"#;
const SOURCE: &str = r#"
import { JavaScript, JsModule, JsValue, require as JsRequire } from @js

func main() {
    js=JavaScript::withExecutable(__RUNTIME__)
    println(js.valid() && js.runtimeName() == __RUNTIME__)
    arg=js.evalWithArg("process.stdout.write(process.argv[1])","--not-a-flag & b",5000)
    println(arg.status()==0 && arg.stdoutText()=="--not-a-flag & b")
    println(arg.ok())
    arg.close()
    println(!arg.ok())
    calc=js.evalJson("input.a+input.b","{\"a\":20,\"b\":22}",5000)
    println(calc.status()==0 && calc.stdoutText()=="42")
    calc.close()

    module=js.require(__MODULE__,5000)
    println(module.valid() && module.runtimeName()==__RUNTIME__)
    first=module.callInt("increment","[40]",5000)
    second=module.callInt("increment","[2]",5000)
    println(first.valid() && first.asInt().unwrap()==40 && second.valid() && second.asInt().unwrap()==42)
    println(first.isNumber() && first.fitsInt() && !first.isBigInt())
    first.close()
    second.close()

    doubled=module.callInt("double","[21]",5000)
    println(doubled.valid() && doubled.asInt().unwrap()==42)
    doubled.close()
    number_value=module.callNumber("fraction","[3]",5000)
    println(number_value.status()==0 && number_value.kind()==4 && number_value.asFloat()==1.5)
    number_value.close()
    greeting=module.callString("hello","[\"mikasa\"]",5000)
    println(greeting.status()==0 && greeting.asString()=="hello mikasa")
    println(greeting.isString() && !greeting.isObject())
    greeting.close()
    ready=module.callBool("isReady","[]",5000)
    println(ready.valid() && ready.asBool().unwrap())
    println(ready.isBool())
    ready.close()
    big=module.callInt("big","[]",5000)
    println(big.valid() && big.asInt().unwrap()==9007199254740993)
    println(big.isBigInt() && big.fitsInt() && !big.isNumber())
    big.close()
    array=module.call("bytes","[]",5000)
    println(array.valid() && array.kind()==9 && array.json()=="[0,255,42]")
    println(array.isBytes() && !array.isArray())
    array.close()
    nil=module.call0("nullValue",5000)
    undef=module.call0("undefinedValue",5000)
    list=module.call0("listValue",5000)
    object=module.call0("objectValue",5000)
    println(nil.isNull() && !nil.isUndefined() && undef.isUndefined())
    println(list.isArray() && object.isObject() && !object.isArray())
    nil.close()
    undef.close()
    list.close()
    object.close()
    wrong=module.callString("current","[]",5000)
    println(!wrong.valid() && wrong.status()==-13)
    println(!wrong.isNull() && !wrong.isString() && !wrong.fitsInt())
    wrong.close()
    failed=module.call("fail","[]",5000)
    println(!failed.valid() && failed.status()==-12 && failed.error().byte_len()>0)
    failed.close()
    current=module.call0Int("current",5000)
    println(current.valid() && current.asInt().unwrap()==42)
    current.close()

    changed=module.setJson("label","\"changed\"",5000)
    println(changed.valid() && changed.asBool().unwrap())
    changed.close()
    label=module.get("label",5000)
    println(label.valid() && label.asString()=="changed")
    label.close()
    names=module.exports(5000)
    println(names.valid() && names.kind()==6)
    names.close()

    independent=js.require(__MODULE__,5000)
    zero=independent.callInt("current","[]",5000)
    println(zero.valid() && zero.asInt().unwrap()==0)
    zero.close()
    independent.close()
    deadline=module.call("hang","[]",100)
    println(deadline.status()==-8 && !module.valid())
    deadline.close()
    module.close()
    js.close()
    if __RUNTIME__ == "node" {
        selectedNode = JavaScript::node()
        println(selectedNode.valid() && selectedNode.runtimeName() == "node")
        selectedNode.close()
    } else if __RUNTIME__ == "bun" {
        selectedBun = JavaScript::bun()
        println(selectedBun.valid() && selectedBun.runtimeName() == "bun")
        selectedBun.close()
    } else {
        selectedDeno = JavaScript::deno()
        println(selectedDeno.valid() && selectedDeno.runtimeName() == "deno")
        selectedDeno.close()
    }

    automatic_module= JsRequire(__MODULE__)
    autoValue=automatic_module.callInt("current","[]",5000)
    println(automatic_module.valid() && autoValue.asInt().unwrap()==0)
    autoValue.close()
    automatic_module.close()

    ts= JsRequire(__TS__)
    tsFirst=ts.callInt("increment","[20]",5000)
    tsSecond=ts.callInt("increment","[22]",5000)
    println(ts.valid() && tsFirst.asInt().unwrap()==20 && tsSecond.asInt().unwrap()==42)
    tsFirst.close()
    tsSecond.close()
    ts.close()
    return
}
"#;
#[test]
fn real_runtime_module_protocol_across_backends() {
    if !["node", "bun", "deno"].into_iter().any(installed) {
        eprintln!("skip: none of Node/Bun/Deno is installed");
        return;
    }
    let typescript = typescript_available();
    if !typescript {
        eprintln!("skip TypeScript check: no installed runtime supports TypeScript by default");
    }
    // Cargo targets must remain outside the input project. A repeated Rust
    // emission would otherwise discover generated .rs files from dependencies.
    let generated_target = Scratch::new();
    for runtime in ["node", "bun", "deno"] {
        if !installed(runtime) {
            eprintln!("skip: {runtime} is not installed");
            continue;
        }
        let dir = Scratch::new();
        fs::write(dir.0.join("counter file.cjs"), MODULE).unwrap();
        fs::write(dir.0.join("calc file.ts"), TS).unwrap();
        fs::write(
            dir.0.join("properties.kson"),
            "name='mikasa_js_module'\nversion='0.1.0'\nedition=2021\n",
        )
        .unwrap();
        let base = if typescript {
            SOURCE.to_owned()
        } else {
            format!(
                "{}    return\n}}\n",
                &SOURCE[..SOURCE
                    .find("    ts= JsRequire(__TS__)")
                    .expect("TS fixture marker")]
            )
        };
        let source = base
            .replace("__RUNTIME__", &format!("\"{runtime}\""))
            .replace("__MODULE__", &quoted(&dir.0.join("counter file.cjs")))
            .replace("__TS__", &quoted(&dir.0.join("calc file.ts")));
        fs::write(dir.0.join("main.mika"), source).unwrap();
        ok(mikasa(&dir.0, &["check", "main.mika"]));
        let expected = "true\n".repeat(if typescript { 32 } else { 31 });
        let check = |out: Output| assert_eq!(ok(out), expected, "{runtime}");
        check(mikasa(&dir.0, &["run", "--backend", "vm"]));
        check(mikasa(&dir.0, &["run", "--backend", "vm", "--owned"]));
        #[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
        check(mikasa(&dir.0, &["run", "--services"]));
        #[cfg(feature = "jit")]
        check(mikasa(&dir.0, &["run", "--backend", "jit"]));
        ok(mikasa(&dir.0, &["build", "--backend", "rust"]));
        check(
            Command::new("cargo")
                .args(["run", "--offline", "--quiet"])
                .current_dir(dir.0.join("dist/rust"))
                .env_remove("CARGO_BUILD_TARGET")
                .env("CARGO_NET_OFFLINE", "true")
                .env("CARGO_TARGET_DIR", &generated_target.0)
                .output()
                .unwrap(),
        );
    }
}

#[test]
fn real_node_api_addon_when_fixture_was_built() {
    let Ok(path) = std::env::var("MIKASA_NODE_ADDON_FIXTURE") else {
        eprintln!("skip: set MIKASA_NODE_ADDON_FIXTURE to built addon");
        return;
    };
    if !installed("node") {
        return;
    }
    let dir = Scratch::new();
    let code = r#"
import { JavaScript } from @js
func main() {
    js=JavaScript::withExecutable("node")
    addon=js.require(__ADDON__,5000)
    println(addon.valid())
    sum=addon.callInt("add","[20,22]",5000)
    println(sum.valid() && sum.asInt().unwrap()==42)
    a=addon.callInt("increment","[40]",5000)
    b=addon.callInt("increment","[2]",5000)
    println(a.valid() && a.asInt().unwrap()==40 && b.valid() && b.asInt().unwrap()==42)
    bad=addon.callInt("increment","[\"bad\"]",5000)
    current=addon.callInt("current","[]",5000)
    println(bad.status()==-12 && current.asInt().unwrap()==42)
    sum.close()
    a.close()
    b.close()
    bad.close()
    current.close()
    addon.close()
    js.close()
    return
}
"#
    .replace("__ADDON__", &quoted(Path::new(&path)));
    fs::write(dir.0.join("main.mika"), code).unwrap();
    fs::write(
        dir.0.join("properties.kson"),
        "name='mikasa_js_addon'\nversion='0.1.0'\nedition=2021\n",
    )
    .unwrap();
    let check = |out| assert_eq!(ok(out), "true\n".repeat(4));
    check(mikasa(&dir.0, &["run", "--backend", "vm"]));
    check(mikasa(&dir.0, &["run", "--backend", "vm", "--owned"]));
    #[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
    check(mikasa(&dir.0, &["run", "--services"]));
    #[cfg(feature = "jit")]
    check(mikasa(&dir.0, &["run", "--backend", "jit"]));
    ok(mikasa(&dir.0, &["build", "--backend", "rust"]));
    check(
        Command::new("cargo")
            .args(["run", "--offline", "--quiet"])
            .current_dir(dir.0.join("dist/rust"))
            .env_remove("CARGO_BUILD_TARGET")
            .env("CARGO_NET_OFFLINE", "true")
            .env("CARGO_TARGET_DIR", dir.0.join("rust-target"))
            .output()
            .unwrap(),
    );
}

#[test]
fn relative_module_path_and_child_cwd_are_the_same_through_rust_launcher() {
    if !["node", "bun", "deno"].into_iter().any(installed) {
        eprintln!("skip: no JavaScript runtime installed");
        return;
    }
    let dir = Scratch::new();
    let target = Scratch::new();
    fs::write(
        dir.0.join("properties.kson"),
        "name='js_relative_root'\nversion='0.1.0'\nedition=2021\n",
    )
    .unwrap();
    fs::write(dir.0.join("relative-data.txt"), "42").unwrap();
    fs::write(dir.0.join("arquivo.js"), "module.exports={value(){return Number(require('node:fs').readFileSync('relative-data.txt','utf8'))}};").unwrap();
    fs::write(
        dir.0.join("main.mika"),
        r#"
import { require as JsRequire } from @js
func main() {
    module = JsRequire("arquivo.js")
    result = module.callInt("value","[]",5000)
    println(result.asInt().unwrap())
    result.close()
    module.close()
    return
}
"#,
    )
    .unwrap();
    assert_eq!(ok(mikasa(&dir.0, &["run", "--backend", "vm"])), "42\n");
    #[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
    assert_eq!(ok(mikasa(&dir.0, &["run", "--services"])), "42\n");
    let out = ok(Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .current_dir(&dir.0)
        .env_remove("CFORGE_TARGET")
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_NET_OFFLINE", "true")
        .env("CARGO_TARGET_DIR", &target.0)
        .args(["run", "--backend", "rust"])
        .output()
        .unwrap());
    assert!(out.ends_with("42\n"), "{out}");
}
