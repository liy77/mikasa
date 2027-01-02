use super::*;

pub type Builtin = fn(&[V]) -> V;

fn arg(a: &[V], i: usize) -> V {
    *a.get(i)
        .unwrap_or_else(|| fail(format!("missing argument {}", i + 1)))
}
fn s(a: &[V], i: usize) -> &'static str {
    want_str(arg(a, i))
}
fn n(a: &[V], i: usize) -> i64 {
    want_int(arg(a, i))
}
fn res<T, E: std::fmt::Display>(r: Result<T, E>, f: impl FnOnce(T) -> V) -> V {
    match r {
        Ok(x) => f(x),
        Err(e) => err_str(e.to_string()),
    }
}

macro_rules! table {
    ($name:expr, $($k:literal => $f:expr),* $(,)?) => {
        match $name {
            // Each builtin is also a symbol of its own, so that a program can link
            // just the ones it calls.
            $($k => {
                #[export_name = concat!("mikasa_b_", $k)]
                static ONE: Builtin = $f;
                Some(ONE)
            })*
            _ => None,
        }
    };
}

fn new_map(_: &[V]) -> V {
    alloc(Obj::Map(Map::default()))
}
fn map_from(a: &[V]) -> V {
    let mut m = Map::default();
    for p in iterate(arg(a, 0)) {
        let xs = want_items(p);
        m.insert(xs[0], xs[1]);
    }
    alloc(Obj::Map(m))
}
fn new_set(_: &[V]) -> V {
    alloc(Obj::Set(Map::default()))
}
fn set_from(a: &[V]) -> V {
    let mut m = Map::default();
    for x in iterate(arg(a, 0)) {
        m.insert(x, TRUE);
    }
    alloc(Obj::Set(m))
}

fn at_str(v: V) -> V {
    match v {
        NULL => string(""),
        v if as_str(v).is_some() => v,
        v => string(json::stringify(v, false)),
    }
}
fn at_int(v: V) -> V {
    int(as_float(v)
        .map(|f| f as i64)
        .or_else(|| as_str(v).and_then(|t| t.trim().parse().ok()))
        .unwrap_or(0))
}
fn at_float(v: V) -> V {
    float(
        as_float(v)
            .or_else(|| as_str(v).and_then(|t| t.trim().parse().ok()))
            .unwrap_or(0.0),
    )
}
fn at_bool(v: V) -> V {
    boolean(
        v == TRUE
            || as_str(v).is_some_and(|t| t.eq_ignore_ascii_case("true"))
            || as_float(v).is_some_and(|f| f != 0.0),
    )
}
fn len_at(v: V) -> V {
    int(items(v)
        .map(|x| x.len())
        .or_else(|| map_of(v).map(|m| m.entries.len()))
        .unwrap_or(0) as i64)
}
fn keys_of(v: V) -> V {
    list(
        map_of(v)
            .map(|m| m.entries.iter().map(|e| e.0).collect())
            .unwrap_or_default(),
    )
}
fn parsed(a: &[V]) -> V {
    json::parse(s(a, 0)).unwrap_or(NULL)
}
fn path_at(a: &[V]) -> V {
    json::at(arg(a, 0), s(a, 1))
}
fn text_at(a: &[V]) -> V {
    json::at(parsed(a), s(a, 1))
}

fn wall_nanos() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as i64)
}
fn mono_nanos() -> i64 {
    static T: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    T.get_or_init(std::time::Instant::now).elapsed().as_nanos() as i64
}
fn sleep(nanos: i64) -> V {
    if nanos > 0 {
        waiting(|| std::thread::sleep(std::time::Duration::from_nanos(nanos as u64)));
    }
    NULL
}
fn read_line() -> String {
    blocking(|| {
        let mut b = String::new();
        if let Err(e) = std::io::stdin().read_line(&mut b) {
            fail(format!("failed to read stdin: {e}"));
        }
        b.trim_end().to_owned()
    })
}
fn prompt(a: &[V]) {
    use std::io::Write;
    print!("{}", s(a, 0));
    let _ = std::io::stdout().flush();
}

