//! `@pqc`: ML-KEM-768 through the code the other backends share. Keys stay opaque.
use super::sync::native_of;
use super::{alloc, fail, int, list, native, want_int, want_items, want_str, Native, Obj, V};

#[allow(dead_code)]
#[path = "../../../../std/pqc.rs"]
mod shared;

macro_rules! opaque {
    ($name:ident, $inner:ty, $kind:literal) => {
        struct $name($inner);
        impl Native for $name {
            fn kind(&self) -> &'static str {
                $kind
            }
            fn call(&mut self, _method: &str, _args: &[V]) -> Option<V> {
                None
            }
            fn as_any(&mut self) -> &mut dyn std::any::Any {
                self
            }
        }
    };
}
opaque!(Private, shared::PrivateKey, "ML-KEM-768 private key");
opaque!(Public, shared::PublicKey, "ML-KEM-768 public key");
opaque!(Secret, shared::SharedSecret, "ML-KEM-768 shared secret");

fn result<T>(r: Result<T, String>, ok: impl FnOnce(T) -> V) -> V {
    match r {
        Ok(v) => ok(v),
        Err(e) => super::err_str(e),
    }
}

fn held<T: 'static>(v: V) -> &'static mut T {
    native_of::<T>(v).unwrap_or_else(|| fail("expected a pqc key"))
}

fn numbers(wire: Vec<i64>) -> V {
    list(wire.into_iter().map(int).collect())
}

fn wire(v: V) -> Vec<i64> {
    want_items(v).iter().map(|x| want_int(*x)).collect()
}

pub fn keygen(_: &[V]) -> V {
    result(shared::keygen(), |k| native(Private(k)))
}

pub fn public_key(a: &[V]) -> V {
    result(shared::public_key(&held::<Private>(a[0]).0), |k| {
        native(Public(k))
    })
}

pub fn export_public_key(a: &[V]) -> V {
    result(shared::export_public_key(&held::<Public>(a[0]).0), numbers)
}

pub fn import_public_key(a: &[V]) -> V {
    result(shared::import_public_key(wire(a[0])), |k| native(Public(k)))
}

pub fn encapsulate(a: &[V]) -> V {
    result(shared::encapsulate(&held::<Public>(a[0]).0), |(c, s)| {
        let c = numbers(c);
        alloc(Obj::Tuple(vec![c, native(Secret(s))]))
    })
}

pub fn decapsulate(a: &[V]) -> V {
    let key = &held::<Private>(a[0]).0;
    result(shared::decapsulate(key, wire(a[1])), |s| native(Secret(s)))
}

pub fn derive_key_bytes(a: &[V]) -> V {
    let secret = &held::<Secret>(a[0]).0;
    result(shared::derive_key_bytes(secret, want_str(a[1])), numbers)
}

/// Stops the program unless both sides derived the same bytes.
pub fn assert_keys_equal(a: &[V]) -> V {
    let (x, y) = (wire(a[0]), wire(a[1]));
    let differ = x
        .iter()
        .zip(&y)
        .fold(x.len() ^ y.len(), |d, (p, q)| d | (p ^ q) as usize);
    if differ != 0 {
        fail("pqc_keys_differ");
    }
    super::NULL
}
