// Shared JS runtime resolver and persistent module protocol host.
mod __mikasa_js_host {
    use super::__mikasa_host_process::{
        capture_spec, resolve_executable, CapturedProcess, ProcessSpec,
    };
    use serde_json::{json, Value};
    use std::{
        collections::BTreeMap,
        fs,
        io::{self, BufRead, BufReader, Read, Write},
        path::{Path, PathBuf},
        process::{Child, Command, Stdio},
        sync::{
            atomic::{AtomicU64, Ordering},
            mpsc, Arc, Mutex,
        },
        thread,
        time::Duration,
    };
    pub const INVALID: i64 = -1;
    pub const NOT_FOUND: i64 = -2;
    pub const IO: i64 = -5;
    pub const BAD_HANDLE: i64 = -7;
    pub const TIMEOUT: i64 = -8;
    pub const LIMIT: i64 = -9;
    pub const ENCODING: i64 = -10;
    pub const EXCEPTION: i64 = -12;
    pub const TYPE: i64 = -13;
    const MAX_FRAME: usize = 65536;
    const MAX_LIVE: usize = 1024;
    const MAX_SESSIONS: usize = 32;
    const MAX_CAPTURE: usize = 32 * 1024 * 1024;
    static NEXT_DIR: AtomicU64 = AtomicU64::new(0);
    const WORKER: &str = r###"
import process from 'node:process';
import { Buffer } from 'node:buffer';
import {createRequire} from 'node:module';
import {pathToFileURL} from 'node:url';
import {createInterface} from 'node:readline';
import {format} from 'node:util';
const write=process.stdout.write.bind(process.stdout);
const log=process.stderr.write.bind(process.stderr);
process.stdout.write=(...args)=>log(...args);
// Bun's console uses a native writer, not process.stdout.write.
for(const level of ['log','info','debug','warn','error','dir','trace']) console[level]=(...args)=>log(format(...args)+'\n');
const send=x=>write(JSON.stringify(x)+'\n');
const error=e=>String(e?.stack||e?.message||e).slice(0,4096);
const path=process.argv[2],runtime=process.argv[3],load=createRequire(import.meta.url);
let owner,esm=false;
try{
 const ext=path.toLowerCase().split('.').pop();
 if(ext==='mjs'||ext==='mts'||(runtime==='deno'&&['js','ts','jsx','tsx'].includes(ext))){
   owner=await import(pathToFileURL(path).href);esm=true;
 }else{
   try{owner=load(path);}catch(e){
     if(e?.code!=='ERR_REQUIRE_ESM'&&e?.code!=='ERR_REQUIRE_ASYNC_MODULE')throw e;
     owner=await import(pathToFileURL(path).href);esm=true;
   }
 }
 send({id:0,ok:true});
}catch(e){send({id:0,ok:false,error:error(e)});process.exit(1);}
const own=(n)=>owner!=null&&(typeof owner==='object'||typeof owner==='function')&&Object.prototype.hasOwnProperty.call(owner,n);
function get(n){if(own(n))return owner[n];if(n==='default'&&!esm)return owner;throw Error('No export named '+n);}
function exportsList(){
 let names=owner!=null&&(typeof owner==='object'||typeof owner==='function')?Object.keys(owner):[];
 if(!esm&&!names.includes('default'))names=['default',...names];
 return names.map(name=>{if(name==='default'&&!own(name))return{name,type:typeof owner};
   const d=Object.getOwnPropertyDescriptor(owner,name);return{name,type:d&&'value'in d?typeof d.value:'accessor'};});
}
function encode(v){
 if(v===undefined)return{kind:0,value:null};
 if(v===null)return{kind:1,value:null};
 if(typeof v==='boolean')return{kind:2,value:v};
 if(typeof v==='number'){if(!Number.isFinite(v))throw Error('Non-finite number');return{kind:Number.isSafeInteger(v)?3:4,value:v};}
 if(typeof v==='string')return{kind:5,value:v};
 if(typeof v==='bigint')return{kind:8,value:String(v)};
 if(v instanceof Uint8Array)return{kind:9,value:Array.from(v)};
 if(typeof v==='object'){
   const serialized=JSON.stringify(v,(_k,item)=>{
     if(item===undefined||['function','symbol','bigint'].includes(typeof item)||
       typeof item==='number'&&!Number.isFinite(item))throw Error('Unsupported nested JSON value');
     return item;});
   const parsed=JSON.parse(serialized);if(parsed===null||typeof parsed!=="object")return encode(parsed);return{kind:Array.isArray(parsed)?6:7,value:parsed};
 }
 throw Error('Functions and symbols cannot be copied; call the export instead');
}
for await(const line of createInterface({input:process.stdin,crlfDelay:Infinity})){
 let id=-1;
 try{
   const req=JSON.parse(line);id=req.id;const{op,name,args}=req;let out;
   if(op===0){const f=get(name);if(typeof f!=='function'||!Array.isArray(args))throw Error('Expected callable export and JSON array');out=await Reflect.apply(f,owner,args);}
   else if(op===1)out=await get(name);
   else if(op===2)out=exportsList();
   else if(op===3){if(esm||!own(name)||!Reflect.set(owner,name,args))throw Error('Export is read-only or missing');out=true;}
   else throw Error('Unknown module operation');
   const response=JSON.stringify({id,ok:true,...encode(out)});
   if(Buffer.byteLength(response,'utf8')>65536)throw Error('Value exceeds 64 KiB frame');
   write(response+'\n');
 }catch(e){send({id,ok:false,error:error(e)});}
}
process.exit(0);
"###;
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Kind {
        Node,
        Bun,
        Deno,
    }
    impl Kind {
        fn name(self) -> &'static str {
            match self {
                Self::Node => "node",
                Self::Bun => "bun",
                Self::Deno => "deno",
            }
        }
        fn parse(name: &str) -> Option<Self> {
            match name.trim_end_matches(".exe") {
                "node" => Some(Self::Node),
                "bun" => Some(Self::Bun),
                "deno" => Some(Self::Deno),
                _ => None,
            }
        }
    }
    #[derive(Clone)]
    struct Runtime {
        kind: Kind,
        path: String,
    }
    fn launch_root() -> Option<PathBuf> {
        // Mikasa's Rust launcher supplies its validated project cwd. A program
        // executed directly (e.g. cargo run) uses its actual cwd instead.
        std::env::var_os("MIKASA_RUN_ROOT")
            .map(PathBuf::from)
            .filter(|root| root.is_absolute() && root.is_dir())
    }
    fn absolute_file(p: &Path) -> Result<PathBuf, i64> {
        let p = if p.is_absolute() {
            p.to_owned()
        } else if let Some(root) = launch_root() {
            root.join(p)
        } else {
            std::path::absolute(p).map_err(|_| INVALID)?
        };
        if !p.is_file() {
            return Err(NOT_FOUND);
        }
        Ok(p)
    }
    fn resolve(name: &str, explicit: Option<Kind>) -> Result<Runtime, i64> {
        if name.is_empty() || name.len() > 4096 || name.contains('\0') {
            return Err(INVALID);
        }
        let path = Path::new(name);
        let leaf = path.file_name().and_then(|s| s.to_str()).ok_or(INVALID)?;
        let inferred = Kind::parse(&leaf.to_ascii_lowercase());
        let kind = explicit.or(inferred).ok_or(INVALID)?;
        let choice = if path.is_absolute() {
            if cfg!(windows)
                && !path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            {
                return Err(INVALID);
            }
            name.to_owned()
        } else {
            // JS accepts only named runtime executables, not arbitrary bare commands.
            if path.file_name() != Some(path.as_os_str()) || inferred != Some(kind) {
                return Err(INVALID);
            }
            if cfg!(windows) {
                format!("{}.exe", kind.name())
            } else {
                kind.name().to_owned()
            }
        };
        let path = resolve_executable(&choice, std::env::var_os("PATH").as_deref())?;
        Ok(Runtime { kind, path })
    }
    fn default_runtime(path: &Path) -> Result<Runtime, i64> {
        let ts = path.extension().and_then(|v| v.to_str()).is_some_and(|v| {
            matches!(
                v.to_ascii_lowercase().as_str(),
                "ts" | "mts" | "cts" | "tsx"
            )
        });
        let order = if ts {
            ["bun", "deno", "node"]
        } else {
            ["node", "bun", "deno"]
        };
        order
            .into_iter()
            .find_map(|v| resolve(v, None).ok())
            .ok_or(NOT_FOUND)
    }
    fn argv(runtime: &Runtime, mode: i64, script: &str, arg: &str) -> Result<Vec<String>, i64> {
        if script.len() > 32768 || arg.len() > 32768 {
            return Err(LIMIT);
        }
        if script.contains('\0') || arg.contains('\0') {
            return Err(INVALID);
        }
        let mut a = vec![runtime.path.clone()];
        if mode == 2 {
            let p = absolute_file(Path::new(script))?
                .into_os_string()
                .into_string()
                .map_err(|_| ENCODING)?;
            match runtime.kind {
                Kind::Node => a.extend(["--".into(), p, arg.into()]),
                Kind::Bun => a.extend([
                    "--no-install".into(),
                    "run".into(),
                    p,
                    "--".into(),
                    arg.into(),
                ]),
                Kind::Deno => a.extend([
                    "run".into(),
                    "--no-prompt".into(),
                    "--cached-only".into(),
                    "--no-remote".into(),
                    "--allow-read".into(),
                    p,
                    arg.into(),
                ]),
            }
        } else {
            let mut code = if mode == 3 {
                if script.len() > 32000 {
                    return Err(LIMIT);
                }
                format!("const input=JSON.parse(require('node:fs').readFileSync(0,'utf8'));const result=({script});process.stdout.write(JSON.stringify(result));")
            } else {
                script.to_owned()
            };
            match runtime.kind {
                Kind::Node => a.extend(["--eval".into(), code]),
                Kind::Bun => a.extend(["--no-install".into(), "--eval".into(), code]),
                Kind::Deno => {
                    code=format!("import {{createRequire as __createRequire}} from 'node:module';import __p from 'node:process';import {{pathToFileURL as __url}} from 'node:url';import {{join as __join}} from 'node:path';globalThis.require=__createRequire(__url(__join(Deno.cwd(),'.mikasa-eval.cjs')));globalThis.process=__p;__p.argv=[Deno.execPath(),...Deno.args];\n{code}");
                    a.extend([
                        "eval".into(),
                        "--cached-only".into(),
                        "--no-remote".into(),
                        code,
                    ])
                }
            }
            if mode == 1 {
                a.push("--".into());
                a.push(arg.into());
            }
        }
        Ok(a)
    }
    struct WorkDir(PathBuf);
    impl WorkDir {
        fn new() -> Result<Self, i64> {
            for _ in 0..32 {
                let p = std::env::temp_dir().join(format!(
                    "mikasa-js-{}-{}",
                    std::process::id(),
                    NEXT_DIR.fetch_add(1, Ordering::Relaxed)
                ));
                #[cfg_attr(not(unix), allow(unused_mut))]
                let mut b = fs::DirBuilder::new();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    b.mode(0o700);
                }
                match b.create(&p) {
                    Ok(()) => return Ok(Self(p)),
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(_) => return Err(IO),
                }
            }
            Err(LIMIT)
        }
    }
    impl Drop for WorkDir {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.0.join("worker.mjs"));
            let _ = fs::remove_dir(&self.0);
        }
    }
    fn read_line(input: &mut impl BufRead) -> Result<Vec<u8>, i64> {
        let mut line = Vec::new();
        loop {
            let bytes = input.fill_buf().map_err(|_| IO)?;
            if bytes.is_empty() {
                return Err(IO);
            }
            let n = bytes
                .iter()
                .position(|b| *b == b'\n')
                .map_or(bytes.len(), |i| i + 1);
            if line.len() + n > MAX_FRAME + 1 {
                return Err(IO);
            }
            let finished = bytes[n - 1] == b'\n';
            line.extend_from_slice(&bytes[..n]);
            input.consume(n);
            if finished {
                return Ok(line);
            }
        }
    }
    struct Session {
        child: Child,
        sender: Option<mpsc::SyncSender<Vec<u8>>>,
        responses: mpsc::Receiver<Result<Vec<u8>, i64>>,
        stderr: Arc<Mutex<Vec<u8>>>,
        _work: WorkDir,
        next: u64,
    }
    impl Drop for Session {
        fn drop(&mut self) {
            self.sender.take();
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
    impl Session {
        fn new(runtime: &Runtime, path: &Path, timeout: i64) -> Result<Self, (i64, String)> {
            let work = WorkDir::new().map_err(|c| (c, "Cannot allocate JS worker".into()))?;
            let script = work.0.join("worker.mjs");
            fs::write(&script, WORKER).map_err(|_| (IO, "Cannot write JS worker".into()))?;
            let mut cmd = Command::new(&runtime.path);
            match runtime.kind {
                Kind::Node => {
                    cmd.arg("--").arg(&script);
                }
                Kind::Bun => {
                    cmd.args(["--no-install", "run"]).arg(&script);
                }
                Kind::Deno => {
                    cmd.args([
                        "run",
                        "--no-prompt",
                        "--cached-only",
                        "--no-remote",
                        "--allow-read",
                    ])
                    .arg(&script);
                }
            }
            cmd.arg(path).arg(runtime.kind.name());
            if let Some(root) = launch_root() {
                cmd.current_dir(root);
            }
            if runtime.kind == Kind::Deno {
                cmd.env("DENO_NO_UPDATE_CHECK", "1");
            }
            cmd.stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let mut child = cmd
                .spawn()
                .map_err(|e| (IO, format!("Cannot start {}: {e}", runtime.kind.name())))?;
            let mut input = child.stdin.take().expect("stdin");
            let output = child.stdout.take().expect("stdout");
            let mut errors = child.stderr.take().expect("stderr");
            let (sender, requests) = mpsc::sync_channel::<Vec<u8>>(1);
            thread::spawn(move || {
                while let Ok(bytes) = requests.recv() {
                    if input.write_all(&bytes).and_then(|_| input.flush()).is_err() {
                        break;
                    }
                }
            });
            let (tx, responses) = mpsc::sync_channel(1);
            thread::spawn(move || {
                let mut reader = BufReader::new(output);
                loop {
                    let r = read_line(&mut reader);
                    let done = r.is_err();
                    if tx.send(r).is_err() || done {
                        break;
                    }
                }
            });
            let stderr = Arc::new(Mutex::new(Vec::new()));
            let tail = stderr.clone();
            thread::spawn(move || {
                let mut b = [0u8; 4096];
                while let Ok(n) = errors.read(&mut b) {
                    if n == 0 {
                        break;
                    }
                    if let Ok(mut v) = tail.lock() {
                        v.extend_from_slice(&b[..n]);
                        let excess = v.len().saturating_sub(8192);
                        v.drain(..excess);
                    }
                }
            });
            let mut result = Self {
                child,
                sender: Some(sender),
                responses,
                stderr,
                _work: work,
                next: 0,
            };
            let hello = result.receive(0, timeout)?;
            if hello["ok"] != true {
                return Err((
                    EXCEPTION,
                    hello["error"]
                        .as_str()
                        .unwrap_or("Module load failed")
                        .to_owned(),
                ));
            }
            Ok(result)
        }
        fn receive(&mut self, id: u64, timeout: i64) -> Result<Value, (i64, String)> {
            let line = match self
                .responses
                .recv_timeout(Duration::from_millis(timeout as u64))
            {
                Ok(Ok(v)) => v,
                Ok(Err(c)) => {
                    let err = self
                        .stderr
                        .lock()
                        .ok()
                        .map(|b| String::from_utf8_lossy(&b).into_owned())
                        .unwrap_or_default();
                    return Err((
                        c,
                        format!("Module worker closed its response stream: {err}"),
                    ));
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    return Err((TIMEOUT, "JavaScript module operation timed out".into()))
                }
                Err(_) => return Err((IO, "Module worker disconnected".into())),
            };
            let r: Value = serde_json::from_slice(&line)
                .map_err(|_| (IO, "Invalid module response".into()))?;
            if r["id"].as_u64() != Some(id) || !r["ok"].is_boolean() {
                return Err((IO, "Unexpected module response".into()));
            }
            Ok(r)
        }
        fn request(
            &mut self,
            op: i64,
            name: &str,
            args: Value,
            timeout: i64,
        ) -> Result<Value, (i64, String)> {
            self.next = self
                .next
                .checked_add(1)
                .ok_or((LIMIT, "Request ID exhausted".into()))?;
            let mut bytes =
                serde_json::to_vec(&json!({"id":self.next,"op":op,"name":name,"args":args}))
                    .map_err(|_| (INVALID, "Invalid request".into()))?;
            if bytes.len() > MAX_FRAME {
                return Err((LIMIT, "Module request exceeds 64 KiB".into()));
            }
            bytes.push(b'\n');
            self.sender
                .as_ref()
                .ok_or((BAD_HANDLE, "Module is closed".into()))?
                .try_send(bytes)
                .map_err(|_| (IO, "Module pipe not ready".into()))?;
            self.receive(self.next, timeout)
        }
    }
    struct Module {
        session: Option<Session>,
        status: i64,
        error: String,
        runtime: String,
    }
    struct JsValue {
        status: i64,
        kind: i64,
        value: Value,
        error: String,
    }
    impl JsValue {
        fn failed(status: i64, error: impl Into<String>) -> Self {
            Self {
                status,
                kind: -1,
                value: Value::Null,
                error: error.into(),
            }
        }
        fn response(r: Value, expected: i64) -> Self {
            if r["ok"] != true {
                return Self::failed(
                    EXCEPTION,
                    r["error"].as_str().unwrap_or("JavaScript exception"),
                );
            }
            let kind = r["kind"].as_i64().unwrap_or(-1);
            let v = r["value"].clone();
            let valid = match kind {
                0 | 1 => v.is_null(),
                2 => v.is_boolean(),
                3 => v
                    .as_f64()
                    .is_some_and(|n| n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.0),
                4 => v.is_number(),
                5 | 8 => v.is_string(),
                6 | 9 => v.is_array(),
                7 => v.is_object(),
                _ => false,
            };
            if !valid {
                return Self::failed(IO, "Invalid typed module data");
            }
            let accept = expected < 0
                || expected == kind
                || expected == 3
                    && kind == 8
                    && v.as_str().and_then(|s| s.parse::<i64>().ok()).is_some()
                || expected == 4 && kind == 3;
            if !accept {
                return Self::failed(TYPE, "JavaScript result does not match requested type");
            }
            Self {
                status: 0,
                kind,
                value: v,
                error: String::new(),
            }
        }
        fn integer(&self) -> Option<i64> {
            match self.kind {
                3 => self
                    .value
                    .as_i64()
                    .or_else(|| self.value.as_f64().map(|n| n as i64)),
                8 => self.value.as_str()?.parse().ok(),
                _ => None,
            }
        }
    }
    enum Resource {
        Runtime(Runtime),
        Capture(CapturedProcess),
        Module(Module),
        Value(JsValue),
    }
    #[derive(Default)]
    pub struct State {
        next: i64,
        resources: BTreeMap<i64, Resource>,
        live_bytes: usize,
    }
    impl State {
        fn size(r: &Resource) -> usize {
            match r {
                Resource::Capture(c) => c.stdout.len() + c.stderr.len(),
                Resource::Value(v) => v.value.to_string().len() + v.error.len(),
                _ => 0,
            }
        }
        fn insert(&mut self, r: Resource) -> i64 {
            let size = Self::size(&r);
            if self.resources.len() >= MAX_LIVE
                || self.live_bytes.saturating_add(size) > MAX_CAPTURE
            {
                return LIMIT;
            }
            let Some(next) = self.next.checked_add(1) else {
                return LIMIT;
            };
            self.next = next;
            self.live_bytes += size;
            self.resources.insert(next, r);
            next
        }
        pub fn runtime(&mut self, name: &str, kind: i64) -> i64 {
            let kind = match kind {
                -1 => None,
                0 => Some(Kind::Node),
                1 => Some(Kind::Bun),
                2 => Some(Kind::Deno),
                _ => return INVALID,
            };
            match resolve(name, kind) {
                Ok(r) => self.insert(Resource::Runtime(r)),
                Err(c) => c,
            }
        }
        pub fn valid_runtime(&self, id: i64) -> bool {
            matches!(self.resources.get(&id), Some(Resource::Runtime(_)))
        }
        pub fn close(&mut self, id: i64, kind: i64) -> i64 {
            if id <= 0 {
                return if id < 0 { id } else { BAD_HANDLE };
            }
            let valid = matches!(
                (self.resources.get(&id), kind),
                (Some(Resource::Runtime(_)), 0)
                    | (Some(Resource::Capture(_)), 1)
                    | (Some(Resource::Module(_)), 2)
                    | (Some(Resource::Value(_)), 3)
            );
            if valid {
                if let Some(resource) = self.resources.remove(&id) {
                    self.live_bytes -= Self::size(&resource);
                }
                0
            } else {
                BAD_HANDLE
            }
        }
        pub fn run(
            &mut self,
            id: i64,
            mode: i64,
            script: &str,
            arg: &str,
            input: &[u8],
            timeout: i64,
        ) -> i64 {
            if id < 0 {
                return id;
            }
            let Some(Resource::Runtime(r)) = self.resources.get(&id) else {
                return BAD_HANDLE;
            };
            if !(0..=4).contains(&mode) || !(1..=60_000).contains(&timeout) {
                return INVALID;
            }
            if input.len() > 65536 {
                return LIMIT;
            }
            let argv = match argv(r, mode, script, arg) {
                Ok(a) => a,
                Err(c) => return c,
            };
            let mut env = BTreeMap::new();
            if r.kind == Kind::Deno {
                env.insert("DENO_NO_UPDATE_CHECK".to_owned(), Some("1".to_owned()));
            }
            let spec = ProcessSpec {
                argv,
                cwd: launch_root().and_then(|root| root.into_os_string().into_string().ok()),
                input: Some(input.to_vec()),
                env,
                ..ProcessSpec::default()
            };
            match capture_spec(&spec, timeout) {
                Ok(r) => self.insert(Resource::Capture(r)),
                Err(c) => c,
            }
        }
        pub fn capture_info(&self, id: i64, field: i64) -> i64 {
            if id < 0 {
                return id;
            }
            let Some(Resource::Capture(r)) = self.resources.get(&id) else {
                return BAD_HANDLE;
            };
            match field {
                0 => r.status,
                1 => 1,
                2 => r.stdout.len() as i64,
                3 => r.stderr.len() as i64,
                _ => INVALID,
            }
        }
        pub fn capture_bytes(
            &self,
            id: i64,
            stream: i64,
            offset: i64,
            max: i64,
        ) -> Result<Vec<u8>, i64> {
            if id < 0 {
                return Err(id);
            }
            let Some(Resource::Capture(r)) = self.resources.get(&id) else {
                return Err(BAD_HANDLE);
            };
            let b = match stream {
                0 => &r.stdout,
                1 => &r.stderr,
                _ => return Err(INVALID),
            };
            let off = usize::try_from(offset).map_err(|_| INVALID)?;
            let max = usize::try_from(max).map_err(|_| INVALID)?;
            if off > b.len() || max > 32768 {
                return Err(INVALID);
            }
            Ok(b[off..(off + max).min(b.len())].to_vec())
        }
        pub fn load(&mut self, runtime: i64, path: &str, timeout: i64) -> i64 {
            if !(1..=60_000).contains(&timeout)
                || path.is_empty()
                || path.len() > 4096
                || path.contains('\0')
            {
                return INVALID;
            }
            if self
                .resources
                .values()
                .filter(|r| {
                    matches!(
                        r,
                        Resource::Module(Module {
                            session: Some(_),
                            ..
                        })
                    )
                })
                .count()
                >= MAX_SESSIONS
            {
                return LIMIT;
            }
            let p = match absolute_file(Path::new(path)) {
                Ok(p) => p,
                Err(c) => return c,
            };
            let r = if runtime == 0 {
                default_runtime(&p)
            } else {
                match self.resources.get(&runtime) {
                    Some(Resource::Runtime(r)) => Ok(r.clone()),
                    _ => Err(if runtime < 0 { runtime } else { BAD_HANDLE }),
                }
            };
            let r = match r {
                Ok(r) => r,
                Err(c) => return c,
            };
            let module = match Session::new(&r, &p, timeout) {
                Ok(s) => Module {
                    session: Some(s),
                    status: 0,
                    error: String::new(),
                    runtime: r.kind.name().into(),
                },
                Err((status, error)) => Module {
                    session: None,
                    status,
                    error,
                    runtime: r.kind.name().into(),
                },
            };
            self.insert(Resource::Module(module))
        }
        pub fn module_info(&self, id: i64, field: i64) -> i64 {
            if id < 0 {
                return id;
            }
            let Some(Resource::Module(m)) = self.resources.get(&id) else {
                return BAD_HANDLE;
            };
            match field {
                0 => m.status,
                1 => i64::from(m.session.is_some()),
                _ => INVALID,
            }
        }
        pub fn request(
            &mut self,
            id: i64,
            op: i64,
            name: &str,
            args: &str,
            timeout: i64,
            expected: i64,
        ) -> i64 {
            if id < 0 {
                return id;
            }
            if !(0..=3).contains(&op)
                || !(1..=60_000).contains(&timeout)
                || !(-1..=9).contains(&expected)
                || name.len() > 4096
                || name.contains('\0')
                || args.len() > MAX_FRAME
            {
                return INVALID;
            }
            if op != 2 && name.is_empty() {
                return INVALID;
            }
            let args = if op == 1 || op == 2 {
                Value::Null
            } else {
                match serde_json::from_str::<Value>(args) {
                    Ok(v) if op == 3 || v.is_array() => v,
                    _ => {
                        return self.insert(Resource::Value(JsValue::failed(
                            INVALID,
                            "Valid JSON required; calls need an array",
                        )))
                    }
                }
            };
            let Some(Resource::Module(m)) = self.resources.get_mut(&id) else {
                return BAD_HANDLE;
            };
            let value = if let Some(session) = m.session.as_mut() {
                match session.request(op, name, args, timeout) {
                    Ok(r) => JsValue::response(r, expected),
                    Err((c, e)) => {
                        if matches!(c, TIMEOUT | IO) {
                            m.session.take();
                            m.status = c;
                            m.error = e.clone();
                        }
                        JsValue::failed(c, e)
                    }
                }
            } else {
                JsValue::failed(m.status, m.error.clone())
            };
            self.insert(Resource::Value(value))
        }
        pub fn value_info(&self, id: i64, field: i64) -> i64 {
            if id < 0 {
                return id;
            }
            let Some(Resource::Value(v)) = self.resources.get(&id) else {
                return BAD_HANDLE;
            };
            match field {
                0 => v.status,
                1 => v.kind,
                2 => v.integer().unwrap_or(0),
                3 => i64::from(v.value.as_bool().unwrap_or(false)),
                4 => v.value.as_f64().unwrap_or(f64::NAN).to_bits() as i64,
                5 => i64::from(v.status == 0 && v.integer().is_some()),
                _ => INVALID,
            }
        }
        pub fn text(&self, id: i64, field: i64) -> Result<String, i64> {
            if id < 0 {
                return Err(id);
            }
            match (self.resources.get(&id), field) {
                (Some(Resource::Value(v)), 0) => Ok(v.value.to_string()),
                (Some(Resource::Value(v)), 1) => Ok(v.value.as_str().unwrap_or("").to_owned()),
                (Some(Resource::Value(v)), 2) => Ok(v.error.clone()),
                (Some(Resource::Module(m)), 3) => Ok(m.error.clone()),
                (Some(Resource::Runtime(r)), 4) => Ok(r.path.clone()),
                (Some(Resource::Runtime(r)), 5) => Ok(r.kind.name().into()),
                (Some(Resource::Module(m)), 6) => Ok(m.runtime.clone()),
                _ => Err(BAD_HANDLE),
            }
        }
    }
}