/// Builtins the lean runtime links by `mikasa_b_*` symbol; not sync, UI or `@c` memory ops.
fn table_builtin(name: &str) -> Option<Builtin> {
    table!(name,
        "println" => |a| { println!("{}", printed(a)); NULL },
        "print" => |a| { use std::io::Write; print!("{}", printed(a)); let _ = std::io::stdout().flush(); NULL },
        "eprintln" => |a| { eprintln!("{}", printed(a)); NULL },
        "eprint" => |a| { eprint!("{}", printed(a)); NULL },
        "dbg" => |a| { let v = arg(a, 0); eprintln!("{}", show(v)); v },
        "format" => format,
        "assert" => |a| { if !truth(arg(a, 0)) { fail(a.get(1).map_or("assertion failed".into(), |m| show(*m))) } NULL },
        "assert_eq" => |a| { if !equal(arg(a, 0), arg(a, 1)) { fail(format!("assertion failed: {} != {}", show(a[0]), show(a[1]))) } NULL },
        "assert_ne" => |a| { if equal(arg(a, 0), arg(a, 1)) { fail(format!("assertion failed: {} == {}", show(a[0]), show(a[1]))) } NULL },
        "panic" => |a| fail(printed(a)),
        "unreachable" => |_| fail("unreachable code reached"),
        "todo" => |_| fail("not yet implemented"),
        "unimplemented" => |_| fail("not implemented"),
        "vec" => |a| arg(a, 0),
        "min" => |a| { let (x, y) = (arg(a, 0), arg(a, 1)); if compare(y, x).is_lt() { y } else { x } },
        "max" => |a| { let (x, y) = (arg(a, 0), arg(a, 1)); if compare(y, x).is_gt() { y } else { x } },
        "drop" => |a| { sync::release_guard(arg(a, 0)); NULL },
        "__json_object" => |a| {
            let mut m = Map::default();
            for p in a.chunks(2) { m.insert(p[0], json::to_json(p[1])); }
            alloc(Obj::Map(m))
        },
        "__json_array" => |a| json::to_json(arg(a, 0)),
        "__str_push" => |a| string(format!("{}{}", s(a, 0), show(arg(a, 1)))),
        "__str_insert" => |a| { let mut t = s(a, 0).to_owned(); t.insert_str(want_usize(arg(a, 1)), want_str(arg(a, 2))); string(t) },
        "__str_truncate" => |a| { let mut t = s(a, 0).to_owned(); t.truncate(want_usize(arg(a, 1))); string(t) },
        "__str_pop" => |a| { let mut t = s(a, 0).to_owned(); let c = t.pop(); tuple(vec![string(t), opt(c.map(|c| string(c.to_string())))]) },
        "__filled" => |a| list(vec![arg(a, 0); want_usize(arg(a, 1))]),

        "Vec::new" => |_| list(Vec::new()),
        "Vec::with_capacity" => |a| list(Vec::with_capacity(want_usize(arg(a, 0)))),
        "Vec::filled" => |a| list(vec![arg(a, 1); want_usize(arg(a, 0))]),
        "Vec::from" => |a| list(iterate(arg(a, 0))),
        "VecDeque::new" => |_| list(Vec::new()),
        "VecDeque::with_capacity" => |a| list(Vec::with_capacity(want_usize(arg(a, 0)))),
        "VecDeque::from" => |a| list(iterate(arg(a, 0))),
        "HashMap::new" => new_map,
        "HashMap::with_capacity" => new_map,
        "HashMap::from" => map_from,
        "Map::new" => new_map,
        "Map::from" => map_from,
        "HashSet::new" => new_set,
        "HashSet::with_capacity" => new_set,
        "HashSet::from" => set_from,
        "Set::new" => new_set,
        "Set::from" => set_from,
        "String::new" => |_| string(""),
        "String::from" => |a| string(show(arg(a, 0))),
        "String::with_capacity" => |_| string(""),
        "String::from_utf8" => |a| res(String::from_utf8(bytes_like(arg(a, 0))), string),
        "String::from_utf8_lossy" => |a| string(String::from_utf8_lossy(&bytes_like(arg(a, 0))).into_owned()),
        "str::from_code" => |a| string(u32::try_from(n(a, 0)).ok().and_then(char::from_u32).map(String::from).unwrap_or_default()),
        "char::from_u32" => |a| opt(u32::try_from(n(a, 0)).ok().and_then(char::from_u32).map(|c| string(c.to_string()))),
        "int::from_str_radix" => |a| res(i64::from_str_radix(s(a, 0), n(a, 1) as u32), int),
        "i64::from_str_radix" => |a| res(i64::from_str_radix(s(a, 0), n(a, 1) as u32), int),
        "assert_keys_equal" => super::pqc::assert_keys_equal,
        "__mika_guarded_get" => |a| blocking(|| super::guarded::get(a)),
        "reflect::of" => |a| super::reflect::of(arg(a, 0)),
        "pqc::keygen" => super::pqc::keygen,
        "pqc::public_key" => super::pqc::public_key,
        "pqc::export_public_key" => super::pqc::export_public_key,
        "pqc::import_public_key" => super::pqc::import_public_key,
        "pqc::encapsulate" => super::pqc::encapsulate,
        "pqc::decapsulate" => super::pqc::decapsulate,
        "pqc::derive_key_bytes" => super::pqc::derive_key_bytes,
        "int::from" => |a| int(n(a, 0)),
        "i64::from" => |a| int(n(a, 0)),
        "float::from" => |a| float(want_float(arg(a, 0))),
        "f64::from" => |a| float(want_float(arg(a, 0))),

        "json::parse" => parsed,
        "json::try_parse" => |a| res(json::parse(s(a, 0)), |v| v),
        "json::stringify" => |a| string(json::stringify(arg(a, 0), false)),
        "json::stringify_pretty" => |a| string(json::stringify(arg(a, 0), true)),
        "json::object" => new_map,
        "json::array" => |_| list(Vec::new()),
        "json::null" => |_| NULL,
        "json::from_int" => |a| int(n(a, 0)),
        "json::from_float" => |a| float(want_float(arg(a, 0))),
        "json::from_bool" => |a| boolean(truth(arg(a, 0))),
        "json::from_str" => |a| string(s(a, 0)),
        "json::is_valid" => |a| boolean(json::parse(s(a, 0)).is_ok()),
        "json::at" => path_at,
        "json::at_str" => |a| at_str(path_at(a)),
        "json::at_int" => |a| at_int(path_at(a)),
        "json::at_float" => |a| at_float(path_at(a)),
        "json::at_bool" => |a| at_bool(path_at(a)),
        "json::has_path" => |a| boolean(path_at(a) != NULL),
        "json::len_at" => |a| len_at(path_at(a)),
        "json::keys_of" => |a| keys_of(arg(a, 0)),
        "json::is_object" => |a| boolean(map_of(arg(a, 0)).is_some()),
        "json::is_array" => |a| boolean(items(arg(a, 0)).is_some()),
        "json::is_null" => |a| boolean(arg(a, 0) == NULL),
        "json::get" => |a| at_str(text_at(a)),
        "json::get_int" => |a| at_int(text_at(a)),
        "json::get_float" => |a| at_float(text_at(a)),
        "json::get_bool" => |a| at_bool(text_at(a)),
        "json::has" => |a| boolean(text_at(a) != NULL),
        "json::len" => |a| len_at(text_at(a)),
        "json::keys" => |a| keys_of(text_at(a)),
        "json::pretty" => |a| string(json::parse(s(a, 0)).map(|v| json::stringify(v, true)).unwrap_or_default()),
        "json::minify" => |a| string(json::parse(s(a, 0)).map(|v| json::stringify(v, false)).unwrap_or_default()),
        "json::locate" => |a| match json::parse(s(a, 0)) {
            Ok(v) => {
                let p = s(a, 1);
                let mut cur = Some(v);
                if !p.is_empty() {
                    for part in p.split('.') {
                        cur = cur.and_then(|c| match map_of(c) {
                            Some(m) => m.get_str(part),
                            None => items(c).and_then(|xs| part.parse::<usize>().ok().and_then(|i| xs.get(i).copied())),
                        });
                    }
                }
                opt(cur.map(|c| string(json::stringify(c, false))))
            }
            Err(_) => NULL,
        },

        "time::now_ms" => |_| int(wall_nanos() / 1_000_000),
        "time::now_secs" => |_| int(wall_nanos() / 1_000_000_000),
        "time::now_nanos" => |_| int(wall_nanos()),
        "time::mono_ms" => |_| int(mono_nanos() / 1_000_000),
        "time::mono_nanos" => |_| int(mono_nanos()),
        "time::sleep_ms" => |a| sleep(n(a, 0).saturating_mul(1_000_000)),
        "time::sleep_secs" => |a| sleep(n(a, 0).saturating_mul(1_000_000_000)),
        "time::sleep_nanos" => |a| sleep(n(a, 0)),
        "__astra_time_nonnegative" => |a| { let v = n(a, 0); if v < 0 { fail("negative time value") } int(v) },

        "mika::input" => |a| { prompt(a); string(read_line()) },
        "mika::readln" => |_| string(read_line()),
        "mika::read_int" => |a| loop {
            prompt(a);
            match read_line().trim().parse::<i64>() { Ok(v) => break int(v), Err(_) => eprintln!("invalid integer, try again") }
        },
        "mika::read_float" => |a| loop {
            prompt(a);
            match read_line().trim().parse::<f64>() { Ok(v) => break float(v), Err(_) => eprintln!("invalid number, try again") }
        },
        "mika::exit" => |a| { use std::io::Write; let _ = std::io::stdout().flush(); std::process::exit(n(a, 0) as i32) },
        "mika::die" => |a| { eprintln!("{}", s(a, 0)); std::process::exit(1) },
        "mika::sleep_ms" => |a| sleep(n(a, 0).saturating_mul(1_000_000)),
        "mika::exists" => |a| boolean(std::path::Path::new(s(a, 0)).exists()),
        "mika::is_file" => |a| boolean(std::path::Path::new(s(a, 0)).is_file()),
        "mika::is_dir" => |a| boolean(std::path::Path::new(s(a, 0)).is_dir()),
        "mika::read_file" => |a| string(std::fs::read_to_string(s(a, 0)).unwrap_or_else(|e| fail(format!("read_file failed: {e}")))),
        "mika::write_file" => |a| { if let Err(e) = std::fs::write(s(a, 0), s(a, 1)) { fail(format!("write_file failed: {e}")) } NULL },
        "mika::trim" => |a| string(s(a, 0).trim()),
        "mika::panic_if" => |a| { if truth(arg(a, 0)) { fail(s(a, 1)) } NULL },
        "mika::now_ms" => |_| int(wall_nanos() / 1_000_000),
        "mika::split" => |a| list(s(a, 0).split(s(a, 1)).map(string).collect()),
        "mika::join" => |a| string(want_items(arg(a, 0)).iter().map(|x| show(*x)).collect::<Vec<_>>().join(s(a, 1))),
        "mika::to_int" => |a| opt(s(a, 0).trim().parse::<i64>().ok().map(int)),
        "mika::to_float" => |a| opt(s(a, 0).trim().parse::<f64>().ok().map(float)),
        "mika::args" => |_| list(program_args().into_iter().map(string).collect()),

        "native_service" => |a| {
            let (op, args) = (n(a, 0), [n(a, 1), n(a, 2), n(a, 3), n(a, 4)]);
            if args[1..] == [0; 3] {
                match (op, args[0]) {
                    (704, t @ 0..=60_000_000_000) => {
                        sleep(t);
                        return int(0);
                    }
                    (705, t @ 0..=60_000) => {
                        sleep(t * 1_000_000);
                        return int(0);
                    }
                    _ => {}
                }
            }
            // A task wait must let the other threads run: one of them may settle the task.
            if op == 964 && (1..=60_000).contains(&args[1]) {
                let started = std::time::Instant::now();
                loop {
                    let status = host()
                        .service(op, [args[0], 0, args[2], 0])
                        .unwrap_or_else(|e| fail(e));
                    if status != 0 || started.elapsed().as_millis() >= args[1] as u128 {
                        return int(status);
                    }
                    waiting(|| std::thread::sleep(std::time::Duration::from_millis(1)));
                }
            }
            if matches!(op, 655 | 1113 | 1116 | 1466..=1469) {
                if let Some(call) = host().detach(op, args) {
                    if op >= 1466 {
                        let before = C_ERROR.with(|c| c.get());
                        let (done, after) = blocking(move || {
                            set_last_error(before);
                            let done = call.run();
                            (done, last_error())
                        });
                        if let Some(e) = done.error() {
                            fail(e);
                        }
                        let out = int(host().attach(done));
                        C_ERROR.with(|c| c.set(after));
                        return out;
                    }
                    let done = blocking(move || call.run());
                    return int(host().attach(done));
                }
            }
            int(host().service(op, args).unwrap_or_else(|e| fail(e)))
        },
        "__mika_buffer_write" => |a| { host().write(n(a, 0), want_str(arg(a, 1)).as_bytes()).unwrap_or_else(|e| fail(e)); NULL },
        "__mika_buffer_out" => |a| {
            let data = host().bytes(n(a, 0), n(a, 2)).unwrap_or_else(|e| fail(e));
            if !data.is_empty() {
                unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), n(a, 1) as usize as *mut u8, data.len()) };
            }
            NULL
        },
        "__mika_buffer_in" => |a| {
            let data = host().bytes(n(a, 0), n(a, 2)).unwrap_or_else(|e| fail(e));
            if !data.is_empty() {
                unsafe { std::ptr::copy_nonoverlapping(n(a, 1) as usize as *const u8, data.as_mut_ptr(), data.len()) };
            }
            NULL
        },
        "native_argc" => |_| int(program_args().len() as i64),
        "native_arg_load" => |a| int(arg_load(n(a, 0), n(a, 1), n(a, 2))),
        "native_open_arg" => |a| { open_arg(n(a, 0)); NULL },
        "native_read" => |a| int(blocking(|| read_input(n(a, 0), n(a, 1)))),
        "native_write" => |a| { write_output(n(a, 0), n(a, 1)); NULL },
        "native_exit" => |a| std::process::exit(n(a, 0) as i32),
        "native_base64_pairs" => |a| { base64_pairs(n(a, 0), n(a, 1), n(a, 2), n(a, 3)); NULL },
        "native_base64_unpairs" => |a| int(base64_unpairs(n(a, 0), n(a, 1), n(a, 2), n(a, 3))),
        "native_byte_get" => |a| int(host().get(n(a, 0)).unwrap_or_else(|e| fail(e))),
        "native_byte_set" => |a| { host().set(n(a, 0), n(a, 1)).unwrap_or_else(|e| fail(e)); NULL },
        "native_move" => |a| { host().copy(n(a, 0), n(a, 1), n(a, 2)).unwrap_or_else(|e| fail(e)); NULL },
        "native_buffer_fill" => |a| { host().fill(n(a, 0), n(a, 1), n(a, 2)).unwrap_or_else(|e| fail(e)); NULL },
        "native_buffer_utf8" => |a| string(host().utf8(n(a, 0), n(a, 1)).unwrap_or_else(|e| fail(e))),
        "__mika_buffer_decode" => |a| string(host().utf8(n(a, 0), n(a, 1)).unwrap_or_else(|e| fail(e))),
        "native_math_to_bits64" => |a| int(want_float(arg(a, 0)).to_bits() as i64),
        "native_math_from_bits64" => |a| float(f64::from_bits(n(a, 0) as u64)),
        "native_math_to_bits32" => |a| int(i64::from((want_float(arg(a, 0)) as f32).to_bits())),
        "native_math_from_bits32" => |a| float(f64::from(f32::from_bits(n(a, 0) as u32))),
    )
}

