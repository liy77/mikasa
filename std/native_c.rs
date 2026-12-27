// Public scalar C classes for the Rust backend. The implementation above is
// the same registry used by Astra. The mutex serializes calls and lifetimes.
use std::sync::{Mutex, MutexGuard, OnceLock};
fn c_registry() -> MutexGuard<'static, CRegistry> {
    static REGISTRY: OnceLock<Mutex<CRegistry>> = OnceLock::new();
    REGISTRY
        .get_or_init(|| Mutex::new(CRegistry::default()))
        .lock()
        .unwrap_or_else(|err| err.into_inner())
}
fn c_require<T>(result: Result<T, String>) -> T {
    result.unwrap_or_else(|err| panic!("{err}"))
}

#[derive(Clone, Copy)]
pub struct CLibrary {
    handle: i64,
}
#[allow(non_snake_case)]
impl CLibrary {
    pub fn open_trusted(path: &str) -> Self {
        Self {
            handle: c_require(c_registry().open_trusted(path)),
        }
    }
    pub fn open_linked(path: &str) -> Self {
        Self {
            handle: c_require(c_registry().open_linked(path)),
        }
    }
    pub fn open_verified_linked(path: &str) -> Self {
        Self {
            handle: c_require(c_registry().open_verified_linked(path)),
        }
    }
    pub fn bind_i32(&self, symbol: &str, arity: i64) -> CI32 {
        assert!((0..=3).contains(&arity), "C: arity must be 0..=3");
        CI32 {
            handle: c_require(c_registry().bind(self.handle, symbol, 0 * 4 + arity)),
        }
    }
    pub fn bind_i64(&self, symbol: &str, arity: i64) -> CI64 {
        assert!((0..=3).contains(&arity), "C: arity must be 0..=3");
        CI64 {
            handle: c_require(c_registry().bind(self.handle, symbol, 1 * 4 + arity)),
        }
    }
    pub fn bind_f32(&self, symbol: &str, arity: i64) -> CF32 {
        assert!((0..=3).contains(&arity), "C: arity must be 0..=3");
        CF32 {
            handle: c_require(c_registry().bind(self.handle, symbol, 2 * 4 + arity)),
        }
    }
    pub fn bind_f64(&self, symbol: &str, arity: i64) -> CF64 {
        assert!((0..=3).contains(&arity), "C: arity must be 0..=3");
        CF64 {
            handle: c_require(c_registry().bind(self.handle, symbol, 3 * 4 + arity)),
        }
    }
    pub fn bind_linked_i32(&self, symbol: &str, arity: i64) -> CI32 {
        assert!((0..=3).contains(&arity), "C: arity must be 0..=3");
        CI32 {
            handle: c_require(c_registry().bind_linked(self.handle, symbol, 0 + arity)),
        }
    }
    pub fn bind_linked_i64(&self, symbol: &str, arity: i64) -> CI64 {
        assert!((0..=3).contains(&arity), "C: arity must be 0..=3");
        CI64 {
            handle: c_require(c_registry().bind_linked(self.handle, symbol, 4 + arity)),
        }
    }
    pub fn bind_linked_f32(&self, symbol: &str, arity: i64) -> CF32 {
        assert!((0..=3).contains(&arity), "C: arity must be 0..=3");
        CF32 {
            handle: c_require(c_registry().bind_linked(self.handle, symbol, 8 + arity)),
        }
    }
    pub fn bind_linked_f64(&self, symbol: &str, arity: i64) -> CF64 {
        assert!((0..=3).contains(&arity), "C: arity must be 0..=3");
        CF64 {
            handle: c_require(c_registry().bind_linked(self.handle, symbol, 12 + arity)),
        }
    }
    pub fn bind_void(&self, symbol: &str, arity: i64) -> CVoid {
        assert!((0..=1).contains(&arity), "C: void arity must be 0..=1");
        CVoid {
            handle: c_require(c_registry().bind(self.handle, symbol, 32 + arity)),
        }
    }
    pub fn bind_f64_i32(&self, symbol: &str) -> CF64I32 {
        CF64I32 {
            handle: c_require(c_registry().bind(self.handle, symbol, 34)),
        }
    }
    pub fn bind_i32_f64(&self, symbol: &str) -> CI32F64 {
        CI32F64 {
            handle: c_require(c_registry().bind(self.handle, symbol, 35)),
        }
    }
    pub fn close(&self) {
        c_require(c_registry().close_library(self.handle));
    }
}

#[derive(Clone, Copy)]
pub struct CI32 {
    handle: i64,
}
impl CI32 {
    pub fn call0(&self) -> i64 {
        c_require(c_registry().call(self.handle, 0, [0, 0, 0]))
    }
    pub fn call1(&self, a: i64) -> i64 {
        c_require(c_registry().call(self.handle, 1, [a, 0, 0]))
    }
    pub fn call2(&self, a: i64, b: i64) -> i64 {
        c_require(c_registry().call(self.handle, 2, [a, b, 0]))
    }
    pub fn call3(&self, a: i64, b: i64, c: i64) -> i64 {
        c_require(c_registry().call(self.handle, 3, [a, b, c]))
    }
    pub fn close(&self) {
        c_require(c_registry().close_function(self.handle));
    }
}

