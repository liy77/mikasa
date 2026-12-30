//! In-process MocidaUI host behind `@uikit`'s `UiHost`.
//!
//! A host executable links this runtime together with MocidaUI and registers its entry
//! points with [`register_ui_host`] before running a program.

use super::libs::Builtin;
use super::*;
use std::sync::OnceLock;

/// Entry points of an in-process MocidaUI host.
#[derive(Clone, Copy)]
pub struct UiHostTable {
    /// Opens a document on the renderer thread. 0 on success.
    pub start: unsafe extern "C" fn(*const u8, usize, i32) -> i32,
    /// Ends the current tick and waits for the next. 1 while open.
    pub next: unsafe extern "C" fn() -> i32,
    pub get_i32: unsafe extern "C" fn(*const u8, usize) -> i32,
    pub set_i32: unsafe extern "C" fn(*const u8, usize, i32),
    pub get: unsafe extern "C" fn(*const u8, usize, *mut usize) -> *const u8,
    pub set: unsafe extern "C" fn(*const u8, usize, *const u8, usize),
    pub animate: unsafe extern "C" fn(),
    pub error: unsafe extern "C" fn(*mut usize) -> *const u8,
    /// Runs a callback on the renderer thread during a tick.
    pub call: unsafe extern "C" fn(usize, i64) -> i64,
    /// Desktop glass and ink operations, see [`glass`].
    pub glass: unsafe extern "C" fn(i32, i64, i64, i64, i64) -> i64,
}

/// Operations of [`UiHostTable::glass`].
pub mod glass {
    /// Follows the desktop behind window `a`, posting message `b` to it on changes.
    pub const FOLLOW: i32 = 0;
    pub const STOP: i32 = 1;
    /// 1 light, 0 dark, -1 unknown.
    pub const BEHIND: i32 = 2;
    /// -1 off, 0 light ink, 1 dark ink.
    pub const AUTO_INK: i32 = 3;
    /// Paints the composed glass under layer `a` of size `b` (w | h << 32), scale `c` in
    /// thousandths, with dark ink when `d` is 1.
    pub const COMPOSE: i32 = 4;
    /// Copies the desktop at `b` (x | y << 32) of size `c` into the pixels at `a`.
    pub const CAPTURE: i32 = 5;
    /// Paints glass under layer `a` inside the f32 distances at `b` over the desktop at `c`.
    /// `d` packs w, h (16 bits each) and scale and bezel in hundredths (16 bits each).
    pub const SHAPE: i32 = 6;
}

static HOST: OnceLock<UiHostTable> = OnceLock::new();

/// Installs the MocidaUI host of this executable.
pub fn register_ui_host(table: UiHostTable) {
    let _ = HOST.set(table);
}

fn host() -> Option<&'static UiHostTable> {
    HOST.get()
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
                in_tick(false);
                let open = blocking(|| unsafe { next() });
                in_tick(open == 1);
                int(open as i64)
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
            None => string("this executable has no MocidaUI host"),
        },
        "__uihost_available" => |_| int(host().is_some() as i64),
        "__uihost_call" => |a| {
            let at = want_int(arg(a, 0)) as usize;
            let value = want_int(arg(a, 1));
            match host() {
                Some(h) => {
                    let call = h.call;
                    int(blocking(|| unsafe { call(at, value) }))
                }
                None => int(-1),
            }
        },
        "__uihost_glass" => |a| {
            let op = want_int(arg(a, 0)) as i32;
            let n = |i| a.get(i).map_or(0, |v| want_int(*v));
            let (w, x, y, z) = (n(1), n(2), n(3), n(4));
            match host() {
                Some(h) => {
                    let glass = h.glass;
                    if op == glass::AUTO_INK {
                        // Only stores a choice.
                        return int(unsafe { glass(op, w, x, y, z) });
                    }
                    int(blocking(|| unsafe { glass(op, w, x, y, z) }))
                }
                None => int(-1),
            }
        },
        _ => return None,
    })
}
