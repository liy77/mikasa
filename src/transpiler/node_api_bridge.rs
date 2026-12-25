// Compiled into the generated .node library, not into the Mikasa compiler.
// Only this adapter uses unsafe. Every symbol below has the exact documented
// stable Node-API C signature. Values and environments are never retained.
use std::{
    ffi::{c_char, c_void, CStr},
    panic::{catch_unwind, AssertUnwindSafe},
    ptr,
    sync::OnceLock,
};

type Env = *mut c_void;
type Value = *mut c_void;
type Info = *mut c_void;
type Status = i32;
type Callback = unsafe extern "C" fn(Env, Info) -> Value;
const OK: Status = 0;
const MAX_STRING_UNITS: usize = 1 << 20;
const MAX_STRING_BYTES: usize = 4 << 20;
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
}
#[cfg(unix)]
#[cfg_attr(target_os = "linux", link(name = "dl"))]
extern "C" {
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}
fn symbol(name: &CStr) -> *mut c_void {
    // SAFETY: these APIs resolve a NUL-terminated symbol in an already loaded
    // process module. We do not load a library or accept external symbol names.
    unsafe {
        #[cfg(windows)]
        {
            const LIBNODE: [u16; 12] = [108, 105, 98, 110, 111, 100, 101, 46, 100, 108, 108, 0];
            for handle in [
                GetModuleHandleW(LIBNODE.as_ptr()),
                GetModuleHandleW(ptr::null()),
            ] {
                if !handle.is_null() {
                    let address = GetProcAddress(handle, name.as_ptr());
                    if !address.is_null() {
                        return address;
                    }
                }
            }
            ptr::null_mut()
        }
        #[cfg(unix)]
        {
            // RTLD_DEFAULT: Linux uses NULL; Darwin uses (void*)-2.
            #[cfg(target_os = "macos")]
            let handle = (-2isize) as *mut c_void;
            #[cfg(not(target_os = "macos"))]
            let handle = ptr::null_mut();
            dlsym(handle, name.as_ptr())
        }
    }
}

type Throw = unsafe extern "C" fn(Env, *const c_char, *const c_char) -> Status;
type GetCbInfo =
    unsafe extern "C" fn(Env, Info, *mut usize, *mut Value, *mut Value, *mut *mut c_void) -> Status;
type Typeof = unsafe extern "C" fn(Env, Value, *mut i32) -> Status;
type GetDouble = unsafe extern "C" fn(Env, Value, *mut f64) -> Status;
type GetBool = unsafe extern "C" fn(Env, Value, *mut bool) -> Status;
type GetSigned = unsafe extern "C" fn(Env, Value, *mut i64, *mut bool) -> Status;
type GetUnsigned = unsafe extern "C" fn(Env, Value, *mut u64, *mut bool) -> Status;
type GetString = unsafe extern "C" fn(Env, Value, *mut u16, usize, *mut usize) -> Status;
type MakeDouble = unsafe extern "C" fn(Env, f64, *mut Value) -> Status;
type MakeSigned = unsafe extern "C" fn(Env, i64, *mut Value) -> Status;
type MakeUnsigned = unsafe extern "C" fn(Env, u64, *mut Value) -> Status;
type MakeBool = unsafe extern "C" fn(Env, bool, *mut Value) -> Status;
type MakeString = unsafe extern "C" fn(Env, *const c_char, usize, *mut Value) -> Status;
type Undefined = unsafe extern "C" fn(Env, *mut Value) -> Status;
type CreateFunction =
    unsafe extern "C" fn(Env, *const c_char, usize, Callback, *mut c_void, *mut Value) -> Status;
type SetNamed = unsafe extern "C" fn(Env, Value, *const c_char, Value) -> Status;