#[derive(Clone, Copy)]
pub struct CI64 {
    handle: i64,
}
impl CI64 {
    pub fn call0(&self) -> i64 {
        c_require(c_registry().call(self.handle, 4, [0, 0, 0]))
    }
    pub fn call1(&self, a: i64) -> i64 {
        c_require(c_registry().call(self.handle, 5, [a, 0, 0]))
    }
    pub fn call2(&self, a: i64, b: i64) -> i64 {
        c_require(c_registry().call(self.handle, 6, [a, b, 0]))
    }
    pub fn call3(&self, a: i64, b: i64, c: i64) -> i64 {
        c_require(c_registry().call(self.handle, 7, [a, b, c]))
    }
    pub fn close(&self) {
        c_require(c_registry().close_function(self.handle));
    }
}

#[derive(Clone, Copy)]
pub struct CF32 {
    handle: i64,
}
impl CF32 {
    pub fn call0(&self) -> f32 {
        f32::from_bits(c_require(c_registry().call(self.handle, 8, [0, 0, 0])) as u32)
    }
    pub fn call1(&self, a: f32) -> f32 {
        f32::from_bits(
            c_require(c_registry().call(self.handle, 9, [i64::from(a.to_bits()), 0, 0])) as u32,
        )
    }
    pub fn call2(&self, a: f32, b: f32) -> f32 {
        f32::from_bits(c_require(c_registry().call(
            self.handle,
            10,
            [i64::from(a.to_bits()), i64::from(b.to_bits()), 0],
        )) as u32)
    }
    pub fn call3(&self, a: f32, b: f32, c: f32) -> f32 {
        f32::from_bits(c_require(c_registry().call(
            self.handle,
            11,
            [
                i64::from(a.to_bits()),
                i64::from(b.to_bits()),
                i64::from(c.to_bits()),
            ],
        )) as u32)
    }
    pub fn close(&self) {
        c_require(c_registry().close_function(self.handle));
    }
}

#[derive(Clone, Copy)]
pub struct CF64 {
    handle: i64,
}
impl CF64 {
    pub fn call0(&self) -> f64 {
        f64::from_bits(c_require(c_registry().call(self.handle, 12, [0, 0, 0])) as u64)
    }
    pub fn call1(&self, a: f64) -> f64 {
        f64::from_bits(
            c_require(c_registry().call(self.handle, 13, [a.to_bits() as i64, 0, 0])) as u64,
        )
    }
    pub fn call2(&self, a: f64, b: f64) -> f64 {
        f64::from_bits(c_require(c_registry().call(
            self.handle,
            14,
            [a.to_bits() as i64, b.to_bits() as i64, 0],
        )) as u64)
    }
    pub fn call3(&self, a: f64, b: f64, c: f64) -> f64 {
        f64::from_bits(c_require(c_registry().call(
            self.handle,
            15,
            [a.to_bits() as i64, b.to_bits() as i64, c.to_bits() as i64],
        )) as u64)
    }
    pub fn close(&self) {
        c_require(c_registry().close_function(self.handle));
    }
}

// Actual target-dependent C ABI types for the generated Rust backend.
// The hosted scalar registry still never passes raw pointers or guesses ABI.
pub use std::ffi::{
    c_char, c_double, c_float, c_int, c_long, c_longlong, c_schar, c_short, c_uchar, c_uint,
    c_ulong, c_ulonglong, c_ushort, c_void, CStr, CString,
};

#[derive(Clone, Copy)]
pub struct CVoid {
    handle: i64,
}
impl CVoid {
    pub fn call0(&self) {
        c_require(c_registry().call(self.handle, 32, [0, 0, 0]));
    }
    pub fn call1(&self, a: i64) {
        c_require(c_registry().call(self.handle, 33, [a, 0, 0]));
    }
    pub fn close(&self) {
        c_require(c_registry().close_function(self.handle));
    }
}

#[derive(Clone, Copy)]
pub struct CF64I32 {
    handle: i64,
}
impl CF64I32 {
    pub fn call2(&self, a: f64, b: i64) -> f64 {
        f64::from_bits(
            c_require(c_registry().call(self.handle, 34, [a.to_bits() as i64, b, 0])) as u64,
        )
    }
    pub fn close(&self) {
        c_require(c_registry().close_function(self.handle));
    }
}

#[derive(Clone, Copy)]
pub struct CI32F64 {
    handle: i64,
}
impl CI32F64 {
    pub fn call2(&self, a: i64, b: f64) -> f64 {
        f64::from_bits(
            c_require(c_registry().call(self.handle, 35, [a, b.to_bits() as i64, 0])) as u64,
        )
    }
    pub fn close(&self) {
        c_require(c_registry().close_function(self.handle));
    }
}