pub fn linked_for_lean(name: &str) -> bool {
    table_builtin(name).is_some()
}

pub fn lookup(name: &str) -> Option<Builtin> {
    table_builtin(name)
        .or_else(|| sync::lookup(name))
        .or_else(|| uihost::lookup(name))
        .or_else(|| memory::lookup(name))
}

thread_local! { static C_ERROR: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; }
#[cfg(windows)]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(code: u32);
}
#[cfg(windows)]
fn last_error() -> u32 {
    unsafe { GetLastError() }
}
#[cfg(windows)]
fn set_last_error(code: u32) {
    unsafe { SetLastError(code) }
}
#[cfg(not(windows))]
fn last_error() -> u32 {
    0
}
#[cfg(not(windows))]
fn set_last_error(_: u32) {}

static mut HOST: Option<astra_vm::service_host::ServiceHost> = None;

#[allow(static_mut_refs)]
fn host() -> &'static mut astra_vm::service_host::ServiceHost {
    if cfg!(feature = "bare") {
        fail("this runtime carries no native services");
    }
    unsafe { HOST.get_or_insert_with(astra_vm::service_host::ServiceHost::default) }
}

/// Arguments after the program itself.
static ARGS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
pub fn set_args(args: Vec<String>) {
    let _ = ARGS.set(args);
}
fn program_args() -> Vec<String> {
    ARGS.get()
        .cloned()
        .unwrap_or_else(|| std::env::args().skip(1).collect())
}