struct Api {
    throw: Throw,
    throw_type: Throw,
    throw_range: Throw,
    cb_info: GetCbInfo,
    typeof_value: Typeof,
    get_double: GetDouble,
    get_bool: GetBool,
    get_signed: GetSigned,
    get_unsigned: GetUnsigned,
    get_string: GetString,
    make_double: MakeDouble,
    make_signed: MakeSigned,
    make_unsigned: MakeUnsigned,
    make_bool: MakeBool,
    make_string: MakeString,
    undefined: Undefined,
    create_function: CreateFunction,
    set_named: SetNamed,
}
impl Api {
    fn load() -> Option<Self> {
        macro_rules! load {
            ($name:literal,$ty:ty) => {{
                let symbol_name =
                    CStr::from_bytes_with_nul(concat!($name, "\0").as_bytes()).ok()?;
                let address = symbol(symbol_name);
                if address.is_null() {
                    return None;
                }
                // SAFETY: the explicit signature aliases above match the
                // official stable napi_* C declarations. The current host
                // supplied this exact symbol; no user-supplied pointer is cast.
                unsafe { std::mem::transmute::<*mut c_void, $ty>(address) }
            }};
        }
        Some(Self {
            throw: load!("napi_throw_error", Throw),
            throw_type: load!("napi_throw_type_error", Throw),
            throw_range: load!("napi_throw_range_error", Throw),
            cb_info: load!("napi_get_cb_info", GetCbInfo),
            typeof_value: load!("napi_typeof", Typeof),
            get_double: load!("napi_get_value_double", GetDouble),
            get_bool: load!("napi_get_value_bool", GetBool),
            get_signed: load!("napi_get_value_bigint_int64", GetSigned),
            get_unsigned: load!("napi_get_value_bigint_uint64", GetUnsigned),
            get_string: load!("napi_get_value_string_utf16", GetString),
            make_double: load!("napi_create_double", MakeDouble),
            make_signed: load!("napi_create_bigint_int64", MakeSigned),
            make_unsigned: load!("napi_create_bigint_uint64", MakeUnsigned),
            make_bool: load!("napi_get_boolean", MakeBool),
            make_string: load!("napi_create_string_utf8", MakeString),
            undefined: load!("napi_get_undefined", Undefined),
            create_function: load!("napi_create_function", CreateFunction),
            set_named: load!("napi_set_named_property", SetNamed),
        })
    }
}
static API: OnceLock<Option<Api>> = OnceLock::new();

