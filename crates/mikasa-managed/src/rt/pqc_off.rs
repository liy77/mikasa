//! `@pqc` in a runtime built without the `crypto` feature.
use super::{fail, V};

macro_rules! missing {
    ($($name:ident),*) => {$(
        pub fn $name(_: &[V]) -> V {
            fail("@pqc needs a runtime built with the `crypto` feature")
        }
    )*};
}
missing!(
    assert_keys_equal,
    keygen,
    public_key,
    export_public_key,
    import_public_key,
    encapsulate,
    decapsulate,
    derive_key_bytes
);