/// The file chosen with `native_open_arg`; stdin when there is none.
static INPUT: std::sync::Mutex<Option<std::fs::File>> = std::sync::Mutex::new(None);

fn argument(index: i64) -> String {
    usize::try_from(index)
        .ok()
        .and_then(|i| program_args().get(i).cloned())
        .unwrap_or_else(|| fail(format!("no argument {index}")))
}

fn bank(at: i64, len: i64) -> &'static mut [u8] {
    host().bytes(at, len).unwrap_or_else(|e| fail(e))
}

fn arg_load(index: i64, at: i64, limit: i64) -> i64 {
    let text = argument(index);
    if text.len() as i64 > limit {
        fail("the argument is longer than the limit");
    }
    bank(at, text.len() as i64).copy_from_slice(text.as_bytes());
    text.len() as i64
}

fn open_arg(index: i64) {
    let path = argument(index);
    let file = std::fs::File::open(&path).unwrap_or_else(|e| fail(format!("{path}: {e}")));
    *INPUT.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
}

fn read_input(at: i64, len: i64) -> i64 {
    use std::io::Read;
    let into = bank(at, len);
    let read = match INPUT.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        Some(file) => file.read(into),
        None => std::io::stdin().read(into),
    };
    match read {
        Ok(n) => n as i64,
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => 0,
        Err(e) => fail(format!("failed to read the input: {e}")),
    }
}