#[derive(Clone, Copy)]
enum ErrorKind {
    Type,
    Range,
    Runtime,
}
struct BridgeError(ErrorKind, &'static CStr);
type Result<T> = std::result::Result<T, BridgeError>;
fn runtime(message: &'static CStr) -> BridgeError {
    BridgeError(ErrorKind::Runtime, message)
}
fn wrong_type(message: &'static CStr) -> BridgeError {
    BridgeError(ErrorKind::Type, message)
}
fn range(message: &'static CStr) -> BridgeError {
    BridgeError(ErrorKind::Range, message)
}
fn api() -> Result<&'static Api> {
    API.get_or_init(Api::load).as_ref().ok_or(runtime(
        c"Host runtime does not expose the required Node-API v6 symbols",
    ))
}
fn ok(status: Status) -> Result<()> {
    if status == OK {
        Ok(())
    } else {
        Err(runtime(c"Node-API operation failed"))
    }
}
fn throw(env: Env, error: BridgeError) -> Value {
    if let Ok(api) = api() {
        let function = match error.0 {
            ErrorKind::Type => api.throw_type,
            ErrorKind::Range => api.throw_range,
            ErrorKind::Runtime => api.throw,
        };
        // SAFETY: env came from the host callback and strings are static C text.
        unsafe {
            function(env, c"MIKASA_NODE_API".as_ptr(), error.1.as_ptr());
        }
    } else {
        // If a runtime is missing one of the required v6 functions, still
        // report a real JS exception when its baseline error API is available.
        let address = symbol(c"napi_throw_error");
        if !address.is_null() {
            // SAFETY: known stable baseline function with documented signature.
            let function = unsafe { std::mem::transmute::<*mut c_void, Throw>(address) };
            unsafe {
                function(env, c"MIKASA_NODE_API".as_ptr(), error.1.as_ptr());
            }
        }
    }
    ptr::null_mut()
}
fn invoke(env: Env, call: impl FnOnce() -> Result<Value>) -> Value {
    match catch_unwind(AssertUnwindSafe(call)) {
        Ok(Ok(value)) => value,
        Ok(Err(error)) => throw(env, error),
        Err(_) => throw(env, runtime(c"Mikasa function failed (checked panic)")),
    }
}
fn arguments(env: Env, info: Info, count: usize) -> Result<Vec<Value>> {
    let api = api()?;
    // One more slot makes extra arguments detectable even on runtimes that
    // report the count copied rather than the count supplied.
    let mut values = vec![ptr::null_mut(); count + 1];
    let mut actual = values.len();
    // SAFETY: host-owned callback info; the argv allocation has actual slots.
    ok(unsafe {
        (api.cb_info)(
            env,
            info,
            &mut actual,
            values.as_mut_ptr(),
            ptr::null_mut(),
            ptr::null_mut(),
        )
    })?;
    if actual != count {
        return Err(wrong_type(c"Incorrect number of arguments"));
    }
    values.truncate(count);
    Ok(values)
}
fn kind(env: Env, value: Value) -> Result<i32> {
    let mut kind = -1;
    // SAFETY: env/value supplied by Node-API; kind points to a live i32.
    ok(unsafe { (api()?.typeof_value)(env, value, &mut kind) })?;
    Ok(kind)
}
fn input_number(env: Env, value: Value) -> Result<f64> {
    if kind(env, value)? != 3 {
        return Err(wrong_type(c"Expected a Number"));
    }
    let mut result = 0.0;
    ok(unsafe { (api()?.get_double)(env, value, &mut result) })?;
    if !result.is_finite() {
        return Err(range(c"Expected a finite Number"));
    }
    Ok(result)
}
fn input_signed(env: Env, value: Value) -> Result<i64> {
    match kind(env, value)? {
        3 => {
            let n = input_number(env, value)?;
            if n.abs() > MAX_SAFE_INTEGER || n.fract() != 0.0 {
                return Err(range(c"Expected an exact safe integer Number or BigInt"));
            }
            Ok(n as i64)
        }
        9 => {
            let mut n = 0i64;
            let mut lossless = false;
            ok(unsafe { (api()?.get_signed)(env, value, &mut n, &mut lossless) })?;
            if !lossless {
                return Err(range(c"BigInt outside signed 64-bit range"));
            }
            Ok(n)
        }
        _ => Err(wrong_type(c"Expected an integer Number or BigInt")),
    }
}
fn input_unsigned(env: Env, value: Value) -> Result<u64> {
    match kind(env, value)? {
        3 => {
            let n = input_number(env, value)?;
            if n < 0.0 || n > MAX_SAFE_INTEGER || n.fract() != 0.0 {
                return Err(range(
                    c"Expected a nonnegative safe integer Number or BigInt",
                ));
            }
            Ok(n as u64)
        }
        9 => {
            let mut n = 0u64;
            let mut lossless = false;
            ok(unsafe { (api()?.get_unsigned)(env, value, &mut n, &mut lossless) })?;
            if !lossless {
                return Err(range(c"BigInt outside unsigned 64-bit range"));
            }
            Ok(n)
        }
        _ => Err(wrong_type(c"Expected an integer Number or BigInt")),
    }
}
fn signed<T: TryFrom<i64>>(env: Env, value: Value) -> Result<T> {
    T::try_from(input_signed(env, value)?)
        .map_err(|_| range(c"Integer outside the declared signed type range"))
}
fn unsigned<T: TryFrom<u64>>(env: Env, value: Value) -> Result<T> {
    T::try_from(input_unsigned(env, value)?)
        .map_err(|_| range(c"Integer outside the declared unsigned type range"))
}
fn single(env: Env, value: Value) -> Result<f32> {
    let n = input_number(env, value)? as f32;
    if !n.is_finite() {
        return Err(range(c"Number outside finite f32 range"));
    }
    Ok(n)
}
fn boolean(env: Env, value: Value) -> Result<bool> {
    if kind(env, value)? != 2 {
        return Err(wrong_type(c"Expected a Boolean"));
    }
    let mut result = false;
    ok(unsafe { (api()?.get_bool)(env, value, &mut result) })?;
    Ok(result)
}
fn string(env: Env, value: Value) -> Result<String> {
    if kind(env, value)? != 4 {
        return Err(wrong_type(c"Expected a String"));
    }
    let api = api()?;
    let mut size = 0usize;
    // SAFETY: query required UTF-16 length first, then allocate exactly that
    // plus the documented trailing NUL. Never borrow memory from the runtime.
    ok(unsafe { (api.get_string)(env, value, ptr::null_mut(), 0, &mut size) })?;
    if size > MAX_STRING_UNITS {
        return Err(range(c"String exceeds the 1 Mi UTF-16 unit limit"));
    }
    let mut units = vec![0u16; size + 1];
    let mut written = 0;
    ok(unsafe { (api.get_string)(env, value, units.as_mut_ptr(), units.len(), &mut written) })?;
    if written != size {
        return Err(runtime(c"Node-API string copy length changed"));
    }
    units.truncate(written);
    String::from_utf16(&units)
        .map_err(|_| wrong_type(c"String contains an unpaired UTF-16 surrogate"))
}
fn make_number(env: Env, n: f64) -> Result<Value> {
    if !n.is_finite() {
        return Err(range(c"Mikasa returned a non-finite Number"));
    }
    let mut value = ptr::null_mut();
    ok(unsafe { (api()?.make_double)(env, n, &mut value) })?;
    Ok(value)
}
fn make_signed(env: Env, n: i64) -> Result<Value> {
    if (-9_007_199_254_740_991..=9_007_199_254_740_991).contains(&n) {
        return make_number(env, n as f64);
    }
    let mut value = ptr::null_mut();
    ok(unsafe { (api()?.make_signed)(env, n, &mut value) })?;
    Ok(value)
}
fn make_unsigned(env: Env, n: u64) -> Result<Value> {
    if n <= 9_007_199_254_740_991 {
        return make_number(env, n as f64);
    }
    let mut value = ptr::null_mut();
    ok(unsafe { (api()?.make_unsigned)(env, n, &mut value) })?;
    Ok(value)
}
fn make_bool(env: Env, n: bool) -> Result<Value> {
    let mut value = ptr::null_mut();
    ok(unsafe { (api()?.make_bool)(env, n, &mut value) })?;
    Ok(value)
}
fn make_string(env: Env, n: String) -> Result<Value> {
    if n.len() > MAX_STRING_BYTES {
        return Err(range(c"Mikasa returned a String larger than 4 MiB"));
    }
    let mut value = ptr::null_mut();
    // SAFETY: the string lives until Node-API copies its explicit UTF-8 length,
    // including embedded NUL bytes; no pointer survives the call.
    ok(unsafe { (api()?.make_string)(env, n.as_ptr().cast(), n.len(), &mut value) })?;
    Ok(value)
}
fn undefined(env: Env) -> Result<Value> {
    let mut value = ptr::null_mut();
    ok(unsafe { (api()?.undefined)(env, &mut value) })?;
    Ok(value)
}
fn register(env: Env, exports: Value, name: &CStr, callback: Callback) -> Result<()> {
    let api = api()?;
    let mut function = ptr::null_mut();
    // SAFETY: static callback, name and exports supplied by the registration
    // ABI; Node-API manages the resulting function and its lifetime.
    ok(unsafe {
        (api.create_function)(
            env,
            name.as_ptr(),
            name.to_bytes().len(),
            callback,
            ptr::null_mut(),
            &mut function,
        )
    })?;
    ok(unsafe { (api.set_named)(env, exports, name.as_ptr(), function) })
}
