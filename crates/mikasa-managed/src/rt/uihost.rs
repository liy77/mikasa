//! In-process MocidaUI host (`mui_host.dll`) behind `@uikit`'s `UiHost`.

use super::libs::Builtin;
use super::*;
use std::sync::OnceLock;

type Start = unsafe extern "C" fn(*const u8, usize, i32) -> i32;
type Next = unsafe extern "C" fn() -> i32;
type GetI32 = unsafe extern "C" fn(*const u8, usize) -> i32;
type SetI32 = unsafe extern "C" fn(*const u8, usize, i32);
type Get = unsafe extern "C" fn(*const u8, usize, *mut usize) -> *const u8;
type Set = unsafe extern "C" fn(*const u8, usize, *const u8, usize);
type Animate = unsafe extern "C" fn();
type Error = unsafe extern "C" fn(*mut usize) -> *const u8;

struct Host {
    start: Start,
    next: Next,
    get_i32: GetI32,
    set_i32: SetI32,
    get: Get,
    set: Set,
    animate: Animate,
    error: Error,
}

static HOST: OnceLock<Option<Host>> = OnceLock::new();

#[cfg(windows)]
fn load() -> Option<Host> {
    use std::os::windows::ffi::OsStrExt;
    extern "system" {
        fn LoadLibraryW(name: *const u16) -> usize;
        fn GetProcAddress(module: usize, name: *const u8) -> usize;
    }
    let path = match std::env::var_os("MUI_HOST_LIB") {
        Some(p) => std::path::PathBuf::from(p),
        None => std::env::current_exe().ok()?.parent()?.join("mui_host.dll"),
    };
    if !path.is_file() {
        return None;
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        let module = LoadLibraryW(wide.as_ptr());
        if module == 0 {
            return None;
        }
        macro_rules! sym {
            ($name:literal, $ty:ty) => {{
                let at = GetProcAddress(module, concat!($name, "\0").as_ptr());
                if at == 0 {
                    return None;
                }
                std::mem::transmute::<usize, $ty>(at)
            }};
        }
        Some(Host {
            start: sym!("mui_host_start", Start),
            next: sym!("mui_host_next", Next),
            get_i32: sym!("mui_host_get_i32", GetI32),
            set_i32: sym!("mui_host_set_i32", SetI32),
            get: sym!("mui_host_get", Get),
            set: sym!("mui_host_set", Set),
            animate: sym!("mui_host_animate", Animate),
            error: sym!("mui_host_error", Error),
        })
    }
}

#[cfg(not(windows))]
fn load() -> Option<Host> {
    None
}

fn host() -> Option<&'static Host> {
    HOST.get_or_init(load).as_ref()
}

fn arg(a: &[V], i: usize) -> V {
    *a.get(i)
        .unwrap_or_else(|| fail(format!("missing argument {}", i + 1)))
}

unsafe fn owned(ptr: *const u8, len: usize) -> V {
    if ptr.is_null() || len == 0 {
        return string("");
    }
    string(String::from_utf8_lossy(std::slice::from_raw_parts(ptr, len)).into_owned())
}

pub fn lookup(name: &str) -> Option<Builtin> {
    Some(match name {
        "__uihost_start" => |a| {
            let path = want_str(arg(a, 0));
            let hidden = want_int(arg(a, 1)) as i32;
            int(host().map_or(
                -2,
                |h| unsafe { (h.start)(path.as_ptr(), path.len(), hidden) } as i64,
            ))
        },
        "__uihost_next" => |_| match host() {
            Some(h) => {
                let next = h.next;
                int(blocking(|| unsafe { next() }) as i64)
            }
            None => int(0),
        },
        "__uihost_get_i32" => |a| {
            let name = want_str(arg(a, 0));
            int(
                host().map_or(0, |h| unsafe { (h.get_i32)(name.as_ptr(), name.len()) }
                    as i64),
            )
        },
        "__uihost_set_i32" => |a| {
            let name = want_str(arg(a, 0));
            let value = want_int(arg(a, 1)) as i32;
            if let Some(h) = host() {
                unsafe { (h.set_i32)(name.as_ptr(), name.len(), value) }
            }
            NULL
        },
        "__uihost_get" => |a| {
            let name = want_str(arg(a, 0));
            match host() {
                Some(h) => unsafe {
                    let mut len = 0;
                    let ptr = (h.get)(name.as_ptr(), name.len(), &mut len);
                    owned(ptr, len)
                },
                None => string(""),
            }
        },
        "__uihost_set" => |a| {
            let name = want_str(arg(a, 0));
            let value = want_str(arg(a, 1));
            if let Some(h) = host() {
                unsafe { (h.set)(name.as_ptr(), name.len(), value.as_ptr(), value.len()) }
            }
            NULL
        },
        "__uihost_animate" => |_| {
            if let Some(h) = host() {
                unsafe { (h.animate)() }
            }
            NULL
        },
        "__uihost_error" => |_| match host() {
            Some(h) => unsafe {
                let mut len = 0;
                let ptr = (h.error)(&mut len);
                owned(ptr, len)
            },
            None => string("mui_host.dll was not found"),
        },
        _ => return None,
    })
}