fn write_output(at: i64, len: i64) {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    if let Err(e) = out.write_all(bank(at, len)).and_then(|()| out.flush()) {
        fail(format!("failed to write stdout: {e}"));
    }
}

/// Encodes whole triplets through a table of 4096 two-byte entries.
fn base64_pairs(from: i64, to: i64, len: i64, table: i64) {
    let table = bank(table, 8192).to_vec();
    let input = bank(from, len).to_vec();
    let out = bank(to, len / 3 * 4);
    for (t, o) in input
        .as_chunks::<3>()
        .0
        .iter()
        .zip(out.as_chunks_mut::<4>().0)
    {
        let v = usize::from(t[0]) << 16 | usize::from(t[1]) << 8 | usize::from(t[2]);
        o[..2].copy_from_slice(&table[(v >> 12) * 2..][..2]);
        o[2..].copy_from_slice(&table[(v & 0xfff) * 2..][..2]);
    }
}

/// Decodes quartets until the table rejects one; returns the input bytes used.
fn base64_unpairs(from: i64, to: i64, len: i64, table: i64) -> i64 {
    let table = bank(table, 131072).to_vec();
    let input = bank(from, len).to_vec();
    let out = bank(to, len / 4 * 3);
    let mut used = 0;
    for (q, o) in input
        .as_chunks::<4>()
        .0
        .iter()
        .zip(out.as_chunks_mut::<3>().0)
    {
        let entry = |a: u8, b: u8| {
            let at = (usize::from(a) | usize::from(b) << 8) * 2;
            u32::from(u16::from_le_bytes([table[at], table[at + 1]]))
        };
        let (x, y) = (entry(q[0], q[1]), entry(q[2], q[3]));
        if x > 4095 || y > 4095 {
            break;
        }
        o.copy_from_slice(&(x << 12 | y).to_be_bytes()[1..]);
        used += 4;
    }
    used
}

fn bytes_like(v: V) -> Vec<u8> {
    if let Some(t) = as_str(v) {
        return t.as_bytes().to_vec();
    }
    if let Some(xs) = items(v) {
        return xs.iter().map(|x| want_int(*x) as u8).collect();
    }
    methods::bytes_of(v).clone()
}

fn printed(a: &[V]) -> String {
    match a {
        [] => String::new(),
        [x] => show(*x),
        [f, ..] if as_str(*f).is_some_and(|t| t.contains('{')) => show(format(a)),
        _ => a.iter().map(|x| show(*x)).collect::<Vec<_>>().join(" "),
    }
}

pub fn roots(out: &mut Vec<V>) {
    sync::roots(out);
}
